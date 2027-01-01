//! Native Windows inventory. Keep command lines private and short-lived.
use super::{Hive, Origin, UNINSTALL, WindowsProgram, product_code, uninstaller_name};
use crate::{Record, mdm::Event};
use ::windows::{
    ApplicationModel::PackageSignatureKind,
    Management::Deployment::{PackageManager, PackageTypes},
    Win32::System::WinRT::{RO_INIT_MULTITHREADED, RoInitialize, RoUninitialize},
    core::HSTRING,
};
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf, Prefix},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::LocalFree, System::SystemInformation::GetSystemDirectoryW,
    UI::Shell::CommandLineToArgvW,
};
use winreg::{RegKey, enums::*};

impl Hive {
    pub(crate) fn handle(self) -> RegKey {
        RegKey::predef(if self == Self::User {
            HKEY_CURRENT_USER
        } else {
            HKEY_LOCAL_MACHINE
        })
    }
    pub(crate) fn view(self) -> u32 {
        if self == Self::Machine32 {
            KEY_WOW64_32KEY
        } else {
            KEY_WOW64_64KEY
        }
    }
}

pub(super) fn installer() -> Option<PathBuf> {
    let mut path = [0u16; 512];
    // SAFETY: path is a writable buffer of exactly the supplied size.
    let n = unsafe { GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) } as usize;
    if n == 0 || n >= path.len() {
        return None;
    }
    let file = PathBuf::from(OsString::from_wide(&path[..n])).join("msiexec.exe");
    file.is_file().then_some(file)
}

struct Apartment;
impl Apartment {
    fn start() -> ::windows::core::Result<Self> {
        // SAFETY: this private guard is constructed and dropped on the same worker thread.
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: balance the successful initialization on this thread.
        unsafe { RoUninitialize() }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Removal {
    Desktop(PathBuf, Vec<String>),
    Msi(String),
    Store(String),
    Settings,
}

struct App {
    record: Record,
    removal: Removal,
}

fn clean(s: &str) -> String {
    s.chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(240)
        .collect::<String>()
        .trim()
        .to_owned()
}
fn value(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name)
        .ok()
        .filter(|v| v.len() <= 32767 && !v.contains('\0'))
        .unwrap_or_default()
}
fn number(key: &RegKey, name: &str) -> u32 {
    key.get_value(name).unwrap_or_default()
}

fn local_absolute(path: &Path) -> bool {
    path.is_absolute()
        && matches!(path.components().next(),Some(Component::Prefix(prefix)) if matches!(prefix.kind(),Prefix::Disk(_)))
        && path.components().skip(1).all(|c| match c {
            Component::RootDir => true,
            Component::Normal(part) => part
                .to_str()
                .is_some_and(|v| !v.contains([':', '*', '?', '"']) && !v.ends_with(['.', ' '])),
            _ => false,
        })
}

fn arguments(line: &str) -> Option<Vec<String>> {
    if line.is_empty() || line.contains(['\r', '\n', '\0']) || line.len() > 32767 {
        return None;
    }
    let mut count = 0;
    let buf: Vec<_> = line.trim().encode_utf16().chain(Some(0)).collect();
    // SAFETY: the input is a NUL-terminated UTF-16 string. On success Windows
    // owns one block containing count strings. Copy them before LocalFree.
    unsafe {
        let raw = CommandLineToArgvW(buf.as_ptr(), &mut count);
        if raw.is_null() {
            return None;
        }
        let args = (1..=128)
            .contains(&count)
            .then(|| {
                std::slice::from_raw_parts(raw, count as usize)
                    .iter()
                    .map(|&s| {
                        let mut len = 0;
                        while *s.add(len) != 0 {
                            len += 1;
                        }
                        String::from_utf16(std::slice::from_raw_parts(s, len)).ok()
                    })
                    .collect::<Option<Vec<_>>>()
            })
            .flatten();
        LocalFree(raw.cast());
        args
    }
}

fn trusted_launcher(file: &Path, scope: Hive, admin: bool) -> bool {
    // Do not allow a per-user registration to supply an elevated command.
    if admin && scope == Hive::User || !local_absolute(file) {
        return false;
    }
    let Ok(resolved) = dunce::canonicalize(file) else {
        return false;
    };
    if !resolved.as_os_str().eq_ignore_ascii_case(file.as_os_str()) || !resolved.is_file() {
        return false;
    }
    let in_directory = |root: &Path| {
        let Ok(root) = dunce::canonicalize(root) else {
            return false;
        };
        resolved
            .strip_prefix(root)
            .is_ok_and(|p| p.components().count() >= 2)
    };
    if ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(|n| crate::paths::env_path(n))
        .any(|p| in_directory(&p))
    {
        return true;
    }
    !admin
        && [dirs::data_local_dir(), dirs::data_dir()]
            .into_iter()
            .flatten()
            .any(|p| in_directory(&p))
}

fn resolve(key: &RegKey, scope: Hive, subkey: &str, raw: &str, admin: bool) -> (Removal, bool) {
    if number(key, "NoRemove") != 0 {
        return (Removal::Settings, false);
    }
    if number(key, "WindowsInstaller") == 1
        && product_code(subkey)
        && !(scope == Hive::User && admin)
    {
        return (Removal::Msi(subkey.to_owned()), false);
    }
    if let Some(args) = arguments(raw)
        && let [exe, tail @ ..] = args.as_slice()
    {
        let file = PathBuf::from(exe);
        if local_absolute(&file)
            && file
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| uninstaller_name(n, tail))
        {
            if matches!(file.try_exists(), Ok(false)) {
                return (Removal::Settings, true);
            }
            if trusted_launcher(&file, scope, admin) {
                return (Removal::Desktop(file, tail.to_vec()), false);
            }
        }
    }
    (Removal::Settings, false)
}

fn id(name: &str, fields: &[&str]) -> String {
    let mut digest = Sha256::new();
    for part in fields {
        digest.update(part.as_bytes());
        digest.update([0]);
    }
    format!("{name} [{:.24}]", format!("{:x}", digest.finalize()))
}

fn desktop(key: &RegKey, scope: Hive, subkey: String, admin: bool) -> Option<App> {
    let name = clean(&value(key, "DisplayName"));
    if name.is_empty()
        || number(key, "SystemComponent") != 0
        || !value(key, "ParentKeyName").is_empty()
        || matches!(
            value(key, "ReleaseType").to_ascii_lowercase().as_str(),
            "hotfix" | "security update" | "update" | "update rollup" | "service pack"
        )
    {
        return None;
    }
    let raw = value(key, "UninstallString");
    let (removal, broken) = resolve(key, scope, &subkey, &raw, admin);
    let version = clean(&value(key, "DisplayVersion"));
    let publisher = clean(&value(key, "Publisher"));
    let folder = value(key, "InstallLocation");
    let location = PathBuf::from(folder.trim().trim_matches('"'));
    let id = id(
        &name,
        &[
            scope.label(),
            &subkey,
            &name,
            &version,
            &raw,
            &folder,
            &publisher,
        ],
    );
    let date = value(key, "InstallDate");
    let program = WindowsProgram {
        publisher: publisher.clone(),
        removable: removal != Removal::Settings,
        broken,
        install_date: super::registration_date(&date),
        estimated_bytes: u64::from(number(key, "EstimatedSize")) * 1024,
        origin: Origin::Desktop { scope, subkey },
    };
    Some(App {
        record: Record {
            id,
            name,
            version,
            description: publisher,
            location: local_absolute(&location).then_some(location),
            program: Some(program),
            ..Default::default()
        },
        removal,
    })
}

fn desktops() -> Result<Vec<App>, String> {
    // SAFETY: the call has no parameters or preconditions.
    let admin = unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 };
    let mut apps = Vec::new();
    for hive in Hive::ALL {
        let key = match hive
            .handle()
            .open_subkey_with_flags(UNINSTALL, KEY_READ | hive.view())
        {
            Ok(key) => key,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{} {UNINSTALL}: {e}", hive.label())),
        };
        for subkey in key.enum_keys().flatten() {
            if let Ok(k) = key.open_subkey_with_flags(&subkey, KEY_READ | hive.view())
                && let Some(app) = desktop(&k, hive, subkey, admin)
            {
                apps.push(app)
            }
        }
    }
    Ok(apps)
}

fn packaged() -> ::windows::core::Result<Vec<App>> {
    let _apartment = Apartment::start()?;
    let pm = PackageManager::new()?;
    let apps =
        pm.FindPackagesByUserSecurityIdWithPackageTypes(&HSTRING::new(), PackageTypes::Main)?;
    Ok(apps
        .into_iter()
        .filter_map(|p| {
            // A missing flag cannot be taken as proof that an OS package is safe.
            if p.SignatureKind().ok()? != PackageSignatureKind::Store
                || p.IsFramework().ok()?
                || p.IsResourcePackage().ok()?
                || p.IsDevelopmentMode().ok()?
                || p.IsBundle().ok()?
                || p.IsOptional().ok()?
            {
                return None;
            }
            let info = p.Id().ok()?;
            let full = info.FullName().ok()?.to_string();
            let family = info.FamilyName().ok()?.to_string();
            let v = info.Version().ok()?;
            let version = format!("{}.{}.{}.{}", v.Major, v.Minor, v.Build, v.Revision);
            let mut name = clean(&p.DisplayName().unwrap_or_default().to_string());
            if name.is_empty() || name.starts_with("ms-resource:") {
                name = clean(&info.Name().ok()?.to_string())
            }
            let publisher = clean(&p.PublisherDisplayName().unwrap_or_default().to_string());
            let program = WindowsProgram {
                publisher: publisher.clone(),
                install_date: p
                    .InstalledDate()
                    .ok()
                    .and_then(|stamp| super::package_date(stamp.UniversalTime)),
                estimated_bytes: 0,
                removable: true,
                broken: false,
                origin: Origin::Store { family },
            };
            Some(App {
                record: Record {
                    id: id(&name, &[&full]),
                    name,
                    version,
                    description: publisher,
                    location: p
                        .InstalledPath()
                        .ok()
                        .map(|s| PathBuf::from(s.to_string()))
                        .filter(|p| local_absolute(p)),
                    program: Some(program),
                    ..Default::default()
                },
                removal: Removal::Store(full),
            })
        })
        .collect())
}

pub(super) fn inventory() -> Result<Vec<Record>, String> {
    let mut apps = desktops()?;
    if let Ok(store) = packaged() {
        apps.extend(store)
    }
    Ok(apps.into_iter().map(|a| a.record).collect())
}

fn remove_store(full: &str) -> ::windows::core::Result<()> {
    let _apartment = Apartment::start()?;
    let result = PackageManager::new()?
        .RemovePackageAsync(&HSTRING::from(full))?
        .join()?;
    result.ExtendedErrorCode()?.ok()
}

pub(super) fn uninstall(
    id: &str,
    stop: &AtomicBool,
    emit: &mut dyn FnMut(Event),
) -> Result<(), String> {
    let app = desktops()?
        .into_iter()
        .find(|a| a.record.id == id)
        .or_else(|| packaged().ok()?.into_iter().find(|a| a.record.id == id))
        .ok_or("Application registration changed. Refresh the list before uninstalling.")?;
    if stop.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let origin = app
        .record
        .program
        .as_ref()
        .ok_or("No Windows registration")?
        .origin
        .clone();
    emit(Event::Log(format!("Windows · {}", app.record.name)));
    let command = match app.removal {
        Removal::Settings => return Err("Open Windows Settings to uninstall this app.".into()),
        Removal::Store(full) => {
            remove_store(&full).map_err(|e| e.to_string())?;
            if packaged()
                .map_err(|e| e.to_string())?
                .iter()
                .any(|a| a.record.id == id)
            {
                return Err("Package is still registered for this account.".into());
            }
            return Ok(());
        }
        Removal::Msi(code) => {
            let mut command = Command::new(installer().ok_or("Windows Installer missing")?);
            command.args(["/x", &code, "/norestart"]);
            command
        }
        Removal::Desktop(exe, args) => {
            let mut command = Command::new(exe);
            command.args(args);
            command
        }
    };
    let status = crate::process::monitor(command, stop, None, |_, _| {}, || {})?;
    if !status.success() && status.code() != Some(3010) {
        return Err(format!("Windows uninstaller: {status}"));
    }
    // Some uninstallers return after starting their own helper process.
    let Origin::Desktop { scope, subkey } = origin else {
        return Err("Missing registration".into());
    };
    for _ in 0..20 {
        match scope
            .handle()
            .open_subkey_with_flags(format!(r"{UNINSTALL}\{subkey}"), KEY_READ | scope.view())
        {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(e) => return Err(e.to_string()),
            Ok(_) => {}
        }
        if stop.load(Ordering::Acquire) {
            return Err("Cancelled".into());
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Err("The registration remains. Check Windows Settings or review the leftovers.".into())
}
