//! Provider boundary for all package operations. Manager, ecosystem and
//! installation are deliberately different identities: the npm registry can
//! supply npm, pnpm and Bun without any one CLI owning the others' packages.
mod cargo;
mod cli;
mod developer;
mod javascript;
mod scoop;
mod winget;

use crate::{Action, Catalog, Request, Settings, mdm::Event};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManagerId {
    Scoop,
    Winget,
    Npm,
    Pnpm,
    Bun,
    Cargo,
}

impl ManagerId {
    pub const ALL: [Self; 6] = [
        Self::Scoop,
        Self::Winget,
        Self::Npm,
        Self::Pnpm,
        Self::Bun,
        Self::Cargo,
    ];

    pub fn id(self) -> &'static str {
        match self {
            Self::Scoop => "scoop",
            Self::Winget => "winget",
            Self::Npm => "npm",
            Self::Pnpm => "pnpm",
            Self::Bun => "bun",
            Self::Cargo => "cargo",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Scoop => "Scoop",
            Self::Winget => "WinGet",
            Self::Bun => "Bun",
            Self::Cargo => "Cargo",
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
        }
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
        }
    }
}

/// Detection does not run package manager code on the startup thread.
pub(crate) fn detect_tools() -> BTreeMap<ManagerId, PathBuf> {
    ManagerId::ALL
        .into_iter()
        .filter_map(|id| id.provider().detect().map(|exe| (id, exe)))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Instance {
    pub key: String,
    pub root: PathBuf,
    pub bin: PathBuf,
    pub registry: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Installation {
    pub version: String,
    pub arch: Option<String>,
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

pub(crate) trait PackageManager: Sync {
    /// Local adapters can serve details and authorize changes from Catalog.
    fn local(&self) -> bool {
        false
    }
    fn is_bound(&self) -> bool {
        false
    }
    /// Extra standalone tools. Local shell facilities are on Environment.
    fn detect(&self) -> Option<PathBuf> {
        None
    }
    fn inventory(&self, catalog: &Catalog, check_updates: bool) -> Result<Inventory, String>;
    fn search(&self, catalog: &Catalog, query: &str) -> Result<Inventory, String>;
    fn details(&self, catalog: &Catalog, id: &str) -> Result<String, String>;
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

pub(crate) fn installed_path<'a>(index: &'a Index, id: &str) -> Option<&'a Path> {
    index
        .installed(id)
        .filter(|item| item.id == id && !item.multiple)
        .and_then(|item| item.location.as_deref())
}
