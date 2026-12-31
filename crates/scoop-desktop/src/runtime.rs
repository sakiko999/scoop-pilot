//! Event-driven connection to the Rust engine. A blocking CLI runs on its own
//! worker so a slow index cannot stall text input, drawing, or another tool.
use crate::{
    Page, Pilot, Toast,
    catalog::{self, Index, Inventories, View},
    diagnostics,
};
use gpui::Context;
use scoop_engine::{DownloadState, Engine, ManagerId, Notice, Request, Settings, SpeedPoint};
use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Search {
    serial: u64,
    pub term: String,
    pub results: Inventories,
    pub pending: HashSet<ManagerId>,
    pub errors: HashMap<ManagerId, String>,
}
impl Search {
    pub fn clear(&mut self) {
        *self = Self {
            serial: self.serial.wrapping_add(1),
            ..Self::default()
        };
    }
}

impl Pilot {
    /// Keep the event loop and the renderer's shared executor free of external
    /// processes. Results return to the owning GPUI entity, if it still exists.
    pub(crate) fn worker<T: Send + 'static>(
        cx: &mut Context<Self>,
        work: impl FnOnce() -> Result<T, String> + Send + 'static,
        apply: impl FnOnce(&mut Self, Result<T, String>, &mut Context<Self>) + 'static,
    ) {
        let (send, recv) = async_channel::bounded(1);
        let spawned = std::thread::Builder::new()
            .name("package-query".into())
            .spawn(move || {
                let _ = send.send_blocking(work());
            });
        cx.spawn(async move |this, cx| {
            let result = match spawned {
                Ok(_) => recv
                    .recv()
                    .await
                    .unwrap_or_else(|_| Err("Package worker stopped".into())),
                Err(err) => Err(err.to_string()),
            };
            let _ = this.update(cx, |this, cx| apply(this, result, cx));
        })
        .detach();
    }
    pub(super) fn connect(&mut self, cx: &mut Context<Self>) {
        let Some(dir) = self.dir.clone() else {
            let (catalog, inventory) = self.preview.load();
            self.inventories = inventory;
            self.catalog = Some(Arc::new(catalog));
            self.reindex(cx);
            return;
        };
        self.loading = true;
        self.startup_error = None;
        let settings = self.settings.clone();
        let (send, changes) = async_channel::unbounded();
        Self::worker(
            cx,
            move || {
                Engine::new(dir, settings, move |event| {
                    let _ = send.try_send(event);
                })
                .map(Arc::new)
                .map_err(|e| e.to_string())
            },
            move |this, result, cx| {
                this.loading = false;
                match result {
                    Ok(engine) => {
                        this.engine = Some(engine);
                        this.sync_engine(true, cx);
                        diagnostics("Catalog initialized");
                    }
                    Err(error) => {
                        this.startup_error = Some(error);
                        cx.notify();
                    }
                }
            },
        );
        cx.spawn(async move |this, cx| {
            while let Ok(first) = changes.recv().await {
                let mut catalog = matches!(first, Notice::Catalog);
                while let Ok(msg) = changes.try_recv() {
                    catalog |= matches!(msg, Notice::Catalog);
                }
                if this
                    .update(cx, |this, cx| this.sync_engine(catalog, cx))
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }
    pub(crate) fn active_manager(&self, manager: ManagerId) -> bool {
        catalog::enabled(manager, &self.settings)
            && self
                .catalog
                .as_ref()
                .is_some_and(|c| c.environment.tool(manager).is_some())
    }
    pub(crate) fn ready(&self, manager: ManagerId) -> bool {
        self.active_manager(manager)
            && !self.refreshing
            && !self.pending.contains(&manager)
            && !self.errors.contains_key(&manager)
            && (manager.uses_catalog() || self.inventories.contains_key(&manager))
    }
    fn sync_engine(&mut self, catalog_changed: bool, cx: &mut Context<Self>) {
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let tasks = engine.tasks();
        let finished = tasks
            .iter()
            .filter(|t| {
                !t.phase.active()
                    && self
                        .tasks
                        .iter()
                        .any(|old| old.id == t.id && old.phase.active())
            })
            .map(|t| t.request.manager)
            .collect::<HashSet<_>>();
        self.tasks = tasks;
        // Progress notifications only update the task summary. In particular,
        // do not rebuild a large package index on every download sample.
        if catalog_changed || !finished.is_empty() {
            let catalog = engine.catalog();
            let rescan = self.catalog.is_none() || self.refreshing && catalog_changed;
            let previous = self.catalog.replace(catalog);
            if catalog_changed {
                self.refreshing = false;
            }
            for id in ManagerId::ALL {
                if id.uses_catalog() {
                    continue;
                }
                if !self.active_manager(id) {
                    self.forget(id);
                    continue;
                }
                let changed = previous.as_ref().and_then(|c| c.environment.tool(id))
                    != self.catalog.as_ref().and_then(|c| c.environment.tool(id));
                if rescan || changed || finished.contains(&id) {
                    if changed {
                        self.forget(id);
                    }
                    self.load_inventory(id, false, cx);
                }
            }
            self.reindex(cx);
        }
        cx.notify()
    }

    fn forget(&mut self, id: ManagerId) {
        *self.generations.entry(id).or_default() += 1;
        self.inventories.remove(&id);
        self.pending.remove(&id);
        self.errors.remove(&id);
        self.online.results.remove(&id);
        self.online.pending.remove(&id);
        self.online.errors.remove(&id);
    }
    fn load_inventory(&mut self, id: ManagerId, check: bool, cx: &mut Context<Self>) {
        if id.uses_catalog() || !self.active_manager(id) {
            return;
        }
        if self.demo {
            if check {
                self.preview.check(&mut self.inventories, id);
            }
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let generation = self.generations.entry(id).or_default();
        *generation += 1;
        let current = *generation;
        self.pending.insert(id);
        self.online.pending.remove(&id);
        self.online.results.remove(&id);
        self.errors.remove(&id);
        Self::worker(
            cx,
            move || engine.inventory(id, check),
            move |this, result, cx| {
                if this.generations.get(&id) != Some(&current) {
                    return;
                }
                this.pending.remove(&id);
                match result {
                    Ok(list) => {
                        this.inventories.insert(id, list);
                        if !this.online.term.is_empty() {
                            this.search_manager(id, cx);
                        }
                    }
                    Err(message) => {
                        this.errors.insert(id, message);
                    }
                }
                this.reindex(cx);
            },
        )
    }
    pub(super) fn in_scope(&self, id: ManagerId) -> bool {
        if !self.active_manager(id) {
            return false;
        }
        let accepts =
            |source: &str| catalog::matches_source(id, source, &self.query, &self.library.filters);
        if id.uses_catalog() {
            return self.catalog.as_ref().is_some_and(|c| {
                if c.buckets.is_empty() {
                    accepts("")
                } else {
                    c.buckets.iter().any(|b| accepts(&b.name))
                }
            });
        }
        accepts(catalog::source_name(id, &self.settings))
    }
    pub(super) fn check_updates(&mut self, cx: &mut Context<Self>) {
        for id in ManagerId::ALL {
            if catalog::global_tools(id) && self.in_scope(id) && !self.pending.contains(&id) {
                self.load_inventory(id, true, cx);
            }
        }
        self.reindex(cx);
    }
    pub(crate) fn refresh(&mut self, cx: &mut Context<Self>) {
        if self.loading || self.refreshing {
            return;
        }
        self.last_refresh = Instant::now();
        if let Some(engine) = &self.engine {
            match engine.refresh() {
                Ok(()) => {
                    self.refreshing = true;
                    self.reindex(cx);
                }
                Err(err) => self.notify(err, cx),
            }
        } else if self.demo {
            if let Some(catalog) = &mut self.catalog {
                Arc::make_mut(catalog).scanned_at = crate::millis();
            }
            self.reindex(cx);
            self.notify(self.t("已刷新预览数据", "Preview refreshed"), cx);
        } else {
            self.connect(cx)
        }
    }
    pub(super) fn reindex(&mut self, cx: &mut Context<Self>) {
        let mut index = Index::build(
            self.catalog.as_deref(),
            &self.settings,
            &self.inventories,
            &self.online.results,
        );
        for id in ManagerId::ALL {
            if !self.ready(id) {
                index.block(id);
            }
        }
        self.library.index = index;
        self.relist(false, cx);
    }
    pub(super) fn query_changed(&mut self, cx: &mut Context<Self>) {
        let had_matches = !self.online.results.is_empty();
        self.online.clear();
        self.library.menu = None;
        if had_matches {
            self.reindex(cx)
        }
        if self.page == Page::Packages {
            self.library.focused = None;
            self.library.collapsed.clear();
            self.relist(true, cx);
        }
        cx.notify();
    }
    pub(super) fn search_online(&mut self, cx: &mut Context<Self>) {
        let term = catalog::search_text(&self.query);
        if term.is_empty() || self.page != Page::Packages {
            return;
        }
        self.change_view(View::Catalog, cx);
        self.online.clear();
        self.online.term = term;
        for manager in ManagerId::ALL {
            self.search_manager(manager, cx);
        }
        self.reindex(cx);
    }
    fn search_manager(&mut self, manager: ManagerId, cx: &mut Context<Self>) {
        if manager.uses_catalog()
            || !self.ready(manager)
            || !self.in_scope(manager)
            || self.online.pending.contains(&manager)
        {
            return;
        }
        let serial = self.online.serial;
        let generation = self.generations.get(&manager).copied();
        let key = self
            .inventories
            .get(&manager)
            .and_then(|i| i.instance.as_ref())
            .map(|i| i.key.clone());
        let term = self.online.term.clone();
        if self.demo {
            self.online
                .results
                .insert(manager, self.preview.search(manager, &term));
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        self.online.pending.insert(manager);
        Self::worker(
            cx,
            move || engine.search(manager, &term, key.as_deref()),
            move |this, result, cx| {
                if this.online.serial != serial
                    || this.generations.get(&manager).copied() != generation
                {
                    return;
                }
                this.online.pending.remove(&manager);
                this.online.errors.remove(&manager);
                match result {
                    Ok(items) => {
                        this.online.results.insert(manager, items);
                    }
                    Err(err) => {
                        this.online.errors.insert(manager, err);
                    }
                }
                this.reindex(cx);
            },
        );
    }
    pub(crate) fn configure(&mut self, next: Settings, cx: &mut Context<Self>) {
        if self.demo {
            if self
                .tasks
                .iter()
                .any(|t| t.phase.active() && !catalog::enabled(t.request.manager, &next))
            {
                return self.notify(
                    self.t(
                        "请等任务完成后再停用包管理器",
                        "Wait for pending tasks to finish before disabling a manager",
                    ),
                    cx,
                );
            }
        } else {
            let Some(engine) = &self.engine else {
                return self.notify(self.t("引擎正在加载", "Engine is not ready"), cx);
            };
            if let Err(err) = engine.configure(next.clone()) {
                return self.notify(err, cx);
            }
        }
        let prev = std::mem::replace(&mut self.settings, next);
        if prev.reduce_motion != self.settings.reduce_motion {
            cx.set_reduce_motion(self.settings.reduce_motion);
        }
        if prev.theme != self.settings.theme || prev.language != self.settings.language {
            self.apply_theme(cx);
        }
        if prev.pinned != self.settings.pinned || prev.opaque != self.settings.opaque {
            self.host
                .apply(&self.settings, self.palette(cx).dark, self.force_opaque);
        }
        let mut changed = false;
        for id in ManagerId::ALL {
            if catalog::enabled(id, &prev) != catalog::enabled(id, &self.settings)
                || prev.manager_sources.get(&id) != self.settings.manager_sources.get(&id)
            {
                if !self.demo {
                    self.forget(id);
                    self.load_inventory(id, false, cx);
                }
                changed = true;
            }
        }
        let rescan = prev.root != self.settings.root
            || prev.cli != self.settings.cli
            || catalog::enabled(ManagerId::Scoop, &prev)
                != catalog::enabled(ManagerId::Scoop, &self.settings);
        if !self.demo && rescan {
            self.refreshing = true;
        }
        if changed || rescan {
            self.online.clear();
            self.reindex(cx);
        }
        cx.notify();
    }

    pub(super) fn enqueue(&mut self, batch: Vec<Request>, cx: &mut Context<Self>) {
        if batch.is_empty() {
            return;
        }
        let count = batch.len();
        let id = if self.demo {
            self.preview.enqueue(&mut self.tasks, batch);
            self.tasks.get(count - 1).map(|j| j.id)
        } else if let Some(engine) = &self.engine {
            match engine.enqueue(batch) {
                Ok(ids) => {
                    self.tasks = engine.tasks();
                    ids.first().copied()
                }
                Err(err) => return self.notify(err, cx),
            }
        } else {
            return;
        };
        self.library.clear_marks();
        self.relist(false, cx);
        self.toast = Some(Toast {
            message: if self.zh() {
                format!("已添加 {count} 项任务")
            } else {
                format!("{count} queued")
            },
            task: id,
            expires: Instant::now() + Duration::from_secs(4),
        });
        cx.notify();
    }
    pub(super) fn stop_task(&mut self, id: u64, cx: &mut Context<Self>) {
        if let Some(engine) = &self.engine {
            if let Err(e) = engine.cancel(id) {
                self.notify(e, cx)
            }
        } else if let Some(job) = self.tasks.iter_mut().find(|t| t.id == id) {
            self.preview.cancel(job);
        }
        cx.notify()
    }
    pub(super) fn purge_finished(&mut self, cx: &mut Context<Self>) {
        if let Some(engine) = &self.engine {
            engine.clear_history();
        }
        self.tasks.retain(|t| t.phase.active());
        cx.notify()
    }
    pub(crate) fn samples(&self, task: u64, file: u64) -> Vec<SpeedPoint> {
        // The samples in a snapshot are shared (Arc) and remain consistent with
        // the file summary even while the engine is ingesting another reading.
        self.tasks
            .iter()
            .find(|j| j.id == task)
            .and_then(|j| j.downloads.iter().find(|d| d.id == file))
            .map(|d| d.samples())
            .unwrap_or_default()
    }

    fn tick(&mut self, cx: &mut Context<Self>) -> Duration {
        let mut wait = Duration::from_millis(500);
        if self.demo
            && let Some(job) = self.tasks.iter_mut().rev().find(|j| j.phase.active())
        {
            wait = Duration::from_millis(200);
            if self.preview.advance(job, &self.settings) {
                if let Some(catalog) = &mut self.catalog {
                    self.preview
                        .apply(&job.request, Arc::make_mut(catalog), &mut self.inventories);
                }
                self.reindex(cx)
            }
            cx.notify()
        } else if self.page == Page::Downloads
            && self.tasks.iter().any(|j| {
                j.downloads
                    .front()
                    .is_some_and(|d| d.state == DownloadState::Downloading)
            })
        {
            cx.notify();
        }
        if self
            .toast
            .as_ref()
            .is_some_and(|t| t.expires <= Instant::now())
        {
            self.toast = None;
            cx.notify()
        }
        let minutes = self.settings.refresh_minutes;
        if minutes > 0
            && self.last_refresh.elapsed() >= Duration::from_secs(u64::from(minutes) * 60)
            && !self.tasks.iter().any(|t| t.phase.active())
        {
            self.refresh(cx);
        }
        wait
    }
    pub(super) fn start_clock(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            while let Ok(wait) = this.update(cx, |this, cx| this.tick(cx)) {
                cx.background_executor().timer(wait).await
            }
        })
        .detach();
    }
}
