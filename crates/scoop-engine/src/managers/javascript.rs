//! npm, pnpm and Bun speak the same registry language. Their global layouts,
//! executable directories, CLI flags and ownership are independent.
use super::{
    Instance, ManagerId, Record,
    cli::{Tool, path_from},
    developer::{Ecosystem, SEARCH_LIMIT, release},
};
use crate::{Action, Request};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub(super) struct JavaScript;

fn segment(value: &str) -> bool {
    value
        .as_bytes()
        .first()
        .is_some_and(u8::is_ascii_alphanumeric)
        && value
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        && !value.contains("..")
}

fn package_name(id: &str) -> bool {
    if id.len() > 214 {
        return false;
    }
    match id.strip_prefix('@') {
        Some(scoped) => scoped
            .split_once('/')
            .is_some_and(|(scope, pkg)| segment(scope) && segment(pkg)),
        None => segment(id),
    }
}

fn description(item: &Value) -> String {
    item["description"]
        .as_str()
        .unwrap_or("")
        .chars()
        .take(1024)
        .collect()
}

fn hit(item: &Value) -> Option<Record> {
    let id = item["name"].as_str().filter(|id| package_name(id))?;
    let version = item["version"].as_str().filter(|v| release(v))?;
    Some(Record {
        id: id.into(),
        name: id.into(),
        version: version.into(),
        description: description(item),
        ..Record::default()
    })
}

fn json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("Invalid package manager JSON: {e}"))
}

fn registry_spec(spec: &str) -> bool {
    !spec.is_empty()
        && !spec.contains([':', '/', '\\'])
        && !spec.starts_with('.')
        && !spec.ends_with(".tgz")
}

fn project_is_local(modules: &Path, id: &str) -> bool {
    // Newer pnpm versions keep the origin in the per-tool project, even
    // when list reports an ordinary version for a file or git installation.
    let Some(project) = modules.parent() else {
        return true;
    };
    let manifest = project.join("package.json");
    if !manifest.is_file() {
        return false;
    }
    let Ok(data) = crate::read_json(&manifest) else {
        return true;
    };
    ["dependencies", "devDependencies", "optionalDependencies"]
        .iter()
        .any(|key| {
            data[*key][id]
                .as_str()
                .is_some_and(|spec| !registry_spec(spec))
        })
}

fn list_json(text: &str, root: &Path, manager: ManagerId) -> Result<Vec<Record>, String> {
    let data = json(text)?;
    // npm returns an object. pnpm returns a list of global environments.
    let lists = match data.as_array() {
        Some(v) => v.as_slice(),
        None => std::slice::from_ref(&data),
    };
    let mut packages = Vec::new();
    for list in lists {
        if !list.is_object() || list.get("error").is_some() {
            return Err("Global package list unavailable".into());
        }
        let Some(deps) = list.get("dependencies") else {
            continue;
        };
        for (id, dep) in deps.as_object().ok_or("Invalid global package list")? {
            if !package_name(id) {
                continue;
            }
            let declared = dep["name"]
                .as_str()
                .or_else(|| dep["from"].as_str())
                .unwrap_or(id);
            let mut linked = dep["link"].as_bool().unwrap_or(false)
                || dep["resolved"]
                    .as_str()
                    .is_some_and(|url| url.starts_with("file:") || url.starts_with("git"))
                || declared != id;
            // pnpm may put every global package into a different virtual
            // project. Prefer its reported path, never infer an npm prefix.
            let location = if manager == ManagerId::Npm {
                let folder = root.join(id);
                linked |= folder.is_symlink();
                Some(folder)
            } else {
                let folder = dep["path"]
                    .as_str()
                    .map(PathBuf::from)
                    .filter(|p| p.is_absolute() && p.ends_with(Path::new("node_modules").join(id)))
                    .or_else(|| root.ends_with("node_modules").then(|| root.join(id)));
                if let Some(modules) = folder
                    .as_deref()
                    .and_then(|p| p.ancestors().find(|part| part.ends_with("node_modules")))
                {
                    linked |= project_is_local(modules, id)
                } else {
                    linked = true;
                }
                // pnpm on Windows can report a verbatim path. Preserve
                // symbolic links and keep the prefix when Win32 requires it.
                folder.map(|path| dunce::simplified(&path).to_owned())
            };
            let version = dep["version"].as_str().unwrap_or("unknown");
            packages.push(Record {
                id: id.clone(),
                name: id.clone(),
                version: version.into(),
                location,
                local: linked || !release(version),
                description: description(dep),
                ..Record::default()
            });
        }
    }
    Ok(packages)
}

fn bun_root(list: &str) -> Result<PathBuf, String> {
    // bun pm ls -g uses its actual globalDir (including bunfig overrides).
    // The tree can contain local references or scoped names; do not parse
    // a display version from it. Read only the declared direct packages.
    let base = list
        .lines()
        .find_map(|line| line.rsplit_once(" node_modules (").map(|(dir, _)| dir))
        .ok_or("Bun did not report its global package directory")?;
    path_from(base)
}

fn read_bun(dir: &Path) -> Result<Vec<Record>, String> {
    let path = dir.join("package.json");
    if !path.exists() {
        return Ok(vec![]);
    }
    let manifest = crate::read_json(&path).map_err(|e| e.to_string())?;
    let mut packages = Vec::new();
    let Some(deps) = manifest.get("dependencies") else {
        return Ok(packages);
    };
    for (id, spec) in deps.as_object().ok_or("Invalid Bun global manifest")? {
        if !package_name(id) {
            continue;
        }
        let folder = dir.join("node_modules").join(id);
        let metadata = crate::read_json(&folder.join("package.json")).unwrap_or_default();
        let version = metadata["version"].as_str().unwrap_or("unknown");
        let registry = spec.as_str().is_some_and(registry_spec);
        packages.push(Record {
            id: id.clone(),
            name: id.clone(),
            version: version.to_string(),
            local: !registry || !release(version) || metadata["name"].as_str() != Some(id),
            description: description(&metadata),
            location: Some(folder),
            ..Record::default()
        });
    }
    Ok(packages)
}

fn registry_url(tool: &Tool, stop: &AtomicBool) -> Option<String> {
    // The registry is informational. Never show or log auth configuration.
    let url = if tool.id == ManagerId::Bun {
        std::env::var("BUN_CONFIG_REGISTRY")
            .or_else(|_| std::env::var("npm_config_registry"))
            .ok()?
    } else {
        tool.query(&["config", "get", "registry"], stop).ok()?
    };
    let parsed = crate::web_address(url.trim())?;
    if parsed.query().is_some() || parsed.fragment().is_some() {
        return None;
    }
    Some(parsed.into())
}

impl Ecosystem for JavaScript {
    fn valid(&self, id: &str) -> bool {
        package_name(id)
    }
    fn installed(&self, tool: &Tool, stop: &AtomicBool) -> Result<(Instance, Vec<Record>), String> {
        let (root, bin, packages) = match tool.id {
            ManagerId::Npm | ManagerId::Pnpm => {
                let root = path_from(&tool.query(&["root", "--global"], stop)?)?;
                let bin = if tool.id == ManagerId::Npm {
                    let prefix = path_from(&tool.query(&["prefix", "--global"], stop)?)?;
                    if cfg!(windows) {
                        prefix
                    } else {
                        prefix.join("bin")
                    }
                } else {
                    path_from(&tool.query(&["bin", "--global"], stop)?)?
                };
                let list = if tool.id == ManagerId::Npm && !root.exists() {
                    Vec::new()
                } else {
                    list_json(
                        &tool
                            .query(&["list", "--global", "--depth=0", "--long", "--json"], stop)?,
                        &root,
                        tool.id,
                    )?
                };
                (root, bin, list)
            }
            ManagerId::Bun => {
                let root = bun_root(&tool.query(&["pm", "ls", "--global"], stop)?)?;
                let bin = path_from(&tool.query(&["pm", "bin", "--global"], stop)?)?;
                let list = read_bun(&root)?;
                (root.join("node_modules"), bin, list)
            }
            _ => return Err("Unsupported JavaScript manager".into()),
        };
        let registry = registry_url(tool, stop);
        Ok((tool.instance(root, bin, registry)?, packages))
    }

    fn search(&self, tool: &Tool, query: &str, stop: &AtomicBool) -> Result<Vec<Record>, String> {
        // Bun has exact metadata lookup but no npm-style full-text search.
        // Never launch npm on its behalf or assume identical private registries.
        let limit = SEARCH_LIMIT.to_string();
        let args = match tool.id {
            ManagerId::Npm => vec!["search", "--json", "--searchlimit", &limit, query],
            ManagerId::Pnpm => vec!["search", "--json", "--search-limit", &limit, query],
            _ => vec![],
        };
        let mut packages = Vec::new();
        let mut failure = None;
        if !args.is_empty() {
            match tool.query(&args, stop).and_then(|v| json(&v)) {
                Ok(data) => packages.extend(data.as_array().into_iter().flatten().filter_map(hit)),
                Err(e) => failure = Some(e),
            }
        }
        if package_name(query) && !packages.iter().any(|p| p.id == query) {
            match self.metadata(tool, query, stop) {
                Ok(item) => packages.insert(0, item),
                Err(e) if packages.is_empty() && !e.contains("404") && !e.contains("not found") => {
                    return Err(e);
                }
                _ => {}
            }
        }
        if packages.is_empty()
            && let Some(e) = failure
        {
            return Err(e);
        }
        Ok(packages)
    }

    fn metadata(&self, tool: &Tool, name: &str, stop: &AtomicBool) -> Result<Record, String> {
        if !package_name(name) {
            return Err("Invalid npm package name".into());
        }
        let verb = if tool.id == ManagerId::Bun {
            "info"
        } else {
            "view"
        };
        let raw = tool.query(
            &[verb, name, "name", "version", "description", "--json"],
            stop,
        )?;
        hit(&json(&raw)?)
            .filter(|v| v.id == name)
            .ok_or_else(|| "Registry returned no exact release".into())
    }

    fn arguments(&self, req: &Request, name: &str, version: &str) -> Vec<String> {
        let remove = matches!(&req.action, Action::Uninstall { .. });
        let verb = match (req.manager, remove) {
            (ManagerId::Npm, false) => "install",
            (ManagerId::Npm, true) => "uninstall",
            (_, false) => "add",
            (_, true) => "remove",
        };
        let target = if remove {
            name.into()
        } else {
            format!("{name}@{version}")
        };
        vec![verb.into(), "--global".into(), target]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scopes_are_not_paths_or_cli_options() {
        for id in [
            "@openai/codex",
            "@scope/project.v1",
            "some-command",
            "foo_bar",
        ] {
            assert!(package_name(id))
        }
        for id in [
            "-g",
            "@bad",
            "a/b",
            "@sc/../x",
            "https://example.org",
            "_/x",
            "a@latest",
            "@x/--all",
            "a&b",
            "foo;run",
            "a%PATH%",
            "./tool",
            "a\\\\bin",
        ] {
            assert!(!package_name(id), "{id}")
        }
    }
    #[test]
    fn pnpm_reports_independent_projects_and_npm_links_are_not_registry_upgrades() {
        let root = std::env::temp_dir().join("global root");
        let actual = root
            .join("v11")
            .join("project")
            .join("node_modules/@scope/tool");
        let pnpm = serde_json::json!([{"dependencies":{"@scope/tool":{"version":"1.2.3","from":"@scope/tool","path":actual}}}]);
        let rows = list_json(&pnpm.to_string(), &root, ManagerId::Pnpm).unwrap();
        assert_eq!(rows[0].location.as_ref(), Some(&actual));
        assert!(!rows[0].local);
        let npm = r#"{"dependencies":{"some-cli":{"version":"2.0.0","link":true,"dependencies":{"transitive":{"version":"1"}}}}}"#;
        let rows = list_json(npm, &root, ManagerId::Npm).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].local);
    }
    #[test]
    fn pnpm_file_origins_and_aliased_packages_do_not_gain_update_actions() {
        let folder = tempfile::tempdir().unwrap();
        let modules = folder.path().join("project").join("node_modules");
        std::fs::create_dir_all(&modules).unwrap();
        let path = modules.join("@dev/tool");
        let items =
            serde_json::json!([{"dependencies":{"@dev/tool":{"version":"1.0.0","path":path}}}]);
        let config = modules.parent().unwrap().join("package.json");
        for (spec, local) in [
            ("file:../app.tgz", true),
            ("npm:some-other@2", true),
            ("link:./other", true),
            ("user/repo", true),
            ("^1.2.3", false),
            ("~1.0.0", false),
        ] {
            std::fs::write(
                &config,
                serde_json::json!({"dependencies":{"@dev/tool":spec}}).to_string(),
            )
            .unwrap();
            let rows = list_json(&items.to_string(), folder.path(), ManagerId::Pnpm).unwrap();
            assert_eq!(rows[0].local, local, "{spec}");
        }
    }

    #[test]
    fn bun_reads_actual_versions_instead_of_specifiers_and_excludes_transitives() {
        let dir = tempfile::tempdir().unwrap();
        let header = format!("{} node_modules (68 installed)", dir.path().display());
        assert_eq!(bun_root(&header).unwrap(), dir.path());
        std::fs::write(
            dir.path().join("package.json"),
            r#"{"dependencies":{"@scope/app":"^1.1.0"}}"#,
        )
        .unwrap();
        let installed = dir.path().join("node_modules/@scope/app");
        std::fs::create_dir_all(&installed).unwrap();
        std::fs::write(
            installed.join("package.json"),
            r#"{"name":"@scope/app","version":"1.2.3","dependencies":{"other":"1"}}"#,
        )
        .unwrap();
        let rows = read_bun(dir.path()).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].version, "1.2.3");
        assert_eq!(rows[0].location.as_ref(), Some(&installed));
        assert!(!rows[0].local);
    }
}
