use super::*;
use std::ops::Range;
use time::{OffsetDateTime, UtcOffset};

#[derive(Clone, Copy)]
struct Columns {
    name: f32,
    version: f32,
    source: f32,
    status: f32,
    extra: bool,
}

impl Columns {
    fn new(width: f32, extended: bool) -> Self {
        let extra = extended && width >= 836.;
        let inner = (width - 54. - if extra { 182. } else { 0. }).max(0.);
        let status = (inner * 0.14).clamp(105., 168.);
        let source = (inner * 0.196).clamp(112., 255.);
        let version = ((inner - status - source) * 0.25).max(80.);
        let name = (inner - status - source - version * 2.).max(65.);
        Self {
            name,
            version,
            source,
            status,
            extra,
        }
    }
    fn width(self, by: Sort) -> f32 {
        match by {
            Sort::Name => self.name,
            Sort::Installed | Sort::Latest => self.version,
            Sort::Status => self.status,
            Sort::Source => self.source,
            Sort::Updated => 103.,
            Sort::Size => 79.,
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
    };
    div()
        .rounded(px(4.))
        .bg(hue.opacity(0.105))
        .text_color(hue)
        .px(px(5.))
        .flex_none()
        .text_size(px(11.5))
        .line_height(px(19.))
        .font_weight(FontWeight::MEDIUM)
        .child(manager.name())
}

pub(super) fn date(stamp: u64) -> String {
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

impl Pilot {
    fn table_header(&self, c: Columns, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let lib = &self.library;
        let all = !lib.checked.is_empty() && lib.checked.len() == lib.shown.len();
        let partial = !all && !lib.checked.is_empty();
        let mut head = row()
            .w_full()
            .flex_none()
            .h(px(35.))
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
        for (by, label) in [
            (Sort::Name, self.t("名称", "Name")),
            (Sort::Installed, self.t("当前版本", "Installed")),
            (Sort::Latest, self.t("最新版本", "Latest")),
            (Sort::Source, self.t("来源", "Source")),
            (Sort::Size, self.t("缓存", "Cache")),
            (Sort::Updated, self.t("更新日期", "Modified")),
            (Sort::Status, self.t("状态", "Status")),
        ] {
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
                    .text_size(px(12.5))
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
    fn group_header(&self, g: usize, p: Palette, cx: &mut Context<Self>) -> AnyElement {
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
            .h(self.row_height())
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
                    .text_size(px(13.))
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
            .h(self.row_height())
            .bg(p.inset)
            .border_b_1()
            .border_color(p.divider)
            .text_size(px(13.))
            .text_color(p.secondary)
            .pl(px(44.))
            .pr(px(13.))
            .child(
                c.cell(Sort::Name)
                    .pl(px(16.))
                    .child(icon("corner-down-right", 14., p.muted))
                    .child(
                        div()
                            .truncate()
                            .child(item.arch.clone().unwrap_or_else(|| "—".into())),
                    ),
            )
            .child(
                c.cell(Sort::Installed)
                    .child(div().truncate().child(item.version.clone())),
            )
            .when_some(path, |s, path| {
                s.child(caption(path.clone(), p).flex_1()).child(
                    labelled(
                        tool("copy-location", "copy", p),
                        self.t("复制路径", "Copy path"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(path.clone(), cx))),
                )
            })
            .into_any_element()
    }
    fn row_height(&self) -> Pixels {
        px(if self.settings.compact { 32. } else { 40. })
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
            .when(r.global && c.name > 185., |s| {
                s.child(
                    caption(self.t("全局", "Global"), p)
                        .flex_none()
                        .bg(p.hover)
                        .rounded(px(3.))
                        .text_size(px(11.))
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
                            .h(px(22.))
                            .text_size(px(11.))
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
            r.id,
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
            .h(self.row_height())
            .border_b_1()
            .border_color(p.divider)
            .bg(active)
            .text_size(px(13.5))
            .cursor_pointer()
            .when(!focused, |s| {
                s.hover(move |s| s.bg(if marked { p.selected } else { p.hover }))
            })
            .child(
                checkbox(
                    "mark",
                    format!("{} {}", self.t("选择", "Select"), r.id),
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
            .child(name)
            .child(current)
            .child(
                c.cell(Sort::Latest)
                    .text_color(if r.status == Status::Update {
                        p.link
                    } else {
                        p.secondary
                    })
                    .child(version(&r.latest)),
            )
            .child(source)
            .when(c.extra, |s| {
                s.child(c.cell(Sort::Size).child(caption(
                    if r.size > 0 {
                        catalog::bytes(r.size)
                    } else {
                        "—".into()
                    },
                    p,
                )))
                .child(c.cell(Sort::Updated).child(caption(date(r.updated), p)))
            })
            .child(status)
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
            Line::Group(g) => self.group_header(g, p, cx),
            Line::Entry(ix) => self.data_row(ix, c, p, cx),
            Line::Installation(ix, slot) => self.installation(ix, slot, c, p, cx),
        }
    }

    pub(super) fn package_table(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let lib = &self.library;
        let c = Columns::new(width, lib.saved.extended);
        let head = self.table_header(c, cx);
        let list = uniform_list(
            "packages-list",
            lib.lines.len(),
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range
                    .map(|n| this.package_line(n, c, cx))
                    .collect::<Vec<_>>()
            }),
        )
        .size_full()
        .track_scroll(&lib.scroll);
        col().size_full().child(head).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .when(lib.lines.is_empty(), |s| s.child(self.package_empty(p, cx)))
                .when(!lib.lines.is_empty(), |s| {
                    s.child(list).vertical_scrollbar(&lib.scroll)
                }),
        )
    }
}
fn related_count(lib: &Workspace, i: usize) -> usize {
    lib.listing.related.get(&i).map_or(1, Vec::len)
}
