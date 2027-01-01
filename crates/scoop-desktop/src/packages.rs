//! State shared by the installed, discovery, and update scopes of one workspace.
//! Row indices live exactly as long as their Index. Long-lived actions, marks and
//! menu targets use the full manager / installation / package key instead.
mod inspector;
mod menu;
mod table;
pub(crate) use table::date;
#[cfg(test)]
mod tests;
mod toolbar;

use crate::{
    Pilot,
    catalog::{self, Filters, Group, Index, Listing, Op, Row, Sort, Status, View},
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::scroll::ScrollableElement as _;
use scoop_engine::{ManagerId, Settings};
use serde::{Deserialize, Serialize};
use std::{collections::HashSet, fs, path::Path};
use tempfile::NamedTempFile;

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Saved {
    stars: HashSet<String>,
    extended: bool,
    grouping: [Option<String>; 3],
}

impl Saved {
    fn read(dir: Option<&Path>) -> Self {
        dir.and_then(|dir| fs::read(dir.join("workspace.json")).ok())
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }
    fn write(&self, dir: &Path) -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = NamedTempFile::new_in(dir)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(dir.join("workspace.json"))?;
        Ok(())
    }
    fn group(&self, view: View) -> Group {
        match self.grouping[view as usize].as_deref() {
            Some("source") => Group::Source,
            Some("manager") => Group::Manager,
            Some("none") => Group::None,
            Some("status") => Group::Status,
            _ if view == View::Catalog => Group::None,
            _ => Group::Status,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Line {
    Group(usize),
    Entry(usize),
    Installation(usize, usize),
}

#[derive(Default)]
pub(crate) struct Workspace {
    pub index: Index,
    pub filters: Filters,
    pub focused: Option<String>,
    pub marks: HashSet<String>,
    pub collapsed: HashSet<String>,
    pub menu: Option<menu::Menu>,
    listing: Listing,
    lines: Vec<Line>,
    // Exclude folded groups and nested read-only installation records from
    // range selection, keyboard focus, and batch actions.
    shown: Vec<usize>,
    expanded: HashSet<String>,
    saved: Saved,
    anchor: Option<String>,
    scroll: table::TableScroll,
    checked: Vec<usize>,
    updates: Vec<usize>,
    pub(super) active: HashSet<String>,
}

impl Workspace {
    pub fn new(dir: Option<&Path>) -> Self {
        let mut state = Self {
            saved: Saved::read(dir),
            ..Default::default()
        };
        state.reset_view(View::Installed);
        state
    }
    pub fn reset_view(&mut self, view: View) {
        self.filters = Filters::default();
        self.switch(view);
    }
    fn switch(&mut self, view: View) {
        self.filters.view = view;
        self.filters.group = self.saved.group(view);
        self.filters.status = None;
        self.marks.clear();
        self.anchor = None;
        self.focused = None;
        self.collapsed.clear();
        self.expanded.clear();
        self.menu = None;
    }
    fn select(&mut self, ix: usize, toggle: bool, shift: bool) {
        let key = self.index.rows[ix].key.clone();
        if shift
            && let Some(start) = self
                .anchor
                .as_deref()
                .and_then(|id| self.visible_position(id))
            && let Some(end) = self.visible_position(&key)
        {
            self.marks = self.shown[start.min(end)..=start.max(end)]
                .iter()
                .map(|&i| self.index.rows[i].key.clone())
                .collect();
        } else {
            if toggle {
                if self.marks.is_empty()
                    && let Some(last) = &self.focused
                    && *last != key
                {
                    self.marks.insert(last.clone());
                }
                self.toggle(ix);
            }
            self.anchor = Some(key.clone());
        }
        self.focused = Some(key);
        self.update_selection();
    }
    fn toggle(&mut self, ix: usize) {
        let key = &self.index.rows[ix].key;
        if !self.marks.remove(key) {
            self.marks.insert(key.clone());
        }
        self.anchor = Some(key.clone());
        self.update_selection();
    }
    fn visible_position(&self, key: &str) -> Option<usize> {
        self.shown
            .iter()
            .position(|&i| self.index.rows[i].key == key)
    }
    fn shown_index(&self, key: &str) -> Option<usize> {
        self.visible_position(key).map(|n| self.shown[n])
    }
    fn focused_index(&self) -> Option<usize> {
        self.shown_index(self.focused.as_ref()?)
    }
    fn update_selection(&mut self) {
        self.checked.clear();
        if !self.marks.is_empty() {
            self.checked.extend(
                self.shown
                    .iter()
                    .copied()
                    .filter(|&i| self.marks.contains(&self.index.rows[i].key)),
            );
        }
    }
    pub fn clear_marks(&mut self) {
        self.marks.clear();
        self.checked.clear();
    }
    fn toggle_all(&mut self) {
        self.marks.clear();
        if self.checked.len() != self.shown.len() {
            self.marks
                .extend(self.shown.iter().map(|&i| self.index.rows[i].key.clone()));
        }
        self.update_selection();
    }
    fn flatten(&mut self) {
        self.lines.clear();
        self.shown.clear();
        let heading = self.filters.group != Group::None
            && (self.filters.group != Group::Status || self.listing.groups.len() > 1);
        for (n, section) in self.listing.groups.iter().enumerate() {
            if heading {
                self.lines.push(Line::Group(n));
                if self.collapsed.contains(&section.key) {
                    continue;
                }
            }
            for &ix in &section.entries {
                self.shown.push(ix);
                self.lines.push(Line::Entry(ix));
                let item = &self.index.rows[ix];
                if self.expanded.contains(&item.key) {
                    self.lines
                        .extend((0..item.installations.len()).map(|i| Line::Installation(ix, i)));
                }
            }
        }
        self.scroll.items_changed(self.lines.len());
        if self.focused_index().is_none() {
            self.focused = None;
        }
        self.update_selection();
    }
    fn list(&mut self, query: &str) {
        self.listing = self.index.view_with_marks(
            query,
            &self.filters,
            &self.saved.stars,
            self.focused.as_deref(),
            &self.marks,
        );
        self.marks.retain(|key| self.index.find(key).is_some());
        self.updates.clear();
        self.updates
            .extend(self.listing.visible.iter().copied().filter(|&i| {
                let r = &self.index.rows[i];
                r.updatable() && !self.active.contains(&r.key)
            }));
        self.flatten();
    }
    fn toggle_section(&mut self, key: &str) {
        if !self.collapsed.remove(key) {
            self.collapsed.insert(key.to_owned());
        }
        self.flatten();
    }
    fn toggle_installations(&mut self, key: &str) {
        if !self.expanded.remove(key) {
            self.expanded.insert(key.to_owned());
        }
        self.flatten();
    }
    fn menu_disabled(&self, package: &Row) -> bool {
        self.active.contains(&package.key)
    }
    fn focused_line(&self) -> Option<usize> {
        let ix = self.focused_index()?;
        self.lines.iter().position(|l| *l == Line::Entry(ix))
    }
    fn reveal_focus(&self) {
        if let Some(position) = self.focused_line() {
            self.scroll.state.scroll_to_reveal_item(position);
        }
    }
    fn move_to(&mut self, key: &str, shift: bool) {
        let current = self.focused_line();
        let len = self.lines.len();
        let is_row = |&i: &usize| matches!(self.lines[i], Line::Entry(_));
        let found = match key {
            "home" => (0..len).find(is_row),
            "end" => (0..len).rev().find(is_row),
            "up" => (0..current.unwrap_or(len)).rev().find(is_row),
            "pageup" => (0..current.unwrap_or(len).saturating_sub(7).max(1).min(len))
                .rev()
                .find(is_row)
                .or_else(|| (0..len).find(is_row)),
            "pagedown" => (current.map_or(0, |i| i + 8)..len)
                .find(is_row)
                .or_else(|| (0..len).rev().find(is_row)),
            "enter" => current.or_else(|| (0..len).find(is_row)),
            _ => (current.map_or(0, |i| i + 1)..len).find(is_row),
        };
        if let Some(position) = found
            && let Line::Entry(i) = self.lines[position]
        {
            self.select(i, false, shift);
            self.scroll.state.scroll_to_reveal_item(position);
        }
    }
}

impl Pilot {
    pub(super) fn change_view(&mut self, view: View, cx: &mut Context<Self>) {
        if self.library.filters.view == view {
            return;
        }
        self.library.switch(view);
        let dirty = !self.online.results.is_empty();
        self.online.clear();
        if dirty {
            self.reindex(cx);
        }
        self.relist(true, cx);
    }
    pub(super) fn relist(&mut self, reset: bool, cx: &mut Context<Self>) {
        self.library.active = self
            .tasks
            .iter()
            .filter(|t| t.phase.active())
            .filter_map(|t| catalog::request_key(&t.request))
            .collect();
        self.library.list(&self.query);
        if reset && !self.library.lines.is_empty() {
            self.library.scroll.state.scroll_to(ListOffset::default());
        }
        cx.notify();
    }
    fn persist_library(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = self.dir.as_deref()
            && let Err(error) = self.library.saved.write(dir)
        {
            self.notify(error.to_string(), cx)
        }
    }
    fn star_package(&mut self, key: String, cx: &mut Context<Self>) {
        if !self.library.saved.stars.remove(&key) {
            self.library.saved.stars.insert(key);
        }
        self.persist_library(cx);
        self.relist(false, cx);
    }
    fn sort_by(&mut self, by: Sort, cx: &mut Context<Self>) {
        let f = &mut self.library.filters;
        f.desc = if f.sort == by {
            !f.desc
        } else {
            matches!(by, Sort::Size | Sort::Updated)
        };
        f.sort = by;
        self.relist(true, cx)
    }
    fn set_inspector(&mut self, inspector: bool, cx: &mut Context<Self>) {
        if self.settings.inspector != inspector {
            self.configure(
                Settings {
                    inspector,
                    ..self.settings.clone()
                },
                cx,
            );
        }
    }
    fn request_op(&mut self, id: &str, op: Op, cx: &mut Context<Self>) {
        if !self.library.active.contains(id)
            && let Some(req) = self.library.index.find(id).and_then(|r| r.request(op))
        {
            self.submit(vec![req], cx);
        }
    }
    fn batch_op(&mut self, op: Op, all: bool, cx: &mut Context<Self>) {
        let lib = &self.library;
        let list = if all { &lib.updates } else { &lib.checked };
        let batch = list
            .iter()
            .map(|&i| &lib.index.rows[i])
            .filter(|r| !lib.active.contains(&r.key))
            .filter_map(|r| r.request(op))
            .collect();
        self.submit(batch, cx);
    }
    pub(super) fn package_key(
        &mut self,
        key: &str,
        cmd: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        match key {
            "a" if cmd => self.library.toggle_all(),
            _ if cmd => return false,
            "down" | "up" | "home" | "end" | "pageup" | "pagedown" | "enter" => {
                self.library.move_to(key, shift);
                if key == "enter" {
                    self.set_inspector(true, cx)
                }
            }
            "space" | " " if let Some(ix) = self.library.focused_index() => self.library.toggle(ix),
            "delete"
                if let Some(key) = self.library.focused.clone()
                    && (self.library.checked.is_empty()
                        || self.library.checked.len() == 1
                            && self.library.marks.contains(&key)) =>
            {
                self.request_op(&key, Op::Uninstall, cx)
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    pub(super) fn packages_page(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let layout = self.layout(w);
        let width = layout.content;
        let inspector = self
            .library
            .focused_index()
            .filter(|_| self.settings.inspector);
        // Give details the full content area when a floating pane would
        // cover the table but leave very little room for its own actions.
        if let Some(ix) = inspector
            && layout.short()
            && layout.capacity() < 460.
        {
            return self.inspector(ix, width, true, cx).into_any_element();
        }
        let overlay = layout.capacity() < 965.;
        let side = (width * 0.296)
            .clamp(layout.scale.scaled(328.), layout.scale.scaled(420.))
            .min(width);
        let table_width = if inspector.is_some() && !overlay {
            width - side
        } else {
            width
        };
        let mut notice = self.feedback(layout.short(), cx);
        let inline = if layout.short() { notice.take() } else { None };
        let table =
            col()
                .flex_1()
                .h_full()
                .min_w_0()
                .child(self.package_table(table_width, inline, cx));
        let area = div()
            .relative()
            .flex()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(table)
            .when_some(inspector, |s, i| {
                let panel = self.inspector(i, side, false, cx);
                if overlay {
                    s.child(
                        div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .bg(black().opacity(0.13))
                            .id("dismiss-panel")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.focused = None;
                                cx.notify()
                            })),
                    )
                    .child(
                        panel
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .right_0()
                            .occlude()
                            .shadow_lg(),
                    )
                } else {
                    s.child(panel)
                }
            });
        let batch = self.batch_toolbar(layout.capacity(), cx);
        col()
            .size_full()
            .when(!layout.short() || batch.is_none(), |s| {
                s.child(self.package_toolbar(layout.capacity(), cx))
            })
            .children(notice)
            .children(batch)
            .child(area)
            .into_any_element()
    }
}
