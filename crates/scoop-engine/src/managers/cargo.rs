//! cargo install manages standalone binaries, not a project's Cargo.toml.
//! Never use cargo update for this operation.
use super::{
    Instance, Record,
    cli::Tool,
    developer::{Ecosystem, SEARCH_LIMIT, release},
};
use crate::{Action, Request};
use std::{
    env,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub(super) struct Crates;

fn crate_name(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id.as_bytes()[0].is_ascii_alphanumeric()
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_'))
}

struct Config {
    root: PathBuf,
    registry: String,
    // Cargo reports the index, not the registry alias, in install --list.
    // Never send this value to the webview. It can contain credentials.
    index: Option<String>,
}

fn configuration(home: &Path, override_root: Option<PathBuf>) -> Result<Config, String> {
    // Cargo gives the legacy, extensionless file priority if both exist.
    let config = [home.join("config"), home.join("config.toml")]
        .into_iter()
        .find(|p| p.is_file());
    let mut root = None;
    let mut registry = env::var("CARGO_REGISTRY_DEFAULT").ok();
    let mut index = None;
    if let Some(file) = config {
        let raw = std::fs::read_to_string(file).map_err(|e| e.to_string())?;
        let value: toml::Value =
            toml::from_str(&raw).map_err(|_| "Cannot parse Cargo configuration")?;
        if let Some(path) = value
            .get("install")
            .and_then(|v| v.get("root"))
            .and_then(|s| s.as_str())
        {
            root = Some(home.parent().unwrap_or(home).join(path));
        }
        if registry.is_none() {
            registry = value
                .get("registry")
                .and_then(|v| v.get("default"))
                .and_then(|s| s.as_str())
                .map(str::to_owned);
        }
        if let Some(name) = registry.as_ref() {
            index = value
                .get("registries")
                .and_then(|v| v.get(name))
                .and_then(|v| v.get("index"))
                .and_then(|s| s.as_str())
                .map(str::to_owned);
        }
    }
    let root = override_root.or(root).unwrap_or_else(|| home.to_path_buf());
    if !root.is_absolute() {
        return Err("Cargo install root must be absolute".into());
    }
    let registry = registry
        .filter(|id| crate_name(id))
        .unwrap_or_else(|| "crates.io".into());
    let variable = format!(
        "CARGO_REGISTRIES_{}_INDEX",
        registry.to_ascii_uppercase().replace('-', "_")
    );
    let index = env::var(variable).ok().or(index);
    Ok(Config {
        root,
        registry,
        index,
    })
}

fn parse_installed(text: &str, bin: &Path, registry: &str) -> Result<Vec<Record>, String> {
    let mut items = Vec::new();
    for line in text
        .lines()
        .filter(|s| !s.trim().is_empty() && !s.starts_with(char::is_whitespace))
    {
        let (name, rest) = line
            .strip_suffix(':')
            .and_then(|l| l.split_once(" v"))
            .ok_or("Unrecognized cargo install --list output")?;
        let (version, source) = rest.split_once(' ').unwrap_or((rest, ""));
        if !crate_name(name) || !release(version) {
            continue;
        }
        items.push(Record {
            id: name.into(),
            name: name.into(),
            version: version.into(),
            location: Some(bin.to_path_buf()),
            local: if source.is_empty() {
                registry != "crates.io"
            } else {
                source != format!("(registry `{registry}`)")
            },
            ..Record::default()
        });
    }
    Ok(items)
}

fn parse_results(text: &str) -> Vec<Record> {
    text.lines()
        .filter_map(|line| {
            let (name, rest) = line.split_once(" = \"")?;
            let (version, desc) = rest.split_once('"')?;
            if !crate_name(name) || !release(version) {
                return None;
            }
            Some(Record {
                id: name.into(),
                name: name.into(),
                version: version.into(),
                description: desc
                    .trim_start()
                    .trim_start_matches('#')
                    .trim()
                    .chars()
                    .take(1024)
                    .collect(),
                ..Record::default()
            })
        })
        .collect()
}

impl Ecosystem for Crates {
    fn valid(&self, name: &str) -> bool {
        crate_name(name)
    }
    fn installed(&self, tool: &Tool, stop: &AtomicBool) -> Result<(Instance, Vec<Record>), String> {
        let home = env::var_os("CARGO_HOME")
            .map(PathBuf::from)
            .or_else(|| dirs::home_dir().map(|p| p.join(".cargo")))
            .filter(|p| p.is_absolute())
            .ok_or("Cargo home unavailable")?;
        let Config {
            root,
            registry,
            index,
        } = configuration(&home, env::var_os("CARGO_INSTALL_ROOT").map(PathBuf::from))?;
        let bin = root.join("bin");
        let source = index.as_deref().unwrap_or(&registry);
        let packages = parse_installed(&tool.query(&["install", "--list"], stop)?, &bin, source)?;
        let mut instance = tool.instance(root, bin, Some(registry))?;
        if let Some(index) = index {
            use sha2::{Digest, Sha256};
            instance.key = format!(
                "{:x}",
                Sha256::digest(format!("{}\0{}", instance.key, index))
            );
        }
        Ok((instance, packages))
    }

    fn search(&self, tool: &Tool, query: &str, stop: &AtomicBool) -> Result<Vec<Record>, String> {
        let out = tool.query(
            &["search", "--limit", &SEARCH_LIMIT.to_string(), query],
            stop,
        )?;
        Ok(parse_results(&out))
    }
    fn metadata(&self, tool: &Tool, name: &str, stop: &AtomicBool) -> Result<Record, String> {
        self.search(tool, name, stop)?
            .into_iter()
            .find(|p| p.id == name)
            .ok_or_else(|| "No exact registry release for this crate".into())
    }
    fn arguments(&self, req: &Request, name: &str, version: &str) -> Vec<String> {
        if matches!(req.action, Action::Uninstall { .. }) {
            vec!["uninstall".into(), name.into()]
        } else {
            vec![
                "install".into(),
                name.into(),
                "--version".into(),
                version.into(),
            ]
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tools_are_not_their_executables_or_project_dependencies() {
        let items=parse_installed("ripgrep v14.1.1:\n    rg.exe\nlocal-cli v0.1.0 (C:\\work tree):\n    a.exe\n    b.exe\n",Path::new("bin"), "crates.io").unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, "ripgrep");
        assert!(!items[0].local);
        assert!(items[1].local);
        let custom = parse_installed(
            "tool v1.2.3 (registry `pilot`):\nother v1.2.3:\n",
            Path::new("bin"),
            "pilot",
        )
        .unwrap();
        assert!(!custom[0].local);
        assert!(custom[1].local);
        let hits = parse_results("ripgrep = \"16.0.0\"    # text search\n... 13 more\n");
        assert_eq!(hits[0].description, "text search");
        assert!(parse_installed("unrecognized!", Path::new("bin"), "crates.io").is_err());
        for bad in [
            "--git",
            "x@y",
            "a/b",
            "x --force",
            "git+https://example.org",
            "a|b",
        ] {
            assert!(!crate_name(bad))
        }
    }

    #[test]
    fn install_root_precedence() {
        let dir = tempfile::tempdir().unwrap();
        let home = dir.path().join(".cargo");
        std::fs::create_dir_all(&home).unwrap();
        let root = |p| configuration(&home, p).unwrap().root;
        assert_eq!(root(None), home);
        std::fs::write(home.join("config.toml"), "[install]\nroot = 'tools'\n").unwrap();
        assert_eq!(root(None), dir.path().join("tools"));
        let custom = dir.path().join("custom");
        assert_eq!(root(Some(custom.clone())), custom);
    }
}
