//! Provider boundary for all package operations. Manager, ecosystem and
//! installation are deliberately different identities: the npm registry can
//! supply npm, pnpm and Bun without any one CLI owning the others' packages.
mod cargo;
mod cli;
mod developer;
mod javascript;
mod scoop;
pub(crate) mod windows;
mod winget;

use crate::{Action, Catalog, Request, Settings, mdm::Event};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
pub use windows::WindowsProgram;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManagerId {
    Scoop,
    Winget,
    Npm,
    Pnpm,
    Bun,
    Cargo,
    Windows,
}

impl ManagerId {
    pub const ALL: [Self; 7] = [
        Self::Scoop,
        Self::Winget,
        Self::Npm,
        Self::Pnpm,
        Self::Bun,
        Self::Cargo,
        Self::Windows,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Scoop => "scoop",
            Self::Winget => "winget",
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Bun => "bun",
            Self::Cargo => "cargo",
            Self::Windows => "windows",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Scoop => "Scoop",
            Self::Winget => "WinGet",
            Self::Bun => "Bun",
            Self::Cargo => "Cargo",
            Self::Windows => "Windows",
            _ => self.id(),
        }
    }
    pub fn ecosystem(self) -> &'static str {
        match self {
            Self::Npm | Self::Pnpm | Self::Bun => "npm",
            Self::Cargo => "crates",
            _ => self.id(),
        }
    }
    pub fn guide(self) -> &'static str {
        match self {
            Self::Scoop => "https://scoop.sh/",
            Self::Winget => "https://learn.microsoft.com/windows/package-manager/winget/",
            Self::Npm => "https://docs.npmjs.com/downloading-and-installing-node-js-and-npm",
            Self::Pnpm => "https://pnpm.io/installation",
            Self::Bun => "https://bun.com/docs/installation",
            Self::Cargo => "https://rustup.rs/",
            Self::Windows => {
                "https://support.microsoft.com/windows/uninstall-or-remove-apps-and-programs-in-windows-4b55f974-2cc6-2d2b-d092-5905080eaf98"
            }
        }
    }

    /// Local uninstall sources have no remote registry, package offers or sync operation.
    pub fn installed_only(self) -> bool {
        self.provider().installed_only()
    }

    /// Catalog-backed managers already have a local scan, including available packages.
    pub fn uses_catalog(self) -> bool {
        self.provider().uses_catalog()
    }

    /// Global tools bind actions to a specific resolved installation.
    pub fn requires_instance(self) -> bool {
        self.provider().requires_instance()
    }

    pub(crate) fn provider(self) -> &'static dyn PackageManager {
        use developer::Developer;
        match self {
            Self::Scoop => &scoop::Scoop,
            Self::Winget => &winget::WinGet,
            Self::Npm => &Developer(Self::Npm),
            Self::Pnpm => &Developer(Self::Pnpm),
            Self::Bun => &Developer(Self::Bun),
            Self::Cargo => &Developer(Self::Cargo),
            Self::Windows => &windows::InstalledApps,
        }
    }
}

/// Detection does not run package manager code on the startup thread.
pub(crate) fn detect_tools(environment: &crate::Environment) -> BTreeMap<ManagerId, PathBuf> {
    ManagerId::ALL
        .into_iter()
        .filter_map(|id| id.provider().detect(environment).map(|exe| (id, exe)))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub key: String,
    // These identify physical directories independent of the CLI. Two
    // managers can share one of them even if the installation keys differ.
    pub root_key: String,
    pub bin_key: String,
    pub root: PathBuf,
    pub bin: PathBuf,
    pub registry: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Installation {
    pub version: String,
    pub arch: Option<String>,
    pub location: Option<PathBuf>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    pub id: String,
    pub name: String,
    pub version: String,
    pub available: Option<String>,
    pub multiple: bool,
    pub pin: Option<String>,
    pub description: String,
    pub location: Option<PathBuf>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub installations: Vec<Installation>,
    /// Local links, aliases and path/git builds must never be replaced by
    /// a same-named registry publication during a bulk update.
    pub local: bool,
    pub version_checked: bool,
    #[serde(skip)]
    pub program: Option<WindowsProgram>,
}

impl Record {
    /// A command addressed only by ID cannot choose among multiple installations.
    /// Preserve all of them in a read-only group. Even equal versions may be
    /// different CPU architectures or live in different directories.
    pub fn add_installation(
        &mut self,
        first_arch: Option<String>,
        other: Installation,
        name: &str,
    ) {
        if self.installations.is_empty() {
            self.installations.push(Installation {
                version: self.version.clone(),
                arch: first_arch,
                location: self.location.take(),
            });
        }
        if crate::version::updatable(&self.version, &other.version, false, false) {
            self.version.clone_from(&other.version);
            if !name.is_empty() {
                self.name = name.into()
            }
        }
        self.multiple = true;
        self.available = None;
        self.installations.push(other);
    }
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Inventory {
    pub version: String,
    pub instance: Option<Instance>,
    pub packages: Vec<Record>,
    pub ignored: usize,
    pub warning: Option<String>,
    pub checked_at: u64,
    pub supports_pins: bool,
    pub limited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct PackageSource {
    pub name: String,
    pub url: String,
}

/// The engine snapshots just the settings that affect this manager's reads.
pub(crate) struct ReadScope {
    pub catalog: std::sync::Arc<Catalog>,
    pub source: Option<PackageSource>,
}

pub(crate) trait PackageManager: Sync {
    fn sources(&self, _catalog: &Catalog) -> Result<Vec<PackageSource>, String> {
        Err("This manager does not expose selectable sources".into())
    }
    fn test_source(&self, _source: &PackageSource) -> Result<u64, String> {
        Err("Source checks unavailable".into())
    }
    fn installed_only(&self) -> bool {
        false
    }
    /// Local adapters can serve details and authorize changes from Catalog.
    fn uses_catalog(&self) -> bool {
        false
    }
    fn requires_instance(&self) -> bool {
        false
    }
    fn installed_path<'a>(
        &self,
        _catalog: &'a Catalog,
        index: &'a Index,
        id: &str,
    ) -> Option<&'a Path> {
        index
            .installed(id)
            .filter(|item| item.id == id && !item.multiple)
            .and_then(|item| item.location.as_deref())
    }
    fn homepage<'a>(&self, _catalog: &'a Catalog, _id: &str) -> Option<&'a str> {
        None
    }
    fn detect(&self, environment: &crate::Environment) -> Option<PathBuf>;
    fn inventory(&self, scope: &ReadScope, check_updates: bool) -> Result<Inventory, String>;
    fn search(&self, scope: &ReadScope, query: &str) -> Result<Inventory, String>;
    fn details(&self, scope: &ReadScope, id: &str) -> Result<String, String>;
    fn authorize(&self, req: &Request, catalog: &Catalog, index: &Index) -> Result<(), String>;
    /// The unit of mutual exclusion inside an installation.
    fn destination(&self, req: &Request, _catalog: &Catalog) -> Option<String> {
        req.action.package_id().map(str::to_ascii_lowercase)
    }
    fn execute(
        &self,
        req: &Request,
        catalog: &Catalog,
        settings: &Settings,
        stop: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String>;
    fn verify(&self, _req: &Request, _before: &Catalog, _after: &Catalog) -> Result<(), String> {
        Ok(())
    }
}

/// A manager can authorize operations only on exact IDs in its own snapshot.
/// Search hits are never evidence of an installed version or an upgrade.
#[derive(Default)]
pub(crate) struct Index {
    installed: HashMap<String, Record>,
    results: HashMap<String, Record>,
    supports_pins: bool,
    pub(crate) instance: Option<Instance>,
    pub(crate) ready: bool,
}

impl Index {
    /// An offline scan after changing one tool must not forget checked
    /// updates for unrelated unchanged tools or send names back online.
    pub fn retain_checks(&self, list: &mut Inventory) {
        if self.instance.is_none() || self.instance != list.instance {
            return;
        }
        for package in &mut list.packages {
            if package.local || package.multiple {
                continue;
            }
            if let Some(saved) = self.installed(&package.id)
                && saved.version_checked
                && !saved.local
                && !saved.multiple
                && package.id == saved.id
                && package.version == saved.version
                && package.location == saved.location
            {
                package.version_checked = true;
                package.available.clone_from(&saved.available);
                if package.description.is_empty() {
                    package.description.clone_from(&saved.description)
                }
            }
        }
    }

    pub fn update(&mut self, list: &Inventory) {
        if self.instance != list.instance {
            self.results.clear()
        }
        self.instance = list.instance.clone();
        self.installed = list
            .packages
            .iter()
            .map(|p| (p.id.to_ascii_lowercase(), p.clone()))
            .collect();
        self.supports_pins = list.supports_pins;
        self.ready = true;
    }
    pub fn remember(&mut self, hits: &Inventory) {
        if self.results.len() + hits.packages.len() > 4096 {
            self.results.clear()
        }
        self.results.extend(
            hits.packages
                .iter()
                .filter(|p| !p.multiple)
                .map(|p| (p.id.clone(), p.clone())),
        );
    }
    pub fn forget(&mut self, id: &str) {
        self.installed.remove(&id.to_ascii_lowercase());
        self.results.retain(|key, _| !key.eq_ignore_ascii_case(id));
    }
    pub fn contains(&self, id: &str) -> bool {
        self.installed
            .get(&id.to_ascii_lowercase())
            .is_some_and(|p| p.id == id)
            || self.results.contains_key(id)
    }
    pub(crate) fn records(&self) -> impl Iterator<Item = &Record> {
        self.installed.values()
    }
    pub fn installed(&self, id: &str) -> Option<&Record> {
        self.installed.get(&id.to_ascii_lowercase())
    }

    pub fn authorize(&self, req: &Request) -> Result<(), String> {
        let id = req.action.package_id().ok_or("Unsupported action")?;
        let installed = self.installed(id);
        let one = installed.filter(|p| !p.multiple && p.id == id);
        let target = req.target_version.as_deref();
        let matches_version = |v: &str| match self.instance {
            Some(_) => target == Some(v),
            None => target.is_none(),
        };
        let allowed = match &req.action {
            Action::Install { .. } => {
                installed.is_none()
                    && self
                        .results
                        .get(id)
                        .is_some_and(|p| matches_version(&p.version))
            }
            Action::Update { .. } => one.is_some_and(|p| {
                p.pin.is_none() && !p.local && p.available.as_deref().is_some_and(matches_version)
            }),
            Action::Uninstall { .. } => one.is_some_and(|p| matches_version(&p.version)),
            Action::Hold { .. } => self.supports_pins && one.is_some_and(|p| p.pin.is_none()),
            Action::Unhold { .. } => self.supports_pins && one.is_some_and(|p| p.pin.is_some()),
            _ => false,
        };
        if allowed {
            Ok(())
        } else {
            Err(format!(
                "{} action unavailable. Refresh the list or search again.",
                req.manager.name()
            ))
        }
    }

    pub fn check_instance(&self, key: Option<&str>) -> Result<(), String> {
        if self.instance.as_ref().map(|i| i.key.as_str()) != key {
            return Err("Installation changed. Refresh packages and try again.".into());
        }
        Ok(())
    }
}

pub(crate) fn verify_request(
    req: &Request,
    catalog: &Catalog,
    index: &Index,
) -> Result<(), String> {
    index.check_instance(req.instance.as_deref())?;
    if req.target_version.is_some() && req.instance.is_none() {
        return Err("Unexpected target version".into());
    }
    req.manager.provider().authorize(req, catalog, index)
}
