use super::{Action, ManagerId, Phase, Task, VecDeque, changes, same_installation};

fn job(id: u64, phase: Phase) -> Task {
    let mut t = Task::new(id, Action::Sync.on(ManagerId::Winget));
    t.phase = phase;
    t.finished = (!phase.active()).then_some(id * 10);
    t
}

#[test]
fn a_task_that_finishes_before_the_first_snapshot_is_not_lost_or_replayed() {
    let after = VecDeque::from([job(1, Phase::Succeeded)]);
    let delta = changes(&VecDeque::new(), &after);
    assert!(delta.finished.contains(&ManagerId::Winget));
    assert_eq!(delta.completion, Some(1));
    let next = changes(&after, &after);
    assert!(next.finished.is_empty());
    assert_eq!(next.completion, None);
}

#[test]
fn coalesced_notices_prioritize_failures_and_report_success_only_at_end() {
    let queued = VecDeque::from([job(2, Phase::Queued), job(1, Phase::Running)]);
    let mut now = VecDeque::from([job(2, Phase::Running), job(1, Phase::Succeeded)]);
    let delta = changes(&queued, &now);
    assert!(!delta.busy_changed);
    assert_eq!(delta.completion, None);
    now[0] = job(2, Phase::Succeeded);
    assert_eq!(changes(&queued, &now).completion, Some(2));
    now[1] = job(1, Phase::Failed);
    let delta = changes(&queued, &now);
    assert!(delta.busy_changed);
    assert_eq!(delta.completion, Some(1));
}

#[test]
fn pruning_a_just_completed_job_still_refreshes_the_installation() {
    let last = VecDeque::from([job(1, Phase::Running)]);
    let delta = changes(&last, &VecDeque::new());
    assert!(delta.busy_changed);
    assert!(delta.finished.contains(&ManagerId::Winget));
    assert!(delta.completion.is_none());
}

#[test]
fn only_identical_physical_roots_within_an_ecosystem_share_writes() {
    use ManagerId::{Bun, Cargo, Npm, Pnpm};
    let (_, mut inv) = crate::demo::Demo::default().load();
    assert!(!same_installation(&inv, Npm, Bun));
    assert!(same_installation(&inv, Npm, Npm));
    let root = inv[&Npm].instance.as_ref().unwrap().root_key.clone();
    for id in [Bun, Cargo] {
        inv.get_mut(&id)
            .unwrap()
            .instance
            .as_mut()
            .unwrap()
            .root_key
            .clone_from(&root);
    }
    assert!(same_installation(&inv, Npm, Bun));
    assert!(!same_installation(&inv, Npm, Pnpm));
    assert!(!same_installation(&inv, Npm, Cargo));
    assert!(!same_installation(&Default::default(), Npm, Pnpm));
}
