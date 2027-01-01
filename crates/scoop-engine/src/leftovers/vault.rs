//! Keep a recoverable copy until the user explicitly chooses permanent
//! deletion. Each slot is independent, so a locked item doesn't discard
//! successful backups from the same batch.
use super::{
    Address, Change, Evidence, Finding, Outcome, Report, Root, Roots, Stamp, Subject, changed,
    files, invalid,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    app: String,
    original: String,
    address: Address,
    stamp: Stamp,
    when: u64,
}
const INFO: &str = "entry.json";
const PAYLOAD: &str = "payload";

fn write_new(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)?;
    file.write_all(bytes)?;
    file.sync_all()
}

fn read_file(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    files::check_chain(path)?;
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(invalid());
    }
    Ok(bytes)
}

// Scoop roots are often on a different drive from AppData. Keep those
// backups on their original volume. A receipt under a custom package root
// can only refer to that root, never to protected files or the registry.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Store {
    User,
    Machine,
    Scoop(Root),
}
impl Store {
    const ALL: [Self; 5] = [
        Self::User,
        Self::Machine,
        Self::Scoop(Root::Persist),
        Self::Scoop(Root::GlobalPersist),
        Self::Scoop(Root::Cache),
    ];
    fn for_address(address: &Address) -> Self {
        match address {
            Address::Files(area @ (Root::Persist | Root::GlobalPersist | Root::Cache), _) => {
                Self::Scoop(*area)
            }
            _ if address.machine() => Self::Machine,
            _ => Self::User,
        }
    }
    fn vault(self, roots: &Roots) -> io::Result<PathBuf> {
        match self {
            Self::User => roots.user.clone(),
            Self::Machine => roots.machine.clone(),
            Self::Scoop(area) => roots
                .locations
                .get(&area)
                .map(|p| p.join(".scoop-pilot-recovery")),
        }
        .ok_or_else(invalid)
    }
}

fn slot_path(roots: &Roots, id: &str, store: Store) -> io::Result<PathBuf> {
    let token = id.strip_prefix("sp-").ok_or_else(invalid)?;
    if !(6..=32).contains(&token.len()) || !token.bytes().all(|v| v.is_ascii_alphanumeric()) {
        return Err(invalid());
    }
    let path = store.vault(roots)?.join(id);
    files::check_chain(&path)?;
    Ok(path)
}

fn read(roots: &Roots, slot: &Path, store: Store) -> io::Result<Receipt> {
    let receipt: Receipt = serde_json::from_slice(&read_file(&slot.join(INFO), 64 * 1024)?)?;
    if Store::for_address(&receipt.address) != store
        || receipt.address.display(roots).as_ref() != Some(&receipt.original)
    {
        return Err(invalid());
    }
    files::check_chain(&slot.join(PAYLOAD))?;
    Ok(receipt)
}

fn list(roots: &Roots, store: Store, report: &mut Report) -> io::Result<()> {
    let vault = store.vault(roots)?;
    files::check_chain(&vault)?;
    for item in fs::read_dir(vault)? {
        let item = item?;
        let Some(name) = item
            .file_name()
            .to_str()
            .map(str::to_owned)
            .filter(|s| s.starts_with("sp-"))
        else {
            continue;
        };
        let receipt = slot_path(roots, &name, store).and_then(|dir| read(roots, &dir, store));
        match receipt {
            Ok(r) => report.items.push(Finding {
                app: r.app,
                path: r.original,
                kind: r.address.kind(),
                evidence: Evidence::Name,
                bytes: r.stamp.bytes,
                entries: r.stamp.entries,
                needs_admin: r.address.machine() && !roots.admin,
                archived_at: Some(r.when),
                subject: Arc::new(Subject::default()),
                address: r.address,
                stamp: r.stamp,
                slot: Some(name),
            }),
            Err(err) => report.problem(&item.path().display().to_string(), err),
        }
    }
    Ok(())
}

pub(super) fn history(roots: &Roots) -> Report {
    let mut report = Report::default();
    for store in Store::ALL {
        if let Ok(vault) = store.vault(roots)
            && let Err(e) = list(roots, store, &mut report)
        {
            report.problem(&vault.display().to_string(), e)
        }
    }
    report
        .items
        .sort_by_key(|i| std::cmp::Reverse(i.archived_at));
    report
}

/// No cross-volume copy-and-delete fallback. Refuse to overwrite a file an
/// application may have recreated, even between the check and the rename.
fn move_item(from: &Path, to: &Path) -> io::Result<()> {
    files::ensure_empty(to)?;
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let wide = |p: &Path| {
            p.as_os_str()
                .encode_wide()
                .chain(Some(0))
                .collect::<Vec<_>>()
        };
        // SAFETY: both UTF-16 buffers survive the call. No replace, defer,
        // copy-across-drives or reboot flags are set.
        if unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 0) } == 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
    #[cfg(not(windows))]
    fs::rename(from, to)
}

fn quarantine(roots: &Roots, item: &Finding) -> io::Result<()> {
    if item.slot.is_some() || item.address.display(roots).as_ref() != Some(&item.path) {
        return Err(changed());
    }
    let vault = Store::for_address(&item.address).vault(roots)?;
    if !vault.try_exists()? {
        files::check_chain(vault.parent().ok_or_else(invalid)?)?;
        fs::create_dir(&vault)?;
    }
    files::check_chain(&vault)?;
    let slot = tempfile::Builder::new()
        .prefix("sp-")
        .rand_bytes(16)
        .tempdir_in(vault)?;
    let receipt = Receipt {
        app: item.app.clone(),
        original: item.path.clone(),
        address: item.address.clone(),
        stamp: item.stamp.clone(),
        when: crate::now(),
    };
    write_new(&slot.path().join(INFO), &serde_json::to_vec(&receipt)?)?;
    let dest = slot.path().join(PAYLOAD);
    match &item.address {
        Address::Files(area, parts) => {
            let path = roots.path(*area, parts)?;
            if files::stamp(&path)? != item.stamp {
                return Err(changed());
            }
            // Never let a temp directory destructor own user data.
            let slot = slot.keep();
            if let Err(e) = move_item(&path, &dest) {
                let _ = fs::remove_file(slot.join(INFO));
                let _ = fs::remove_dir(slot);
                return Err(e);
            }
        }
        #[cfg(windows)]
        Address::Registry(scope, key) => {
            let (stamp, bytes) = super::registry::snapshot(*scope, key)?;
            if stamp != item.stamp {
                return Err(changed());
            }
            write_new(&dest, &bytes)?;
            if read_file(&dest, super::registry::LIMIT)? != bytes {
                return Err(changed());
            }
            let _ = slot.keep();
            super::registry::remove(*scope, key, &stamp)?;
        }
        #[cfg(not(windows))]
        Address::Registry(..) => return Err(invalid()),
    }
    Ok(())
}

fn recover(roots: &Roots, item: &Finding, restore: bool) -> io::Result<()> {
    let store = Store::for_address(&item.address);
    let slot = slot_path(roots, item.slot.as_deref().ok_or_else(invalid)?, store)?;
    let receipt = read(roots, &slot, store)?;
    if receipt.address != item.address
        || receipt.original != item.path
        || receipt.stamp != item.stamp
        || item.archived_at != Some(receipt.when)
    {
        return Err(changed());
    }
    let payload = slot.join(PAYLOAD);
    match &item.address {
        Address::Files(area, parts) => {
            if files::stamp(&payload)? != receipt.stamp {
                return Err(changed());
            }
            if restore {
                move_item(&payload, &roots.path(*area, parts)?)?
            } else if payload.is_dir() {
                fs::remove_dir_all(&payload)?
            } else {
                fs::remove_file(&payload)?
            }
        }
        #[cfg(windows)]
        Address::Registry(scope, key) => {
            let data = read_file(&payload, super::registry::LIMIT)?;
            if super::registry::signature(&data) != receipt.stamp.signature {
                return Err(changed());
            }
            if restore {
                super::registry::restore(*scope, key, &data, &receipt.stamp)?
            }
            fs::remove_file(&payload)?;
        }
        #[cfg(not(windows))]
        Address::Registry(..) => return Err(invalid()),
    }
    fs::remove_file(slot.join(INFO))?;
    fs::remove_dir(slot)
}

pub(super) fn apply(roots: &Roots, action: Change, items: &[Finding]) -> Outcome {
    let mut result = Outcome::default();
    let mut seen = HashSet::new();
    for item in items {
        let id = item.identifier();
        if !seen.insert(id.to_lowercase()) {
            continue;
        }
        let change = if item.address.machine() && !roots.admin {
            Err(io::ErrorKind::PermissionDenied.into())
        } else {
            match action {
                Change::Quarantine => quarantine(roots, item),
                Change::Restore => recover(roots, item, true),
                Change::Purge => recover(roots, item, false),
            }
        };
        match change {
            Ok(()) => result.done.push(id.to_owned()),
            Err(e) => result.errors.push(format!("{} · {e}", item.path)),
        }
    }
    result
}
