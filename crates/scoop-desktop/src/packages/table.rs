use super::*;
use time::{OffsetDateTime, UtcOffset};

/// The same virtual list handles one-line rows, two-line rows and headings.
/// A height hint gives the scrollbar an accurate estimate even for large
/// catalogs. Keep the top package when the text size or row layout changes.
pub(super) struct TableScroll {
    pub(super) state: ListState,
    height: Pixels,
}

impl Default for TableScroll {
    fn default() -> Self {
        Self {
            state: ListState::new(0, ListAlignment::Top, px(100.)),
            height: px(40.),
        }
    }
}

impl TableScroll {
    pub(super) fn items_changed(&self, count: usize) {
        let anchor = self.state.logical_scroll_top();
        self.state.reset_with_uniform_height(count, self.height);
        self.state.scroll_to(anchor);
    }

    fn resize(&mut self, height: Pixels, focus: Option<usize>) {
        let end = self.state.is_scrolled_to_end() == Some(true);
        let focus = focus.filter(|&ix| {
            height > self.height
                && self
                    .state
                    .bounds_for_item(ix)
                    .is_some_and(|b| b.intersects(&self.state.viewport_bounds()))
        });
        let anchor = self.state.logical_scroll_top();
        let fraction = anchor.offset_in_item / self.height;
        self.height = height;
        self.state
            .reset_with_uniform_height(self.state.item_count(), height);
        if end {
            self.state.scroll_to_end();
        } else if let Some(item_ix) = focus {
            // The new viewport is not laid out yet. Pin visible focus so a
            // larger font cannot move keyboard selection below the fold.
            self.state.scroll_to(ListOffset {
                item_ix,
                ..Default::default()
            });
        } else {
            self.state.scroll_to(ListOffset {
                offset_in_item: height * fraction,
                ..anchor
            });
        }
    }
}

#[derive(Clone, Copy)]
struct Columns {
    name: f32,
    version: f32,
    source: f32,
    status: f32,
    extra: bool,
    stacked: bool,
    cache: f32,
    updated: f32,
}

impl Columns {
    fn new(width: f32, extended: bool, scale: crate::TextScale) -> Self {
        let available = (width - 54.).max(0.);
        let capacity = scale.capacity(available);
        let extra = extended && capacity >= 782.;
        let stacked = capacity < 555.;
        let cache = if extra { scale.scaled(79.) } else { 0. };
        let updated = if extra { scale.scaled(103.) } else { 0. };
        let inner = available - cache - updated;
        let (name, version, source, status) = if stacked {
            // Two lines share the same checkbox and hitbox. Keep the package
            // and manager together, then show the version transition and status.
            let source = (inner * 0.32).min(scale.scaled(155.));
            let status = (inner * 0.35).min(scale.scaled(162.));
            (
                inner - source,
                ((inner - status - 24.) / 2.).max(0.),
                source,
                status,
            )
        } else {
            let status = (inner * 0.14).clamp(scale.scaled(105.), scale.scaled(168.));
            let source = (inner * 0.196).clamp(scale.scaled(112.), scale.scaled(255.));
            let version = ((inner - status - source) * 0.25).max(scale.scaled(80.));
            (
                inner - status - source - version * 2.,
                version,
                source,
                status,
            )
        };
        Self {
            name,
            version,
            source,
            status,
            extra,
            stacked,
            cache,
            updated,
        }
    }
    fn width(self, by: Sort) -> f32 {
        match by {
            Sort::Name => self.name,
            Sort::Installed | Sort::Latest => self.version,
            Sort::Status => self.status,
            Sort::Source => self.source,
            Sort::Updated => self.updated,
            Sort::Size => self.cache,
        }
    }
    fn cell(self, by: Sort) -> Div {
        row()
            .w(px(self.width(by)))
            .h_full()
            .min_w_0()
            .flex_none()
            .overflow_hidden()
            .pr(px(8.))
            .gap(px(5.))
    }
}

pub(super) fn tone(status: Status, p: Palette) -> Hsla {
    match status {
        Status::Update => p.link,
        Status::Current => p.success,
        Status::Available => p.muted,
        Status::Broken | Status::Missing => p.danger,
        Status::Held | Status::Unsupported | Status::Multiple => p.warning,
    }
}

pub(super) fn manager_tag(manager: ManagerId, p: Palette) -> Div {
    let hue = match manager {
        ManagerId::Scoop => p.link,
        ManagerId::Winget => if p.dark { rgb(0xb6a4ff) } else { rgb(0x6741bd) }.into(),
        ManagerId::Npm => p.danger,
        ManagerId::Pnpm => p.warning,
        ManagerId::Bun => if p.dark { rgb(0xf49dcc) } else { rgb(0xad386b) }.into(),
        ManagerId::Cargo => p.success,
        ManagerId::Windows => if p.dark { rgb(0x5ed5d9) } else { rgb(0x007477) }.into(),
    };
    div()
        .rounded(px(4.))
        .bg(hue.opacity(0.105))
        .text_color(hue)
        .px(px(5.))
        .flex_none()
        .text_size(text_px(11.5))
        .line_height(text_px(19.))
        .font_weight(FontWeight::MEDIUM)
        .child(manager.name())
}

pub(crate) fn date(stamp: u64) -> String {
    if stamp == 0 {
        return "—".into();
    }
    let Ok(time) = OffsetDateTime::from_unix_timestamp_nanos(i128::from(stamp) * 1_000_000) else {
        return "—".into();
    };
    let t = time.to_offset(UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
    format!("{:04}-{:02}-{:02}", t.year(), u8::from(t.month()), t.day())
}

fn checkbox(
    id: impl Into<ElementId>,
    name: String,
    checked: bool,
    partial: bool,
    p: Palette,
) -> Stateful<Div> {
    let set = checked || partial;
    row()
        .id(id)
        .role(Role::CheckBox)
        .aria_label(name)
        .aria_toggled(if partial {
            Toggled::Mixed
        } else if checked {
            Toggled::True
        } else {
            Toggled::False
        })
        .w(px(44.))
        .h_full()
        .justify_center()
        .flex_none()
        .cursor_pointer()
        .child(
            row()
                .size(px(15.))
                .rounded(px(4.))
                .border_1()
                .justify_center()
                .border_color(if set { p.accent } else { p.muted.opacity(0.58) })
                .bg(if set { p.accent } else { p.canvas })
                .when(set, |s| {
                    s.child(icon(
                        if partial { "minus" } else { "check" },
                        13.,
                        p.on_accent,
                    ))
                }),
        )
}

impl Sort {
    pub(super) fn options(zh: bool) -> [(Self, &'static str); 7] {
        [
            (Self::Name, if zh { "名称" } else { "Name" }),
            (Self::Installed, if zh { "当前版本" } else { "Installed" }),
            (Self::Latest, if zh { "最新版本" } else { "Latest" }),
            (Self::Source, if zh { "来源" } else { "Source" }),
            (Self::Size, if zh { "大小" } else { "Size" }),
            (Self::Updated, if zh { "日期" } else { "Date" }),
            (Self::Status, if zh { "状态" } else { "Status" }),
        ]
    }
}

impl Pilot {
    fn table_header(&self, c: Columns, notice: Option<Div>, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let lib = &self.library;
        let all = !lib.checked.is_empty() && lib.checked.len() == lib.shown.len();
        let partial = !all && !lib.checked.is_empty();
        let mut head = row()
            .w_full()
            .flex_none()
            .h(p.scale.control(35.))
            .bg(p.inset)
            .border_b_1()
            .border_color(p.border)
            .child(
                checkbox(
                    "mark-visible",
                    self.t("全选当前列表", "Select all visible packages")
                        .to_string(),
                    all,
                    partial,
                    p,
                )
                .tab_index(0)
                .control_id("mark-all")
                .on_click(cx.listener(|this, _, w, cx| {
                    this.library.toggle_all();
                    w.focus(&this.focus, cx);
                    cx.notify()
                })),
            );
        let options = Sort::options(self.zh());
        if c.stacked || notice.is_some() {
            let (_, label) = options
                .iter()
                .find(|(by, _)| *by == lib.filters.sort)
                .copied()
                .unwrap_or(options[0]);
            return head
                .child(
                    labelled(
                        button("sort-list", "", Kind::Quiet, p),
                        format!("{} {label}", self.t("排序", "Sort by")),
                    )
                    .control_id("sort-list")
                    .px(px(4.))
                    .text_color(p.secondary)
                    .when(notice.is_none(), |s| {
                        s.child(self.t("排序", "Sort by")).child(label)
                    })
                    .child(icon(
                        if lib.filters.desc {
                            "arrow-down"
                        } else {
                            "arrow-up"
                        },
                        14.,
                        p.secondary,
                    ))
                    .child(icon("chevron-down", 14., p.secondary))
                    .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                        this.show_menu(menu::Popup::Sort, e.position(), w, cx)
                    })),
                )
                .children(notice.map(|s| s.min_w_0().flex_1().h_full().border_b_0()));
        }
        for (by, label) in options {
            if !c.extra && matches!(by, Sort::Size | Sort::Updated) {
                continue;
            }
            let active = lib.filters.sort == by;
            let fg = if active { p.text } else { p.secondary };
            head = head.child(
                c.cell(by)
                    .id(("sort", by as usize))
                    .role(Role::Button)
                    .aria_label(label)
                    .control_id(format!("sort-{by:?}"))
                    .tab_index(0)
                    .text_color(fg)
                    .text_size(text_px(12.5))
                    .gap(px(3.))
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.selected))
                    .child(div().truncate().child(label))
                    .when(active, |s| {
                        s.child(icon(
                            if lib.filters.desc {
                                "arrow-down"
                            } else {
                                "arrow-up"
                            },
                            12.,
                            fg,
                        ))
                    })
                    .on_click(cx.listener(move |this, _, w, cx| {
                        this.sort_by(by, cx);
                        w.focus(&this.focus, cx)
                    })),
            );
        }
        head
    }
    fn group_header(&self, g: usize, c: Columns, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lib = &self.library;
        let section = &lib.listing.groups[g];
        let hidden = lib.collapsed.contains(&section.key);
        let label = match section.status {
            Some(Status::Current) => self.t("其他已安装", "Other installed").to_owned(),
            Some(status) => status.label(self.zh()).to_owned(),
            None => section.key.clone(),
        };
        let count = section.entries.len();
        let sum = if self.zh() {
            format!("{count} 项")
        } else {
            count.to_string()
        };
        let section_key = section.key.clone();
        row()
            .id(format!("group-{}", section.key))
            .role(Role::Button)
            .aria_label(label.clone())
            .aria_expanded(!hidden)
            .control_id(format!("section-{}", section.key))
            .w_full()
            .h(if c.stacked {
                p.scale.extent(32., 19.)
            } else {
                self.row_height(c)
            })
            .px(px(13.))
            .gap(px(9.))
            .bg(p.inset)
            .border_b_1()
            .border_color(p.border)
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .child(icon(
                if hidden {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                13.,
                p.secondary,
            ))
            .child(
                dot(section.status.map_or(p.link, |s| tone(s, p)))
                    .size(px(8.))
                    .rounded(px(2.)),
            )
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(text_px(13.))
                    .child(label),
            )
            .child(caption(sum, p))
            .on_click(cx.listener(move |this, _, w, cx| {
                this.library.toggle_section(&section_key);
                w.focus(&this.focus, cx);
                cx.notify();
            }))
            .into_any_element()
    }
    fn installation(
        &self,
        ix: usize,
        slot: usize,
        c: Columns,
        p: Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let item = &self.library.index.rows[ix].installations[slot];
        let path = item.location.as_ref().map(|p| p.display().to_string());
        row()
            .id(("installation", ix * 1024 + slot))
            .w_full()
            .h(self.row_height(c))
            .bg(p.inset)
            .border_b_1()
            .border_color(p.divider)
            .text_size(text_px(13.))
            .text_color(p.secondary)
            .pl(px(44.))
            .pr(px(13.))
            .map(|s| {
                let arch = c
                    .cell(Sort::Name)
                    .when(c.stacked, |s| s.w(px(c.version)))
                    .pl(px(8.))
                    .child(icon("corner-down-right", 14., p.muted))
                    .child(
                        div()
                            .truncate()
                            .child(item.arch.clone().unwrap_or_else(|| "—".into())),
                    );
                let version = c
                    .cell(Sort::Installed)
                    .when(c.stacked, |s| s.flex_1())
                    .child(div().truncate().child(item.version.clone()));
                let location = row().min_w_0().flex_1().when_some(path, |s, path| {
                    s.child(caption(path.clone(), p).min_w_0().flex_1()).child(
                        labelled(
                            tool("copy-location", "copy", p),
                            self.t("复制路径", "Copy path"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.copy(path.clone(), cx))),
                    )
                });
                if c.stacked {
                    s.child(
                        col()
                            .size_full()
                            .child(row().flex_1().child(arch).child(version))
                            .child(location),
                    )
                } else {
                    s.child(arch).child(version).child(location)
                }
            })
            .into_any_element()
    }
    fn row_height(&self, c: Columns) -> Pixels {
        if c.stacked {
            self.text_scale
                .extent(if self.settings.compact { 51. } else { 59. }, 43.)
        } else {
            self.text_scale
                .control(if self.settings.compact { 32. } else { 40. })
        }
    }
    fn data_row(&self, ix: usize, c: Columns, p: Palette, cx: &mut Context<Self>) -> AnyElement {
        let lib = &self.library;
        let r = &lib.index.rows[ix];
        let focused = lib.focused.as_ref() == Some(&r.key);
        let marked = lib.marks.contains(&r.key);
        let favorite = lib.saved.stars.contains(&r.key);
        let busy = lib.active.contains(&r.key);
        let tone = tone(r.status, p);
        let related = lib
            .listing
            .related
            .get(&ix)
            .filter(|_| lib.filters.group == Group::None && lib.filters.view == View::Catalog);
        let active = if focused {
            p.selected
        } else if marked {
            p.selected.opacity(0.55)
        } else {
            p.canvas
        };
        let name = c
            .cell(Sort::Name)
            .gap(px(8.))
            .child(package_icon(
                &r.id,
                &r.name,
                if self.settings.compact { 17. } else { 20. },
            ))
            .child(
                div()
                    .min_w_0()
                    .font_weight(FontWeight::MEDIUM)
                    .truncate()
                    .child(r.name.clone()),
            )
            .when(r.global && p.scale.capacity(c.name) > 185., |s| {
                s.child(
                    caption(self.t("全局", "Global"), p)
                        .flex_none()
                        .bg(p.hover)
                        .rounded(px(3.))
                        .text_size(text_px(11.))
                        .px(px(4.)),
                )
            })
            .when(favorite, |s| s.child(icon("star", 14., p.warning)));
        let version = |v: &Option<String>| {
            div()
                .min_w_0()
                .truncate()
                .child(v.clone().unwrap_or_else(|| "—".into()))
        };
        let current = c.cell(Sort::Installed).child(version(&r.installed)).when(
            !r.installations.is_empty(),
            |s| {
                let expanded = lib.expanded.contains(&r.key);
                let count = r.installations.len();
                let target = r.key.clone();
                s.child(
                    labelled(
                        button("instances", format!("×{count}"), Kind::Selected, p)
                            .px(px(4.))
                            .gap_0()
                            .h(p.scale.extent(22., 17.))
                            .text_size(text_px(11.))
                            .aria_expanded(expanded)
                            .child(icon(
                                if expanded {
                                    "chevron-down"
                                } else {
                                    "chevron-right"
                                },
                                12.,
                                p.link,
                            )),
                        self.t("查看所有记录", "All installations"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.library.toggle_installations(&target);
                        cx.notify()
                    })),
                )
            },
        );
        let source = c
            .cell(Sort::Source)
            .child(manager_tag(r.manager, p))
            .when_some(related, |s, group| {
                s.child(caption(format!("+{}", group.len() - 1), p).text_color(p.link))
            })
            .when(
                !r.source.eq_ignore_ascii_case(r.manager.id()) && !r.source.is_empty(),
                |s| s.child(caption(r.source.clone(), p)),
            );
        let status = c
            .cell(Sort::Status)
            .when(busy, |s| {
                s.child(icon("clock", 13., p.link))
                    .child(caption(self.t("任务中", "Queued"), p).text_color(p.link))
            })
            .when(!busy, |s| {
                s.child(dot(tone))
                    .child(caption(r.status.label(self.zh()), p).text_color(
                        if r.status == Status::Current {
                            p.secondary
                        } else {
                            tone
                        },
                    ))
            });
        let a11y = format!(
            "{} · {} · {} · {}",
            r.manager.name(),
            r.name,
            r.display_id(),
            r.status.label(self.zh())
        );
        let key = r.key.clone();
        let check_key = key.clone();
        let select_key = key.clone();
        row()
            .id(format!("row-{}", r.key))
            .role(Role::Button)
            .aria_label(a11y)
            .aria_selected(focused || marked)
            .control_id(format!("row-{}-{}", r.manager.id(), r.id))
            .w_full()
            .h(self.row_height(c))
            .border_b_1()
            .border_color(p.divider)
            .bg(active)
            .text_size(text_px(13.5))
            .cursor_pointer()
            .when(!focused, |s| {
                s.hover(move |s| s.bg(if marked { p.selected } else { p.hover }))
            })
            .child(
                checkbox(
                    "mark",
                    format!("{} {}", self.t("选择", "Select"), r.display_id()),
                    marked,
                    false,
                    p,
                )
                .control_id(format!("mark-{}-{}", r.manager.id(), r.id))
                .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                    cx.stop_propagation();
                    let Some(ix) = this.library.shown_index(&check_key) else {
                        return;
                    };
                    if e.modifiers().shift {
                        this.library.select(ix, false, true)
                    } else {
                        this.library.toggle(ix)
                    }
                    w.focus(&this.focus, cx);
                    cx.notify();
                })),
            )
            .map(|s| {
                let latest = c
                    .cell(Sort::Latest)
                    .text_color(if r.status == Status::Update {
                        p.link
                    } else {
                        p.secondary
                    })
                    .child(version(&r.latest));
                if c.stacked {
                    let installed = r.installed.is_some() || !r.installations.is_empty();
                    let changed = installed && r.latest.is_some() && r.latest != r.installed;
                    let versions = row()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .when(installed, |s| {
                            s.child(
                                current
                                    .when(changed, |s| s.w_auto().max_w(px(c.version)))
                                    .when(!changed, |s| s.flex_1()),
                            )
                        })
                        .when(changed, |s| {
                            s.child(div().w(px(22.)).flex_none().child(icon(
                                "arrow-right",
                                14.,
                                p.muted,
                            )))
                        })
                        .when(!installed || changed, |s| s.child(latest.flex_1()));
                    s.child(
                        col()
                            .h_full()
                            .flex_1()
                            .min_w_0()
                            .py(px(3.))
                            .child(row().flex_1().min_h_0().child(name).child(source))
                            .child(row().flex_1().min_h_0().child(versions).child(status)),
                    )
                } else {
                    s.child(name)
                        .child(current)
                        .child(latest)
                        .child(source)
                        .when(c.extra, |s| {
                            s.child(c.cell(Sort::Size).child(caption(
                                if r.size > 0 && !r.manager.uses_catalog() {
                                    format!("≈ {}", catalog::bytes(r.size))
                                } else if r.size > 0 {
                                    catalog::bytes(r.size)
                                } else {
                                    "—".into()
                                },
                                p,
                            )))
                            .child(
                                c.cell(Sort::Updated).child(caption(
                                    r.installed_on
                                        .map_or_else(|| date(r.updated), |d| d.to_string()),
                                    p,
                                )),
                            )
                        })
                        .child(status)
                }
            })
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, w, cx| {
                    cx.stop_propagation();
                    this.show_menu(menu::Popup::Package(key.clone()), e.position, w, cx);
                }),
            )
            .on_click(cx.listener(move |this, e: &ClickEvent, w, cx| {
                if e.is_right_click() {
                    return;
                }
                let Some(ix) = this.library.shown_index(&select_key) else {
                    return;
                };
                let mods = e.modifiers();
                this.library
                    .select(ix, mods.platform || mods.control, mods.shift);
                if e.click_count() >= 2 || related_count(&this.library, ix) > 1 {
                    this.set_inspector(true, cx)
                }
                w.focus(&this.focus, cx);
                cx.notify();
            }))
            .into_any_element()
    }
    fn package_line(&self, n: usize, c: Columns, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        match self.library.lines[n] {
            Line::Group(g) => self.group_header(g, c, p, cx),
            Line::Entry(ix) => self.data_row(ix, c, p, cx),
            Line::Installation(ix, slot) => self.installation(ix, slot, c, p, cx),
        }
    }

    pub(super) fn package_table(
        &mut self,
        width: f32,
        notice: Option<Div>,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        let c = Columns::new(width, self.library.saved.extended, p.scale);
        let count = self.library.lines.len();
        let height = self.row_height(c);
        if height != self.library.scroll.height {
            self.library
                .scroll
                .resize(height, self.library.focused_line());
        }
        let head = self.table_header(c, notice, cx);
        let body = if count == 0 {
            empty_panel("empty-packages", self.package_empty(p, cx))
        } else {
            virtual_rows(
                &self.library.scroll.state,
                height,
                cx.processor(move |this, n: usize, _, cx| this.package_line(n, c, cx)),
            )
            .flex_1()
            .min_h_0()
        };
        col().size_full().child(head).child(body)
    }
}
fn related_count(lib: &Workspace, i: usize) -> usize {
    lib.listing.related.get(&i).map_or(1, Vec::len)
}

#[cfg(test)]
mod tests {
    use super::{Columns, Sort, TableScroll};
    use crate::TextScale;
    use gpui::{ListOffset, px};

    #[test]
    fn resizing_preserves_the_top_package_and_relative_row_offset() {
        let mut scroll = TableScroll::default();
        scroll.items_changed(1_000);
        scroll.state.scroll_to(ListOffset {
            item_ix: 315,
            offset_in_item: px(10.),
        });
        for height in [96., 113., 32., 40.] {
            scroll.resize(px(height), None);
            let anchor = scroll.state.logical_scroll_top();
            assert_eq!(anchor.item_ix, 315);
            assert_eq!(anchor.offset_in_item, px(height / 4.));
        }
        scroll.items_changed(12);
        assert!(scroll.state.logical_scroll_top().item_ix <= 12);
        scroll.items_changed(0);
        assert_eq!(scroll.state.logical_scroll_top().item_ix, 0);
    }

    #[test]
    fn every_row_fits_its_viewport_at_intermediate_text_scales() {
        for percent in 100..=225 {
            let scale = TextScale::new(f64::from(percent) / 100.);
            for width in (560..=2000).step_by(13).map(|x| x as f32) {
                for extended in [false, true] {
                    let c = Columns::new(width, extended, scale);
                    let inner = width - 54.;
                    if c.stacked {
                        assert!(!c.extra);
                        assert!((c.name + c.source - inner).abs() < 0.01);
                        assert!((c.version * 2. + c.status + 24. - inner).abs() < 0.01);
                    } else {
                        let total: f32 = Sort::options(true)
                            .into_iter()
                            .map(|(by, _)| c.width(by))
                            .sum();
                        assert!((total - inner).abs() < 0.01);
                    }
                    assert!(c.name >= scale.scaled(130.));
                    assert!(c.version >= scale.scaled(60.));
                    assert!(c.source >= scale.scaled(70.));
                }
            }
        }
    }
}
