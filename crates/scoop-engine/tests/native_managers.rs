//! End-to-end tests with the public Rust API used by the desktop app.
//! Only scripts/native-engine.mjs on a disposable GitHub-hosted Windows runner
//! creates the private Scoop tree, local mirror and downloader profile.
#![cfg(all(windows, target_arch = "x86_64"))]

#[path = "native_managers/mdm.rs"]
mod mdm;
#[path = "native_managers/winget.rs"]
mod winget;

use scoop_engine::{
    Action, Backend, DownloadState, Engine, ManagerId, Mode, Phase, Request, Settings, Task,
};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
    thread,
    time::{Duration, Instant},
};

const SCOOP_ID: &str = "main/pilot-fixture";

fn path(name: &str) -> PathBuf {
    let path = PathBuf::from(env::var_os(name).unwrap_or_else(|| panic!("Missing {name}")));
    assert!(path.is_absolute(), "{name} must be absolute");
    path
}

fn wait_for(label: &str, seconds: u64, mut ready: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(seconds);
    while !ready() {
        assert!(Instant::now() < deadline, "Timed out waiting for {label}");
        thread::sleep(Duration::from_millis(120));
    }
}

// Bound the only subprocesses launched outside the engine: the initial
// portable install and MDM's commands to enable and disable its local API.
fn succeeds(command: &mut Command, seconds: u64) -> bool {
    let Ok(mut child) = command.spawn() else {
        return false;
    };
    let end = Instant::now() + Duration::from_secs(seconds);
    while Instant::now() < end {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) => thread::sleep(Duration::from_millis(100)),
            Err(_) => break,
        }
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}

struct Fixture {
    temp: PathBuf,
    cli: PathBuf,
    engine: Engine,
}

impl Fixture {
    fn new() -> Self {
        for (key, expected) in [
            ("GITHUB_ACTIONS", "true"),
            ("RUNNER_ENVIRONMENT", "github-hosted"),
            ("RUNNER_OS", "Windows"),
            ("RUNNER_ARCH", "X64"),
            ("MDM_REMOTE", "off"),
            ("MDM_ARIA2", "off"),
            ("MDM_OFFSCREEN", "1"),
        ] {
            assert_eq!(env::var(key).as_deref(), Ok(expected), "{key}");
        }
        let runner = path("RUNNER_TEMP");
        let root = path("SCOOP");
        let temp = root.parent().unwrap().to_owned();
        assert_eq!(temp.parent(), Some(runner.as_path()));
        assert!(
            temp.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("pilot-native 试用-")
        );
        assert_eq!(root, temp.join("Scoop"));
        assert_eq!(path("SCOOP_GLOBAL"), temp.join("global"));
        assert_eq!(path("SCOOP_CACHE"), root.join("cache"));
        assert_eq!(path("XDG_CONFIG_HOME"), temp.join("config"));
        assert_eq!(path("MDM_DOWNLOADS"), temp.join("mdm downloads"));
        let cli = path("PILOT_MDM");
        let bin = cli.parent().unwrap();
        assert!(cli.ends_with("misterdownloadmanager-cli.exe") && cli.is_file());
        assert_eq!(bin.parent().unwrap(), runner.join("pilot-downloader"));
        assert_eq!(path("MDM_DATA_DIR"), bin.join("data"));

        let profile = temp.join("profile");
        let settings = Settings::load(&profile).unwrap();
        assert_eq!(settings.backend, Backend::Native, "legacy download_backend");
        assert!(settings.root.is_none() && settings.proxy.is_none());
        assert!(settings.ghproxy_enabled);
        let url = url::Url::parse(settings.ghproxy_url.as_deref().unwrap()).unwrap();
        assert_eq!(url.host_str(), Some("127.0.0.1"));
        assert_eq!(url.path(), "/gh/");
        let engine = Engine::new(profile, settings, |_| {}).unwrap();
        let snapshot = engine.catalog();
        let system = &snapshot.environment;
        assert_eq!(system.root, root);
        assert_eq!(system.cache, root.join("cache"));
        assert_eq!(system.global, temp.join("global"));
        assert!(system.tool(ManagerId::Scoop).is_some());
        assert!(system.tool(ManagerId::Winget).is_some());
        let shell = system.powershell.as_ref().unwrap();
        assert!(shell.file_name().unwrap().eq_ignore_ascii_case("pwsh.exe"));
        println!("Testing Scoop via {}", shell.display());
        assert_eq!(snapshot.packages.len(), 1);
        assert!(snapshot.package(SCOOP_ID).unwrap().installed.is_none());
        Self { temp, cli, engine }
    }

    fn hits(&self, log: &str) -> u64 {
        fs::metadata(self.temp.join(log)).unwrap().len()
    }

    fn run(&self, request: Request) -> Task {
        let id = self.engine.enqueue(vec![request]).unwrap()[0];
        self.completed(id)
    }

    fn completed(&self, id: u64) -> Task {
        let task = || {
            self.engine
                .tasks()
                .into_iter()
                .find(|t| t.id == id)
                .unwrap()
        };
        wait_for(&format!("task {id}"), 150, || !task().phase.active());
        let task = task();
        println!("Task {id} · {} · {:?}", task.request.target(), task.phase);
        for line in &task.logs {
            println!("{line}");
        }
        assert_eq!(task.phase, Phase::Succeeded, "{:?}", task.error);
        if task.request.manager == ManagerId::Scoop {
            assert!(!task.logs.iter().any(|line| line.starts_with("[stderr]")));
        }
        task
    }

    fn use_mdm_cli(&self, mirror: bool) {
        self.engine
            .configure(Settings {
                backend: Backend::Mdm,
                mode: Mode::Cli,
                cli: Some(self.cli.clone()),
                proxy: Some("none".into()),
                ghproxy_enabled: mirror,
                ..self.engine.settings()
            })
            .unwrap();
        self.wait_for_cli(Some(&self.cli));
    }

    fn wait_for_cli(&self, expected: Option<&Path>) {
        wait_for("downloader discovery", 30, || {
            self.engine.catalog().environment.mdm.as_deref() == expected
        });
    }

    fn verify_scoop(&self) {
        let engine = &self.engine;
        let snapshot = engine.catalog();
        let root = &snapshot.environment.root;
        let settings = engine.settings();
        let run = |action: Action| self.run(action.on(ManagerId::Scoop));
        let installed = || {
            engine
                .catalog()
                .package(SCOOP_ID)
                .unwrap()
                .installed
                .clone()
        };
        let payload = fs::read(self.temp.join("expected.txt")).unwrap();
        let matches = |path: PathBuf| {
            assert!(
                fs::read(&path).unwrap() == payload,
                "Wrong bytes at {}",
                path.display()
            )
        };
        let verify = |task: &Task, transport: &str, version: &str| {
            assert_eq!(task.downloads.len(), 1);
            let transfer = &task.downloads[0];
            assert_eq!(transfer.state, DownloadState::Verified);
            assert_eq!(transfer.file, "pilot.txt");
            assert_eq!(transfer.transport, transport);
            assert!(transfer.via_proxy);
            let progress = transfer.progress.as_ref().unwrap();
            assert_eq!(progress.downloaded, payload.len() as u64);
            assert_eq!(progress.total, Some(progress.downloaded));
            assert_eq!(progress.speed, None);
            assert!(
                serde_json::to_value(transfer)
                    .unwrap()
                    .get("samples")
                    .is_none()
            );
            let catalog = engine.catalog();
            let cache = catalog.cache.iter().find(|c| c.version == version).unwrap();
            matches(root.join("cache").join(&cache.file));
        };

        let download = Action::Download {
            id: SCOOP_ID.into(),
        };
        let native = run(download.clone());
        verify(&native, "curl", "1.0.0");
        assert!(
            native
                .logs
                .iter()
                .any(|s| s.contains("GHProxy · checksum verified"))
        );
        let transfer = &native.downloads[0];
        let samples = engine.download_samples(native.id, transfer.id);
        assert!((2..=241).contains(&samples.len()));
        assert!(samples.iter().any(|s| s.speed > 0));
        assert!(samples.windows(2).all(|p| p[0].elapsed < p[1].elapsed));
        assert!(engine.download_samples(native.id, 0).is_empty());
        assert_eq!(self.hits("scoop.get"), 1);
        println!("Verified {} curl speed samples", samples.len());
        let files = engine.catalog().cache.clone();
        assert_eq!(files.len(), 1);
        run(Action::ClearCache { files });
        assert!(engine.catalog().cache.is_empty());

        self.use_mdm_cli(true);
        verify(&run(download), "MDM CLI", "1.0.0");
        assert!(installed().is_none());
        assert_eq!(engine.catalog().cache.len(), 1);
        let requests = self.hits("scoop.get");
        assert!(requests > 1);
        let install = run(Action::Install {
            id: SCOOP_ID.into(),
        });
        assert!(install.downloads.is_empty());
        assert_eq!(
            self.hits("scoop.get"),
            requests,
            "Scoop did not reuse the cached file"
        );
        assert_eq!(installed().unwrap().version, "1.0.0");
        assert_eq!(engine.catalog().packages[0].arch, snapshot.packages[0].arch);
        let current = root.join("apps/pilot-fixture/current/pilot.txt");
        matches(current.clone());
        run(Action::Hold {
            id: SCOOP_ID.into(),
        });
        assert!(installed().unwrap().held);
        let manifest = root.join("buckets/main/bucket/pilot-fixture.json");
        let mut json: serde_json::Value =
            serde_json::from_slice(&fs::read(&manifest).unwrap()).unwrap();
        json["version"] = "2.0.0".into();
        fs::write(manifest, serde_json::to_vec_pretty(&json).unwrap()).unwrap();
        engine.refresh().unwrap();
        wait_for("Scoop manifest refresh", 30, || {
            engine.catalog().packages[0].updatable
        });
        let update = Action::Update {
            id: SCOOP_ID.into(),
        };
        assert!(
            engine
                .enqueue(vec![update.clone().on(ManagerId::Scoop)])
                .is_err()
        );
        run(Action::Unhold {
            id: SCOOP_ID.into(),
        });
        {
            let _desktop = mdm::Desktop::start(&self.cli);
            engine
                .configure(Settings {
                    mode: Mode::Ipc,
                    proxy: None,
                    ..engine.settings()
                })
                .unwrap();
            engine.refresh().unwrap();
            wait_for("portable MDM discovery", 30, || {
                engine.catalog().environment.ipc
            });
            verify(&run(update), "MDM IPC", "2.0.0");
            assert!(self.hits("scoop.get") > requests);
            matches(current);
        }
        assert_eq!(installed().unwrap().version, "2.0.0");
        assert_eq!(installed().unwrap().previous, ["1.0.0"]);
        run(Action::Cleanup {
            id: SCOOP_ID.into(),
        });
        assert!(installed().unwrap().previous.is_empty());
        let cached = engine.catalog().cache.clone();
        assert_eq!(cached.len(), 2);
        run(Action::ClearCache {
            files: vec![cached[0].clone()],
        });
        assert_eq!(engine.catalog().cache, cached[1..]);
        engine.configure(settings).unwrap();
        self.wait_for_cli(snapshot.environment.mdm.as_deref());
        // Keep the installed fixture until the mixed uninstall below.
    }
}

#[test]
#[ignore = "requires scripts/native-engine.mjs on an isolated GitHub-hosted Windows x64 runner"]
fn native_managers() {
    let fixture = Fixture::new();
    fixture.verify_scoop();
    winget::verify(&fixture);
    assert!(!fixture.engine.busy());
    fixture.engine.clear_history();
    assert!(fixture.engine.tasks().is_empty());
}
