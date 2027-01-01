use super::{Catalog, Kind, Path, PathBuf, Stamp, component, invalid, product_name};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, fs, io, time::SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) enum Root {
    Local,
    Roaming,
    Low,
    Programs,
    ProgramFiles,
    ProgramFiles32,
    Shared,
    Packages,
    Start,
    CommonStart,
    Desktop,
    Persist,
    GlobalPersist,
    Cache,
}
impl Root {
    pub(super) fn machine(self) -> bool {
        matches!(
            self,
            Self::ProgramFiles
                | Self::ProgramFiles32
                | Self::Shared
                | Self::CommonStart
                | Self::GlobalPersist
        )
    }
    pub(super) fn kind(self, parts: &[String]) -> Kind {
        match self {
            Self::Persist | Self::GlobalPersist => Kind::Persist,
            Self::Cache => Kind::Cache,
            Self::Start | Self::CommonStart | Self::Desktop => Kind::Shortcut,
            Self::Programs | Self::ProgramFiles | Self::ProgramFiles32 => Kind::Install,
            Self::Local | Self::Roaming
                if parts.last().is_some_and(|p| {
                    [".ini", ".cfg", ".json", ".log"]
                        .iter()
                        .any(|e| p.ends_with(e))
                }) =>
            {
                Kind::Config
            }
            _ => Kind::Data,
        }
    }
    fn accepts(self, parts: &[String]) -> bool {
        if parts.is_empty() || parts.len() > 2 || !parts.iter().all(|v| component(v)) {
            return false;
        }
        let first = &parts[0];
        match self {
            Self::Cache => {
                parts.len() == 1
                    && first.split('#').count() >= 3
                    && crate::valid_name(first.split('#').next().unwrap_or_default())
            }
            Self::Persist | Self::GlobalPersist => {
                parts.len() == 1 && crate::valid_name(first) && !first.eq_ignore_ascii_case("scoop")
            }
            Self::Packages => {
                parts.len() == 1
                    && first.contains('_')
                    && !first.to_ascii_lowercase().starts_with("microsoft.windows.")
            }
            Self::Desktop => {
                parts.len() == 1 && first.strip_suffix(".lnk").is_some_and(product_name)
            }
            _ => parts.iter().all(|p| product_name(p)),
        }
    }
}

#[derive(Default)]
pub(super) struct Roots {
    pub(super) locations: HashMap<Root, PathBuf>,
    pub(super) user: Option<PathBuf>,
    pub(super) machine: Option<PathBuf>,
    pub(super) admin: bool,
}

impl Roots {
    pub(super) fn load(catalog: &Catalog) -> Self {
        let env = &catalog.environment;
        let mut this = Self {
            admin: env.admin,
            ..Default::default()
        };
        for (area, dir) in [
            (Root::Persist, env.root.join("persist")),
            (Root::GlobalPersist, env.global.join("persist")),
            (Root::Cache, env.cache.clone()),
        ] {
            if dir.is_absolute() {
                this.locations.insert(area, dir);
            }
        }
        #[cfg(windows)]
        {
            use crate::paths::env_path;
            if let Some(local) = dirs::data_local_dir() {
                this.user = Some(local.join("Scoop Pilot Recovery"));
                this.locations
                    .insert(Root::Programs, local.join("Programs"));
                this.locations
                    .insert(Root::Packages, local.join("Packages"));
                this.locations.insert(Root::Local, local);
            }
            if let Some(dir) = dirs::data_dir() {
                this.locations.insert(
                    Root::Start,
                    dir.join("Microsoft/Windows/Start Menu/Programs"),
                );
                this.locations.insert(Root::Roaming, dir);
            }
            if let Some(dir) = dirs::home_dir() {
                this.locations
                    .insert(Root::Low, dir.join("AppData/LocalLow"));
            }
            if let Some(dir) = env_path("ProgramFiles") {
                this.machine = Some(dir.join("Scoop Pilot Recovery"));
                this.locations.insert(Root::ProgramFiles, dir);
            }
            if let Some(dir) = env_path("ProgramData") {
                this.locations.insert(
                    Root::CommonStart,
                    dir.join("Microsoft/Windows/Start Menu/Programs"),
                );
                this.locations.insert(Root::Shared, dir);
            }
            if let Some(path) = env_path("ProgramFiles(x86)") {
                this.locations.insert(Root::ProgramFiles32, path);
            }
            if let Some(path) = dirs::desktop_dir() {
                this.locations.insert(Root::Desktop, path);
            }
        }
        this
    }
    pub(super) fn path(&self, area: Root, parts: &[String]) -> io::Result<PathBuf> {
        if !area.accepts(parts) {
            return Err(invalid());
        }
        let base = self.locations.get(&area).ok_or_else(invalid)?;
        if !base.is_absolute() || base.parent().is_none() {
            return Err(invalid());
        }
        let path = parts.iter().fold(base.clone(), |p, s| p.join(s));
        // A config override must not allow a parent of another managed root
        // or the recovery store itself to be selected as a cleanup target.
        for dir in self
            .locations
            .values()
            .chain(self.user.iter())
            .chain(self.machine.iter())
        {
            if same_or_under(dir, &path) {
                return Err(invalid());
            }
        }
        Ok(path)
    }
    pub(super) fn vault(&self, machine: bool) -> io::Result<&Path> {
        if machine {
            self.machine.as_deref()
        } else {
            self.user.as_deref()
        }
        .ok_or_else(invalid)
    }
}

fn same_or_under(dir: &Path, base: &Path) -> bool {
    let norm = |path: &Path| path.to_string_lossy().replace('\\', "/").to_lowercase();
    Path::new(&norm(dir)).starts_with(norm(base))
}

fn ordinary(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Also reject junctions, mount points and cloud placeholders.
        if meta.file_attributes() & 0x400 != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink() && (meta.is_file() || meta.is_dir())
}

pub(super) fn check_chain(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path
            .components()
            .any(|p| matches!(p, std::path::Component::ParentDir))
    {
        return Err(invalid());
    }
    for p in path.ancestors().collect::<Vec<_>>().into_iter().rev() {
        let meta = fs::symlink_metadata(p)?;
        if !ordinary(&meta) || (!meta.is_dir() && p != path) {
            return Err(invalid());
        }
    }
    Ok(())
}

pub(super) fn ensure_empty(path: &Path) -> io::Result<()> {
    check_chain(path.parent().ok_or_else(invalid)?)?;
    match fs::symlink_metadata(path) {
        Ok(_) => Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            "Destination exists",
        )),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

/// Read metadata only, with bounded traversal. Never descend into a link.
/// Include descendant names and sizes, so replacing a child also invalidates
/// the parent even if its own last-write time did not change.
pub(super) fn stamp(path: &Path) -> io::Result<Stamp> {
    check_chain(path)?;
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    let mut entries = 0;
    let mut todo = vec![(path.to_owned(), 0)];
    const MAX_ENTRIES: usize = 100_000;
    while let Some((p, depth)) = todo.pop() {
        let meta = fs::symlink_metadata(&p)?;
        if !ordinary(&meta) || depth > 48 {
            return Err(invalid());
        }
        entries += 1;
        let part = p.strip_prefix(path).map_err(|_| invalid())?;
        hash.update(part.as_os_str().as_encoded_bytes());
        hash.update([0, meta.is_dir() as u8]);
        for time in [meta.created(), meta.modified()] {
            let nanos = time
                .ok()
                .and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_nanos());
            hash.update(nanos.to_le_bytes());
        }
        if meta.is_file() {
            bytes = bytes.saturating_add(meta.len());
            hash.update(meta.len().to_le_bytes());
        } else {
            let mut children = Vec::new();
            for child in fs::read_dir(&p)? {
                if entries + todo.len() + children.len() >= MAX_ENTRIES {
                    return Err(io::Error::other("Folder exceeds inspection limit"));
                }
                children.push(child?.path());
            }
            children.sort();
            todo.extend(children.into_iter().map(|p| (p, depth + 1)));
        }
    }
    Ok(Stamp {
        bytes,
        entries: entries as u64,
        signature: format!("{:x}", hash.finalize()),
    })
}
