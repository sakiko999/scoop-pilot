//! An actual registered application on the disposable Windows Actions machine.
//! The copied integration test executable serves as its own tiny uninstaller.
//! It can remove only its freshly minted, single leaf registration.
use super::{Action, Backend, Engine, ManagerId, Phase, Settings, until};
use std::{
    env, fs,
    path::{Path, PathBuf},
};
use winreg::{RegKey, enums::*};

const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const PREFIX: &str = "Pilot Desktop Fixture ";
const BIN: &str = "uninstall.exe";

struct Registration(RegKey, String);
impl Drop for Registration {
    fn drop(&mut self) {
        let _ = self.0.delete_subkey(&self.1);
    }
}

fn command(exe: &Path) -> String {
    format!(
        r#""{}" --ignored --exact desktop::native_uninstall"#,
        exe.display()
    )
}

#[test]
#[ignore = "requires the disposable Windows x64 GitHub-hosted runner"]
fn native_uninstall() {
    assert_eq!(env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    assert_eq!(
        env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    assert_eq!(env::var("RUNNER_OS").as_deref(), Ok("Windows"));
    assert_eq!(env::var("RUNNER_ARCH").as_deref(), Ok("X64"));
    let scratch = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap());
    assert!(scratch.is_absolute());
    let scoop = PathBuf::from(env::var_os("SCOOP").unwrap());
    assert!(scoop.parent().is_some_and(|base| {
        base.parent() == Some(scratch.as_path())
            && base
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pilot 试用-")
    }));

    let exe = dunce::canonicalize(env::current_exe().unwrap()).unwrap();
    // SAFETY: the Windows shell function is parameterless.
    let elevated = unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 };
    let (folder, hive) = if elevated {
        (
            PathBuf::from(env::var_os("ProgramFiles").unwrap()),
            HKEY_LOCAL_MACHINE,
        )
    } else {
        (dirs::data_local_dir().unwrap(), HKEY_CURRENT_USER)
    };
    let folder = dunce::canonicalize(folder).unwrap();
    let registry = RegKey::predef(hive)
        .open_subkey_with_flags(UNINSTALL, KEY_READ | KEY_WRITE | KEY_WOW64_64KEY)
        .unwrap();

    if exe.file_name().unwrap() == BIN {
        let app = exe.parent().unwrap();
        assert_eq!(app.parent(), Some(folder.as_path()));
        let name = app.file_name().unwrap().to_str().unwrap();
        let nonce = name.strip_prefix(PREFIX).unwrap();
        assert_eq!(nonce.len(), 16);
        assert!(nonce.bytes().all(|c| c.is_ascii_alphanumeric()));
        let registration = registry.open_subkey(name).unwrap();
        assert_eq!(
            registration.get_value::<String, _>("DisplayName").unwrap(),
            name
        );
        assert_eq!(
            registration
                .get_value::<String, _>("UninstallString")
                .unwrap(),
            command(&exe)
        );
        drop(registration);
        registry.delete_subkey(name).unwrap();
        fs::write(app.join("uninstalled.txt"), b"fixture ran").unwrap();
        return;
    }

    let dir = tempfile::Builder::new()
        .prefix(PREFIX)
        .rand_bytes(16)
        .tempdir_in(folder)
        .unwrap();
    let app = dir.path();
    let name = app.file_name().unwrap().to_str().unwrap().to_owned();
    let remover = app.join(BIN);
    fs::copy(exe, &remover).unwrap();
    let (k, created) = registry.create_subkey(&name).unwrap();
    assert_eq!(created, REG_CREATED_NEW_KEY);
    let cleanup = Registration(registry, name.clone());
    k.set_value("DisplayName", &name).unwrap();
    k.set_value("DisplayVersion", &"1.2.3").unwrap();
    k.set_value("EstimatedSize", &4096u32).unwrap();
    k.set_value("InstallDate", &"20260915").unwrap();
    k.set_value("Publisher", &"Scoop Pilot Integration")
        .unwrap();
    k.set_value("InstallLocation", &app.to_str().unwrap())
        .unwrap();
    k.set_value("UninstallString", &command(&remover)).unwrap();
    drop(k);
    let settings = Settings {
        root: Some(scoop),
        backend: Backend::Native,
        disabled_managers: ManagerId::ALL
            .into_iter()
            .filter(|id| *id != ManagerId::Windows)
            .map(|id| id.id().to_owned())
            .collect(),
        ..Settings::default()
    };
    let profile = tempfile::tempdir_in(&scratch).unwrap();
    let engine = Engine::new(profile.path().to_path_buf(), settings, |_| {}).unwrap();
    let app_record = engine
        .inventory(ManagerId::Windows, false)
        .unwrap()
        .packages
        .into_iter()
        .find(|p| p.name == name)
        .expect("Desktop record not detected");
    let details = app_record.program.unwrap();
    assert!(details.removable && !details.broken);
    assert_eq!(details.estimated_bytes, 4194304);
    assert_eq!(details.install_date.unwrap().to_string(), "2026-09-15");
    assert!(engine.scan_leftovers(&name).is_err());
    let job = engine
        .enqueue(vec![
            Action::Uninstall { id: app_record.id }.on(ManagerId::Windows),
        ])
        .unwrap()[0];
    until(|| !engine.busy());
    let tasks = engine.tasks();
    let result = tasks.iter().find(|t| t.id == job).unwrap();
    assert_eq!(result.phase, Phase::Succeeded, "{:?}", result.error);
    assert!(cleanup.0.open_subkey(&name).is_err());
    assert_eq!(
        fs::read(app.join("uninstalled.txt")).unwrap(),
        b"fixture ran"
    );
    let report = result
        .leftovers
        .as_ref()
        .expect("missing read-only inspection");
    assert!(
        report.items.iter().any(|i| Path::new(&i.path) == app),
        "{:?}",
        report.issues
    );
    assert!(
        engine
            .scan_uninstalled(job)
            .unwrap()
            .items
            .iter()
            .any(|i| Path::new(&i.path) == app)
    );
    println!(
        "Verified native inventory, direct EXE removal, exact registration disappearance and read-only leftover scan"
    );
}
