//! The native workspace projects engine snapshots into an index. Rebuild the index
//! when a manager changes, then filter and sort row indices for each view.
//!
//! A registry match describes an offer. An installation belongs to one specific
//! manager and instance. Only the latter can authorize changes to installed tools.
mod commands;
mod listing;
#[cfg(test)]
mod tests;

pub use commands::*;
pub use listing::*;

use scoop_engine::{
    Action, Catalog, Installation, Instance, Inventory, ManagerId, PackageSource, Record, Request,
    Settings,
};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::PathBuf,
};

pub type Inventories = BTreeMap<ManagerId, Inventory>;

pub fn enabled(manager: ManagerId, settings: &Settings) -> bool {
    settings.enabled(manager)
}

pub fn global_tools(manager: ManagerId) -> bool {
    manager.requires_instance()
}

pub fn source_name(manager: ManagerId, settings: &Settings) -> &str {
    settings
        .manager_sources
        .get(&manager)
        .map_or(manager.id(), |s| s.name.as_str())
}

pub fn sync_request(manager: ManagerId, settings: &Settings) -> Option<Request> {
    if !enabled(manager, settings) || !matches!(manager, ManagerId::Scoop | ManagerId::Winget) {
        return None;
    }
    let mut request = Action::Sync.on(manager);
    request.source = settings.manager_sources.get(&manager).cloned();
    Some(request)
}

#[derive(Debug, Clone)]
pub struct Source {
    pub manager: ManagerId,
    pub name: String,
    pub url: Option<String>,
    pub count: Option<usize>,
    pub updated: u64,
    pub path: Option<PathBuf>,
    pub installed: usize,
}

pub fn sources(
    catalog: Option<&Catalog>,
    settings: &Settings,
    inventories: &Inventories,
) -> Vec<Source> {
    let mut result = Vec::new();
    for manager in ManagerId::ALL {
        if !enabled(manager, settings) || manager.installed_only() {
            continue;
        }
        if let Some(catalog) = catalog {
            if catalog.environment.tool(manager).is_none() {
                continue;
            }
            if manager.uses_catalog() {
                let mut installed = HashMap::new();
                for pkg in catalog.packages.iter().filter(|p| p.installed.is_some()) {
                    *installed.entry(pkg.bucket.as_str()).or_insert(0) += 1;
                }
                for bucket in &catalog.buckets {
                    result.push(Source {
                        manager,
                        name: bucket.name.clone(),
                        url: bucket.source.clone(),
                        path: Some(bucket.path.clone()),
                        updated: bucket.updated,
                        count: Some(bucket.count),
                        installed: installed.get(bucket.name.as_str()).copied().unwrap_or(0),
                    });
                }
                continue;
            }
        } else if manager.uses_catalog() || !inventories.contains_key(&manager) {
            continue;
        }
        let inventory = inventories.get(&manager);
        let registry = inventory
            .and_then(|i| i.instance.as_ref())
            .and_then(|i| i.registry.clone());
        let url = settings
            .manager_sources
            .get(&manager)
            .map(|s| s.url.clone())
            .or(registry)
            .or_else(|| {
                (manager == ManagerId::Winget)
                    .then(|| "https://cdn.winget.microsoft.com/cache".into())
            });
        result.push(Source {
            manager,
            name: source_name(manager, settings).to_owned(),
            url,
            updated: 0,
            path: None,
            count: None,
            installed: inventory.map_or(0, |i| i.packages.len()),
        });
    }
    result
}

// Keep the old favorite keys, including the opaque global instance. The original
// id and the endpoint used at confirmation remain separate from the key.
fn package_key(manager: ManagerId, instance: Option<&str>, id: &str) -> String {
    let mut key = format!("{}:", manager.id());
    if let Some(instance) = instance {
        key.push_str(instance);
        key.push(':');
    }
    key.push_str(&id.to_lowercase());
    key
}

pub fn request_key(request: &Request) -> Option<String> {
    let id = match &request.action {
        Action::InstallMdm => MDM_ID,
        action => action.package_id()?,
    };
    Some(package_key(
        request.manager,
        request.instance.as_deref(),
        id,
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Op {
    Install,
    Update,
    Download,
    Uninstall,
    Hold,
    Unhold,
    Reset,
    Cleanup,
}

#[derive(Debug, Clone, Copy)]
enum Access {
    ReadOnly,
    Manifest {
        install: bool,
        download: bool,
        manage: bool,
        reset: bool,
    },
    Inventory {
        pins: bool,
    },
}

#[derive(Debug, Clone, Copy)]
enum Warning {
    PowerShell,
    Admin,
    Conflict,
    Broken,
    WindowsSettings,
    Missing,
    Unsupported,
    Multiple,
    Local,
    Refresh,
}

#[derive(Debug, Clone)]
pub struct Row {
    pub key: String,
    pub manager: ManagerId,
    pub id: String,
    pub name: String,
    pub source: String,
    pub instance: Option<Instance>,
    pub installations: Vec<Installation>,
    pub program: Option<scoop_engine::WindowsProgram>,
    pub installed_on: Option<time::Date>,
    pub local: bool,
    pub status: Status,
    pub latest: Option<String>,
    pub installed: Option<String>,
    pub held: bool,
    pub global: bool,
    pub updated: u64,
    pub location: Option<PathBuf>,
    pub previous: Vec<String>,
    pub pin: Option<String>,
    pub size: u64,
    pub arch: String,
    pub description: String,
    pub homepage: Option<String>,
    pub license: Option<String>,
    pub depends: Vec<String>,
    pub notes: Vec<String>,
    selection: Option<PackageSource>,
    access: Access,
    warning: Option<Warning>,
    // A protected or held package may still have a newer release to show.
    has_update: bool,
    online_match: bool,
    search: String,
}

impl Row {
    pub fn display_id(&self) -> &str {
        self.program
            .as_ref()
            .map_or(&self.id, |app| app.identifier())
    }
    pub fn date_key(&self) -> u64 {
        self.installed_on.map_or(self.updated, |date| {
            date.midnight().assume_utc().unix_timestamp() as u64 * 1000
        })
    }
    pub fn source_label(&self) -> String {
        if self.source.is_empty() || self.source.eq_ignore_ascii_case(self.manager.id()) {
            self.manager.name().into()
        } else {
            format!("{} · {}", self.manager.name(), self.source)
        }
    }

    pub fn warning(&self, zh: bool) -> Option<&'static str> {
        let (cn, en) = match self.warning? {
            Warning::PowerShell => (
                "请先安装 PowerShell。",
                "Install PowerShell to manage these packages.",
            ),
            Warning::Admin => (
                "管理全局软件包需要管理员权限。",
                "Administrator privileges required.",
            ),
            Warning::Conflict => (
                "已从其他软件源安装同名软件。",
                "Already installed from another bucket.",
            ),
            Warning::WindowsSettings if self.program.as_ref().is_some_and(|app| app.broken) => (
                "找不到卸载器，可检查失效记录和残留。",
                "The uninstaller is missing. Review the registration and leftovers.",
            ),
            Warning::WindowsSettings => (
                "请在 Windows 设置中管理此应用。",
                "Manage this app in Windows Settings.",
            ),
            Warning::Broken => ("安装元数据不完整。", "Incomplete installation metadata."),
            Warning::Missing => ("本地软件源不包含此清单。", "Missing from local buckets."),
            Warning::Unsupported => ("当前架构不受支持。", "Architecture not supported."),
            Warning::Multiple => (
                "该 ID 对应多条记录，已停用写入操作。",
                "Multiple matches for this ID. Changes are disabled.",
            ),
            Warning::Local => (
                "来源与当前仓库不一致，已跳过更新检查。",
                "This installation is not from the active registry. Updates are skipped.",
            ),
            Warning::Refresh => (
                "请刷新安装清单后再操作。",
                "Refresh the installed packages before making changes.",
            ),
        };
        Some(if zh { cn } else { en })
    }

    pub fn updatable(&self) -> bool {
        self.can(Op::Update)
    }

    pub fn primary_command(&self) -> Option<String> {
        [Op::Install, Op::Update, Op::Unhold, Op::Hold]
            .into_iter()
            .find_map(|op| self.request(op))
            .map(|request| command(&request))
    }

    pub fn can(&self, op: Op) -> bool {
        let installed = self.installed.is_some();
        match self.access {
            Access::ReadOnly => false,
            Access::Manifest {
                install,
                download,
                manage,
                reset,
            } => match op {
                Op::Install => install,
                Op::Download => download,
                Op::Update => manage && self.status == Status::Update,
                Op::Hold => manage && !self.held,
                Op::Unhold => manage && self.held,
                Op::Reset => manage && reset,
                Op::Cleanup => manage && !self.previous.is_empty(),
                Op::Uninstall => manage,
            },
            Access::Inventory { pins } => match op {
                Op::Install => !installed && self.status == Status::Available,
                Op::Update => self.status == Status::Update,
                Op::Hold => installed && pins && !self.held,
                Op::Unhold => installed && pins && self.held,
                Op::Uninstall => installed,
                _ => false,
            },
        }
    }

    pub fn request(&self, op: Op) -> Option<Request> {
        if !self.can(op) {
            return None;
        }
        let id = self.id.clone();
        let mut request = match op {
            Op::Install => Action::Install { id },
            Op::Update => Action::Update { id },
            Op::Download => Action::Download { id },
            Op::Uninstall => Action::Uninstall { id },
            Op::Hold => Action::Hold { id },
            Op::Unhold => Action::Unhold { id },
            Op::Reset => Action::Reset { id, version: None },
            Op::Cleanup => Action::Cleanup { id },
        }
        .on(self.manager);
        request.source = self.selection.clone();
        if let Some(instance) = &self.instance {
            request.instance = Some(instance.key.clone());
            request.target_version = if op == Op::Uninstall {
                self.installed.clone()
            } else {
                self.latest.clone()
            };
        }
        Some(request)
    }

    fn block(&mut self) {
        self.access = Access::ReadOnly;
        self.warning.get_or_insert(Warning::Refresh);
    }

    fn index_text(&mut self) {
        self.search = [
            self.display_id(),
            &self.name,
            self.manager.name(),
            self.manager.ecosystem(),
            &self.source,
            &self.description,
            self.installed.as_deref().unwrap_or_default(),
            self.latest.as_deref().unwrap_or_default(),
            &self.arch,
            self.license.as_deref().unwrap_or_default(),
        ]
        .join(" ")
        .to_lowercase();
    }

    fn from_record(
        manager: ManagerId,
        settings: &Settings,
        inventory: Option<&Inventory>,
        record: &Record,
        online: bool,
    ) -> Self {
        let instance = inventory.and_then(|i| i.instance.clone());
        let held = !online && record.pin.is_some();
        let local = !online && record.local;
        let status = if record.multiple {
            Status::Multiple
        } else if online {
            Status::Available
        } else if held {
            Status::Held
        } else if !local && record.available.as_ref().is_some_and(|v| !v.is_empty()) {
            Status::Update
        } else {
            Status::Current
        };
        let mut row = Self {
            key: package_key(
                manager,
                instance.as_ref().map(|i| i.key.as_str()),
                &record.id,
            ),
            manager,
            id: record.id.clone(),
            name: record.name.clone(),
            source: record.program.as_ref().map_or_else(
                || source_name(manager, settings).into(),
                |v| v.source().to_owned(),
            ),
            selection: settings.manager_sources.get(&manager).cloned(),
            status,
            installed: (!online).then(|| record.version.clone()),
            latest: if online {
                Some(record.version.clone())
            } else {
                record.available.clone()
            },
            has_update: status == Status::Update,
            held,
            local,
            pin: record.pin.clone(),
            global: !online && instance.is_some(),
            location: record.location.clone(),
            instance,
            installations: record.installations.clone(),
            program: record.program.clone(),
            description: record.description.clone(),
            previous: Vec::new(),
            arch: String::new(),
            size: record.program.as_ref().map_or(0, |app| app.estimated_bytes),
            installed_on: record.program.as_ref().and_then(|app| app.install_date),
            updated: 0,
            homepage: None,
            license: None,
            depends: Vec::new(),
            notes: Vec::new(),
            online_match: online,
            search: String::new(),
            access: Access::Inventory {
                pins: inventory.is_some_and(|i| i.supports_pins),
            },
            warning: local.then_some(Warning::Local),
        };
        if record.multiple {
            row.access = Access::ReadOnly;
            row.warning = Some(Warning::Multiple);
        } else if manager.installed_only()
            && (online || !record.program.as_ref().is_some_and(|p| p.removable))
        {
            row.access = Access::ReadOnly;
            row.warning = Some(Warning::WindowsSettings);
            if record.program.as_ref().is_some_and(|p| p.broken) {
                row.status = Status::Broken;
            }
        } else if inventory.is_none() || global_tools(manager) != row.instance.is_some() {
            row.block();
        }
        row
    }

    fn merge_match(&mut self, hit: &Record) {
        self.online_match = true;
        if self.latest.is_none() && !hit.version.is_empty() {
            self.latest = Some(hit.version.clone());
        }
        if self.description.is_empty() {
            self.description.clone_from(&hit.description);
        }
        // Never grant an install, upgrade or removal because of a search result.
        // An ambiguous result can, however, reduce existing write permissions.
        if hit.multiple {
            self.status = Status::Multiple;
            self.access = Access::ReadOnly;
            self.warning = Some(Warning::Multiple);
            self.has_update = false;
        }
    }
}

#[derive(Debug, Default)]
pub struct Index {
    pub rows: Vec<Row>,
    positions: HashMap<String, usize>,
    // Exact, unambiguous pairs only. Explicit manager filters can still reach either row.
    desktop_pairs: Vec<(usize, usize)>,
}

impl Index {
    pub fn build(
        catalog: Option<&Catalog>,
        settings: &Settings,
        inventories: &Inventories,
        matches: &Inventories,
    ) -> Self {
        let mut index = Self::default();
        for manager in ManagerId::ALL {
            if !enabled(manager, settings)
                || catalog.is_some_and(|c| c.environment.tool(manager).is_none())
            {
                continue;
            }
            if manager.uses_catalog() {
                if let Some(catalog) = catalog {
                    index.add_manifests(manager, catalog);
                }
                continue;
            }
            let inventory = inventories.get(&manager);
            if let Some(local) = inventory {
                for record in &local.packages {
                    index.insert(Row::from_record(
                        manager, settings, inventory, record, false,
                    ));
                }
            }
            let Some(hits) = matches.get(&manager) else {
                continue;
            };
            // A delayed registry reply must not create an offer at a different prefix.
            if global_tools(manager)
                && (hits.instance.is_none()
                    || hits.instance.as_ref() != inventory.and_then(|i| i.instance.as_ref()))
            {
                continue;
            }
            for record in &hits.packages {
                let key = package_key(
                    manager,
                    hits.instance.as_ref().map(|i| i.key.as_str()),
                    &record.id,
                );
                if let Some(position) = index.positions.get(&key) {
                    index.rows[*position].merge_match(record);
                } else {
                    index.insert(Row::from_record(manager, settings, inventory, record, true));
                }
            }
        }
        let mut desktop = HashMap::<_, Vec<usize>>::new();
        for (i, row) in index.rows.iter_mut().enumerate() {
            row.index_text();
            if matches!(row.manager, ManagerId::Winget | ManagerId::Windows)
                && row.status != Status::Multiple
                && !row.name.is_empty()
                && let Some(v) = row
                    .installed
                    .as_deref()
                    .filter(|v| !v.is_empty() && !v.eq_ignore_ascii_case("unknown"))
            {
                desktop
                    .entry((row.name.to_lowercase(), v.to_lowercase()))
                    .or_default()
                    .push(i);
            }
        }
        for group in desktop.into_values() {
            if let [a, b] = group.as_slice()
                && index.rows[*a].manager != index.rows[*b].manager
            {
                // Share only display data. Keep authorizations, commands and
                // the installed record tied to the selected provider.
                let (preferred, native) = if index.rows[*a].manager.installed_only() {
                    (*b, *a)
                } else {
                    (*a, *b)
                };
                index.rows[preferred].installed_on = index.rows[native].installed_on;
                index.rows[preferred].size = index.rows[native].size;
                index.desktop_pairs.push((preferred, native));
            }
        }
        index
    }

    pub fn find(&self, key: &str) -> Option<&Row> {
        self.positions.get(key).map(|&i| &self.rows[i])
    }

    /// Preserve visible rows while their inventory is being replaced.
    pub fn block(&mut self, manager: ManagerId) {
        for row in self.rows.iter_mut().filter(|r| r.manager == manager) {
            row.block();
        }
    }

    fn insert(&mut self, row: Row) {
        self.positions.insert(row.key.clone(), self.rows.len());
        self.rows.push(row);
    }

    fn add_manifests(&mut self, manager: ManagerId, catalog: &Catalog) {
        let env = &catalog.environment;
        let mut sizes = HashMap::new();
        for file in &catalog.cache {
            let size = sizes.entry(file.app.to_ascii_lowercase()).or_insert(0_u64);
            *size = size.saturating_add(file.size);
        }
        let mut users = HashSet::new();
        let mut globals = HashSet::new();
        for package in catalog.packages.iter().filter(|p| p.installed.is_some()) {
            let set = if package.global() {
                &mut globals
            } else {
                &mut users
            };
            set.insert(package.name.to_ascii_lowercase());
        }
        for pkg in &catalog.packages {
            let installed = pkg.installed.as_ref();
            let name = pkg.name.to_ascii_lowercase();
            let conflict = installed.is_none() && users.contains(&name);
            let admin = pkg.global() && !env.admin;
            let status = match installed {
                None if pkg.supported => Status::Available,
                None => Status::Unsupported,
                Some(i) if i.broken => Status::Broken,
                Some(_) if pkg.latest.is_none() => Status::Missing,
                Some(i) if i.held => Status::Held,
                Some(_) if !pkg.supported => Status::Unsupported,
                Some(_) if pkg.updatable => Status::Update,
                Some(_) => Status::Current,
            };
            let warning = if env.powershell.is_none() {
                Some(Warning::PowerShell)
            } else if admin {
                Some(Warning::Admin)
            } else if conflict {
                Some(Warning::Conflict)
            } else {
                match status {
                    Status::Broken => Some(Warning::Broken),
                    Status::Missing => Some(Warning::Missing),
                    Status::Unsupported => Some(Warning::Unsupported),
                    _ => None,
                }
            };
            let access = if env.powershell.is_some() && name != "scoop" {
                let download = pkg.latest.is_some() && pkg.supported;
                Access::Manifest {
                    install: installed.is_none() && download && !conflict,
                    download,
                    manage: installed.is_some() && !admin,
                    reset: pkg.global() || !globals.contains(&name),
                }
            } else {
                Access::ReadOnly
            };
            self.insert(Row {
                key: package_key(manager, None, &pkg.id),
                manager,
                id: pkg.id.clone(),
                name: pkg.name.clone(),
                source: pkg.bucket.clone(),
                selection: None,
                status,
                latest: pkg.latest.clone(),
                installed: installed.map(|i| i.version.clone()),
                has_update: pkg.updatable,
                held: pkg.held(),
                global: pkg.global(),
                installed_on: None,
                updated: installed.map_or(pkg.modified, |i| i.updated),
                location: installed.map(|i| i.location.clone()),
                previous: installed.map(|i| i.previous.clone()).unwrap_or_default(),
                arch: pkg.arch.clone(),
                description: pkg.description.clone(),
                homepage: pkg.homepage.clone(),
                license: pkg.license.clone(),
                depends: pkg.depends.clone(),
                notes: pkg.notes.clone(),
                size: sizes.get(&name).copied().unwrap_or(0),
                pin: None,
                instance: None,
                installations: Vec::new(),
                program: None,
                local: false,
                access,
                warning,
                online_match: false,
                search: String::new(),
            });
        }
    }
}
