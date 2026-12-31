//! Recreate the proposed action from the current row. A search result, a
//! rescan or a settings change can make a formerly writable row read-only.
use super::{Action, Pilot, Request, Row};
use crate::catalog::{self, Op};
use gpui::Context;
use scoop_engine::{CacheFile, Catalog};
use std::{
    collections::HashSet,
    sync::{Arc, Weak},
};

pub(super) fn still_offered(row: &Row, request: &Request) -> bool {
    let op = match &request.action {
        Action::Install { .. } => Op::Install,
        Action::Update { .. } => Op::Update,
        Action::Uninstall { .. } => Op::Uninstall,
        Action::Download { .. } => Op::Download,
        Action::Hold { .. } => Op::Hold,
        Action::Unhold { .. } => Op::Unhold,
        Action::Cleanup { .. } => Op::Cleanup,
        Action::Reset { .. } => Op::Reset,
        _ => return false,
    };
    let Some(mut current) = row.request(op) else {
        return false;
    };
    if let Action::Reset {
        version: Some(version),
        ..
    } = &request.action
    {
        if !row.previous.contains(version) {
            return false;
        }
        current.action = Action::Reset {
            id: row.id.clone(),
            version: Some(version.clone()),
        };
    }
    &current == request
}

fn cache_matches(current: &[CacheFile], requested: &[CacheFile]) -> bool {
    let mut known: HashSet<_> = current.iter().collect();
    !requested.is_empty() && requested.iter().all(|f| known.remove(f))
}

pub(super) fn unchanged_catalog(
    snapshot: &Option<Weak<Catalog>>,
    current: Option<&Arc<Catalog>>,
) -> bool {
    snapshot
        .as_ref()
        .is_none_or(|old| current.is_some_and(|c| old.ptr_eq(&Arc::downgrade(c))))
}

impl Pilot {
    pub(crate) fn changed_target(&mut self, cx: &mut Context<Self>) {
        self.notify(
            self.t(
                "软件包、安装位置或软件源已更改，请刷新后重新选择。",
                "The package, installation or source changed. Refresh and select it again.",
            ),
            cx,
        )
    }

    pub(crate) fn request_context_matches(&self, req: &Request) -> bool {
        if req.source.as_ref() != self.settings.manager_sources.get(&req.manager) {
            return false;
        }
        match &req.action {
            Action::Sync => self.source_sync(req.manager).as_ref() == Some(req),
            Action::AddBucket { .. } | Action::RemoveBucket { .. } => {
                self.can_manage_source(req.manager)
            }
            Action::ClearCache { files } => {
                self.ready(req.manager)
                    && self
                        .catalog
                        .as_ref()
                        .is_some_and(|c| cache_matches(&c.cache, files))
            }
            _ => {
                let installed = self
                    .inventories
                    .get(&req.manager)
                    .and_then(|inv| inv.instance.as_ref());
                self.ready(req.manager) && installed.map(|i| &i.key) == req.instance.as_ref()
            }
        }
    }
    pub(super) fn request_available(&self, req: &Request) -> bool {
        self.request_context_matches(req)
            && (req.action.package_id().is_none()
                || self.target_row(req).is_some_and(|row| {
                    !self.library.active.contains(&row.key) && still_offered(row, req)
                }))
    }
    pub(super) fn target_row(&self, req: &Request) -> Option<&Row> {
        self.library.index.find(&catalog::request_key(req)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{catalog::Index, demo::Demo};
    use scoop_engine::{Inventory, ManagerId, Record, Settings};

    #[test]
    fn a_new_catalog_invalidates_the_prior_review_even_with_the_same_package_names() {
        let (list, _) = Demo::default().load();
        let mut catalog = Arc::new(list);
        let snapshot = Some(Arc::downgrade(&catalog));
        assert!(unchanged_catalog(&snapshot, Some(&catalog)));
        Arc::make_mut(&mut catalog).scanned_at += 1;
        assert!(!unchanged_catalog(&snapshot, Some(&catalog)));
        assert!(!unchanged_catalog(&snapshot, None));
        assert!(unchanged_catalog(&None, Some(&catalog)));
    }

    #[test]
    fn a_search_detecting_multiple_installations_revokes_the_open_action() {
        let entry = Record {
            id: "acme.tool".into(),
            name: "Example".into(),
            version: "1.0".into(),
            available: Some("2.0".into()),
            ..Default::default()
        };
        let inventory = Inventory {
            packages: vec![entry.clone()],
            ..Default::default()
        };
        let manager = ManagerId::Winget;
        let locals = [(manager, inventory)].into();
        let index = Index::build(None, &Settings::default(), &locals, &Default::default());
        let req = index.rows[0].request(Op::Uninstall).unwrap();
        assert!(still_offered(&index.rows[0], &req));
        let duplicate = Record {
            multiple: true,
            ..entry
        };
        let hits = Inventory {
            packages: vec![duplicate],
            ..Default::default()
        };
        let new_index = Index::build(
            None,
            &Settings::default(),
            &locals,
            &[(manager, hits)].into(),
        );
        assert_eq!(new_index.rows[0].latest, index.rows[0].latest);
        assert!(!still_offered(&new_index.rows[0], &req));
    }

    #[test]
    fn cache_deletion_is_bound_to_each_checked_file() {
        let (catalog, _) = Demo::default().load();
        let first = catalog.cache[0].clone();
        let mut changed = first.clone();
        changed.modified += 1;
        assert!(cache_matches(&catalog.cache, std::slice::from_ref(&first)));
        assert!(!cache_matches(&catalog.cache, &[]));
        assert!(!cache_matches(&catalog.cache, &[changed]));
        assert!(!cache_matches(&catalog.cache, &[first.clone(), first]));
    }
}
