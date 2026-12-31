use scoop_engine::{Backend, Environment, Language, Mode, Scanner, Settings, Theme};
use std::{fs, path::Path};

fn put(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, content).unwrap();
}

#[test]
fn scope_and_origin_are_both_part_of_identity() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    for (origin, version) in [("main", "2.0"), ("extras", "9.0")] {
        put(
            root,
            &format!("buckets/{origin}/bucket/nested/tool.json"),
            &format!("{{\"version\":\"{version}\",\"url\":\"https://example.org/tool.zip\"}}"),
        );
    }
    put(
        root,
        "buckets/main/.git/config",
        "[remote \"origin\"]\n url = https://user:token@example.org/main.git?key=private\n",
    );
    put(
        root,
        "apps/tool/current/scoop-manifest.json",
        "\u{feff}{\"version\":\"1.0\"}",
    );
    put(
        root,
        "apps/tool/current/manifest.json",
        r#"{"version":"0.1"}"#,
    );
    put(
        root,
        "apps/tool/current/scoop-install.json",
        r#"{"bucket":"Main","hold":true,"architecture":"32bit"}"#,
    );
    put(
        root,
        "global/apps/tool/current/manifest.json",
        r#"{"version":"3.0"}"#,
    );
    put(
        root,
        "global/apps/tool/current/install.json",
        r#"{"bucket":"main"}"#,
    );
    let catalog = Scanner::default().scan(Environment::at(root));
    assert_eq!(catalog.packages.len(), 3);
    assert_eq!(catalog.buckets.iter().map(|b| b.count).sum::<usize>(), 2);
    assert_eq!(
        catalog.buckets[1].source.as_deref(),
        Some("https://example.org/main.git")
    );
    let local = catalog.package("main/tool").unwrap();
    assert_eq!(local.installed.as_ref().unwrap().version, "1.0");
    assert!(local.held() && local.updatable);
    assert_eq!(local.arch, "32bit");
    let global = catalog.package("main/tool@global").unwrap();
    assert!(!global.updatable && global.global());
    assert!(catalog.package("extras/tool").unwrap().installed.is_none());
    assert!(!serde_json::to_string(&catalog).unwrap().contains("token"));
}

#[test]
fn no_junction_stale_bucket_and_cache_invalidation() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "config.json", r#"{"NO_JUNCTION":true}"#);
    put(
        root,
        "apps/vanished/1.7/manifest.json",
        r#"{"version":"1.7"}"#,
    );
    put(
        root,
        "apps/vanished/1.7/install.json",
        r#"{"bucket":"unsubscribed"}"#,
    );
    put(
        root,
        "buckets/main/foo.json",
        r#"{"version":"1","architecture":{"arm64":{"url":"https://example.org/file"}}}"#,
    );
    put(root, "buckets/main/bad.json", "not json");
    let mut scanner = Scanner::default();
    let mut env = Environment::at(root);
    env.arch = "64bit".into();
    let a = scanner.scan(env.clone());
    let orphan = a.package("unsubscribed/vanished").unwrap();
    assert_eq!(orphan.latest, None);
    assert_eq!(orphan.installed.as_ref().unwrap().version, "1.7");
    assert!(!a.package("main/foo").unwrap().supported);
    assert_eq!(a.warnings.len(), 1);
    put(
        root,
        "buckets/main/foo.json",
        r#"{"version":"1.9","license":{"identifier":"MIT"},"depends":["dep1","dep2"]}"#,
    );
    let b = scanner.scan(env.clone());
    let changed = b.package("main/foo").unwrap();
    assert_eq!(changed.latest.as_deref(), Some("1.9"));
    assert_eq!(changed.license.as_deref(), Some("MIT"));
    assert_eq!(changed.depends.len(), 2);
    fs::remove_file(root.join("buckets/main/foo.json")).unwrap();
    assert!(scanner.scan(env).package("main/foo").is_none());
}

#[test]
fn legacy_preferences_and_network_validation() {
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "preferences.json",
        r#"{
        "language":"EnUs","theme":"Dark","opaque_window":true,"always_on_top":true,
        "reduce_motion":true,"show_detail_pane":false,"download_backend":"MdmOnly",
        "mdm_mode":"RunningAppIpc","mdm_connections":256,"scoop_root_override":null
    }"#,
    );
    let mut cfg = Settings::load(dir.path()).unwrap();
    assert_eq!(
        (cfg.language, cfg.theme, cfg.backend, cfg.mode),
        (Language::En, Theme::Dark, Backend::Mdm, Mode::Ipc)
    );
    assert!(cfg.opaque && cfg.pinned && cfg.reduce_motion && !cfg.inspector);
    assert_eq!(cfg.connections, 128);
    cfg.save(dir.path()).unwrap();
    assert_eq!(Settings::load(dir.path()).unwrap(), cfg);
    cfg.proxy = Some("https://me:secret@localhost".into());
    assert!(cfg.save(dir.path()).is_err());
    assert!(
        !fs::read_to_string(dir.path().join("preferences.json"))
            .unwrap()
            .contains("secret")
    );
}
#[test]
fn arm_emulation_and_arch_specific_manifests_use_scoop_architectures() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    put(root, "config.json", r#"{"default_architecture":"AArch64"}"#);
    put(
        root,
        "buckets/main/bucket/native.json",
        r#"{"version":"1","architecture":{"arm64":{"url":"https://example.org/arm64"}}}"#,
    );
    put(
        root,
        "buckets/main/bucket/portable.json",
        r#"{"version":"1","url":"https://example.org/text.txt"}"#,
    );
    put(
        root,
        "buckets/main/bucket/missing.json",
        r#"{"version":"1"}"#,
    );
    let catalog = Scanner::default().scan(Environment::at(root));
    assert_eq!(catalog.environment.arch, "arm64");
    assert_eq!(catalog.package("main/native").unwrap().arch, "arm64");
    assert!(["32bit", "64bit"].contains(&catalog.package("main/portable").unwrap().arch.as_str()));
    assert!(!catalog.package("main/missing").unwrap().supported);
}

#[test]
fn disabled_adapters_skip_scans_and_reject_direct_invocations() {
    use scoop_engine::{Action, Engine, ManagerId};
    let dir = tempfile::tempdir().unwrap();
    put(
        dir.path(),
        "buckets/main/bucket/native.json",
        r#"{"version":"1","url":"https://example.org/tool.zip"}"#,
    );
    let mut settings = Settings::default();
    assert!(settings.disabled_managers.is_empty());
    put(dir.path(), "apps/scoop/current/bin/scoop.ps1", "# fixture");
    settings.root = Some(dir.path().to_owned());
    settings.disabled_managers = ManagerId::ALL.iter().map(|id| id.id().into()).collect();
    settings.save(dir.path()).unwrap();
    let loaded = Settings::load(dir.path()).unwrap();
    assert_eq!(settings.disabled_managers, loaded.disabled_managers);
    let engine = Engine::new(dir.path().to_owned(), loaded, |_| {}).unwrap();
    assert!(engine.catalog().packages.is_empty());
    assert!(engine.catalog().buckets.is_empty());
    for manager in ManagerId::ALL {
        assert!(
            engine
                .inventory(manager, false)
                .unwrap_err()
                .contains("disabled")
        );
        assert!(
            engine
                .search(manager, "git", None)
                .unwrap_err()
                .contains("disabled")
        );
        assert!(
            engine
                .details(manager, "Git.Git", None)
                .unwrap_err()
                .contains("disabled")
        );
        assert!(
            engine
                .homepage(manager, "Git.Git", None)
                .unwrap_err()
                .contains("disabled")
        );
        assert!(
            engine
                .installed_path(manager, "Git.Git", None)
                .unwrap_err()
                .contains("disabled")
        );
        let change = Action::Install {
            id: "Git.Git".into(),
        }
        .on(manager);
        assert!(
            engine
                .enqueue(vec![change])
                .unwrap_err()
                .contains("disabled")
        );
    }
    for request in [
        Action::Sync.on(ManagerId::Scoop),
        Action::Sync.on(ManagerId::Winget),
        Action::InstallMdm.on(ManagerId::Winget),
    ] {
        assert!(
            engine
                .enqueue(vec![request])
                .unwrap_err()
                .contains("disabled")
        );
    }
    assert!(engine.tasks().is_empty());
}
