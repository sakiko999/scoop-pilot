use super::*;
use crate::{Action, Environment};
use std::fs;

struct Fixture {
    _temp: tempfile::TempDir,
    catalog: Catalog,
    roots: Roots,
    data: PathBuf,
    app: Subject,
}
impl Fixture {
    fn new() -> Self {
        let temp = tempfile::tempdir().unwrap();
        let dir = dunce::canonicalize(temp.path()).unwrap();
        let root = dir.join("Scoop sandbox");
        fs::create_dir(&root).unwrap();
        let catalog = Catalog {
            environment: Environment::at(&root),
            packages: vec![],
            buckets: vec![],
            cache: vec![],
            warnings: vec![],
            scanned_at: 0,
            elapsed_ms: 0,
        };
        let data = dir.join("User Data");
        fs::create_dir(&data).unwrap();
        let roots = Roots {
            user: Some(dir.join("Vault")),
            machine: Some(dir.join("Machine vault")),
            admin: false,
            locations: [
                (Root::Roaming, data.clone()),
                (Root::Persist, root.join("persist")),
                (Root::Cache, root.join("cache")),
                (Root::ProgramFiles, dir.join("Apps")),
            ]
            .into(),
        };
        Self {
            _temp: temp,
            catalog,
            roots,
            data,
            app: Subject::named("Pilot笔记771").unwrap(),
        }
    }
    fn folder(&self) -> PathBuf {
        self.data.join(&self.app.name)
    }
    fn populate(&self) {
        let path = self.folder();
        fs::create_dir_all(path.join("layer")).unwrap();
        fs::write(path.join("layer/file.dat"), [0, 1, 2, 3]).unwrap();
        fs::write(self.data.join(format!("{}.ini", self.app.name)), b"conf").unwrap();
        fs::create_dir(self.data.join(format!("{} beta", self.app.name))).unwrap();
    }
    fn scan(&self) -> Report {
        scan_in(&self.app, &self.catalog, &self.roots)
    }
    fn history(&self) -> Report {
        vault::history(&self.roots)
    }
    fn change(&self, change: Change, items: &[Finding]) -> Outcome {
        vault::apply(&self.roots, change, items)
    }
}

#[test]
fn manual_scan_never_takes_a_path_glob_device_or_shared_tree() {
    for name in [
        "",
        "..",
        r"..\work",
        "/home",
        "a?b",
        r"C:\Users",
        "*.ini",
        "CON",
        "prn.txt",
        "data",
        "数据",
        "用户",
        "XY",
        "WindowsApps",
        "Windows",
        "reg:foo",
        "Local",
        ".config",
        "Git",
        "Program Files",
        "System32",
        "npm",
        "Microsoft",
        "Common Files",
        "scoop-pilot",
        "node_modules",
        "123456",
        "Foo.",
    ] {
        assert!(Subject::named(name).is_err(), "allowed {name}");
    }
    assert!(Subject::named("Pilot Studio").is_ok());
    assert!(Subject::named("笔记").is_ok());
    let env = Fixture::new();
    assert!(env.roots.path(Root::Roaming, &["Cache".into()]).is_err());
    assert!(env.roots.path(Root::Persist, &["scoop".into()]).is_err());
    assert!(
        env.roots
            .path(Root::Cache, &["anything.exe".into()])
            .is_err()
    );
    assert!(
        env.roots
            .path(Root::Roaming, &["MyApp".into(), "..".into()])
            .is_err()
    );
}

#[test]
fn exact_scan_is_read_only_quarantine_restore_and_final_purge_are_distinct() {
    let f = Fixture::new();
    f.populate();
    let report = f.scan();
    assert_eq!(report.items.len(), 2, "{:?}", report.issues);
    assert!(f.folder().is_dir());
    assert!(f.history().items.is_empty());
    let folder = report
        .items
        .iter()
        .find(|i| i.kind == Kind::Data)
        .unwrap()
        .clone();
    assert_eq!((folder.bytes, folder.entries), (4, 3));
    assert!(
        f.change(Change::Purge, std::slice::from_ref(&folder))
            .done
            .is_empty()
    );
    let result = f.change(Change::Quarantine, &[folder.clone(), folder]);
    assert!(result.errors.is_empty(), "{:?}", result.errors);
    assert_eq!(result.done.len(), 1);
    assert!(!f.folder().exists());
    assert!(f.data.join("Pilot笔记771 beta").exists() && f.data.join("Pilot笔记771.ini").exists());
    let history = f.history();
    assert_eq!(history.items.len(), 1);
    assert_eq!(history.items[0].path, f.folder().display().to_string());
    fs::create_dir(f.folder()).unwrap();
    fs::write(f.folder().join("new"), "latest").unwrap();
    assert_eq!(f.change(Change::Restore, &history.items).errors.len(), 1);
    assert_eq!(fs::read(f.folder().join("new")).unwrap(), b"latest");
    assert_eq!(f.history().items.len(), 1);
    fs::remove_dir_all(f.folder()).unwrap();
    let outcome = f.change(Change::Restore, &history.items);
    assert_eq!(outcome.done.len(), 1, "{:?}", outcome.errors);
    assert_eq!(
        fs::read(f.folder().join("layer/file.dat")).unwrap(),
        [0, 1, 2, 3]
    );
    assert!(f.history().items.is_empty());
    assert_eq!(f.change(Change::Quarantine, &f.scan().items).done.len(), 2);
    let receipt = f.history();
    assert_eq!(f.change(Change::Purge, &receipt.items).done.len(), 2);
    assert!(f.history().items.is_empty());
    assert!(f.data.join("Pilot笔记771 beta").exists());
}

#[test]
fn changed_descendants_and_changed_receipts_are_rejected_individually() {
    let mut f = Fixture::new();
    f.populate();
    let report = f.scan();
    fs::write(f.folder().join("layer/file.dat"), b"a larger document").unwrap();
    let outcome = f.change(Change::Quarantine, &report.items);
    assert_eq!((outcome.done.len(), outcome.errors.len()), (1, 1));
    assert!(f.folder().is_dir());
    let saved = f.history();
    let slot = f
        .roots
        .user
        .as_ref()
        .unwrap()
        .join(saved.items[0].slot.as_ref().unwrap());
    fs::write(slot.join("payload"), b"changed after quarantine").unwrap();
    assert_eq!(f.change(Change::Restore, &saved.items).errors.len(), 1);
    let receipt = slot.join("entry.json");
    let mut v: serde_json::Value = crate::read_json(&receipt).unwrap();
    v["original"] = "outside".into();
    fs::write(&receipt, serde_json::to_vec(&v).unwrap()).unwrap();
    assert_eq!(f.change(Change::Purge, &saved.items).errors.len(), 1);
    assert_eq!(f.history().skipped, 1);
    let prior = f.scan();
    f.roots
        .locations
        .insert(Root::Roaming, f.data.join("alternate"));
    assert_eq!(f.change(Change::Quarantine, &prior.items).errors.len(), 1);
    assert!(f.folder().exists());
}

#[test]
fn links_at_any_depth_do_not_escape_a_candidate() {
    let f = Fixture::new();
    fs::create_dir(f.folder()).unwrap();
    let outside = f.data.join("another app");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("keep"), b"keep").unwrap();
    let link = f.folder().join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&outside, &link).unwrap();
    #[cfg(windows)]
    {
        // A directory junction does not require developer mode or elevation.
        let status = std::process::Command::new("cmd.exe")
            .args(["/d", "/c", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .status()
            .unwrap();
        assert!(status.success());
    }
    let report = f.scan();
    assert!(report.items.is_empty());
    assert_eq!(report.skipped, 1, "{:?}", report.issues);
    assert_eq!(
        report.issues,
        [format!("{} · {}", f.folder().display(), invalid())]
    );
    assert_eq!(fs::read(outside.join("keep")).unwrap(), b"keep");
}

#[test]
fn scoop_persist_and_cache_are_bound_to_the_uninstalled_identity() {
    let mut f = Fixture::new();
    let root = &f.catalog.environment.root;
    fs::create_dir_all(root.join("persist/pilot-fixture")).unwrap();
    fs::create_dir_all(root.join("cache")).unwrap();
    for file in [
        "pilot-fixture#1#file.zip",
        "pilot-fixture-other#1#file.zip",
        "pilot-fixture#1#file.part",
    ] {
        fs::write(root.join("cache").join(file), "data").unwrap()
    }
    let pkg = crate::Package {
        id: "main/pilot-fixture".into(),
        name: "pilot-fixture".into(),
        ..Default::default()
    };
    let req = Action::Uninstall { id: pkg.id.clone() }.on(ManagerId::Scoop);
    f.catalog.packages.push(pkg);
    f.catalog.cache = crate::cache::scan(&root.join("cache"));
    f.app = Subject::capture(&req, &f.catalog, None).unwrap();
    let report = f.scan();
    assert_eq!(report.items.len(), 2);
    assert_eq!(report.items[0].kind, Kind::Persist);
    assert_eq!(report.items[1].kind, Kind::Cache);
    assert!(report.items.iter().all(|i| i.evidence == Evidence::Package));
    let persisted = root.join("persist/pilot-fixture");
    let cached = root.join("cache/pilot-fixture#1#file.zip");
    let outcome = f.change(Change::Quarantine, &report.items);
    assert_eq!(outcome.done.len(), 2, "{:?}", outcome.errors);
    assert!(!persisted.exists() && !cached.exists());
    assert!(root.join("cache/pilot-fixture-other#1#file.zip").exists());
    assert!(!f.roots.user.as_ref().unwrap().exists());
    let saved = f.history();
    assert_eq!(saved.items.len(), 2);
    assert_eq!(f.change(Change::Restore, &saved.items).done.len(), 2);
    assert!(persisted.exists());
    assert_eq!(fs::read(cached).unwrap(), b"data");
    assert!(f.history().items.is_empty());
}

#[cfg(windows)]
#[test]
fn windows_registry_roundtrip_preserves_raw_values_children_and_sibling_keys() {
    use winreg::{RegKey, enums::*};
    struct TestKey(RegKey, String);
    impl Drop for TestKey {
        fn drop(&mut self) {
            let _ = self.0.delete_subkey_all(&self.1);
        }
    }
    let mut f = Fixture::new();
    let token = format!(
        "ScoopPilotCleanupFixture{}{}",
        std::process::id(),
        crate::now()
    );
    let software = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Software", KEY_READ | KEY_WRITE)
        .unwrap();
    let (test, status) = software.create_subkey(&token).unwrap();
    assert_eq!(status, REG_CREATED_NEW_KEY);
    let _guard = TestKey(software, token.clone());
    let app = "Pilot Test Notebook";
    let (item, _) = test.create_subkey(app).unwrap();
    item.set_value("", &"试用").unwrap();
    item.set_value("Number", &42u32).unwrap();
    let (child, _) = item.create_subkey("Preferences").unwrap();
    child.set_value("Theme", &"Light").unwrap();
    test.set_value("other", &"sibling").unwrap();
    drop(child);
    drop(item);
    f.app.name = app.into();
    f.app.vendor = Some(token.clone());
    let report = f.scan();
    let item = report
        .items
        .iter()
        .find(|item| item.path.ends_with(&format!(r"{token}\{app}")))
        .unwrap()
        .clone();
    assert_eq!(item.kind, Kind::Registry);
    let outcome = f.change(Change::Quarantine, std::slice::from_ref(&item));
    assert_eq!(outcome.done.len(), 1, "{:?}", outcome.errors);
    assert!(test.open_subkey(app).is_err());
    assert_eq!(test.get_value::<String, _>("other").unwrap(), "sibling");
    let outcome = f.change(Change::Restore, &f.history().items);
    assert_eq!(outcome.done.len(), 1, "{:?}", outcome.errors);
    let key = test.open_subkey(app).unwrap();
    assert_eq!(key.get_value::<String, _>("").unwrap(), "试用");
    assert_eq!(key.get_value::<u32, _>("Number").unwrap(), 42);
    assert_eq!(
        key.open_subkey("Preferences")
            .unwrap()
            .get_value::<String, _>("Theme")
            .unwrap(),
        "Light"
    );
    drop(key);
    test.open_subkey_with_flags(app, KEY_SET_VALUE)
        .unwrap()
        .set_value("Number", &99u32)
        .unwrap();
    assert_eq!(f.change(Change::Quarantine, &[item]).errors.len(), 1);
}

#[cfg(windows)]
#[test]
fn broken_uninstaller_rescan_is_bound_to_the_original_product_registration() {
    use winreg::{RegKey, enums::*};
    struct Registered(RegKey, String);
    impl Drop for Registered {
        fn drop(&mut self) {
            let _ = self.0.delete_subkey_all(&self.1);
        }
    }
    let f = Fixture::new();
    let name = format!("ScoopPilotOrphan{}{}", std::process::id(), crate::now());
    let parent = RegKey::predef(HKEY_CURRENT_USER)
        .create_subkey(UNINSTALL)
        .unwrap()
        .0;
    let (k, created) = parent.create_subkey(&name).unwrap();
    assert_eq!(created, REG_CREATED_NEW_KEY);
    let _guard = Registered(parent, name.clone());
    k.set_value("DisplayName", &name).unwrap();
    k.set_value("DisplayVersion", &"1.0").unwrap();
    k.set_value(
        "UninstallString",
        &format!("\"{}\" /remove", f.data.join("unins001.exe").display()),
    )
    .unwrap();
    let find = || {
        crate::managers::windows::installed()
            .unwrap()
            .into_iter()
            .find(|p| p.name == name)
    };
    let p = find().expect("HKCU program missing");
    assert!(!p.program.as_ref().unwrap().removable);
    let before = Subject::broken(&p).unwrap();
    let report = scan_in(&before, &f.catalog, &f.roots);
    assert_eq!(report.items.len(), 1);
    assert_eq!(report.items[0].kind, Kind::Registration);
    k.set_value("DisplayVersion", &"2.0").unwrap();
    let next = find().unwrap();
    assert_ne!(p.id, next.id);
    assert!(f.change(Change::Quarantine, &report.items).done.is_empty());
    let missing = Subject::broken(&next).unwrap();
    drop(k);
    let report = scan_in(&missing, &f.catalog, &f.roots);
    let outcome = f.change(Change::Quarantine, &report.items);
    assert_eq!(outcome.done.len(), 1, "{:?}", outcome.errors);
    assert!(find().is_none());
    let outcome = f.change(Change::Restore, &f.history().items);
    assert_eq!(outcome.done.len(), 1, "{:?}", outcome.errors);
    assert_eq!(find().unwrap().id, next.id);
}

#[test]
fn installation_evidence_requires_a_known_root_and_matching_product() {
    let mut f = Fixture::new();
    let apps = &f.roots.locations[&Root::ProgramFiles];
    let path = apps.join("PilotNotes");
    fs::create_dir_all(&path).unwrap();
    f.app.name = "Pilot Notes (x64)".into();
    assert!(f.scan().items.is_empty());
    f.app.location = Some(path.clone());
    let scan = f.scan();
    assert_eq!(scan.items.len(), 1, "{:?}", scan.issues);
    let candidate = &scan.items[0];
    assert!(candidate.needs_admin);
    assert_eq!(candidate.evidence, Evidence::Location);
    assert_eq!(candidate.kind, Kind::Install);
    assert!(candidate.contains_installation(&Record {
        location: Some(path.join("Tools")),
        ..Default::default()
    }));
    assert!(!candidate.contains_installation(&Record {
        location: Some(apps.join("PilotNotes Beta")),
        ..Default::default()
    }));
    assert!(f.change(Change::Quarantine, &scan.items).done.is_empty());
    assert!(path.exists());
    f.app.name = "Other Studio".into();
    assert!(f.scan().items.is_empty());
    f.app.name = "Pilot Notes".into();
    let outside = f.data.parent().unwrap().join("PilotNotes");
    fs::create_dir(&outside).unwrap();
    f.app.location = Some(outside);
    assert!(f.scan().items.is_empty());
}

#[test]
fn data_roots_cannot_select_arbitrary_files_or_fake_shortcuts() {
    let mut f = Fixture::new();
    fs::write(f.folder(), b"not an app directory").unwrap();
    let root = f.data.parent().unwrap().join("Desktop");
    fs::create_dir_all(root.join(format!("{}.lnk", f.app.name))).unwrap();
    f.roots.locations.insert(Root::Desktop, root);
    let report = f.scan();
    assert!(report.items.is_empty());
    assert_eq!(report.skipped, 2, "{:?}", report.issues);
}

#[test]
fn package_recovery_slots_are_bound_to_the_respective_package_root() {
    let f = Fixture::new();
    f.populate();
    let item = f.scan().items.remove(0);
    assert_eq!(f.change(Change::Quarantine, &[item]).done.len(), 1);
    let history = f.history();
    let name = history.items[0].slot.as_ref().unwrap();
    let user = f.roots.user.as_ref().unwrap();
    let injected = f.roots.locations[&Root::Persist].join(".scoop-pilot-recovery");
    fs::create_dir_all(&injected).unwrap();
    fs::rename(user.join(name), injected.join(name)).unwrap();
    let next = f.history();
    assert!(next.items.is_empty());
    assert_eq!(next.skipped, 1);
    assert!(f.change(Change::Restore, &history.items).done.is_empty());
    assert!(injected.join(name).join("payload").exists());
}
