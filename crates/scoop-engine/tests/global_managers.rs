//! scripts/global-smoke.mjs creates private installation roots and serves
//! two versions of a tiny command from loopback registries. This test is a
//! separate process so it never mutates the environment of other Rust tests.
use scoop_engine::{Action, Engine, ManagerId, Phase, Request, Settings};
use std::{
    env, fs,
    path::Path,
    thread,
    time::{Duration, Instant},
};

const JS: &str = "@pilot-test/sample";
const CRATE: &str = "pilot-test-tool";
const TOOLS: [ManagerId; 4] = [
    ManagerId::Npm,
    ManagerId::Pnpm,
    ManagerId::Bun,
    ManagerId::Cargo,
];

fn package(manager: ManagerId) -> &'static str {
    if manager == ManagerId::Cargo {
        CRATE
    } else {
        JS
    }
}
fn wait_until_idle(engine: &Engine) {
    let deadline = Instant::now() + Duration::from_secs(180);
    while engine.busy() {
        assert!(Instant::now() < deadline, "CLI verification timeout");
        thread::sleep(Duration::from_millis(100));
    }
}

fn submit(engine: &Engine, requests: Vec<Request>) {
    let ids = engine.enqueue(requests).unwrap();
    wait_until_idle(engine);
    let tasks = engine.tasks();
    for id in ids {
        let t = tasks.iter().find(|job| job.id == id).unwrap();
        println!("{} {:?}: {:?}", t.request.target(), t.phase, t.logs);
        assert_eq!(t.phase, Phase::Succeeded, "{:?}", t.error);
    }
}

fn action(manager: ManagerId, key: &str, kind: &str, version: &str) -> Request {
    // Exercise the same serialized boundary as the desktop client.
    serde_json::from_value(serde_json::json!({
        "manager":manager,"instance":key,"kind":kind,"id":package(manager),"targetVersion":version
    }))
    .unwrap()
}

#[test]
#[ignore = "run via node scripts/global-smoke.mjs"]
fn real_global_managers() {
    let home = env::var("PILOT_TEST_GLOBALS").unwrap();
    let home = Path::new(&home);
    assert!(
        home.is_absolute()
            && home
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pilot-tools-")
    );
    // npm and pnpm may retain a Windows 8.3 component in %TEMP% while
    // Bun expands it. Check the real existing ancestor before writing.
    // The leaf (e.g. an empty node_modules) need not exist on first use.
    let canonical_home = home.canonicalize().unwrap();
    let isolated = |path: &Path| {
        path.is_absolute()
            && !path
                .components()
                .any(|part| matches!(part, std::path::Component::ParentDir))
            && path
                .ancestors()
                .find(|p| p.exists())
                .is_some_and(|ancestor| {
                    ancestor
                        .canonicalize()
                        .is_ok_and(|p| p.starts_with(&canonical_home))
                })
    };
    assert!(!isolated(home.parent().unwrap()));
    assert!(!isolated(&home.join("missing/../../outside")));
    let settings = Settings {
        disabled_managers: vec!["scoop".into(), "winget".into()],
        ..Settings::default()
    };
    let engine = Engine::new(home.join("settings"), settings, |_| {}).unwrap();
    let mut keys = Vec::new();
    let mut installs = Vec::new();
    let mut roots = Vec::new();
    for manager in TOOLS {
        let list = engine
            .inventory(manager, false)
            .unwrap_or_else(|e| panic!("{manager:?}: {e}"));
        let instance = list.instance.unwrap();
        println!("{manager:?} {} {:?}", list.version, instance);
        assert!(
            isolated(&instance.root),
            "outside isolated directory: {:?}",
            instance.root
        );
        assert!(
            isolated(&instance.bin),
            "outside isolated bin: {:?}",
            instance.bin
        );
        let custom = match manager {
            ManagerId::Pnpm => Some(("pnpm packages", "pnpm commands")),
            ManagerId::Bun => Some(("bun project", "bun commands")),
            _ => None,
        };
        if let Some((root, bin)) = custom {
            assert!(
                instance.root.ancestors().any(|path| path
                    .canonicalize()
                    .is_ok_and(|p| p == canonical_home.join(root))),
                "{manager:?} did not use the configured package directory"
            );
            assert_eq!(
                instance.bin.canonicalize().unwrap(),
                canonical_home.join(bin)
            );
        }
        if manager == ManagerId::Cargo {
            assert_eq!(
                instance.root.canonicalize().unwrap(),
                canonical_home.join("cargo home").join("crates root")
            );
        }
        assert!(list.packages.is_empty());
        assert!(!roots.contains(&instance.root));
        assert!(!keys.contains(&instance.key));
        let key = &instance.key;
        let name = package(manager);
        let request = action(manager, key, "install", "1.0.0");
        assert!(
            engine.enqueue(vec![request.clone()]).is_err(),
            "unobserved install"
        );
        assert!(engine.search(manager, "--all", Some(key)).is_err());
        let result = engine.search(manager, name, Some(key)).unwrap();
        assert!(
            result
                .packages
                .iter()
                .any(|p| p.id == name && p.version == "1.0.0"),
            "{result:?}"
        );
        assert!(
            engine
                .details(manager, name, Some(key))
                .unwrap()
                .contains("1.0.0")
        );
        assert!(
            engine
                .enqueue(vec![action(manager, key, "install", "8.0.0")])
                .is_err()
        );
        assert!(
            engine
                .enqueue(vec![action(manager, "stale", "install", "1.0.0")])
                .is_err()
        );
        assert!(engine.enqueue(vec![Action::Sync.on(manager)]).is_err());
        assert!(
            engine
                .enqueue(vec![request.clone(), request.clone()])
                .is_err()
        );
        installs.push(request);
        keys.push(instance.key);
        roots.push(instance.root);
    }
    let mut wrong = installs[0].clone();
    wrong.manager = ManagerId::Bun;
    assert!(engine.enqueue(vec![installs[1].clone(), wrong]).is_err());
    assert!(engine.tasks().is_empty());
    // The UI has an authorized plan. Change the actual prefix *without*
    // refreshing the GUI. The worker must re-resolve it and refuse to write.
    let npmrc = home.join(".npmrc");
    let config = fs::read_to_string(&npmrc).unwrap();
    let other = home.join("other prefix");
    fs::create_dir(&other).unwrap();
    fs::write(&npmrc, config.replace("npm prefix", "other prefix")).unwrap();
    engine.enqueue(vec![installs[0].clone()]).unwrap();
    wait_until_idle(&engine);
    let stale = engine.tasks().pop_front().unwrap();
    assert_eq!(
        stale.phase,
        Phase::Failed,
        "unexpected result: {:?}",
        stale.logs
    );
    assert!(
        stale
            .error
            .as_deref()
            .is_some_and(|e| e.contains("Global installation changed")),
        "{:?}",
        stale.error
    );
    assert!(fs::read_dir(&other).unwrap().next().is_none());
    let switched = engine
        .inventory(ManagerId::Npm, false)
        .unwrap()
        .instance
        .unwrap();
    assert_ne!(switched.key, keys[0]);
    assert!(engine.enqueue(vec![installs[0].clone()]).is_err());
    // A relative npm prefix resolves inside each fresh temporary CLI
    // directory. Reject it at scan time, even before a user can select it.
    fs::write(&npmrc, "prefix=temporary-prefix\n").unwrap();
    let err = engine.inventory(ManagerId::Npm, false).unwrap_err();
    assert!(err.contains("working directory"), "{err}");
    fs::write(npmrc, config).unwrap();
    let restored = engine
        .inventory(ManagerId::Npm, false)
        .unwrap()
        .instance
        .unwrap();
    assert_eq!(restored.key, keys[0]);
    engine
        .search(ManagerId::Npm, JS, Some(&restored.key))
        .unwrap();
    println!("Rejected stale npm target after a real prefix change");
    submit(&engine, installs);
    std::fs::write(home.join("upgrade"), "2").unwrap();
    let mut upgrades = Vec::new();
    for (manager, key) in TOOLS.into_iter().zip(&keys) {
        let list = engine.inventory(manager, true).unwrap();
        assert_eq!(list.packages.len(), 1, "{manager:?}: {list:?}");
        let pkg = &list.packages[0];
        assert_eq!(pkg.version, "1.0.0");
        assert!(isolated(pkg.location.as_ref().unwrap()));
        assert_eq!(
            pkg.available.as_deref(),
            Some("2.0.0"),
            "{manager:?}: {list:?}"
        );
        assert!(
            engine
                .installed_path(manager, &pkg.id, Some(key))
                .unwrap()
                .is_dir()
        );
        let offline = engine.inventory(manager, false).unwrap();
        assert!(offline.packages[0].version_checked);
        assert_eq!(offline.packages[0].available.as_deref(), Some("2.0.0"));
        upgrades.push(action(manager, key, "update", "2.0.0"));
    }
    submit(&engine, upgrades);
    for (manager, key) in TOOLS.into_iter().zip(&keys) {
        let list = engine.inventory(manager, false).unwrap();
        assert_eq!(list.packages[0].version, "2.0.0");
        assert!(
            engine
                .enqueue(vec![action(manager, key, "uninstall", "1.0.0")])
                .is_err()
        );
        submit(&engine, vec![action(manager, key, "uninstall", "2.0.0")]);
        assert!(
            engine
                .inventory(manager, false)
                .unwrap()
                .packages
                .is_empty()
        );
        if manager == ManagerId::Npm {
            for other in [ManagerId::Pnpm, ManagerId::Bun] {
                assert_eq!(
                    engine.inventory(other, false).unwrap().packages[0].version,
                    "2.0.0"
                );
            }
        }
    }
    let cargo_config = home.join("cargo home").join("profile").join("install.toml");
    let config = fs::read_to_string(&cargo_config).unwrap();
    fs::write(
        &cargo_config,
        config.replace("./crates root", "crates root"),
    )
    .unwrap();
    let err = engine.inventory(ManagerId::Cargo, false).unwrap_err();
    assert!(err.contains("install.root"), "{err}");
    println!("Rejected working-directory-dependent npm and Cargo roots");
    assert!(
        fs::read_to_string(home.join("launch/package.json"))
            .unwrap()
            .contains("untouched")
    );
    println!(
        "Verified four global managers, exact versions, cross-manager isolation and batch validation."
    );
}
