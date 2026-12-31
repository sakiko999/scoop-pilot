//! Shared lifecycle of a per-user CLI tool installation. An ecosystem owns
//! package metadata and syntax, a manager owns the files and the command.
use super::{
    Index, Instance, Inventory, ManagerId, PackageManager, Record,
    cargo::Crates,
    cli::{self, Tool},
    javascript::JavaScript,
};
use crate::{Action, Catalog, Request, Settings, mdm::Event, now, process};
use semver::Version;
use std::{
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};

pub(super) struct Developer(pub ManagerId);

pub(super) trait Ecosystem: Sync {
    fn valid(&self, name: &str) -> bool;
    fn installed(&self, tool: &Tool, stop: &AtomicBool) -> Result<(Instance, Vec<Record>), String>;
    fn search(&self, tool: &Tool, query: &str, stop: &AtomicBool) -> Result<Vec<Record>, String>;
    fn metadata(&self, tool: &Tool, name: &str, stop: &AtomicBool) -> Result<Record, String>;
    fn arguments(&self, req: &Request, name: &str, version: &str) -> Vec<String>;
}

pub(super) const SEARCH_LIMIT: usize = 30;
pub(super) fn release(input: &str) -> bool {
    input.len() <= 100 && Version::parse(input).is_ok()
}
fn newer(current: &str, latest: &str) -> bool {
    let (Ok(a), Ok(b)) = (Version::parse(current), Version::parse(latest)) else {
        return false;
    };
    b.pre.is_empty() && b.cmp_precedence(&a).is_gt()
}

impl Developer {
    fn ecosystem(&self) -> &'static dyn Ecosystem {
        match self.0 {
            ManagerId::Cargo => &Crates,
            ManagerId::Npm | ManagerId::Pnpm | ManagerId::Bun => &JavaScript,
            _ => unreachable!("not a registered developer tool"),
        }
    }

    fn parameters<'a>(&self, req: &'a Request) -> Result<(&'a str, &'a str), String> {
        let id = match &req.action {
            Action::Install { id } | Action::Update { id } | Action::Uninstall { id } => id,
            _ => return Err(format!("Unsupported {} operation", self.0.name())),
        };
        if !self.ecosystem().valid(id) {
            return Err("Invalid registry package name".into());
        }
        let version = req
            .target_version
            .as_deref()
            .ok_or("Missing target version")?;
        if !matches!(req.action, Action::Uninstall { .. }) && !release(version) {
            return Err("Invalid registry version".into());
        }
        Ok((id, version))
    }
}

impl PackageManager for Developer {
    fn is_bound(&self) -> bool {
        true
    }
    fn detect(&self) -> Option<std::path::PathBuf> {
        cli::detect(self.0)
    }

    fn inventory(&self, catalog: &Catalog, check_updates: bool) -> Result<Inventory, String> {
        let tool = Tool::new(catalog, self.0)?;
        let stop = AtomicBool::new(false);
        let eco = self.ecosystem();
        let version = tool
            .query(&["--version"], &stop)?
            .lines()
            .next()
            .unwrap_or_default()
            .to_owned();
        let (instance, mut packages) = eco.installed(&tool, &stop)?;
        // Local startup never discloses the installed package list to a
        // registry. Version lookups are an explicit action, bounded in time.
        let mut missed = 0;
        if check_updates {
            let end = Instant::now() + Duration::from_secs(75);
            for pkg in packages.iter_mut().filter(|p| !p.local && !p.multiple) {
                if Instant::now() >= end {
                    missed += 1;
                    continue;
                }
                match eco.metadata(&tool, &pkg.id, &stop) {
                    Ok(hit) if hit.id == pkg.id => {
                        if newer(&pkg.version, &hit.version) {
                            pkg.available = Some(hit.version)
                        }
                        if pkg.description.is_empty() {
                            pkg.description = hit.description
                        }
                    }
                    _ => missed += 1,
                }
            }
        }
        Ok(Inventory {
            version,
            instance: Some(instance),
            packages,
            checked_at: now(),
            warning: (missed > 0).then(|| format!("{missed} registry version checks unavailable")),
            ..Inventory::default()
        })
    }

    fn search(&self, catalog: &Catalog, query: &str) -> Result<Inventory, String> {
        if !cli::valid_query(query) {
            return Err("Enter a package name or keywords (no flags, URLs or paths)".into());
        }
        let tool = Tool::new(catalog, self.0)?;
        let mut packages = self
            .ecosystem()
            .search(&tool, query.trim(), &AtomicBool::new(false))?;
        let limited = packages.len() >= SEARCH_LIMIT;
        packages.truncate(SEARCH_LIMIT);
        Ok(Inventory {
            packages,
            limited,
            ..Inventory::default()
        })
    }

    fn details(&self, catalog: &Catalog, id: &str) -> Result<String, String> {
        if !self.ecosystem().valid(id) {
            return Err("Invalid package name".into());
        }
        let info =
            self.ecosystem()
                .metadata(&Tool::new(catalog, self.0)?, id, &AtomicBool::new(false))?;
        Ok(format!(
            "{} @ {}\n{}\n\n{}",
            info.id,
            info.version,
            self.0.name(),
            info.description
        ))
    }

    fn authorize(&self, req: &Request, catalog: &Catalog, index: &Index) -> Result<(), String> {
        if !index.ready
            || index.instance.is_none()
            || !catalog.environment.tools.contains_key(&self.0)
        {
            return Err("Refresh the installation first".into());
        }
        self.parameters(req)?;
        index.authorize(req)
    }

    fn execute(
        &self,
        req: &Request,
        catalog: &Catalog,
        _: &Settings,
        stop: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        let (id, version) = self.parameters(req)?;
        let eco = self.ecosystem();
        let tool = Tool::new(catalog, self.0)?;
        if self.detect().as_deref() != Some(tool.exe) {
            return Err("The active CLI changed. Refresh packages.".into());
        }
        let (before, packages) = eco.installed(&tool, stop)?;
        if Some(before.key.as_str()) != req.instance.as_deref() {
            return Err("Global installation changed. Refresh packages.".into());
        }
        let current = packages.iter().find(|p| p.id.eq_ignore_ascii_case(id));
        match (&req.action, current) {
            (Action::Install { .. }, None) => {}
            (Action::Update { .. }, Some(p))
                if p.id == id && !p.multiple && !p.local && newer(&p.version, version) => {}
            (Action::Uninstall { .. }, Some(p))
                if p.id == id && !p.multiple && p.version == version => {}
            _ => return Err("The installed package changed. Refresh packages.".into()),
        }
        process::checked(stop)?;
        let args = eco.arguments(req, id, version);
        emit(Event::Log(format!(
            "{} · {}",
            self.0.name(),
            before.root.display()
        )));
        let args: Vec<_> = args.iter().map(String::as_str).collect();
        tool.run(&args, stop, emit)?;
        process::checked(stop)?;
        let (after, items) = eco.installed(&tool, stop)?;
        let changed = if matches!(req.action, Action::Uninstall { .. }) {
            !items.iter().any(|p| p.id.eq_ignore_ascii_case(id))
        } else {
            items
                .iter()
                .any(|p| p.id == id && !p.multiple && p.version == version)
        };
        if before.key != after.key || !changed {
            return Err(format!(
                "{} exited successfully but the requested change was not found in the selected installation",
                self.0.name()
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn registry_upgrades_require_a_newer_stable_release() {
        assert!(newer("1.9.0", "1.10.0"));
        for (a, b) in [
            ("2.0.0", "1.0.0"),
            ("1.0.0", "1.0.0+build"),
            ("1.0.0", "2.0.0-alpha.1"),
            ("local", "1.0.0"),
        ] {
            assert!(!newer(a, b));
        }
    }
}
