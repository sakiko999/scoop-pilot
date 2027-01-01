use super::*;
use scoop_engine::{Environment, ManagerId::*, Scanner};
use std::fs;

fn record(id: &str, version: &str) -> Record {
    Record {
        id: id.into(),
        name: id.into(),
        version: version.into(),
        ..Record::default()
    }
}

fn inventory(manager: ManagerId, packages: Vec<Record>) -> Inventory {
    let name = manager.id();
    Inventory {
        instance: global_tools(manager).then(|| Instance {
            key: format!("prefix-{name}"),
            root_key: format!("root-{name}"),
            bin_key: format!("bin-{name}"),
            root: format!("/tools/{name}/packages").into(),
            bin: format!("/tools/{name}/bin").into(),
            registry: Some("https://example.test".into()),
        }),
        packages,
        supports_pins: manager == Winget,
        ..Inventory::default()
    }
}

fn index(local: &Inventories, online: &Inventories) -> Index {
    Index::build(None, &Settings::default(), local, online)
}

fn discovery() -> Filters {
    Filters {
        view: View::Catalog,
        group: Group::None,
        ..Filters::default()
    }
}

#[test]
fn discovery_groups_related_offers_but_installed_rows_favorites_and_actions_keep_their_owner() {
    let mut local = Inventories::new();
    let mut online = Inventories::new();
    for manager in [Bun, Pnpm, Npm] {
        local.insert(
            manager,
            inventory(manager, vec![record("typescript", "1.0.0")]),
        );
        online.insert(
            manager,
            inventory(manager, vec![record("typescript", "2.0.0")]),
        );
    }
    local.insert(Cargo, inventory(Cargo, vec![record("typescript", "0.2.0")]));
    let idx = index(&local, &online);
    let bun = "bun:prefix-bun:typescript";
    let favorites = HashSet::from([bun.into()]);
    let list = idx.view("ecosystem:npm", &Filters::default(), &favorites, None);
    assert_eq!(list.visible.len(), 3);
    assert_eq!(
        idx.view("is:starred", &Filters::default(), &favorites, None)
            .visible
            .len(),
        1
    );

    let list = idx.view("ecosystem:npm", &discovery(), &favorites, Some(bun));
    assert_eq!(list.visible.len(), 1);
    let i = list.visible[0];
    let row = &idx.rows[i];
    assert_eq!(row.key, bun);
    assert_eq!(row.latest.as_deref(), Some("2.0.0"));
    assert!(!row.updatable() && !row.can(Op::Install));
    let targets: Vec<_> = list.related[&i].iter().map(|&i| &idx.rows[i]).collect();
    assert_eq!(
        targets.iter().map(|r| r.manager).collect::<Vec<_>>(),
        [Npm, Pnpm, Bun]
    );
    assert_eq!(conflicting_destination(&targets), None);
    let remove = row.request(Op::Uninstall).unwrap();
    assert_eq!(remove.instance.as_deref(), Some("prefix-bun"));
    assert_eq!(remove.target_version.as_deref(), Some("1.0.0"));
    assert_eq!(request_key(&remove).as_deref(), Some(bun));
    assert_eq!(command(&remove), "bun remove --global typescript");
    assert_eq!(target_name(&remove, true), "typescript @ 1.0.0");
    assert!(destructive(&remove));

    for group in [Group::Manager, Group::Source] {
        let list = idx.view(
            "typescript",
            &Filters {
                group,
                ..discovery()
            },
            &favorites,
            None,
        );
        assert_eq!(list.visible.len(), 4);
        assert_eq!(list.groups.len(), 4);
    }
    assert_eq!(
        idx.view("typescript", &discovery(), &favorites, None)
            .visible
            .len(),
        2
    );
}

#[test]
fn global_installs_bind_exact_versions_and_ignore_stale_prefixes() {
    for (manager, expected, remove) in [
        (
            Npm,
            "npm install --global tool@2.0.0",
            "npm uninstall --global tool",
        ),
        (
            Pnpm,
            "pnpm add --global tool@2.0.0",
            "pnpm remove --global tool",
        ),
        (
            Bun,
            "bun add --global tool@2.0.0",
            "bun remove --global tool",
        ),
        (
            Cargo,
            "cargo install tool --version 2.0.0",
            "cargo uninstall tool",
        ),
    ] {
        let mut local = Inventories::from([(manager, inventory(manager, vec![]))]);
        let online =
            Inventories::from([(manager, inventory(manager, vec![record("tool", "2.0.0")]))]);
        let idx = index(&local, &online);
        let offer = &idx.rows[0];
        let install = offer.request(Op::Install).unwrap();
        assert_eq!(install.manager, manager);
        assert_eq!(command(&install), expected);
        assert!(notice(&install, true).is_some());
        assert_eq!(install.target_version.as_deref(), Some("2.0.0"));

        let inventory = local.get_mut(&manager).unwrap();
        let mut pkg = record("tool", "1.0.0");
        pkg.available = Some("2.0.0".into());
        pkg.version_checked = true;
        inventory.packages.push(pkg);
        let idx = index(&local, &online);
        let row = idx.find(&offer.key).unwrap();
        let update = row.request(Op::Update).unwrap();
        assert_eq!(update.target_version.as_deref(), Some("2.0.0"));
        assert_eq!(update.instance, install.instance);
        assert_eq!(command(&update), expected);
        assert_eq!(command(&row.request(Op::Uninstall).unwrap()), remove);
        assert!(!row.can(Op::Install));

        let changed = local.get_mut(&manager).unwrap();
        changed.instance.as_mut().unwrap().key.push_str("-changed");
        changed.packages[0].local = true;
        let idx = index(&local, &online);
        assert_eq!(idx.rows.len(), 1);
        assert!(idx.find(&offer.key).is_none());
        assert!(!idx.rows[0].updatable());
        assert!(idx.rows[0].warning(true).is_some());
    }
}

#[test]
fn shared_commands_warn_independently_of_conflicting_package_trees() {
    let mut inventories = Inventories::new();
    for manager in [Npm, Pnpm, Cargo] {
        let mut inv = inventory(manager, vec![record("demo", "1.0.0")]);
        inv.instance.as_mut().unwrap().bin_key = "shared-bin".into();
        inventories.insert(manager, inv);
    }
    let idx = index(&inventories, &Inventories::new());
    let requests = vec![idx.rows[0].request(Op::Uninstall).unwrap()];
    assert_eq!(
        conflicting_destination(&idx.rows.iter().collect::<Vec<_>>()),
        None
    );
    assert!(shared_directories(&[], &inventories, true).is_empty());
    let warnings = shared_directories(&requests, &inventories, true);
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].contains("npm / pnpm / Cargo"));
    for inventory in inventories.values_mut() {
        inventory.instance.as_mut().unwrap().root_key = "shared-root".into();
    }
    let idx = index(&inventories, &Inventories::new());
    assert_eq!(shared_directories(&requests, &inventories, true).len(), 2);
    assert_eq!(
        conflicting_destination(&[&idx.rows[0], &idx.rows[1]]),
        Some("demo".into())
    );
    assert_eq!(conflicting_destination(&[&idx.rows[0], &idx.rows[2]]), None);
}

#[test]
fn installed_records_and_aliases_keep_their_original_permissions() {
    let mut eligible = record("Demo.Upgrade", "1");
    eligible.available = Some("2".into());
    let mut held = record("Demo.Pinned", "1");
    held.available = Some("2".into());
    held.pin = Some("Blocking".into());
    let local = Inventories::from([(
        Winget,
        inventory(Winget, vec![record("Demo.Editor", "1"), eligible, held]),
    )]);
    let online = Inventories::from([(
        Winget,
        inventory(
            Winget,
            vec![record("demo.editor", "2"), record("Demo.New", "3")],
        ),
    )]);
    let mut idx = index(&local, &online);
    assert_eq!(idx.rows.len(), 4);
    let editor = idx.find("winget:demo.editor").unwrap();
    assert_eq!(editor.id, "Demo.Editor");
    assert_eq!(editor.latest.as_deref(), Some("2"));
    assert!(!editor.can(Op::Install) && !editor.updatable());
    assert_eq!(
        command(&editor.request(Op::Hold).unwrap()),
        "winget pin add --id Demo.Editor --exact --source winget --disable-interactivity --blocking"
    );
    let held = idx.find("winget:demo.pinned").unwrap();
    assert!(held.can(Op::Unhold) && !held.updatable());
    let updates = idx.view(
        "",
        &Filters {
            view: View::Updates,
            ..Default::default()
        },
        &HashSet::new(),
        None,
    );
    assert_eq!(updates.visible.len(), 1);
    assert_eq!(idx.rows[updates.visible[0]].id, "Demo.Upgrade");
    let search = |query| {
        idx.view(query, &discovery(), &HashSet::new(), None)
            .visible
            .len()
    };
    assert_eq!(search("alias"), 2);
    assert_eq!(search("alias is:installed"), 1);
    assert_eq!(search("alias is:available"), 1);
    assert_eq!(search("alias source:other"), 0);
    assert_eq!(search("alias is:update"), 0);
    idx.block(Winget);
    assert!(
        idx.rows
            .iter()
            .all(|r| !r.updatable() && !r.can(Op::Uninstall) && !r.can(Op::Install))
    );
    let pending = index(&Inventories::new(), &online);
    assert!(pending.rows.iter().all(|r| !r.can(Op::Install)));
}

#[test]
fn ambiguous_ids_show_all_versions_and_architectures_without_writes() {
    let mut pkg = record("Example.Runtime", "9.0.1");
    for arch in ["x86", "x64"] {
        pkg.add_installation(
            None,
            Installation {
                version: "9.0.3".into(),
                arch: Some(arch.into()),
                location: None,
            },
            "Runtime",
        );
    }
    let local = Inventories::from([(Winget, inventory(Winget, vec![pkg]))]);
    let online = Inventories::from([(
        Winget,
        inventory(Winget, vec![record("Example.Runtime", "10.0")]),
    )]);
    let idx = index(&local, &online);
    let row = &idx.rows[0];
    assert_eq!(row.installed.as_deref(), Some("9.0.3"));
    assert_eq!(row.installations.len(), 3);
    assert_eq!(row.installations[0].version, "9.0.1");
    assert_eq!(row.installations[1].arch.as_deref(), Some("x86"));
    assert_eq!(row.installations[2].arch.as_deref(), Some("x64"));
    assert_eq!(row.status, Status::Multiple);
    assert!(row.warning(true).unwrap().contains("停用写入"));
    for op in [Op::Install, Op::Update, Op::Hold, Op::Unhold, Op::Uninstall] {
        assert!(row.request(op).is_none());
    }
}

#[test]
fn source_selection_scopes_search_sync_changes_and_disabled_managers() {
    let source = PackageSource {
        name: "mirror".into(),
        url: "https://example.test/index".into(),
    };
    let mut settings = Settings::default();
    settings.manager_sources.insert(Winget, source.clone());
    let local = Inventories::from([(Winget, inventory(Winget, vec![]))]);
    let online = Inventories::from([(Winget, inventory(Winget, vec![record("Demo.Test", "1")]))]);
    let idx = Index::build(None, &settings, &local, &online);
    let entry = &idx.rows[0];
    let req = entry.request(Op::Install).unwrap();
    assert_eq!(req.source.as_ref(), Some(&source));
    assert_eq!(request_key(&req).as_deref(), Some("winget:demo.test"));
    assert_eq!(entry.source_label(), "WinGet · mirror");
    assert_eq!(
        command(&req),
        "winget install --id Demo.Test --exact --source mirror --disable-interactivity --no-upgrade --silent --accept-package-agreements --accept-source-agreements"
    );
    assert_eq!(
        command(&sync_request(Winget, &settings).unwrap()),
        "winget source update --name mirror --disable-interactivity"
    );
    let list = sources(None, &settings, &local);
    assert_eq!(list[0].url.as_ref(), Some(&source.url));
    assert_eq!(list[0].installed, 0);
    let filters = Filters {
        source: Some((Winget, "mirror".into())),
        ..discovery()
    };
    assert!(matches_source(Winget, "mirror", "bucket:Mirror", &filters));
    assert!(!matches_source(Scoop, "mirror", "source:Mirror", &filters));
    assert!(!matches_source(Winget, "winget", "test", &filters));
    assert_eq!(
        search_text("  Is:held manager:winget  GitHub   CLI  BUCKET:main arch:X64 "),
        "GitHub CLI"
    );
    assert_eq!(
        search_text("ecosystem:npm manager:pnpm @scope/tool"),
        "@scope/tool"
    );
    assert_eq!(
        ManagerId::ALL
            .into_iter()
            .filter(|&m| matches_source(m, m.id(), "ecosystem:npm", &Filters::default()))
            .collect::<Vec<_>>(),
        [Npm, Pnpm, Bun]
    );
    settings.disabled_managers.push("winget".into());
    assert!(sync_request(Winget, &settings).is_none());
    assert!(sources(None, &settings, &local).is_empty());
    assert!(
        Index::build(None, &settings, &local, &online)
            .rows
            .is_empty()
    );
}

#[test]
fn ranking_numeric_versions_and_group_order_are_deterministic() {
    let mut alias = record("Alias.Cli", "1.20");
    alias.description = "Git command".into();
    let mut exact = record("Git.Git", "1.2");
    exact.name = "git".into();
    let mut prefix = record("Git.GitLfs", "1.10");
    prefix.name = "git-lfs".into();
    prefix.available = Some("2".into());
    let local = Inventories::from([(Winget, inventory(Winget, vec![alias, exact, prefix]))]);
    let idx = index(&local, &Inventories::new());
    let list = |filters| idx.view("git", &filters, &HashSet::new(), None);
    assert_eq!(list(discovery()).visible, [1, 2, 0]);
    let versions = Filters {
        sort: Sort::Installed,
        ..discovery()
    };
    assert_eq!(list(versions.clone()).visible, [1, 2, 0]);
    assert_eq!(
        list(Filters {
            desc: true,
            ..versions
        })
        .visible,
        [0, 2, 1]
    );
    let status = list(Filters::default());
    assert_eq!(status.visible, [2, 1, 0]);
    assert_eq!(status.groups[0].status, Some(Status::Update));
    assert_eq!(status.groups[1].status, Some(Status::Current));
}

#[test]
fn mixed_confirmations_keep_each_owners_arguments_and_favorite_key() {
    let remove = |id: &str, manager| Action::Uninstall { id: id.into() }.on(manager);
    let scoop = remove("main/pilot-fixture", Scoop);
    let winget = remove("sharkdp.hexyl", Winget);
    assert_eq!(command(&scoop), "scoop uninstall pilot-fixture");
    assert_eq!(
        command(&winget),
        "winget uninstall --id sharkdp.hexyl --exact --source winget --disable-interactivity"
    );
    for request in [scoop, winget] {
        assert!(destructive(&request));
        assert!(notice(&request, false).is_some());
        assert_eq!(request_name(&request, true), "卸载");
    }
    let switch = Action::Reset {
        id: "main/Git@global".into(),
        version: Some("2.50.1".into()),
    }
    .on(Scoop);
    assert_eq!(command(&switch), "scoop reset Git@2.50.1");
    assert_eq!(target_name(&switch, true), "main/Git (全局) @ 2.50.1");
    assert_eq!(
        request_key(&switch).as_deref(),
        Some("scoop:main/git@global")
    );
    assert_eq!(request_name(&switch, false), "Switch version");
    let mdm = Action::InstallMdm.on(Winget);
    assert_eq!(
        request_key(&mdm).as_deref(),
        Some("winget:ahmednefzaoui.misterdownloadmanager")
    );
    assert!(command(&mdm).contains("--id AhmedNefzaoui.MisterDownloadManager --exact"));
    assert!(request_key(&Action::Sync.on(Scoop)).is_none());
}

#[test]
fn discovery_prefers_an_installed_target_and_honors_explicit_source_constraints() {
    let id = "@scope/tool";
    let local = Inventories::from([
        (Npm, inventory(Npm, vec![])),
        (Pnpm, inventory(Pnpm, vec![record(id, "1.0.0")])),
    ]);
    let online = Inventories::from([(Npm, inventory(Npm, vec![record(id, "2.0.0")]))]);
    let mut idx = index(&local, &online);
    let npm = "npm:prefix-npm:@scope/tool";
    let stars = HashSet::from([npm.to_owned()]);
    let chosen = |q, selected| {
        let list = idx.view(q, &discovery(), &stars, selected);
        assert_eq!(list.visible.len(), 1);
        idx.rows[list.visible[0]].manager
    };
    assert_eq!(chosen(id, None), Pnpm);
    assert_eq!(chosen(id, Some(npm)), Npm);
    assert_eq!(chosen("ecosystem:npm is:starred", None), Npm);
    assert_eq!(chosen("source:pnpm", Some(npm)), Pnpm);
    let row = idx.find(npm).unwrap();
    assert_eq!(
        command(&row.request(Op::Install).unwrap()),
        "npm install --global @scope/tool@2.0.0"
    );
    idx.block(Npm);
    assert!(!idx.find(npm).unwrap().can(Op::Install));
    assert!(
        idx.find("pnpm:prefix-pnpm:@scope/tool")
            .unwrap()
            .can(Op::Uninstall)
    );
}

// Use real scanner input so Scoop's per-scope IDs, permissions and cache data
// exercise the same public boundary that the desktop consumes.
fn manifests() -> Catalog {
    let root = tempfile::tempdir().unwrap();
    let write = |path: &str, json: &str| {
        let file = root.path().join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, json).unwrap();
    };
    write("apps/scoop/current/bin/scoop.ps1", "");
    let release = r#"{"version":"2","url":"https://example.test/file"}"#;
    for name in ["git", "cli", "scoop", "node"] {
        write(&format!("buckets/main/bucket/{name}.json"), release);
    }
    for name in ["git", "cli"] {
        write(&format!("buckets/extras/bucket/{name}.json"), release);
    }
    for path in ["apps/git", "global/apps/git", "apps/node", "apps/removed"] {
        write(
            &format!("{path}/current/manifest.json"),
            r#"{"version":"1"}"#,
        );
        let install = if path == "apps/node" {
            r#"{"bucket":"main","hold":true}"#
        } else {
            r#"{"bucket":"main"}"#
        };
        write(&format!("{path}/current/install.json"), install);
    }
    write("apps/node/0.5/install.json", "{}");
    write("cache/git#1#first", "123");
    write("cache/git#2#second", "12345");
    let mut env = Environment::at(root.path());
    env.powershell = Some("pwsh.exe".into());
    env.arch = "64bit".into();
    env.admin = false;
    Scanner::default().scan(env)
}

#[test]
fn scoop_scope_and_write_permissions_are_distinct_from_update_candidates() {
    let mut catalog = manifests();
    let local = Inventories::new();
    let settings = Settings::default();
    let idx = Index::build(Some(&catalog), &settings, &local, &local);
    let git = idx.find("scoop:main/git").unwrap();
    assert_eq!(git.size, 8);
    assert!(!git.can(Op::Reset));
    assert_eq!(
        command(&git.request(Op::Update).unwrap()),
        "scoop update git"
    );
    assert_eq!(git.status, Status::Update);
    let global = idx.find("scoop:main/git@global").unwrap();
    assert_eq!(global.status, Status::Update);
    assert!(!global.updatable() && !global.can(Op::Uninstall));
    assert_eq!(
        command(&global.request(Op::Download).unwrap()),
        "scoop download main/git"
    );
    assert!(global.warning(false).unwrap().contains("Administrator"));
    assert!(!idx.find("scoop:extras/git").unwrap().can(Op::Install));
    assert!(!idx.find("scoop:main/scoop").unwrap().can(Op::Install));
    let held = idx.find("scoop:main/node").unwrap();
    assert_eq!(held.status, Status::Held);
    assert!(!held.updatable() && held.can(Op::Unhold));
    assert!(held.can(Op::Cleanup) && held.can(Op::Reset));
    let missing = idx.find("scoop:main/removed").unwrap();
    assert_eq!(missing.status, Status::Missing);
    assert!(missing.can(Op::Uninstall));
    let starred = HashSet::from([git.key.clone()]);
    assert_eq!(
        idx.view(
            "arch:x64 is:starred manager:scoop",
            &discovery(),
            &starred,
            None
        )
        .visible
        .len(),
        1
    );
    assert_eq!(
        idx.view(
            "is:global is:installed",
            &Filters::default(),
            &starred,
            None
        )
        .visible
        .len(),
        1
    );
    let rows = idx.view(
        "bucket:main arch:64bit",
        &Filters {
            view: View::Updates,
            ..Default::default()
        },
        &starred,
        None,
    );
    assert_eq!(rows.visible.len(), 3);
    assert_eq!(
        rows.visible
            .iter()
            .filter(|&&i| idx.rows[i].updatable())
            .count(),
        1
    );
    let cli = idx.find("scoop:main/cli").unwrap();
    let other = idx.find("scoop:extras/cli").unwrap();
    assert!(cli.can(Op::Install) && other.can(Op::Install));
    assert_eq!(conflicting_destination(&[cli, other]), Some("cli".into()));
    let sources = sources(Some(&catalog), &settings, &local);
    assert_eq!(
        sources.iter().find(|s| s.name == "main").unwrap().installed,
        4
    );
    catalog.environment.admin = true;
    let idx = Index::build(Some(&catalog), &settings, &local, &local);
    let global = idx.find("scoop:main/git@global").unwrap();
    assert_eq!(
        command(&global.request(Op::Update).unwrap()),
        "scoop update git --global"
    );
    catalog.environment.powershell = None;
    let idx = Index::build(Some(&catalog), &settings, &local, &local);
    assert!(!idx.find("scoop:main/git").unwrap().can(Op::Update));
}

#[test]
fn only_unambiguous_windows_twins_are_grouped_and_the_native_target_stays_selectable() {
    let mut app = record("Willow [abc]", "1.0");
    app.name = "Willow".into();
    app.program = Some(scoop_engine::WindowsProgram::example("Willow", false));
    let mut other = record("Studio.Willow", "1.0");
    other.name = "Willow".into();
    let mut local = Inventories::from([
        (Windows, inventory(Windows, vec![app.clone()])),
        (Winget, inventory(Winget, vec![other])),
    ]);
    let idx = index(&local, &Inventories::new());
    let f = Filters::default();
    let view = idx.view("", &f, &HashSet::new(), None);
    assert_eq!(view.visible.len(), 1);
    assert_eq!(idx.rows[view.visible[0]].manager, Winget);
    let windows = &idx.rows[view.related[&view.visible[0]][1]];
    assert_eq!(windows.manager, Windows);
    assert_eq!(windows.display_id(), "Willow");
    assert_eq!(windows.size, 36 * 1024 * 1024);
    assert!(windows.date_key() > 0);
    let paired = &idx.rows[view.visible[0]];
    assert_eq!(paired.size, windows.size);
    assert_eq!(paired.installed_on, windows.installed_on);
    assert_eq!(paired.display_id(), "Studio.Willow");
    assert!(paired.program.is_none());
    assert!(windows.can(Op::Uninstall) && !windows.can(Op::Update));
    assert_eq!(
        idx.view("", &f, &HashSet::new(), Some(&windows.key))
            .visible,
        vec![1]
    );
    assert_eq!(
        idx.view("manager:windows", &f, &HashSet::new(), None)
            .visible,
        vec![1]
    );
    app.id = "Willow [other]".into();
    app.program = Some(scoop_engine::WindowsProgram::example("Willow", true));
    local.get_mut(&Windows).unwrap().packages.push(app);
    let idx = index(&local, &Inventories::new());
    assert_eq!(idx.view("", &f, &HashSet::new(), None).visible.len(), 3);
    assert!(!idx.rows.last().unwrap().can(Op::Uninstall));
    assert!(
        !sources(None, &Settings::default(), &local)
            .iter()
            .any(|s| s.manager == Windows)
    );
}
