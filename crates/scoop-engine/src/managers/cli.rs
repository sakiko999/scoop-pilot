//! Resolve only known CLIs. Never run them in the GUI's launch directory:
//! a project can supply an unrelated lockfile, npmrc, toolchain or scripts.
use super::{Instance, ManagerId};
use crate::{Catalog, mdm::Event, process};
use sha2::{Digest, Sha256};
use std::{
    env,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::AtomicBool,
    time::Duration,
};

const OUTPUT_LIMIT: usize = 8 * 1024 * 1024;
pub(super) const QUERY: Duration = Duration::from_secs(25);

fn paths() -> Vec<PathBuf> {
    let mut dirs: Vec<_> = env::split_paths(&env::var_os("PATH").unwrap_or_default())
        .filter(|p| p.is_absolute())
        .collect();
    for (key, relative) in [
        ("CARGO_HOME", "bin"),
        ("BUN_INSTALL", "bin"),
        ("PNPM_HOME", ""),
        ("PNPM_HOME", "bin"),
        ("APPDATA", "npm"),
        ("LOCALAPPDATA", "pnpm"),
        ("LOCALAPPDATA", "pnpm/bin"),
        ("ProgramFiles", "nodejs"),
    ] {
        if let Some(p) = env::var_os(key)
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            dirs.push(p.join(relative));
        }
    }
    if let Some(home) = dirs::home_dir() {
        dirs.extend([home.join(".cargo/bin"), home.join(".bun/bin")]);
    }
    dirs
}

pub(super) fn detect(id: ManagerId) -> Option<PathBuf> {
    // Corepack and Node on Windows ship .cmd launchers, while a standalone
    // pnpm, Bun and rustup normally supply .exe files.
    let names: &[&str] = match (cfg!(windows), id) {
        (true, ManagerId::Npm) => &["npm.exe", "npm.cmd"],
        (true, ManagerId::Pnpm) => &["pnpm.exe", "pnpm.cmd"],
        (true, ManagerId::Bun) => &["bun.exe"],
        (true, ManagerId::Cargo) => &["cargo.exe"],
        (false, ManagerId::Npm) => &["npm"],
        (false, ManagerId::Pnpm) => &["pnpm"],
        (false, ManagerId::Bun) => &["bun"],
        (false, ManagerId::Cargo) => &["cargo"],
        _ => return None,
    };
    paths().into_iter().find_map(|base| {
        names
            .iter()
            .map(|name| base.join(name))
            .find(|p| p.is_file())
    })
}

// Canonicalize as far as the filesystem allows. A new installation often
// has a bin directory but no package directory yet. Retain its missing suffix.
fn path_identity(path: &Path) -> Result<String, String> {
    let path = path
        .ancestors()
        .find_map(|parent| {
            let base = parent.canonicalize().ok()?;
            Some(base.join(path.strip_prefix(parent).ok()?))
        })
        .unwrap_or_else(|| path.to_owned());
    let text = path.to_str().ok_or("Invalid global path")?;
    let text = text.trim_end_matches(std::path::MAIN_SEPARATOR);
    Ok(if cfg!(windows) {
        text.replace('\\', "/").to_lowercase()
    } else {
        text.to_string()
    })
}

pub(super) struct Tool<'a> {
    pub id: ManagerId,
    pub exe: &'a Path,
    work: tempfile::TempDir,
}

impl<'a> Tool<'a> {
    pub fn new(catalog: &'a Catalog, id: ManagerId) -> Result<Self, String> {
        let exe = catalog
            .environment
            .tool(id)
            .filter(|p| p.is_absolute() && p.is_file())
            .ok_or_else(|| format!("{} unavailable", id.name()))?;
        let work = tempfile::Builder::new()
            .prefix("pilot-global-")
            .tempdir()
            .map_err(|e| e.to_string())?;
        Ok(Self { id, exe, work })
    }
    fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(self.exe);
        cmd.current_dir(self.work.path())
            .env("NO_COLOR", "1")
            .env("CARGO_TERM_COLOR", "never")
            // A PATH shim need not have a real CLI behind it. Probing one
            // must not trigger Corepack to install or upgrade the manager.
            .env("COREPACK_ENABLE_NETWORK", "0")
            .env("COREPACK_ENABLE_PROJECT_SPEC", "0")
            .env("COREPACK_DEFAULT_TO_LATEST", "0")
            .env("COREPACK_ENABLE_DOWNLOAD_PROMPT", "0")
            .env("COREPACK_ENABLE_AUTO_PIN", "0")
            .env("npm_config_update_notifier", "false")
            .env("PNPM_CONFIG_UPDATE_NOTIFIER", "false")
            .env("NO_UPDATE_NOTIFIER", "1")
            .args(args);
        cmd
    }

    pub fn read(
        &self,
        args: &[&str],
        stop: &AtomicBool,
        limit: Duration,
    ) -> Result<String, String> {
        let mut out = Vec::new();
        let mut err = String::new();
        let mut overflow = false;
        let status = process::monitor_bytes(
            self.command(args),
            stop,
            Some(limit),
            |line, stderr| {
                if stderr {
                    if err.len() < 1024 {
                        err.push_str(&safe_line(&String::from_utf8_lossy(line)));
                        err.push(' ')
                    }
                } else if out.len() + line.len() >= OUTPUT_LIMIT {
                    overflow = true
                } else {
                    out.extend_from_slice(line);
                }
            },
            || {},
        )?;
        if overflow {
            return Err(format!("{} output exceeds 8 MiB", self.id.name()));
        }
        if !status.success() {
            return Err(format!(
                "{} {}: {status} {}",
                self.id.name(),
                args[0],
                err.trim()
            ));
        }
        let mut text = String::from_utf8(out)
            .map_err(|_| format!("{} returned non-UTF-8 output", self.id.name()))?;
        text.truncate(text.trim_end().len());
        Ok(text)
    }
    pub fn query(&self, args: &[&str], stop: &AtomicBool) -> Result<String, String> {
        self.read(args, stop, QUERY)
    }
    pub fn run(
        &self,
        args: &[&str],
        stop: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        emit(Event::Executing);
        emit(Event::Log(format!("> {} {}", self.id.id(), args.join(" "))));
        process::run(self.command(args), stop, |line, _| {
            emit(Event::Log(safe_line(line)))
        })
    }

    pub fn instance(
        &self,
        root: PathBuf,
        bin: PathBuf,
        registry: Option<String>,
    ) -> Result<Instance, String> {
        if !root.is_absolute() || !bin.is_absolute() {
            return Err("Cannot resolve global installation directories".into());
        }
        // An npmrc prefix can be relative to the invocation directory. Such a
        // "global" installation would disappear with this tool's TempDir.
        let root_id = path_identity(&root)?;
        let bin_id = path_identity(&bin)?;
        let work = path_identity(self.work.path())?;
        if [&root_id, &bin_id]
            .into_iter()
            .any(|dir| Path::new(dir).starts_with(&work))
        {
            return Err(format!(
                "{} global directory depends on the working directory. Configure an absolute path.",
                self.id.name()
            ));
        }
        // Keep the path supplied by the CLI for display. The token binds
        // actions to the tool, installation, executable directory and registry.
        // The frontend never supplies a directory or an executable to run.
        let mut digest = Sha256::new();
        for value in [
            self.id.id(),
            self.exe.to_str().ok_or("Invalid executable path")?,
            &path_identity(self.exe)?,
            &root_id,
            &bin_id,
            registry.as_deref().unwrap_or(""),
        ] {
            digest.update(value.as_bytes());
            digest.update([0]);
        }
        Ok(Instance {
            key: format!("{:x}", digest.finalize()),
            root_key: format!("{:x}", Sha256::digest(root_id.as_bytes())),
            bin_key: format!("{:x}", Sha256::digest(bin_id.as_bytes())),
            root: dunce::simplified(&root).to_owned(),
            bin: dunce::simplified(&bin).to_owned(),
            registry,
        })
    }
}

fn safe_line(text: &str) -> String {
    let lower = text.to_ascii_lowercase();
    if [
        "_auth",
        "_token",
        "token=",
        "authorization:",
        "bearer ",
        "password=",
        "npm_",
        "ghp_",
    ]
    .iter()
    .any(|part| lower.contains(part))
        || text
            .split_whitespace()
            .any(|word| word.contains("://") && (word.contains('@') || word.contains('?')))
    {
        return "[redacted]".into();
    }
    text.chars()
        .filter(|c| !c.is_control())
        .take(2048)
        .collect()
}

pub(super) fn path_from(text: &str) -> Result<PathBuf, String> {
    let dir = PathBuf::from(text.trim());
    if dir.is_absolute() && !text.contains(['\n', '\r', '\0']) {
        Ok(dir)
    } else {
        Err("CLI did not report an absolute global directory".into())
    }
}

pub(super) fn valid_query(query: &str) -> bool {
    let trimmed = query.trim();
    // Also safe for Node's batch launchers; tokens can never be options,
    // paths, URLs, shell redirections, variable expansions or pipelines.
    !trimmed.is_empty()
        && trimmed.len() <= 150
        && query
            .chars()
            .all(|c| c.is_alphanumeric() || " ._@/-".contains(c))
        && trimmed
            .split_whitespace()
            .all(|s| !s.starts_with(['-', '.', '/']) && !s.contains(".."))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installation_key_is_stable_when_the_first_package_creates_directories() {
        let home = tempfile::tempdir().unwrap();
        let root = home.path().join("a b").join("node_modules");
        let original = path_identity(&root).unwrap();
        std::fs::create_dir_all(&root).unwrap();
        assert_eq!(original, path_identity(&root).unwrap());
        assert_ne!(original, path_identity(&home.path().join("other")).unwrap());
    }

    #[test]
    fn a_global_tool_must_outlive_the_working_directory() {
        let dir = tempfile::tempdir().unwrap();
        let tool = Tool {
            id: ManagerId::Npm,
            exe: dir.path(),
            work: tempfile::tempdir_in(&dir).unwrap(),
        };
        let regular = dir.path().join("modules");
        let ephemeral = tool.work.path().canonicalize().unwrap().join("missing");
        assert!(
            tool.instance(regular.clone(), ephemeral.clone(), None)
                .is_err()
        );
        assert!(tool.instance(ephemeral, regular.clone(), None).is_err());
        assert!(tool.instance(regular, dir.path().join("bin"), None).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn different_tools_and_symlinks_can_share_physical_directories() {
        let home = tempfile::tempdir().unwrap();
        let real = home.path().join("physical");
        let alias = home.path().join("alias");
        std::fs::create_dir(&real).unwrap();
        std::os::unix::fs::symlink(&real, &alias).unwrap();
        let tool = |id| Tool {
            id,
            exe: home.path(),
            work: tempfile::tempdir_in(&home).unwrap(),
        };
        let npm = tool(ManagerId::Npm)
            .instance(real.join("node_modules"), real.clone(), None)
            .unwrap();
        let bun = tool(ManagerId::Bun)
            .instance(alias.join("node_modules"), alias.clone(), None)
            .unwrap();
        assert_ne!(npm.key, bun.key);
        assert_eq!(npm.root_key, bun.root_key);
        assert_eq!(npm.bin_key, bun.bin_key);
    }

    #[test]
    fn search_is_data_not_an_option_or_an_executable_path() {
        for bad in [
            "",
            "x --help",
            "-g",
            "a&b",
            "%APPDATA%",
            "../secret",
            "a|b",
            "a\nb",
            "foo;exit",
            "$(bad)",
            "https://bad.test",
        ] {
            assert!(!valid_query(bad), "{bad}");
        }
        assert!(valid_query("@scope/cli"));
        assert!(valid_query("rust 工具"));
        assert_eq!(safe_line("Authorization: secret"), "[redacted]");
        assert_eq!(
            safe_line("fetch https://a:b@registry.invalid"),
            "[redacted]"
        );
    }
}
