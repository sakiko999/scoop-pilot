use super::{Group, Index, ManagerId, Saved, Sort, Status, View, Workspace, fs};

fn library() -> Workspace {
    let (catalog, inventories) = crate::demo::Demo::default().load();
    let mut workspace = Workspace::new(None);
    workspace.index = Index::build(
        Some(&catalog),
        &Default::default(),
        &inventories,
        &Default::default(),
    );
    workspace.list("");
    workspace
}

#[test]
fn folded_packages_are_excluded_from_keyboard_and_batch_operations() {
    let mut w = library();
    let ix = w.shown[0];
    assert_eq!(w.index.rows[ix].status, Status::Update);
    w.select(ix, false, false);
    w.toggle(ix);
    let all_updates = w.updates.clone();
    assert!(!all_updates.is_empty());
    w.toggle_section("update");
    assert!(w.focused.is_none());
    assert!(w.checked.is_empty());
    assert_eq!(w.updates, all_updates);
    w.toggle_all();
    assert!(!w.checked.is_empty());
    assert!(!w.checked.contains(&ix));
    assert!(
        w.checked
            .iter()
            .all(|&i| w.index.rows[i].status != Status::Update)
    );
    w.move_to("home", false);
    assert_eq!(w.focused_index(), w.shown.first().copied());
    w.toggle_section("update");
    assert!(!w.checked.contains(&ix));
}

#[test]
fn range_selection_follows_display_order_excluding_collapsed_groups() {
    let mut w = library();
    w.filters.group = Group::Manager;
    w.list("");
    let middle = w.listing.groups[1].clone();
    w.toggle_section(&middle.key);
    w.move_to("home", false);
    w.move_to("end", true);
    assert_eq!(w.checked, w.shown);
    assert!(middle.entries.iter().all(|i| !w.checked.contains(i)));
    w.clear_marks();
    w.move_to("home", false);
    w.move_to("down", true);
    assert_eq!(w.checked, w.shown[0..2]);
}

#[test]
fn query_only_applies_visible_marks_and_scope_keeps_sorting() {
    let mut w = library();
    let git = w.shown_index("scoop:main/git").unwrap();
    let second = w.shown_index("winget:microsoft.powertoys").unwrap();
    w.toggle(git);
    w.toggle(second);
    w.list("manager:winget");
    assert_eq!(w.checked, [second]);
    w.list("");
    assert_eq!(w.checked.len(), 2);
    w.filters.manager = Some(ManagerId::Winget);
    w.filters.sort = Sort::Latest;
    w.filters.desc = true;
    w.switch(View::Catalog);
    w.list("");
    assert!(w.marks.is_empty() && w.checked.is_empty());
    assert_eq!(w.filters.sort, Sort::Latest);
    assert!(w.filters.desc);
    assert_eq!(w.filters.manager, Some(ManagerId::Winget));
    assert_eq!(w.filters.group, Group::None);
}

#[test]
fn workspace_file_recovers_from_damage_and_restores_exact_keys() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("workspace.json");
    fs::write(&file, b"broken").unwrap();
    let mut saved = Saved::read(Some(dir.path()));
    assert!(saved.stars.is_empty());
    saved.stars.insert("npm:some-global-prefix:eslint".into());
    saved.extended = true;
    saved.grouping[View::Installed as usize] = Some("manager".into());
    saved.write(dir.path()).unwrap();
    let mut restored = Workspace::new(Some(dir.path()));
    assert_eq!(restored.saved.stars, saved.stars);
    assert!(restored.saved.extended);
    assert_eq!(restored.filters.group, Group::Manager);
    restored.switch(View::Updates);
    assert_eq!(restored.filters.group, Group::Status);
    assert!(Workspace::new(None).saved.stars.is_empty());
}
