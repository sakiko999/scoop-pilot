//! Post-uninstall inspection is read-only. Only entries actually returned by
//! this scanner can be submitted for quarantine. No command line, glob, raw
//! registry path or deletion path is accepted from the desktop.
mod files;
#[cfg(windows)]
mod registry;
#[cfg(test)]
mod tests;
mod vault;

use crate::{
    Catalog, ManagerId, Record, Request,
    managers::windows::{Hive, Origin, UNINSTALL},
};
use files::{Root, Roots};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Kind {
    Data,
    Config,
    Install,
    Cache,
    Persist,
    Shortcut,
    Registry,
    Startup,
    AppPath,
    Registration,
}

#[derive(Clone, Copy, Debug, Hash, PartialEq, Eq)]
pub enum Evidence {
    Name,
    Publisher,
    Location,
    Package,
    Broken,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Deserialize, Serialize)]
enum Key {
    Config { vendor: Option<String>, app: String },
    AppPath(String),
    Startup(String),
    Registration(String),
}

impl Key {
    fn path(&self) -> String {
        match self {
            Self::Config {
                vendor: Some(v),
                app,
            } => format!(r"Software\{v}\{app}"),
            Self::Config { vendor: None, app } => format!(r"Software\{app}"),
            Self::AppPath(exe) => {
                format!(r"Software\Microsoft\Windows\CurrentVersion\App Paths\{exe}")
            }
            Self::Startup(_) => r"Software\Microsoft\Windows\CurrentVersion\Run".into(),
            Self::Registration(key) => format!(r"{UNINSTALL}\{key}"),
        }
    }
    fn valid(&self) -> bool {
        match self {
            Self::Config { vendor, app } => {
                vendor.as_deref().is_none_or(product_name) && product_name(app)
            }
            Self::AppPath(exe) => exe.strip_suffix(".exe").is_some_and(product_name),
            Self::Startup(name) => product_name(name),
            Self::Registration(key) => component(key),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
enum Address {
    Files(Root, Vec<String>),
    Registry(Hive, Key),
}
impl Address {
    fn display(&self, roots: &Roots) -> Option<String> {
        match self {
            Self::Files(root, parts) => roots
                .path(*root, parts)
                .ok()
                .map(|p| p.display().to_string()),
            Self::Registry(hive, key) if key.valid() => {
                let mut label = format!(r"{}\{}", hive.label(), key.path());
                if let Key::Startup(value) = key {
                    label.push_str(&format!("  ·  {value}"));
                }
                Some(label)
            }
            _ => None,
        }
    }
    fn machine(&self) -> bool {
        match self {
            Self::Files(root, _) => root.machine(),
            Self::Registry(hive, _) => *hive != Hive::User,
        }
    }
    fn kind(&self) -> Kind {
        match self {
            Self::Registry(_, Key::Startup(_)) => Kind::Startup,
            Self::Registry(_, Key::Registration(_)) => Kind::Registration,
            Self::Registry(_, Key::AppPath(_)) => Kind::AppPath,
            Self::Registry(_, Key::Config { .. }) => Kind::Registry,
            Self::Files(root, parts) => root.kind(parts),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Stamp {
    signature: String,
    bytes: u64,
    entries: u64,
}

/// A result carries a private locator and a snapshot of the item the user saw.
/// Display strings are never used as paths.
#[derive(Debug, Clone)]
pub struct Finding {
    pub app: String,
    pub path: String,
    pub kind: Kind,
    pub evidence: Evidence,
    pub bytes: u64,
    pub entries: u64,
    pub needs_admin: bool,
    pub archived_at: Option<u64>,
    pub(crate) subject: Arc<Subject>,
    address: Address,
    stamp: Stamp,
    slot: Option<String>,
}

impl Finding {
    /// Example entries never resolve to a real filesystem or registry address.
    pub fn example(app: &str, path: String, kind: Kind, evidence: Evidence, bytes: u64) -> Self {
        Self {
            app: app.into(),
            path,
            kind,
            evidence,
            bytes,
            entries: 1,
            needs_admin: false,
            archived_at: None,
            subject: Arc::new(Subject::default()),
            address: Address::Files(Root::Local, vec![]),
            stamp: Stamp {
                signature: String::new(),
                bytes,
                entries: 1,
            },
            slot: None,
        }
    }
    pub(crate) fn contains_installation(&self, record: &Record) -> bool {
        !self.is_registry()
            && record
                .location
                .as_ref()
                .is_some_and(|dir| files::same_or_under(dir, Path::new(&self.path)))
    }
    pub fn is_registry(&self) -> bool {
        matches!(
            self.kind,
            Kind::Registry | Kind::AppPath | Kind::Startup | Kind::Registration
        )
    }
    pub fn identifier(&self) -> &str {
        self.slot.as_deref().unwrap_or(&self.path)
    }
    pub fn matches_snapshot(&self, other: &Self) -> bool {
        self.slot == other.slot
            && self.address == other.address
            && self.path == other.path
            && self.stamp == other.stamp
    }
}

#[derive(Clone, Default, Debug)]
pub struct Report {
    /// Includes a name even if a rescan found no remaining items.
    pub scanned: Vec<String>,
    pub items: Vec<Finding>,
    pub issues: Vec<String>,
    pub skipped: usize,
}
impl Report {
    fn problem(&mut self, what: &str, err: io::Error) {
        if err.kind() == io::ErrorKind::NotFound {
            return;
        }
        self.skipped += 1;
        if self.issues.len() < 12 {
            self.issues.push(format!("{what} · {err}"))
        }
    }
    pub fn extend(&mut self, other: Self) {
        self.scanned.extend(other.scanned);
        self.skipped += other.skipped;
        self.issues.extend(
            other
                .issues
                .into_iter()
                .take(12usize.saturating_sub(self.issues.len())),
        );
        let mut seen: HashSet<_> = self
            .items
            .iter()
            .map(|i| i.identifier().to_lowercase())
            .collect();
        self.items.extend(
            other
                .items
                .into_iter()
                .filter(|i| seen.insert(i.identifier().to_lowercase())),
        );
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Quarantine,
    Restore,
    Purge,
}
#[derive(Default, Debug)]
pub struct Outcome {
    pub done: Vec<String>,
    pub errors: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Subject {
    pub(crate) name: String,
    pub(crate) manager: Option<ManagerId>,
    pub(crate) id: String,
    vendor: Option<String>,
    location: Option<PathBuf>,
    family: Option<String>,
    broken: Option<(Hive, String)>,
    scoop_global: bool,
}

fn component(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 255
        && s.trim() == s
        && !s.ends_with('.')
        && !s.starts_with('.')
        && !s.contains(['/', '\\', ':', '?', '*', '<', '>', '"', '|', '~'])
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        && !matches!(
            s.split('.')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "con"
                | "prn"
                | "aux"
                | "nul"
                | "conin$"
                | "conout$"
                | "com1"
                | "com2"
                | "com3"
                | "com4"
                | "com5"
                | "com6"
                | "com7"
                | "com8"
                | "com9"
                | "lpt1"
                | "lpt2"
                | "lpt3"
                | "lpt4"
                | "lpt5"
                | "lpt6"
                | "lpt7"
                | "lpt8"
                | "lpt9"
        )
}

/// Narrow exact product names, never a fuzzy substring or a publisher alone.
pub(crate) fn product_name(s: &str) -> bool {
    // Two Han characters can be a complete app name. Short Latin initials
    // often refer to shared settings and are too ambiguous for a name scan.
    let han_pair = s.chars().count() == 2
        && s.chars()
            .all(|c| matches!(c,'\u{3400}'..='\u{4dbf}'|'\u{4e00}'..='\u{9fff}'));
    if !component(s)
        || (!han_pair && s.chars().filter(|c| c.is_alphanumeric()).count() < 3)
        || !s.chars().any(char::is_alphabetic)
    {
        return false;
    }
    !matches!(
        s.to_ascii_lowercase().as_str(),
        "系统"
            | "公共"
            | "共享"
            | "缓存"
            | "下载"
            | "桌面"
            | "文档"
            | "数据"
            | "文件"
            | "配置"
            | "用户"
            | "程序"
            | "软件"
            | "应用"
            | "设置"
            | "工具"
            | "微软"
            | "腾讯"
            | "microsoft"
            | "microsoft shared"
            | "windows"
            | "windowsapps"
            | "windows kits"
            | "windows nt"
            | "windows defender"
            | "software"
            | "classes"
            | "policies"
            | "clients"
            | "registeredapplications"
            | "wow6432node"
            | "system"
            | "system32"
            | "currentversion"
            | "uninstall"
            | "run"
            | "explorer"
            | "common files"
            | "internet explorer"
            | "office"
            | "packages"
            | "programdata"
            | "program files"
            | "program files (x86)"
            | "programs"
            | "applications"
            | "apps"
            | "application data"
            | "appdata"
            | "local"
            | "roaming"
            | "data"
            | "default"
            | "package cache"
            | "temp"
            | "tmp"
            | "cache"
            | "caches"
            | "documents"
            | "desktop"
            | "downloads"
            | "pictures"
            | "music"
            | "videos"
            | "public"
            | "start menu"
            | "startup"
            | "users"
            | "fonts"
            | "local settings"
            | "config"
            | "settings"
            | "logs"
            | "shared"
            | "common"
            | "tools"
            | "bin"
            | "scoop"
            | "scoop-pilot"
            | "scoop pilot"
            | "scooppilot"
            | "scoop pilot recovery"
            | "winget"
            | "npm"
            | "npm-cache"
            | "pnpm"
            | "bun"
            | "cargo"
            | "rustup"
            | "node_modules"
            | "nodejs"
            | "pip"
            | "yarn"
            | "git"
            | "docker"
            | "onedrive"
            | "google"
            | "adobe"
            | "mozilla"
            | "intel"
            | "nvidia"
            | "nvidia corporation"
            | "apple"
            | "github"
            | "steam"
            | "valve"
            | "bravesoftware"
            | "jetbrains"
            | "discordcanary"
            | "user data"
    )
}
fn invalid() -> io::Error {
    io::Error::other("Unsafe or unsupported target")
}
fn changed() -> io::Error {
    io::Error::other("The item changed. Scan again.")
}
fn is_same_path(left: &Path, right: &Path) -> bool {
    let normal = |p: &Path| {
        p.to_string_lossy()
            .replace('/', "\\")
            .trim_end_matches('\\')
            .to_lowercase()
    };
    normal(left) == normal(right)
}

impl Subject {
    pub(crate) fn named(name: &str) -> Result<Self, String> {
        let name = name.trim();
        if !product_name(name) {
            return Err("Enter a specific application name without paths or wildcards.".into());
        }
        Ok(Self {
            name: name.into(),
            ..Default::default()
        })
    }
    pub(crate) fn capture(
        req: &Request,
        catalog: &Catalog,
        record: Option<&Record>,
    ) -> Option<Self> {
        let crate::Action::Uninstall { id } = &req.action else {
            return None;
        };
        let mut app = Self {
            manager: Some(req.manager),
            id: id.clone(),
            ..Default::default()
        };
        if req.manager.uses_catalog() {
            let p = catalog.package(id)?;
            app.name = p.name.clone();
            app.scoop_global = p.global();
        } else {
            let p = record?;
            app.name = p.name.clone();
            app.location = p.location.clone();
            app.attach(p);
        }
        Some(app)
    }

    fn attach(&mut self, p: &Record) {
        if let Some(meta) = &p.program {
            self.vendor = product_name(&meta.publisher).then(|| meta.publisher.clone());
            self.location = p.location.clone();
            match &meta.origin {
                Origin::Store { family } => self.family = Some(family.clone()),
                Origin::Desktop { scope, subkey } if meta.broken => {
                    self.broken = Some((*scope, subkey.clone()))
                }
                _ => {}
            }
        }
    }

    pub(crate) fn is_broken(&self) -> bool {
        self.broken.is_some()
    }

    pub(crate) fn matches(&self, name: &str) -> bool {
        !self.name.is_empty() && self.name.to_lowercase() == name.to_lowercase()
    }

    pub(crate) fn recognizes(&self, record: &Record) -> bool {
        if self.matches(&record.name) {
            return true;
        }
        if let Some(meta) = &record.program {
            match &meta.origin {
                Origin::Desktop { scope, subkey } => self
                    .broken
                    .as_ref()
                    .is_some_and(|(h, k)| h == scope && k.eq_ignore_ascii_case(subkey)),
                Origin::Store { family } => self
                    .family
                    .as_ref()
                    .is_some_and(|f| f.eq_ignore_ascii_case(family)),
            }
        } else {
            false
        }
    }
    pub(crate) fn broken(record: &Record) -> Option<Self> {
        let mut subject = Self {
            manager: Some(ManagerId::Windows),
            id: record.id.clone(),
            name: record.name.clone(),
            ..Default::default()
        };
        subject.attach(record);
        subject.is_broken().then_some(subject)
    }

    pub(crate) fn enrich<'a>(&mut self, records: impl Iterator<Item = &'a Record>) {
        if self.manager != Some(ManagerId::Winget) {
            return;
        }
        let matches: Vec<_> = records.filter(|p| self.matches(&p.name)).collect();
        if let [p] = matches.as_slice() {
            self.attach(p)
        }
    }
}

fn probe(roots: &Roots, address: &Address) -> io::Result<Stamp> {
    match address {
        Address::Files(area, parts) => {
            let path = roots.path(*area, parts)?;
            // A matching name is not enough if an unrelated file occupies a
            // folder's slot or a directory masquerades as a shortcut.
            files::check_chain(&path)?;
            let file = match address.kind() {
                Kind::Cache | Kind::Config => true,
                Kind::Shortcut => parts.last().is_some_and(|s| s.ends_with(".lnk")),
                _ => false,
            };
            if std::fs::symlink_metadata(&path)?.is_file() != file {
                return Err(invalid());
            }
            files::stamp(&path)
        }
        #[cfg(windows)]
        Address::Registry(hive, key) => registry::snapshot(*hive, key).map(|v| v.0),
        #[cfg(not(windows))]
        Address::Registry(..) => Err(io::ErrorKind::NotFound.into()),
    }
}

struct Scan<'a> {
    roots: &'a Roots,
    subject: Arc<Subject>,
    seen: HashSet<String>,
    report: Report,
}

impl Scan<'_> {
    // Trust an install directory only inside a known root, with a product
    // leaf backed by the display name. Do not infer other paths from it.
    fn known_installation(&mut self) {
        let Some(location) = &self.subject.location else {
            return;
        };
        let Some(leaf) = location
            .file_name()
            .and_then(|x| x.to_str())
            .filter(|s| product_name(s))
        else {
            return;
        };
        let display = self.subject.name.to_lowercase();
        let display = [
            " (x64)",
            " (x86)",
            " (64-bit)",
            " (32-bit)",
            " (user)",
            " (machine)",
        ]
        .into_iter()
        .find_map(|suffix| display.strip_suffix(suffix))
        .unwrap_or(&display);
        let compact = |s: &str| {
            s.chars()
                .filter(|c| !c.is_whitespace() && !matches!(c, '-' | '_'))
                .collect::<String>()
                .to_lowercase()
        };
        if compact(display) != compact(leaf) {
            return;
        }
        for area in [
            Root::Programs,
            Root::ProgramFiles,
            Root::ProgramFiles32,
            Root::Local,
            Root::Roaming,
        ] {
            for prefix in [None, self.subject.vendor.clone()] {
                let parts: Vec<String> = prefix.into_iter().chain([leaf.to_owned()]).collect();
                if let Ok(path) = self.roots.path(area, &parts)
                    && is_same_path(location, &path)
                {
                    self.inspect(Address::Files(area, parts), Evidence::Location);
                    return;
                }
            }
        }
    }

    fn inspect(&mut self, address: Address, evidence: Evidence) {
        let Some(path) = address.display(self.roots) else {
            return;
        };
        if !self.seen.insert(path.to_lowercase()) {
            return;
        }
        match probe(self.roots, &address) {
            Ok(stamp) => self.report.items.push(Finding {
                app: self.subject.name.clone(),
                path,
                kind: address.kind(),
                evidence,
                bytes: stamp.bytes,
                entries: stamp.entries,
                needs_admin: address.machine() && !self.roots.admin,
                archived_at: None,
                subject: self.subject.clone(),
                address,
                stamp,
                slot: None,
            }),
            Err(err) => self.report.problem(&path, err),
        }
    }
}

pub(crate) fn scan(subject: &Subject, catalog: &Catalog) -> Report {
    scan_in(subject, catalog, &Roots::load(catalog))
}
fn scan_in(subject: &Subject, catalog: &Catalog, roots: &Roots) -> Report {
    let mut take = Scan {
        roots,
        subject: Arc::new(subject.clone()),
        seen: HashSet::new(),
        report: Report {
            scanned: vec![subject.name.clone()],
            ..Default::default()
        },
    };
    if let Some((scope, key)) = &subject.broken {
        take.inspect(
            Address::Registry(*scope, Key::Registration(key.clone())),
            Evidence::Broken,
        );
    }
    if let Some(family) = &subject.family {
        take.inspect(
            Address::Files(Root::Packages, vec![family.clone()]),
            Evidence::Package,
        );
    }
    if subject.manager == Some(ManagerId::Scoop)
        && crate::valid_name(&subject.name)
        && !subject.name.eq_ignore_ascii_case("scoop")
    {
        let root = if subject.scoop_global {
            Root::GlobalPersist
        } else {
            Root::Persist
        };
        take.inspect(
            Address::Files(root, vec![subject.name.clone()]),
            Evidence::Package,
        );
        for f in catalog
            .cache
            .iter()
            .filter(|f| f.app.eq_ignore_ascii_case(&subject.name))
            .take(500)
        {
            take.inspect(
                Address::Files(Root::Cache, vec![f.file.clone()]),
                Evidence::Package,
            )
        }
    }
    take.known_installation();
    let name = &subject.name;
    if product_name(name) {
        let mut vendors = vec![None];
        if let Some(v) = &subject.vendor
            && !v.eq_ignore_ascii_case(name)
        {
            vendors.push(Some(v.clone()))
        }
        for vendor in vendors {
            let parts: Vec<String> = vendor.clone().into_iter().chain([name.clone()]).collect();
            let basis = if vendor.is_some() {
                Evidence::Publisher
            } else {
                Evidence::Name
            };
            for area in [
                Root::Local,
                Root::Roaming,
                Root::Low,
                Root::Programs,
                Root::ProgramFiles,
                Root::ProgramFiles32,
                Root::Shared,
                Root::Start,
                Root::CommonStart,
            ] {
                let install = matches!(
                    area,
                    Root::Programs | Root::ProgramFiles | Root::ProgramFiles32
                );
                let exact = subject
                    .location
                    .as_ref()
                    .zip(roots.path(area, &parts).ok())
                    .is_some_and(|(loc, found)| is_same_path(loc, &found));
                // An arbitrary name never grants access to installation trees.
                if !install || exact || subject.is_broken() {
                    take.inspect(
                        Address::Files(area, parts.clone()),
                        if exact { Evidence::Location } else { basis },
                    );
                }
            }
            for hive in Hive::ALL {
                take.inspect(
                    Address::Registry(
                        hive,
                        Key::Config {
                            vendor: vendor.clone(),
                            app: name.clone(),
                        },
                    ),
                    basis,
                );
            }
        }
        for area in [Root::Local, Root::Roaming] {
            for ext in ["ini", "json", "log", "cfg"] {
                take.inspect(
                    Address::Files(area, vec![format!("{name}.{ext}")]),
                    Evidence::Name,
                )
            }
        }
        for area in [Root::Start, Root::CommonStart, Root::Desktop] {
            take.inspect(
                Address::Files(area, vec![format!("{name}.lnk")]),
                Evidence::Name,
            )
        }
        // App Paths is shared across WOW64 views on supported Windows.
        // The 32-bit view can be a registry link, not a second match.
        // https://learn.microsoft.com/windows/win32/winprog64/shared-registry-keys
        for hive in [Hive::User, Hive::Machine64] {
            take.inspect(
                Address::Registry(hive, Key::AppPath(format!("{name}.exe"))),
                Evidence::Name,
            );
        }
        for hive in Hive::ALL {
            take.inspect(
                Address::Registry(hive, Key::Startup(name.clone())),
                Evidence::Name,
            );
        }
    }
    take.report
}

pub(crate) fn history(catalog: &Catalog) -> Report {
    vault::history(&Roots::load(catalog))
}
pub(crate) fn change(catalog: &Catalog, action: Change, items: &[Finding]) -> Outcome {
    vault::apply(&Roots::load(catalog), action, items)
}
