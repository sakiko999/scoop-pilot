//! Filesystem-backed Scoop operations. Bucket and cache capabilities are
//! confined to this adapter.
use super::{Index, Inventory, PackageManager, Record};
use crate::{
    Action, Backend, Catalog, Package, Request, Settings, cache,
    mdm::{self, Event},
    process, valid_name, web_address,
};
use std::sync::atomic::AtomicBool;

pub(super) struct Scoop;

impl PackageManager for Scoop {
    fn detect(&self, environment: &crate::Environment) -> Option<std::path::PathBuf> {
        let script = environment.root.join("apps/scoop/current/bin/scoop.ps1");
        script.is_file().then_some(script)
    }
    fn installed_path<'a>(
        &self,
        catalog: &'a Catalog,
        _: &'a Index,
        id: &str,
    ) -> Option<&'a std::path::Path> {
        catalog
            .package(id)?
            .installed
            .as_ref()
            .map(|p| p.location.as_path())
    }
    fn homepage<'a>(&self, catalog: &'a Catalog, id: &str) -> Option<&'a str> {
        catalog.package(id)?.homepage.as_deref()
    }
    fn uses_catalog(&self) -> bool {
        true
    }
    fn inventory(&self, scope: &super::ReadScope, _: bool) -> Result<Inventory, String> {
        let catalog = scope.catalog.as_ref();
        // The UI already has this snapshot (with extra manifest/cache fields).
        // Expose the same records to other consumers via the uniform interface.
        let packages = catalog
            .packages
            .iter()
            .filter_map(|pkg| {
                let ins = pkg.installed.as_ref()?;
                Some(Record {
                    id: pkg.id.clone(),
                    name: pkg.name.clone(),
                    version: ins.version.clone(),
                    available: pkg.updatable.then(|| pkg.latest.clone()).flatten(),
                    location: Some(ins.location.clone()),
                    description: pkg.description.clone(),
                    pin: ins.held.then(|| "held".into()),
                    ..Record::default()
                })
            })
            .collect();
        Ok(Inventory {
            packages,
            version: catalog
                .environment
                .scoop_version
                .clone()
                .unwrap_or_default(),
            checked_at: catalog.scanned_at,
            supports_pins: true,
            ..Inventory::default()
        })
    }

    fn search(&self, scope: &super::ReadScope, query: &str) -> Result<Inventory, String> {
        let catalog = scope.catalog.as_ref();
        let needle = query.to_lowercase();
        let packages = catalog
            .packages
            .iter()
            .filter(|pkg| {
                pkg.id.to_lowercase().contains(&needle)
                    || pkg.description.to_lowercase().contains(&needle)
            })
            .map(|pkg| Record {
                id: pkg.id.clone(),
                name: pkg.name.clone(),
                version: pkg.latest.clone().unwrap_or_default(),
                description: pkg.description.clone(),
                ..Record::default()
            })
            .collect();
        Ok(Inventory {
            packages,
            ..Inventory::default()
        })
    }

    fn details(&self, scope: &super::ReadScope, id: &str) -> Result<String, String> {
        let catalog = scope.catalog.as_ref();
        let path = &catalog.package(id).ok_or("Missing package")?.manifest;
        if path.metadata().map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
            return Err("Manifest exceeds 4 MiB".into());
        }
        std::fs::read_to_string(path).map_err(|e| e.to_string())
    }

    fn authorize(&self, req: &Request, catalog: &Catalog, _: &Index) -> Result<(), String> {
        req.action.validate(catalog)
    }

    fn destination(&self, req: &Request, catalog: &Catalog) -> Option<String> {
        if let Action::Install { id } = &req.action {
            catalog.package(id).map(|p| p.name.to_ascii_lowercase())
        } else {
            None
        }
    }

    fn execute(
        &self,
        req: &Request,
        catalog: &Catalog,
        settings: &Settings,
        stop: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        req.action.run(catalog, settings, stop, emit)
    }

    fn verify(&self, req: &Request, before: &Catalog, after: &Catalog) -> Result<(), String> {
        req.action.verify(before, after)
    }
}

impl Action {
    fn validate(&self, catalog: &Catalog) -> Result<(), String> {
        let env = &catalog.environment;
        match self {
            Self::ClearCache { files }
                if env.windows
                    && env.tool(super::ManagerId::Scoop).is_some()
                    && !files.is_empty()
                    && cache::matches(&catalog.cache, files) =>
            {
                Ok(())
            }
            Self::ClearCache { .. } => Err("No matching cache entries".into()),
            _ if !env.windows
                || env.tool(super::ManagerId::Scoop).is_none()
                || env.powershell.is_none() =>
            {
                Err("Scoop or PowerShell is unavailable".into())
            }
            _ => self.args(catalog).map(|_| ()),
        }
    }

    fn package<'a>(&self, catalog: &'a Catalog) -> Result<&'a Package, String> {
        self.package_id()
            .and_then(|id| catalog.package(id))
            .filter(|p| valid_name(&p.name) && !p.name.eq_ignore_ascii_case("scoop"))
            .ok_or_else(|| "Package no longer in the catalog".into())
    }

    fn args(&self, catalog: &Catalog) -> Result<Vec<String>, String> {
        use Action::*;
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
            ClearCache { .. } | InstallMdm => Err("No Scoop command for this task".into()),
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

    fn run(
        &self,
        catalog: &Catalog,
        settings: &Settings,
        cancel: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        self.validate(catalog)?;
        process::checked(cancel)?;
        let env = &catalog.environment;
        let cmd = match self {
            Self::ClearCache { files } => return cache::remove(&env.cache, files),
            _ => {
                if matches!(
                    self,
                    Self::Install { .. } | Self::Update { .. } | Self::Download { .. }
                ) && (mdm::enabled(env, settings) || settings.ghproxy_enabled)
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
    fn verify(&self, before: &Catalog, after: &Catalog) -> Result<(), String> {
        use Action::*;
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
        let update = Action::Update { id: id.clone() };
        assert!(update.args(&catalog).is_err());
        assert!(update.verify(&catalog, &catalog).is_err());
        assert!(
            Action::Install {
                id: "extras/git".into()
            }
            .args(&catalog)
            .is_err()
        );
        assert!(
            Action::Reset {
                id: id.clone(),
                version: None
            }
            .args(&catalog)
            .is_err()
        );
        assert_eq!(
            Action::Unhold { id }.args(&catalog).unwrap(),
            ["unhold", "git"]
        );
        let global = Action::Uninstall {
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
                Action::AddBucket {
                    name: name.into(),
                    url: None
                }
                .args(&catalog)
                .is_err()
            );
        }
        assert!(
            Action::AddBucket {
                name: "games".into(),
                url: Some("file:///tmp/x".into())
            }
            .args(&catalog)
            .is_err()
        );
        assert!(
            Action::AddBucket {
                name: "games".into(),
                url: Some("https://example.org/games.git".into())
            }
            .args(&catalog)
            .is_ok()
        );
    }
}
