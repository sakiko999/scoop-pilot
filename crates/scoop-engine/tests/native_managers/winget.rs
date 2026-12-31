//! This test only installs a portable hexyl fixture. Never run the binary or
//! change the machine's registered sources.
use super::{Fixture, SCOOP_ID, succeeds};
use scoop_engine::{
    Action, DownloadState, Engine, Inventory, ManagerId, ManagerId::Winget, PackageSource, Record,
    Task, test_ghproxy,
};
use std::{process::Command, sync::Barrier, thread};

const ID: &str = "sharkdp.hexyl";
const PREVIOUS: &str = "0.15.0";

fn hexyl(inventory: &Inventory) -> Option<&Record> {
    inventory
        .packages
        .iter()
        .find(|p| p.id.eq_ignore_ascii_case(ID))
}

fn source_and_search(engine: &Engine) -> String {
    let settings = engine.settings();
    let community = engine
        .sources(Winget)
        .unwrap()
        .into_iter()
        .find(|source| source.name.eq_ignore_ascii_case("winget"))
        .expect("WinGet community index");
    let index = url::Url::parse(&community.url).unwrap();
    assert_eq!(index.scheme(), "https");
    let forged = PackageSource {
        url: "https://unexpected.invalid".into(),
        ..community.clone()
    };
    assert!(engine.test_source(Winget, &forged).is_err());
    let mut selection = settings.clone();
    selection.manager_sources.insert(Winget, forged);
    assert!(engine.configure(selection.clone()).is_err());
    if index.host_str() == Some("cdn.winget.microsoft.com") {
        let elapsed = engine.test_source(Winget, &community).unwrap();
        println!("Verified WinGet index in {elapsed} ms");
    }
    assert_eq!(engine.settings(), settings);
    selection.manager_sources.insert(Winget, community.clone());
    engine.configure(selection).unwrap();

    let barrier = Barrier::new(2);
    let inventory = || {
        barrier.wait();
        engine.inventory(Winget, false).unwrap()
    };
    let first = thread::scope(|scope| {
        let reader = scope.spawn(inventory);
        let list = inventory();
        assert_eq!(list.checked_at, reader.join().unwrap().checked_at);
        list
    });
    println!(
        "WinGet {} · {} packages · {} unresolved",
        first.version,
        first.packages.len(),
        first.ignored
    );
    assert!(
        hexyl(&first).is_none(),
        "Refusing to touch a preinstalled package"
    );

    // Installation requires both the selected source and a known search result.
    let mut install = Action::Install { id: ID.into() }.on(Winget);
    install.source = Some(community);
    assert!(engine.enqueue(vec![install.clone()]).is_err());
    assert!(engine.search(Winget, "--all", None).is_err());
    let result = engine.search(Winget, ID, None).unwrap();
    let package = hexyl(&result).expect("hexyl missing in index");
    assert_eq!(package.id, ID);
    assert!(
        engine
            .details(Winget, ID, None)
            .unwrap()
            .contains("https://github.com/sharkdp/hexyl/releases/download/")
    );
    engine.configure(settings.clone()).unwrap();
    assert!(engine.details(Winget, ID, None).is_err());
    assert!(engine.enqueue(vec![install]).is_err());

    // The fixture returns HTTP 200 for both probes, but only the second
    // response has the expected SHA-256. Probing never changes preferences.
    let prefix = settings.ghproxy_url.as_deref().unwrap();
    assert!(
        test_ghproxy(prefix)
            .unwrap_err()
            .contains("Checksum mismatch")
    );
    assert_eq!(engine.settings(), settings);
    test_ghproxy(prefix).unwrap();
    assert_eq!(engine.settings(), settings);
    package.version.clone()
}

fn verified(task: &Task, transport: &str, mirror: bool) {
    assert_eq!(task.downloads.len(), 1);
    let transfer = &task.downloads[0];
    assert_eq!(transfer.transport, transport);
    assert_eq!(transfer.state, DownloadState::Verified);
    assert_eq!(transfer.via_proxy, mirror);
    assert!(task.logs.iter().any(|s| s.contains("SHA-256 verified")));
    assert!(!task.logs.iter().any(|s| {
        s.contains("GHProxy → WinGet")
            || s.to_ascii_lowercase()
                .contains("downloading https://github.com/")
    }));
}

pub(super) fn verify(fixture: &Fixture) {
    let engine = &fixture.engine;
    let latest = source_and_search(engine);
    let initial = engine.catalog();
    let exe = initial.environment.tool(Winget).unwrap();
    assert!(
        succeeds(
            Command::new(exe).args([
                "install",
                "--id",
                ID,
                "--exact",
                "--source",
                "winget",
                "--disable-interactivity",
                "--version",
                PREVIOUS,
                "--no-upgrade",
                "--silent",
                "--accept-package-agreements",
                "--accept-source-agreements",
            ]),
            120
        ),
        "Failed to seed the older portable fixture"
    );

    let installed = || {
        let inventory = engine.inventory(Winget, false).unwrap();
        hexyl(&inventory).cloned()
    };
    let older = installed().unwrap();
    assert_eq!(older.version, PREVIOUS);
    assert_eq!(older.available.as_ref(), Some(&latest));
    let pin = fixture.run(Action::Hold { id: ID.into() }.on(Winget));
    assert!(pin.logs.iter().any(|line| line.contains("--blocking")));
    assert!(installed().unwrap().pin.is_some());
    let update = Action::Update { id: ID.into() }.on(Winget);
    assert!(engine.enqueue(vec![update.clone()]).is_err());
    fixture.run(Action::Unhold { id: ID.into() }.on(Winget));
    let unlocked = installed().unwrap();
    assert!(unlocked.pin.is_none());
    assert_eq!(unlocked.available.as_ref(), Some(&latest));

    verified(&fixture.run(update), "curl", true);
    assert_eq!(fixture.hits("winget.get"), 1);
    assert_eq!(installed().unwrap().version, latest);
    let uninstall = Action::Uninstall { id: ID.into() }.on(Winget);
    fixture.run(uninstall.clone());
    assert!(installed().is_none());

    // The next install goes directly through MDM. No mirror GET is expected.
    let settings = engine.settings();
    fixture.use_mdm_cli(false);
    engine.search(Winget, ID, None).unwrap();
    let install = Action::Install { id: ID.into() }.on(Winget);
    let direct = fixture.run(install.clone());
    verified(&direct, "MDM CLI", false);
    assert!(
        direct
            .logs
            .iter()
            .any(|s| s.contains("Direct (GHProxy off)"))
    );
    assert_eq!(fixture.hits("winget.get"), 1);
    assert_eq!(installed().unwrap().version, latest);
    fixture.run(uninstall.clone());
    assert!(installed().is_none());

    // The second mirror response has bad bytes. The engine must discard it
    // before WinGet performs a fresh install with its own hash verification.
    engine.configure(settings).unwrap();
    fixture.wait_for_cli(initial.environment.mdm.as_deref());
    engine.search(Winget, ID, None).unwrap();
    let fallback = fixture.run(install);
    assert_eq!(fixture.hits("winget.get"), 2);
    assert!(
        fallback
            .logs
            .iter()
            .any(|s| s.contains("GHProxy → WinGet · Checksum mismatch"))
    );
    assert!(!fallback.logs.iter().any(|s| s.contains("SHA-256 verified")));
    assert_eq!(fallback.downloads[0].state, DownloadState::Failed);
    assert!(fallback.downloads[0].via_proxy);
    assert_eq!(installed().unwrap().version, latest);

    // One atomic batch, two providers, both outcomes checked independently.
    let scoop = Action::Uninstall {
        id: SCOOP_ID.into(),
    }
    .on(ManagerId::Scoop);
    let ids = engine.enqueue(vec![scoop, uninstall]).unwrap();
    assert_eq!(ids.len(), 2);
    for id in ids {
        fixture.completed(id);
    }
    assert!(
        engine
            .catalog()
            .package(SCOOP_ID)
            .unwrap()
            .installed
            .is_none()
    );
    assert!(installed().is_none());
}
