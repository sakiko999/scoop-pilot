//! Uninstall results live beside the existing package cache. Files and
//! registry values are reviewed together and always start unselected.
mod panel;
use crate::{Dialog, Page, Pilot, ui::*};
use gpui::{Context, ListAlignment, ListState, Window, px};
use scoop_engine::{
    Phase, Task,
    leftovers::{Change, Evidence, Finding, Kind as ItemKind, Outcome, Report},
};
use std::collections::{HashSet, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Tab {
    #[default]
    Leftovers,
    Cache,
    Quarantine,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Filter {
    #[default]
    All,
    Files,
    Registry,
}

enum Scan {
    Name(String),
    Task(u64),
    Broken,
    History,
}

pub(crate) struct Plan {
    change: Change,
    items: Vec<Finding>,
    scroll: ListState,
}

impl Plan {
    #[cfg(any(windows, feature = "ui-test"))]
    pub fn resize(&self, scale: crate::TextScale) {
        reflow_rows(&self.scroll, scale.extent(74., 42.))
    }
    pub fn label(&self, zh: bool) -> &'static str {
        let (cn, en) = match self.change {
            Change::Quarantine => ("移入隔离区", "Quarantine"),
            Change::Restore => ("恢复", "Restore"),
            Change::Purge => ("永久删除", "Delete forever"),
        };
        if zh { cn } else { en }
    }
    pub fn permanent(&self) -> bool {
        self.change == Change::Purge
    }
    pub fn heading(&self, zh: bool) -> String {
        let n = self.items.len();
        let unit = if n == 1 { "item" } else { "items" };
        match (zh, self.change) {
            (true, Change::Quarantine) => format!("隔离 {n} 项残留"),
            (true, Change::Restore) => format!("恢复 {n} 项"),
            (true, Change::Purge) => format!("永久删除 {n} 项"),
            (false, Change::Quarantine) => format!("Quarantine {n} {unit}"),
            (false, Change::Restore) => format!("Restore {n} {unit}"),
            (false, Change::Purge) => format!("Delete {n} {unit} forever"),
        }
    }
    fn warning(&self, zh: bool) -> &'static str {
        let (cn, en) = match self.change {
            Change::Quarantine => (
                "请核对是否包含个人文件或其他应用共用的数据。隔离后可恢复。",
                "Check for personal or shared files. Quarantine is reversible.",
            ),
            Change::Restore => (
                "恢复到原位置。若目标已存在，将跳过该项并保留备份。",
                "Restore to the original location. Existing files and keys will be skipped and the backup will be kept.",
            ),
            Change::Purge => (
                "下列备份将被永久删除，无法从隔离区恢复。请确认不再需要其中的数据。",
                "This permanently removes the selected backups. They cannot be restored from quarantine.",
            ),
        };
        if zh { cn } else { en }
    }
}

pub(super) struct Cleanup {
    tab: Tab,
    filter: Filter,
    live: Report,
    saved: Report,
    pub busy: bool,
    marks: HashSet<String>,
    visible: Vec<usize>,
    query: String,
    scroll: ListState,
    latest: u64,
    info: Option<String>,
}

impl Default for Cleanup {
    fn default() -> Self {
        Self {
            tab: Tab::default(),
            filter: Filter::All,
            live: Report::default(),
            saved: Report::default(),
            busy: false,
            marks: HashSet::new(),
            visible: Vec::new(),
            query: String::new(),
            scroll: ListState::new(0, ListAlignment::Top, px(110.)),
            latest: 0,
            info: None,
        }
    }
}
impl Cleanup {
    pub fn enter(&mut self) {
        self.switch(Tab::Leftovers);
    }
    pub fn count(&self) -> usize {
        self.live.items.len()
    }
    pub fn on_leftovers(&self) -> bool {
        self.tab == Tab::Leftovers
    }
    pub fn in_history(&self) -> bool {
        self.tab == Tab::Quarantine
    }
    fn report(&self) -> &Report {
        if self.in_history() {
            &self.saved
        } else {
            &self.live
        }
    }
    fn switch(&mut self, tab: Tab) {
        self.tab = tab;
        self.filter = Filter::All;
        self.query.clear();
        self.info = None;
        self.rebuild();
    }
    pub fn filter(&mut self, query: &str) {
        let query = query.trim().to_lowercase();
        if query != self.query {
            self.query = query;
            self.rebuild()
        }
    }
    fn rebuild(&mut self) {
        self.marks.clear();
        self.visible = self
            .report()
            .items
            .iter()
            .enumerate()
            .filter(|(_, v)| {
                (self.filter == Filter::All || (self.filter == Filter::Registry) == v.is_registry())
                    && (self.query.is_empty()
                        || v.app.to_lowercase().contains(&self.query)
                        || v.path.to_lowercase().contains(&self.query))
            })
            .map(|(i, _)| i)
            .collect();
        self.scroll.reset(self.visible.len());
    }
    fn receive_report(&mut self, report: Report) {
        // Replace stale stamps. A later operation must never inherit selection.
        let scanned: HashSet<_> = report.scanned.iter().map(|n| n.to_lowercase()).collect();
        self.live.scanned.clear();
        self.live.skipped = 0;
        self.live.issues.clear();
        let paths: HashSet<_> = report.items.iter().map(|v| v.path.to_lowercase()).collect();
        self.live.items.retain(|i| {
            !scanned.contains(&i.app.to_lowercase()) && !paths.contains(&i.path.to_lowercase())
        });
        self.live.extend(report);
        if self.on_leftovers() {
            self.rebuild();
        }
    }
    pub fn receive(&mut self, tasks: &VecDeque<Task>) {
        for t in tasks.iter().rev() {
            if t.id > self.latest
                && t.phase == Phase::Succeeded
                && let Some(report) = &t.leftovers
            {
                self.latest = t.id;
                self.receive_report((**report).clone());
            }
        }
    }
    #[cfg(feature = "ui-test")]
    pub fn row_for(&self, path: &std::path::Path) -> Option<usize> {
        self.visible
            .iter()
            .position(|&i| std::path::Path::new(&self.report().items[i].path) == path)
    }
    #[cfg(feature = "ui-test")]
    pub fn selected_count(&self) -> usize {
        self.selected().count()
    }
    fn toggle(&mut self, id: &str) {
        if !self.busy
            && !self.marks.remove(id)
            && self.marks.len() < 2000
            && self
                .visible
                .iter()
                .map(|&i| &self.report().items[i])
                .any(|f| !f.needs_admin && f.identifier() == id)
        {
            self.marks.insert(id.to_owned());
        }
    }
    fn selectable(&self) -> usize {
        self.visible
            .iter()
            .filter(|&&i| !self.report().items[i].needs_admin)
            .count()
    }
    fn toggle_all(&mut self) {
        if self.busy {
            return;
        }
        if self.selectable().min(2000) == self.marks.len() {
            self.marks.clear();
            return;
        }
        self.marks = self
            .visible
            .iter()
            .map(|&i| &self.report().items[i])
            .filter(|i| !i.needs_admin)
            .take(2000)
            .map(|i| i.identifier().to_owned())
            .collect()
    }
    fn selected(&self) -> impl Iterator<Item = &Finding> {
        self.visible
            .iter()
            .map(|&i| &self.report().items[i])
            .filter(|i| !i.needs_admin && self.marks.contains(i.identifier()))
    }
    // A user can keep app data without moving it. Only affect the current
    // results. A later explicit scan may find the same paths again.
    fn keep(&mut self) {
        if self.busy || !self.on_leftovers() {
            return;
        }
        let keep: HashSet<_> = self
            .visible
            .iter()
            .copied()
            .filter(|&i| {
                self.marks.is_empty() || self.marks.contains(self.live.items[i].identifier())
            })
            .collect();
        let mut n = 0;
        self.live.items.retain(|_| {
            let retain = !keep.contains(&n);
            n += 1;
            retain
        });
        self.info = None;
        self.rebuild()
    }
    fn plan(&self, change: Change) -> Option<Plan> {
        if self.busy
            || (change == Change::Quarantine) != self.on_leftovers()
            || self.tab == Tab::Cache
        {
            return None;
        }
        let items: Vec<_> = self.selected().cloned().collect();
        if !(1..=2000).contains(&items.len()) {
            return None;
        }
        Some(Plan {
            change,
            scroll: ListState::new(items.len() + 1, ListAlignment::Top, px(110.)),
            items,
        })
    }
    fn complete(&mut self, change: Change, done: &[String], history: Report) {
        let keys = done.iter().map(String::as_str).collect::<HashSet<_>>();
        if change == Change::Quarantine {
            self.live.items.retain(|v| !keys.contains(v.identifier()));
        }
        self.saved = history;
        self.rebuild()
    }
}

pub(super) fn example(app: &str, broken: bool) -> Report {
    let mut items = vec![
        Finding::example(
            app,
            format!(r"C:\Users\Pilot\AppData\Roaming\{app}"),
            ItemKind::Data,
            Evidence::Name,
            12_411_220,
        ),
        Finding::example(
            app,
            format!(r"C:\Users\Pilot\AppData\Local\{app}"),
            ItemKind::Data,
            Evidence::Name,
            2_156_328,
        ),
        Finding::example(
            app,
            format!(r"C:\Users\Pilot\Desktop\{app}.lnk"),
            ItemKind::Shortcut,
            Evidence::Name,
            1823,
        ),
        Finding::example(
            app,
            format!(r"HKCU\Software\Willow Studio\{app}"),
            ItemKind::Registry,
            Evidence::Publisher,
            2060,
        ),
    ];
    if broken {
        items.insert(
            0,
            Finding::example(
                app,
                format!(r"HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\{app}"),
                ItemKind::Registration,
                Evidence::Broken,
                1400,
            ),
        );
    }
    Report {
        scanned: vec![app.to_owned()],
        items,
        ..Default::default()
    }
}

impl Pilot {
    pub(crate) fn open_leftovers(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Cache, w, cx);
        cx.notify()
    }
    pub(crate) fn scan_registered(&mut self, name: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.open_leftovers(w, cx);
        self.set_query(name, w, cx);
        self.start_scan(Scan::Name(name.into()), cx);
    }
    pub(crate) fn scan_task(&mut self, id: u64, w: &mut Window, cx: &mut Context<Self>) {
        self.open_leftovers(w, cx);
        self.start_scan(Scan::Task(id), cx)
    }
    pub(crate) fn scan_by_name(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let term = self.query.trim().to_string();
        if term.is_empty() {
            self.search.update(cx, |s, cx| s.focus(w, cx));
            self.notify(
                self.t(
                    "在上方输入已卸载软件的完整名称，再按 Enter",
                    "Enter the exact uninstalled app name above and press Enter",
                ),
                cx,
            );
            return;
        }
        w.focus(&self.focus, cx);
        self.start_scan(Scan::Name(term), cx)
    }
    fn show_part(&mut self, part: Tab, w: &mut Window, cx: &mut Context<Self>) {
        if self.cleanup.busy {
            return;
        }
        self.toast = None;
        self.cleanup.switch(part);
        self.set_query("", w, cx);
        w.focus(&self.focus, cx);
        if part == Tab::Quarantine {
            self.start_scan(Scan::History, cx)
        }
        cx.notify()
    }
    fn start_scan(&mut self, mode: Scan, cx: &mut Context<Self>) {
        if self.cleanup.busy {
            return;
        }
        self.cleanup.busy = true;
        self.cleanup.info = None;
        self.cleanup.marks.clear();
        let history = matches!(mode, Scan::History);
        if self.demo {
            let result = match mode {
                Scan::Name(name) if !name.eq_ignore_ascii_case("Willow Reader") => Report {
                    items: self
                        .cleanup
                        .live
                        .items
                        .iter()
                        .filter(|i| i.app.eq_ignore_ascii_case(&name))
                        .cloned()
                        .collect(),
                    scanned: vec![name],
                    ..Default::default()
                },
                Scan::Broken | Scan::Name(_) => example("Willow Reader", true),
                Scan::Task(id) => self
                    .tasks
                    .iter()
                    .find(|t| t.id == id)
                    .and_then(|t| t.leftovers.as_deref())
                    .cloned()
                    .unwrap_or_default(),
                Scan::History => self.cleanup.saved.clone(),
            };
            self.got_scan(history, Ok(result), cx);
            return;
        }
        let Some(engine) = self.engine.clone() else {
            self.cleanup.busy = false;
            self.notify(self.t("引擎尚未就绪", "Engine unavailable"), cx);
            return;
        };
        Self::worker(
            cx,
            move || match mode {
                Scan::Name(name) => engine.scan_leftovers(&name),
                Scan::Task(id) => engine.scan_uninstalled(id),
                Scan::Broken => engine.broken_registrations(),
                Scan::History => Ok(engine.quarantine_history()),
            },
            move |this, result, cx| this.got_scan(history, result, cx),
        );
        cx.notify()
    }

    fn got_scan(&mut self, history: bool, result: Result<Report, String>, cx: &mut Context<Self>) {
        self.cleanup.busy = false;
        match result {
            Ok(mut report) => {
                if history {
                    self.cleanup.saved = report;
                } else {
                    if self.demo {
                        report
                            .items
                            .retain(|f| !self.cleanup.saved.items.iter().any(|s| s.path == f.path))
                    }
                    let n = report.items.len();
                    self.cleanup.info = Some(if self.zh() {
                        format!("本次扫描找到 {n} 项")
                    } else {
                        format!("{n} matches in this scan")
                    });
                    self.cleanup.receive_report(report)
                }
                self.cleanup.rebuild();
            }
            Err(msg) => {
                self.cleanup.info = Some(msg.clone());
                self.notify(msg, cx)
            }
        }
        cx.notify()
    }

    fn review_cleanup(&mut self, action: Change, cx: &mut Context<Self>) {
        if let Some(plan) = self.cleanup.plan(action) {
            self.dialog = Some(Dialog::Cleanup(Box::new(plan)));
            cx.notify()
        }
    }
    pub(crate) fn apply_cleanup(&mut self, plan: Plan, cx: &mut Context<Self>) {
        let change = plan.change;
        let current = self.cleanup.selected().collect::<Vec<_>>();
        if self.cleanup.busy
            || current.len() != plan.items.len()
            || !current
                .iter()
                .zip(&plan.items)
                .all(|(a, b)| a.matches_snapshot(b))
        {
            return self.changed_target(cx);
        }
        self.cleanup.busy = true;
        if self.demo {
            let mut history = self.cleanup.saved.clone();
            let mut result = Outcome::default();
            for mut item in plan.items {
                result.done.push(item.identifier().to_owned());
                match change {
                    Change::Quarantine => {
                        item.archived_at = Some(crate::millis());
                        history.items.insert(0, item);
                    }
                    Change::Restore | Change::Purge => {
                        history.items.retain(|i| i.path != item.path);
                        if change == Change::Restore {
                            item.archived_at = None;
                            self.cleanup.live.items.push(item);
                        }
                    }
                }
            }
            self.changed_cleanup(change, Ok((result, history)), cx);
            return;
        }
        let Some(engine) = self.engine.clone() else {
            self.cleanup.busy = false;
            return;
        };
        Self::worker(
            cx,
            move || {
                let outcome = engine.change_leftovers(change, &plan.items)?;
                Ok((outcome, engine.quarantine_history()))
            },
            move |this, result, cx| this.changed_cleanup(change, result, cx),
        );
        cx.notify()
    }

    fn changed_cleanup(
        &mut self,
        change: Change,
        result: Result<(Outcome, Report), String>,
        cx: &mut Context<Self>,
    ) {
        self.cleanup.busy = false;
        let (done, history) = match result {
            Ok(r) => r,
            Err(e) => {
                self.cleanup.marks.clear();
                self.cleanup.info = Some(e.clone());
                self.notify(e, cx);
                return;
            }
        };
        self.cleanup.complete(change, &done.done, history);
        let n = done.done.len();
        let label = match change {
            Change::Quarantine => self.t("已隔离", "Quarantined"),
            Change::Restore => self.t("已恢复", "Restored"),
            Change::Purge => self.t("已永久删除", "Deleted"),
        };
        self.cleanup.info = Some(format!("{label} {n}"));
        if !done.errors.is_empty() {
            let heading = if self.zh() {
                format!("完成 {n} 项，跳过 {} 项", done.errors.len())
            } else {
                format!("{n} completed, {} skipped", done.errors.len())
            };
            self.message(heading, done.errors.join("\n\n"), cx)
        }
        if n > 0 && !self.demo && change != Change::Purge {
            self.refresh(cx)
        }
        cx.notify()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoop_engine::{Action, ManagerId};
    use std::sync::Arc;
    fn removal(id: u64, name: &str) -> Task {
        let mut t = Task::new(
            id,
            Action::Uninstall {
                id: name.to_string(),
            }
            .on(ManagerId::Windows),
        );
        t.phase = Phase::Succeeded;
        t.leftovers = Some(Arc::new(example(name, false)));
        t
    }

    #[test]
    fn keep_only_dismisses_visible_records_and_never_changes_the_vault() {
        let mut c = Cleanup::default();
        c.receive(&VecDeque::from([removal(2, "Two"), removal(1, "One")]));
        c.enter();
        c.filter("One");
        let id = c.live.items[c.visible[0]].identifier().to_owned();
        c.toggle(&id);
        c.keep();
        assert_eq!(c.count(), 7);
        assert!(c.marks.is_empty());
        c.keep();
        assert_eq!(c.count(), 4);
        assert!(c.live.items.iter().all(|r| r.app == "Two"));
        c.saved = example("Notes", false);
        c.switch(Tab::Quarantine);
        c.toggle_all();
        c.keep();
        assert_eq!(c.count(), 4);
        assert_eq!(c.saved.items.len(), 4);
    }
    #[test]
    fn multiple_uninstalls_accumulate_and_prior_results_cannot_reappear() {
        let mut c = Cleanup::default();
        let tasks = VecDeque::from([removal(3, "Three"), removal(2, "Two"), removal(1, "One")]);
        c.receive(&tasks);
        c.enter();
        assert!(c.on_leftovers());
        assert_eq!(c.visible.len(), 12);
        c.filter("Three");
        c.toggle_all();
        assert_eq!(c.marks.len(), 4);
        let removed = c
            .selected()
            .map(|i| i.identifier().to_owned())
            .collect::<Vec<_>>();
        c.complete(Change::Quarantine, &removed, Report::default());
        c.receive(&tasks);
        assert_eq!(c.count(), 8);
        assert!(c.visible.is_empty());
        c.receive_report(Report {
            scanned: vec!["two".into()],
            ..Default::default()
        });
        c.filter("");
        assert_eq!(c.visible.len(), 4);
        assert!(c.selected().next().is_none());
        assert!(c.live.items.iter().all(|i| i.app == "One"));
    }

    #[test]
    fn filters_clear_selection_and_elevated_rows_cannot_enter_a_plan() {
        let mut c = Cleanup::default();
        let mut data = example("Notes", false);
        data.items[0].needs_admin = true;
        c.receive_report(data);
        c.enter();
        let id = c.live.items[0].identifier().to_owned();
        c.toggle(&id);
        assert!(c.plan(Change::Quarantine).is_none());
        c.toggle_all();
        assert_eq!(c.plan(Change::Quarantine).unwrap().items.len(), 3);
        assert!(c.plan(Change::Restore).is_none());
        assert!(c.plan(Change::Purge).is_none());
        c.filter("HKCU");
        assert!(c.marks.is_empty());
        assert_eq!(c.visible.len(), 1);
        c.toggle_all();
        assert!(c.selected().all(Finding::is_registry));
        c.busy = true;
        assert!(c.plan(Change::Quarantine).is_none());
        c.busy = false;
        c.saved = example("Notes", false);
        c.switch(Tab::Quarantine);
        assert!(c.plan(Change::Purge).is_none());
        c.toggle_all();
        assert!(c.plan(Change::Quarantine).is_none());
        assert!(c.plan(Change::Purge).unwrap().permanent());
        assert!(!c.plan(Change::Restore).unwrap().permanent());
    }

    #[test]
    fn repeated_scan_replaces_metadata_and_invalidates_the_current_plan() {
        let mut c = Cleanup::default();
        c.switch(Tab::Leftovers);
        c.receive_report(example("Notes", true));
        c.toggle_all();
        assert_eq!(c.marks.len(), 5);
        let mut next = example("Notes", false);
        next.items[1].needs_admin = true;
        c.receive_report(next);
        assert_eq!(c.count(), 4);
        assert!(c.marks.is_empty());
        assert_eq!(c.selectable(), 3);
    }
}
