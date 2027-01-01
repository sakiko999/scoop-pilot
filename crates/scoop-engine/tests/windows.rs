//! The Windows Actions job creates the fixture and a loopback file server.
//! Run this separately from the GPUI check so a GUI issue can never hide
//! an integration failure in Scoop itself.
#![cfg(windows)]

#[path = "windows/desktop.rs"]
mod desktop;

use scoop_engine::{Action, Backend, Engine, ManagerId, Phase, Settings};
use std::{
    env, fs,
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

fn until(mut ready: impl FnMut() -> bool) {
    let start = Instant::now();
    while !ready() {
        assert!(
            start.elapsed() < Duration::from_secs(50),
            "Operation timed out"
        );
        thread::sleep(Duration::from_millis(100));
    }
}

fn run(engine: &Engine, request: Action, expected: Phase) {
    println!("{request:?}");
    let id = engine.enqueue(vec![request.on(ManagerId::Scoop)]).unwrap()[0];
    until(|| !engine.busy());
    let jobs = engine.tasks();
    let job = jobs.iter().find(|job| job.id == id).unwrap();
    for log in &job.logs {
        println!("{log}");
    }
    assert_eq!(job.phase, expected);
}

#[test]
#[ignore = "created and run only by scripts/windows-smoke.mjs --engine"]
fn windows_scoop() {
    let temp = PathBuf::from(env::var_os("RUNNER_TEMP").unwrap());
    let root = PathBuf::from(env::var_os("SCOOP").unwrap());
    let global = PathBuf::from(env::var_os("SCOOP_GLOBAL").unwrap());
    assert!(temp.is_absolute() && root.starts_with(&temp) && global.starts_with(&temp));
    assert_eq!(env::var("GITHUB_ACTIONS").as_deref(), Ok("true"));
    let base = root.parent().unwrap();
    assert!(
        base.file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with("pilot 试用-")
    );
    let id = "main/pilot-fixture".to_owned();
    let manifest = root.join("buckets/main/bucket/pilot-fixture.json");
    let first = fs::read_to_string(&manifest).unwrap();
    assert!(first.contains("http://127.0.0.1:"));
    let settings = Settings {
        root: Some(root.clone()),
        backend: Backend::Mdm,
        cli: Some(base.join("missing/misterdownloadmanager-cli.exe")),
        ..Settings::default()
    };
    let engine = Engine::new(base.join("settings"), settings, |_| {}).unwrap();
    let snapshot = engine.catalog();
    assert!(
        snapshot
            .environment
            .tool(scoop_engine::ManagerId::Scoop)
            .is_some()
    );
    assert!(snapshot.environment.powershell.is_some());
    let shell = snapshot.environment.powershell.as_ref().unwrap();
    println!("Testing Windows PowerShell via {}", shell.display());
    assert!(shell.ends_with("powershell.exe"));
    assert_eq!(snapshot.environment.root, root);
    assert_eq!(snapshot.environment.cache, root.join("cache"));
    assert_eq!(snapshot.environment.global, global);
    assert_eq!(snapshot.packages.len(), 1);
    assert!(snapshot.package(&id).unwrap().installed.is_none());
    let get = || engine.catalog().package(&id).unwrap().installed.clone();
    let request = Action::Install { id: id.clone() };
    assert!(
        engine
            .enqueue(vec![
                request.clone().on(ManagerId::Scoop),
                request.clone().on(ManagerId::Scoop)
            ])
            .is_err()
    );
    assert!(engine.tasks().is_empty());
    run(&engine, request.clone(), Phase::Failed);
    assert!(get().is_none());
    engine
        .configure(Settings {
            backend: Backend::Auto,
            ..engine.settings()
        })
        .unwrap();
    run(
        &engine,
        Action::Download { id: id.clone() },
        Phase::Succeeded,
    );
    assert!(get().is_none());
    assert_eq!(engine.catalog().cache.len(), 1);
    run(&engine, request, Phase::Succeeded);
    assert_eq!(get().unwrap().version, "1.0.0");
    let installed = root.join("apps/pilot-fixture/current/pilot.txt");
    assert_eq!(
        fs::read_to_string(&installed).unwrap(),
        "Scoop Pilot integration test\n"
    );
    run(&engine, Action::Hold { id: id.clone() }, Phase::Succeeded);
    assert!(get().unwrap().held);
    fs::write(&manifest, first.replace("1.0.0", "2.0.0")).unwrap();
    engine.refresh().unwrap();
    until(|| engine.catalog().package(&id).unwrap().updatable);
    let update = Action::Update { id: id.clone() };
    assert!(
        engine
            .enqueue(vec![update.clone().on(ManagerId::Scoop)])
            .is_err()
    );
    run(&engine, Action::Unhold { id: id.clone() }, Phase::Succeeded);
    run(&engine, update, Phase::Succeeded);
    assert_eq!(get().unwrap().version, "2.0.0");
    assert_eq!(get().unwrap().previous, ["1.0.0"]);
    for version in ["1.0.0", "2.0.0"] {
        run(
            &engine,
            Action::Reset {
                id: id.clone(),
                version: Some(version.into()),
            },
            Phase::Succeeded,
        );
        assert_eq!(get().unwrap().version, version);
    }
    run(
        &engine,
        Action::Cleanup { id: id.clone() },
        Phase::Succeeded,
    );
    let snapshot = engine.catalog();
    assert!(get().unwrap().previous.is_empty());
    assert_eq!(snapshot.cache.len(), 2);
    run(
        &engine,
        Action::ClearCache {
            files: vec![snapshot.cache[0].clone()],
        },
        Phase::Succeeded,
    );
    assert_eq!(&engine.catalog().cache, &snapshot.cache[1..]);
    run(
        &engine,
        Action::Uninstall { id: id.clone() },
        Phase::Succeeded,
    );
    assert!(get().is_none());
    assert!(!installed.exists());
}
