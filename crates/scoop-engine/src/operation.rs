use crate::{
    Backend, CacheFile, Catalog, Package, Settings, cache,
    mdm::{self, Event},
    process, valid_name, web_address, winget,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::AtomicBool;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum Request {
    Install { id: String },
    Update { id: String },
    Download { id: String },
    Uninstall { id: String },
    Hold { id: String },
    Unhold { id: String },
    Reset { id: String, version: Option<String> },
    Cleanup { id: String },
    AddBucket { name: String, url: Option<String> },
    RemoveBucket { name: String },
    Sync,
    ClearCache { files: Vec<CacheFile> },
    InstallMdm,
    WingetInstall { id: String },
    WingetUpgrade { id: String },
    WingetUninstall { id: String },
    WingetPin { id: String },
    WingetUnpin { id: String },
    WingetSync,
}

impl Request {
    pub(crate) fn manager(&self) -> &'static str {
        use Request::*;
        match self {
            Install { .. }
            | Update { .. }
            | Download { .. }
            | Uninstall { .. }
            | Hold { .. }
            | Unhold { .. }
            | Reset { .. }
            | Cleanup { .. }
            | AddBucket { .. }
            | RemoveBucket { .. }
            | Sync
            | ClearCache { .. } => "scoop",
            WingetInstall { .. }
            | WingetUpgrade { .. }
            | WingetUninstall { .. }
            | WingetPin { .. }
            | WingetUnpin { .. }
            | WingetSync
            | InstallMdm => "winget",
        }
    }

    pub fn package_id(&self) -> Option<&str> {
        use Request::*;
        match self {
            Install { id }
            | Update { id }
            | Uninstall { id }
            | Hold { id }
            | Unhold { id }
            | Download { id }
            | Reset { id, .. }
            | Cleanup { id } => Some(id),
            _ => None,
        }
    }

    pub fn target(&self) -> String {
        match self {
            Self::Sync => "Scoop".into(),
            Self::AddBucket { name, .. } | Self::RemoveBucket { name } => name.clone(),
            Self::ClearCache { files } => format!("{} × cache", files.len()),
            Self::InstallMdm => "Mister Download Manager".into(),
            Self::WingetInstall { id }
            | Self::WingetUpgrade { id }
            | Self::WingetPin { id }
            | Self::WingetUnpin { id }
            | Self::WingetUninstall { id } => format!("WinGet · {id}"),
            Self::WingetSync => "WinGet".into(),
            _ => self.package_id().unwrap_or_default().to_owned(),
        }
    }

    pub(crate) fn validate(&self, catalog: &Catalog) -> Result<(), String> {
        let env = &catalog.environment;
        if let Some((action, id)) = self.winget_action() {
            winget::executable(env)?;
            if action != winget::Action::Sync && !winget::valid_id(id) {
                return Err("Invalid WinGet ID".into());
            }
            return Ok(());
        }
        match self {
            Self::ClearCache { files }
                if env.windows
                    && env.scoop.is_some()
                    && !files.is_empty()
                    && cache::matches(&catalog.cache, files) =>
            {
                Ok(())
            }
            Self::ClearCache { .. } => Err("No matching cache entries".into()),
            _ if !env.ready() => Err("Scoop or PowerShell is unavailable".into()),
            _ => self.args(catalog).map(|_| ()),
        }
    }

    fn package<'a>(&self, catalog: &'a Catalog) -> Result<&'a Package, String> {
        self.package_id()
            .and_then(|id| catalog.package(id))
            .filter(|p| valid_name(&p.name) && !p.name.eq_ignore_ascii_case("scoop"))
            .ok_or_else(|| "Package no longer in the catalog".into())
    }

    pub(crate) fn args(&self, catalog: &Catalog) -> Result<Vec<String>, String> {
        use Request::*;
        let has_bucket = |name: &str| {
            catalog
                .buckets
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(name))
        };
        match self {
            Sync => Ok(vec!["update".into()]),
            AddBucket { name, url } if valid_name(name) && !has_bucket(name) => {
                let mut args = vec!["bucket".into(), "add".into(), name.clone()];
                if let Some(url) = url {
                    let parsed = web_address(url).ok_or("Invalid repository URL")?;
                    if parsed.scheme() != "https"
                        || parsed.query().is_some()
                        || parsed.fragment().is_some()
                        || url.contains([' ', '\t', '"', '\'', ';', '&', '|', '$', '<', '>'])
                    {
                        return Err(
                            "Use an HTTPS Git URL without credentials, query or fragment".into(),
                        );
                    }
                    args.push(parsed.to_string());
                }
                Ok(args)
            }
            RemoveBucket { name } if valid_name(name) && has_bucket(name) => {
                Ok(vec!["bucket".into(), "rm".into(), name.clone()])
            }
            AddBucket { .. } | RemoveBucket { .. } => {
                Err("Invalid, duplicate or missing bucket".into())
            }
            ClearCache { .. }
            | InstallMdm
            | WingetInstall { .. }
            | WingetUpgrade { .. }
            | WingetPin { .. }
            | WingetUnpin { .. }
            | WingetUninstall { .. }
            | WingetSync => Err("No Scoop command for this task".into()),
            _ => {
                let package = self.package(catalog)?;
                let name = &package.name;
                let installed = package.installed.as_ref();
                let available =
                    valid_name(&package.bucket) && package.latest.is_some() && package.supported;
                let conflict = |global: bool| {
                    catalog.packages.iter().any(|p| {
                        p.name.eq_ignore_ascii_case(name)
                            && p.installed.is_some()
                            && p.global() == global
                    })
                };
                if !matches!(self, Download { .. })
                    && package.global()
                    && !catalog.environment.admin
                {
                    return Err("Administrator rights are required for global packages".into());
                }
                let mut args: Vec<String> = match self {
                    Install { .. } if available && installed.is_none() && !conflict(false) => {
                        vec!["install".into(), package.target()]
                    }
                    Download { .. } if available => vec![
                        "download".into(),
                        package.target(),
                        "--arch".into(),
                        package.arch.clone(),
                    ],
                    Update { .. } if available && package.updatable && !package.held() => {
                        vec!["update".into(), name.clone()]
                    }
                    Uninstall { .. } if installed.is_some() => {
                        vec!["uninstall".into(), name.clone()]
                    }
                    Hold { .. } if installed.is_some() && !package.held() => {
                        vec!["hold".into(), name.clone()]
                    }
                    Unhold { .. } if package.held() => vec!["unhold".into(), name.clone()],
                    Cleanup { .. } if installed.is_some_and(|i| !i.previous.is_empty()) => {
                        vec!["cleanup".into(), name.clone()]
                    }
                    Reset { version, .. }
                        if installed.is_some() && (package.global() || !conflict(true)) =>
                    {
                        let target = match version {
                            None => name.clone(),
                            Some(v)
                                if valid_name(v)
                                    && installed.is_some_and(|i| i.previous.contains(v)) =>
                            {
                                format!("{name}@{v}")
                            }
                            Some(_) => return Err("Version no longer installed".into()),
                        };
                        vec!["reset".into(), target]
                    }
                    _ => return Err(format!("Operation no longer available for {name}")),
                };
                if package.global() && !matches!(self, Reset { .. } | Download { .. }) {
                    args.push("--global".into());
                }
                Ok(args)
            }
        }
    }

    pub(crate) fn execute(
        &self,
        catalog: &Catalog,
        settings: &Settings,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        settings.require_manager(self.manager())?;
        self.validate(catalog)?;
        process::checked(cancel)?;
        let env = &catalog.environment;
        if let Some((action, id)) = self.winget_action() {
            return winget::run(env, action, id, settings, cancel, emit);
        }
        let cmd = match self {
            Self::ClearCache { files } => return cache::remove(&env.cache, files),
            _ => {
                if matches!(
                    self,
                    Self::Install { .. } | Self::Update { .. } | Self::Download { .. }
                ) && (settings.backend != Backend::Scoop || settings.ghproxy_enabled)
                {
                    let package = self.package(catalog)?;
                    match mdm::prefetch(env, settings, package, cancel, emit) {
                        Ok(()) if matches!(self, Self::Download { .. }) => return Ok(()),
                        Ok(()) => {}
                        Err(e) if settings.backend != Backend::Mdm => {
                            process::checked(cancel)?;
                            emit(Event::Log(format!("Scoop · {e}")));
                        }
                        Err(e) => return Err(e),
                    }
                }
                process::checked(cancel)?;
                let args = self.args(catalog)?;
                emit(Event::Executing);
                emit(Event::Log(format!("> scoop {}", args.join(" "))));
                process::scoop(env, &args)?
            }
        };
        process::run(cmd, cancel, |line, stderr| {
            let line = strip_ansi(line);
            if !line.is_empty() {
                emit(Event::Log(if stderr {
                    format!("[stderr] {line}")
                } else {
                    line
                }));
            }
        })
    }

    /// Scoop subcommands can exit 0 after emitting an error. Verify the
    /// filesystem postcondition before painting a package operation green.
    pub(crate) fn verify(&self, before: &Catalog, after: &Catalog) -> Result<(), String> {
        use Request::*;
        let get = |id: &str| after.package(id).and_then(|p| p.installed.as_ref());
        let valid = match self {
            Install { id } => get(id).is_some_and(|p| !p.broken),
            Update { id } => get(id).is_some_and(|p| {
                !p.broken
                    && before
                        .package(id)
                        .and_then(|p| p.installed.as_ref())
                        .is_some_and(|old| old.version != p.version)
            }),
            Hold { id } => get(id).is_some_and(|p| p.held),
            Unhold { id } => get(id).is_some_and(|p| !p.held),
            Uninstall { id } => get(id).is_none(),
            Cleanup { id } => get(id).is_some_and(|p| p.previous.is_empty()),
            Reset {
                id,
                version: Some(v),
            } => get(id).is_some_and(|p| &p.version == v),
            AddBucket { name, .. } => after
                .buckets
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(name)),
            RemoveBucket { name } => !after
                .buckets
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(name)),
            _ => true,
        };
        if valid {
            Ok(())
        } else {
            Err("Scoop returned success but the requested change was not found. Check the task log.".into())
        }
    }
}

fn strip_ansi(line: &str) -> String {
    let mut chars = line.chars().peekable();
    let mut result = String::new();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' && chars.next_if_eq(&'[').is_some() {
            for part in chars.by_ref() {
                if ('@'..='~').contains(&part) {
                    break;
                }
            }
        } else if ch == '\t' || !ch.is_control() {
            result.push(ch);
        }
        if result.len() >= 2048 {
            break;
        }
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Environment, Scanner};
    use std::fs;

    #[test]
    fn held_global_reset_and_duplicate_actions_are_checked_against_the_catalog() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        for dir in [
            "buckets/main/bucket",
            "apps/git/current",
            "global/apps/git/current",
            "buckets/extras/bucket",
        ] {
            fs::create_dir_all(root.join(dir)).unwrap();
        }
        for bucket in ["main", "extras"] {
            fs::write(
                root.join(format!("buckets/{bucket}/bucket/git.json")),
                r#"{"version":"2.0","url":"https://example.org/tool.zip"}"#,
            )
            .unwrap();
        }
        for dir in ["apps/git/current", "global/apps/git/current"] {
            fs::write(
                root.join(dir).join("scoop-install.json"),
                r#"{"bucket":"main","hold":true}"#,
            )
            .unwrap();
            fs::write(
                root.join(dir).join("scoop-manifest.json"),
                r#"{"version":"1.0"}"#,
            )
            .unwrap();
        }
        let mut catalog = Scanner::default().scan(Environment::at(root));
        let id = String::from("main/git");
        let update = Request::Update { id: id.clone() };
        assert!(update.args(&catalog).is_err());
        assert!(update.verify(&catalog, &catalog).is_err());
        assert!(
            Request::Install {
                id: "extras/git".into()
            }
            .args(&catalog)
            .is_err()
        );
        assert!(
            Request::Reset {
                id: id.clone(),
                version: None
            }
            .args(&catalog)
            .is_err()
        );
        assert_eq!(
            Request::Unhold { id }.args(&catalog).unwrap(),
            ["unhold", "git"]
        );
        let global = Request::Uninstall {
            id: "main/git@global".into(),
        };
        catalog.environment.admin = false;
        assert!(global.args(&catalog).is_err());
        catalog.environment.admin = true;
        assert_eq!(
            global.args(&catalog).unwrap(),
            ["uninstall", "git", "--global"]
        );
        for name in ["..", "-a", "bad/name", "name space", "foo*", "x;exit"] {
            assert!(
                Request::AddBucket {
                    name: name.into(),
                    url: None
                }
                .args(&catalog)
                .is_err()
            );
        }
        assert!(
            Request::AddBucket {
                name: "games".into(),
                url: Some("file:///tmp/x".into())
            }
            .args(&catalog)
            .is_err()
        );
        assert!(
            Request::AddBucket {
                name: "games".into(),
                url: Some("https://example.org/games.git".into())
            }
            .args(&catalog)
            .is_ok()
        );
    }
}
