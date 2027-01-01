//! Windows is an installed-only provider. No registry command or path is
//! accepted from a request. Re-read the exact registration before executing it.
use super::{Index, Inventory, PackageManager, ReadScope};
use crate::{Action, Catalog, Environment, Request, Settings, mdm::Event};
use std::{path::PathBuf, sync::atomic::AtomicBool};

#[cfg(windows)]
mod system;

pub(super) struct InstalledApps;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowsProgram {
    pub publisher: String,
    pub estimated_bytes: u64,
    pub install_date: Option<time::Date>,
    pub removable: bool,
    pub broken: bool,
    pub(crate) origin: Origin,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Origin {
    Desktop { scope: Hive, subkey: String },
    Store { family: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub(crate) enum Hive {
    User,
    Machine64,
    Machine32,
}

impl Hive {
    pub(crate) const ALL: [Self; 3] = [Self::User, Self::Machine64, Self::Machine32];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::User => "HKCU",
            Self::Machine64 => "HKLM (64)",
            Self::Machine32 => "HKLM (32)",
        }
    }
}

fn registration_date(value: &str) -> Option<time::Date> {
    if value.len() != 8 || !value.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let year = value[..4].parse().ok()?;
    let month = time::Month::try_from(value[4..6].parse::<u8>().ok()?).ok()?;
    let day = value[6..].parse().ok()?;
    time::Date::from_calendar_date(year, month, day)
        .ok()
        .filter(|d| d.year() >= 1970)
}
#[cfg(any(test, windows))]
fn package_date(ticks: i64) -> Option<time::Date> {
    // WinRT UniversalTime uses 100 ns units from 1601-01-01 UTC.
    let seconds = ticks / 10_000_000 - 11_644_473_600;
    let instant = time::OffsetDateTime::from_unix_timestamp(seconds).ok()?;
    (seconds > 0).then(|| {
        instant
            .to_offset(time::UtcOffset::current_local_offset().unwrap_or(time::UtcOffset::UTC))
            .date()
    })
}

impl WindowsProgram {
    /// Metadata only, without a real Windows installation or launch target.
    pub fn example(name: &str, broken: bool) -> Self {
        Self {
            publisher: "Willow Studio".into(),
            estimated_bytes: 36 * 1024 * 1024,
            install_date: registration_date("20260915"),
            broken,
            removable: !broken,
            origin: Origin::Desktop {
                scope: Hive::User,
                subkey: name.into(),
            },
        }
    }
    pub fn identifier(&self) -> &str {
        match &self.origin {
            Origin::Desktop { subkey, .. } => subkey,
            Origin::Store { family } => family,
        }
    }
    pub fn registry_path(&self) -> Option<String> {
        let Origin::Desktop { scope, subkey } = &self.origin else {
            return None;
        };
        let hive = match scope {
            Hive::User => r"HKEY_CURRENT_USER\Software",
            Hive::Machine64 => r"HKEY_LOCAL_MACHINE\Software",
            Hive::Machine32 => r"HKEY_LOCAL_MACHINE\Software\WOW6432Node",
        };
        let (_, key) = UNINSTALL.split_once('\\')?;
        Some(format!(r"{hive}\{key}\{subkey}"))
    }

    pub fn source(&self) -> &'static str {
        match &self.origin {
            Origin::Desktop { scope, .. } => scope.label(),
            Origin::Store { .. } => "Microsoft Store",
        }
    }
}

pub(crate) const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";

pub(crate) fn installed() -> Result<Vec<crate::Record>, String> {
    #[cfg(windows)]
    return system::inventory();
    #[cfg(not(windows))]
    Err("Windows application inventory requires Windows".into())
}

impl PackageManager for InstalledApps {
    fn installed_only(&self) -> bool {
        true
    }

    fn detect(&self, _: &Environment) -> Option<PathBuf> {
        #[cfg(windows)]
        return system::installer();
        #[cfg(not(windows))]
        None
    }

    fn inventory(&self, _: &ReadScope, _: bool) -> Result<Inventory, String> {
        Ok(Inventory {
            packages: installed()?,
            checked_at: crate::now(),
            ..Default::default()
        })
    }

    fn search(&self, _: &ReadScope, _: &str) -> Result<Inventory, String> {
        Err("Windows lists local apps only".into())
    }

    fn details(&self, _: &ReadScope, id: &str) -> Result<String, String> {
        let record = installed()?
            .into_iter()
            .find(|r| r.id == id)
            .ok_or("App changed. Refresh Windows apps.")?;
        let program = record.program.ok_or("Missing registration")?;
        let source = program
            .registry_path()
            .unwrap_or_else(|| program.identifier().to_owned());
        Ok([
            record.name,
            record.version,
            program.publisher,
            program
                .install_date
                .map(|d| d.to_string())
                .unwrap_or_default(),
            record
                .location
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            source,
        ]
        .into_iter()
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("\n"))
    }

    fn authorize(&self, req: &Request, _: &Catalog, index: &Index) -> Result<(), String> {
        if let Action::Uninstall { id } = &req.action
            && req.source.is_none()
            && index.ready
            && index
                .installed(id)
                .and_then(|r| r.program.as_ref())
                .is_some_and(|app| app.removable)
        {
            index.authorize(req)
        } else {
            Err("Use Windows Settings to remove this application.".into())
        }
    }

    fn execute(
        &self,
        req: &Request,
        _: &Catalog,
        _: &Settings,
        stop: &AtomicBool,
        emit: &mut dyn FnMut(Event),
    ) -> Result<(), String> {
        #[cfg(windows)]
        if let Action::Uninstall { id } = &req.action {
            return system::uninstall(id, stop, emit);
        }
        let _ = (req, stop, emit);
        Err("Unsupported Windows action".into())
    }
}

#[cfg(any(test, windows))]
fn product_code(text: &str) -> bool {
    text.len() == 38
        && text.bytes().enumerate().all(|(i, b)| match i {
            0 => b == b'{',
            37 => b == b'}',
            9 | 14 | 19 | 24 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
}

/// Allow vendor removal programs and recognised setup switches. General
/// command interpreters and other launchers are left to Windows Settings.
#[cfg(any(test, windows))]
fn uninstaller_name(file: &str, args: &[String]) -> bool {
    let lower = file.to_ascii_lowercase();
    let Some(stem) = lower.strip_suffix(".exe") else {
        return false;
    };
    stem.starts_with("unins")
        || stem.starts_with("unwise")
        || stem.contains("uninstall")
        || matches!(stem, "setup" | "update" | "installer")
            && args.iter().any(|arg| {
                matches!(
                    arg.to_ascii_lowercase().as_str(),
                    "--uninstall" | "/uninstall" | "-uninstall" | "/remove" | "/uninst" | "/u"
                )
            })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn windows_dates_require_real_calendar_values() {
        assert_eq!(
            registration_date("20240229").unwrap().to_string(),
            "2024-02-29"
        );
        for s in [
            "",
            "2024/1/2",
            "20250229",
            "20241312",
            "bad dates",
            "12345678",
        ] {
            assert!(registration_date(s).is_none());
        }
        assert!(package_date(0).is_none());
        assert_eq!(package_date(133_486_272_000_000_000).unwrap().year(), 2024);
    }

    #[test]
    fn direct_launch_accepts_only_constrained_removers() {
        assert!(product_code("{AABBCCDD-1234-5678-90AB-1234567890AA}"));
        assert!(!product_code("{a} /q"));
        assert!(!product_code("{AABBCCDD-1234-5678-90AB-1234567890GG}"));
        assert!(uninstaller_name("Unins000.exe", &[]));
        assert!(uninstaller_name("Setup.exe", &["--uninstall".into()]));
        for file in [
            "cmd.exe",
            "powershell.exe",
            "rundll32.exe",
            "uninst.bat",
            "uninstall.exe.cmd",
            "reg.exe",
        ] {
            assert!(!uninstaller_name(file, &["--uninstall".into()]));
        }
        assert!(!uninstaller_name("Update.exe", &[]));
    }
}
