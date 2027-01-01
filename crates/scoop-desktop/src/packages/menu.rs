use super::*;
use std::collections::BTreeSet;

#[derive(Clone, Debug)]
pub(super) enum Popup {
    Scope,
    Manager,
    Group,
    Filters,
    Source,
    Architecture,
    Status,
    ScopeFilter,
    Sort,
    More,
    Batch,
    Package(String),
}

#[derive(Clone)]
enum Choice {
    View(View),
    Manager(Option<ManagerId>),
    Group(Group),
    Sort(Sort),
    Reset,
    Open(Popup),
    Source(Option<(ManagerId, String)>),
    Architecture(String),
    Status(Option<Status>),
    Global(Option<bool>),
    Sync,
    Check,
    Export,
    Import,
    Compact,
    Extended,
    Inspector,
    Help,
    Leftovers,
    CheckRegistration(String),
    Settings,
    Star(String),
    Operation(String, Op),
    Batch(Op),
    Copy(String),
    Details(String),
    Folder(String),
    Home(String),
}

#[derive(Clone)]
struct Item {
    name: String,
    icon: &'static str,
    checked: bool,
    action: Choice,
}
impl Item {
    fn new(name: impl Into<String>, icon: &'static str, action: Choice) -> Self {
        Self {
            name: name.into(),
            icon,
            checked: false,
            action,
        }
    }
    fn checked(mut self, value: bool) -> Self {
        self.checked = value;
        self
    }
}

pub(crate) struct Menu {
    popup: Popup,
    point: Point<Pixels>,
    items: Vec<Item>,
    hover: Option<usize>,
    scroll: ScrollHandle,
}
const OPERATIONS: [(Op, &str); 8] = [
    (Op::Install, "download"),
    (Op::Update, "circle-arrow-up"),
    (Op::Download, "cloud-download"),
    (Op::Hold, "lock"),
    (Op::Unhold, "lock-open"),
    (Op::Reset, "refresh-cw"),
    (Op::Cleanup, "brush-cleaning"),
    (Op::Uninstall, "trash"),
];
impl Pilot {
    fn menu_items(&self, popup: &Popup) -> Vec<Item> {
        let lib = &self.library;
        let f = &lib.filters;
        let all = self.t("全部", "All");
        let zh = self.zh();
        let t = |cn, en| self.t(cn, en);
        let mut options = vec![];
        match popup {
            Popup::Scope => {
                for (v, g) in [
                    (View::Installed, "package-check"),
                    (View::Catalog, "boxes"),
                    (View::Updates, "circle-arrow-up"),
                ] {
                    options.push(Item::new(v.label(zh), g, Choice::View(v)).checked(v == f.view))
                }
            }
            Popup::Manager => {
                options.push(
                    Item::new(
                        t("全部管理器", "All managers"),
                        "boxes",
                        Choice::Manager(None),
                    )
                    .checked(f.manager.is_none()),
                );
                for id in ManagerId::ALL
                    .into_iter()
                    .filter(|&id| self.active_manager(id))
                {
                    options.push(
                        Item::new(id.name(), "package", Choice::Manager(Some(id)))
                            .checked(f.manager == Some(id)),
                    );
                }
                options.push(Item::new(
                    t("管理包管理器", "Manage package managers"),
                    "settings-2",
                    Choice::Settings,
                ))
            }
            Popup::Sort => {
                for (by, label) in Sort::options(zh) {
                    let active = by == f.sort;
                    let icon = if active && f.desc {
                        "arrow-down"
                    } else {
                        "arrow-up"
                    };
                    options.push(Item::new(label, icon, Choice::Sort(by)).checked(active));
                }
            }
            Popup::Group => {
                for (group, icon, label) in [
                    (
                        Group::Status,
                        "layout-list",
                        t("按状态分组", "Group by status"),
                    ),
                    (
                        Group::Manager,
                        "layers",
                        t("按包管理器分组", "Group by manager"),
                    ),
                    (
                        Group::Source,
                        "folder-tree",
                        t("按软件源分组", "Group by source"),
                    ),
                    (Group::None, "list", t("平铺列表", "Flat list")),
                ] {
                    options.push(
                        Item::new(label, icon, Choice::Group(group)).checked(f.group == group),
                    )
                }
            }
            Popup::Filters => {
                options.push(Item::new(
                    t("重置筛选", "Reset filters"),
                    "rotate-ccw",
                    Choice::Reset,
                ));
                let source = f.source.as_ref().map_or(all, |(_, s)| s.as_str());
                let arch = if f.arch.is_empty() {
                    all
                } else {
                    catalog::arch_label(&f.arch)
                };
                let status = f.status.map_or(all, |s| s.label(zh));
                let range = f.global.map_or(all, |g| {
                    if g {
                        t("全局", "Global")
                    } else {
                        t("当前用户", "Current user")
                    }
                });
                for (name, value, icon, next) in [
                    (t("软件源", "Source"), source, "inbox", Popup::Source),
                    (t("架构", "Architecture"), arch, "cpu", Popup::Architecture),
                    (t("状态", "Status"), status, "circle-dot", Popup::Status),
                    (t("范围", "Scope"), range, "user", Popup::ScopeFilter),
                ] {
                    options.push(Item::new(
                        format!("{name}  ·  {value}"),
                        icon,
                        Choice::Open(next),
                    ));
                }
            }
            Popup::Source => {
                options.push(
                    Item::new(all, "boxes", Choice::Source(None)).checked(f.source.is_none()),
                );
                for source in
                    catalog::sources(self.catalog.as_deref(), &self.settings, &self.inventories)
                {
                    if f.manager.is_some_and(|m| m != source.manager) {
                        continue;
                    }
                    let name = if source.name.eq_ignore_ascii_case(source.manager.id()) {
                        source.manager.name().to_owned()
                    } else {
                        format!("{} · {}", source.manager.name(), source.name)
                    };
                    let choice = Some((source.manager, source.name));
                    let checked = f.source == choice;
                    options.push(Item::new(name, "inbox", Choice::Source(choice)).checked(checked));
                }
            }
            Popup::Architecture => {
                options.push(
                    Item::new(all, "cpu", Choice::Architecture(String::new()))
                        .checked(f.arch.is_empty()),
                );
                for arch in lib
                    .index
                    .rows
                    .iter()
                    .map(|r| r.arch.as_str())
                    .filter(|s| !s.is_empty())
                    .collect::<BTreeSet<_>>()
                {
                    options.push(
                        Item::new(
                            catalog::arch_label(arch),
                            "cpu",
                            Choice::Architecture(arch.into()),
                        )
                        .checked(f.arch == arch),
                    );
                }
            }
            Popup::Status => {
                options
                    .push(Item::new(all, "list", Choice::Status(None)).checked(f.status.is_none()));
                for s in Status::ALL {
                    options.push(
                        Item::new(s.label(zh), "circle-dot", Choice::Status(Some(s)))
                            .checked(f.status == Some(s)),
                    );
                }
            }
            Popup::ScopeFilter => {
                for (value, label) in [
                    (None, all),
                    (Some(false), t("当前用户", "Current user")),
                    (Some(true), t("全局", "Global")),
                ] {
                    options.push(
                        Item::new(label, "user", Choice::Global(value)).checked(f.global == value),
                    )
                }
            }
            Popup::More => {
                options.push(
                    Item::new(t("紧凑行高", "Compact rows"), "rows-4", Choice::Compact)
                        .checked(self.settings.compact),
                );
                options.push(
                    Item::new(
                        t("显示大小和日期列", "Show size and date columns"),
                        "columns-3",
                        Choice::Extended,
                    )
                    .checked(lib.saved.extended),
                );
                options.push(
                    Item::new(
                        t("详细信息面板", "Details panel"),
                        "panel-right",
                        Choice::Inspector,
                    )
                    .checked(self.settings.inspector),
                );
                if self.can_check_tools() {
                    options.push(Item::new(
                        t("检查全局工具更新", "Check global CLI updates"),
                        "refresh-cw",
                        Choice::Check,
                    ));
                }
                if !self.sync_requests().is_empty() {
                    options.push(Item::new(
                        t("同步软件源", "Sync sources"),
                        "cloud-download",
                        Choice::Sync,
                    ));
                }
                options.push(Item::new(
                    t("卸载残留清理", "Uninstall cleanup"),
                    "brush-cleaning",
                    Choice::Leftovers,
                ));
                if self.active_manager(ManagerId::Scoop) {
                    options.push(Item::new(
                        t("导入 Scoopfile", "Import Scoopfile"),
                        "file-input",
                        Choice::Import,
                    ));
                    options.push(Item::new(
                        t("导出 Scoopfile", "Export Scoopfile"),
                        "file-output",
                        Choice::Export,
                    ));
                }
                options.push(Item::new(
                    t("键盘快捷键", "Keyboard shortcuts"),
                    "keyboard",
                    Choice::Help,
                ));
            }
            Popup::Package(key) => {
                if let Some(r) = lib.index.find(key) {
                    let star = lib.saved.stars.contains(key);
                    options.push(Item::new(
                        if star {
                            t("取消收藏", "Remove favorite")
                        } else {
                            t("收藏", "Add favorite")
                        },
                        "star",
                        Choice::Star(key.clone()),
                    ));
                    if !lib.menu_disabled(r) {
                        for (op, icon) in OPERATIONS {
                            if r.can(op) {
                                options.push(Item::new(
                                    op.label(zh),
                                    icon,
                                    Choice::Operation(key.clone(), op),
                                ))
                            }
                        }
                    }
                    if r.program.as_ref().is_some_and(|p| p.broken) {
                        options.push(Item::new(
                            t("检查失效卸载项", "Check broken entry"),
                            "scan-search",
                            Choice::CheckRegistration(r.name.clone()),
                        ));
                    }
                    options.push(Item::new(
                        t("复制标识符", "Copy package ID"),
                        "copy",
                        Choice::Copy(r.display_id().to_owned()),
                    ));
                    if let Some(path) = r.program.as_ref().and_then(|p| p.registry_path()) {
                        options.push(Item::new(
                            t("复制卸载注册表路径", "Copy uninstall registry path"),
                            "database",
                            Choice::Copy(path),
                        ));
                    }
                    if let Some(command) = r.primary_command() {
                        options.push(Item::new(
                            t("复制命令", "Copy command"),
                            "clipboard",
                            Choice::Copy(command),
                        ));
                    }
                    if r.location.is_some() && !self.demo {
                        options.push(Item::new(
                            t("打开安装目录", "Open installation folder"),
                            "folder-open",
                            Choice::Folder(key.clone()),
                        ))
                    }
                    if r.homepage.is_some() {
                        options.push(Item::new(
                            t("项目主页", "Homepage"),
                            "external-link",
                            Choice::Home(key.clone()),
                        ))
                    }
                    options.push(Item::new(
                        t("查看软件包信息", "Package information"),
                        "file-text",
                        Choice::Details(key.clone()),
                    ));
                }
            }
            Popup::Batch => {
                for (op, icon) in OPERATIONS {
                    let n = lib
                        .checked
                        .iter()
                        .map(|&i| &lib.index.rows[i])
                        .filter(|r| r.can(op) && !lib.menu_disabled(r))
                        .count();
                    if n > 0 {
                        options.push(Item::new(
                            format!("{} {n}", op.label(zh)),
                            icon,
                            Choice::Batch(op),
                        ));
                    }
                }
            }
        }
        options
    }
    fn sync_requests(&self) -> Vec<scoop_engine::Request> {
        ManagerId::ALL
            .into_iter()
            .filter(|&m| self.in_scope(m))
            .filter_map(|m| self.source_sync(m))
            .collect()
    }
    pub(super) fn clear_filters(&mut self, cx: &mut Context<Self>) {
        let f = &mut self.library.filters;
        *f = Filters {
            sort: f.sort,
            desc: f.desc,
            view: f.view,
            group: f.group,
            ..Default::default()
        };
        self.restrict_results(cx);
    }
    fn restrict_results(&mut self, cx: &mut Context<Self>) {
        self.library.collapsed.clear();
        let dirty = !self.online.results.is_empty();
        self.online.clear();
        if dirty {
            self.reindex(cx);
        }
        self.relist(true, cx);
    }
    fn choose(&mut self, choice: Choice, w: &mut Window, cx: &mut Context<Self>) {
        let Some(menu) = self.library.menu.take() else {
            return;
        };
        w.focus(&self.focus, cx);
        cx.notify();
        match choice {
            Choice::Open(next) => return self.show_menu(next, menu.point, w, cx),
            Choice::View(v) => return self.change_view(v, cx),
            Choice::Reset => return self.clear_filters(cx),
            Choice::Manager(m) => {
                self.library.filters.manager = m;
                self.library.filters.source = None;
                return self.restrict_results(cx);
            }
            Choice::Source(v) => {
                self.library.filters.source = v;
                return self.restrict_results(cx);
            }
            Choice::Architecture(a) => self.library.filters.arch = a,
            Choice::Global(g) => self.library.filters.global = g,
            Choice::Status(s) => self.library.filters.status = s,
            Choice::Sort(by) => return self.sort_by(by, cx),
            Choice::Group(g) => {
                self.library.filters.group = g;
                let key = match g {
                    Group::Manager => "manager",
                    Group::Source => "source",
                    Group::Status => "status",
                    Group::None => "none",
                };
                self.library.saved.grouping[self.library.filters.view as usize] = Some(key.into());
                self.persist_library(cx);
            }
            Choice::Extended => {
                self.library.saved.extended = !self.library.saved.extended;
                return self.persist_library(cx);
            }
            Choice::Compact => {
                return self.configure(
                    Settings {
                        compact: !self.settings.compact,
                        ..self.settings.clone()
                    },
                    cx,
                );
            }
            Choice::Inspector => return self.set_inspector(!self.settings.inspector, cx),
            Choice::Check => return self.check_updates(cx),
            Choice::Sync => return self.submit(self.sync_requests(), cx),
            Choice::Help => return self.help(cx),
            Choice::Leftovers => return self.open_leftovers(w, cx),
            Choice::CheckRegistration(name) => return self.scan_registered(&name, w, cx),
            Choice::Settings => return self.settings_at("package-managers", w, cx),
            Choice::Import => return self.import_list(cx),
            Choice::Export => return self.export_list(cx),
            Choice::Star(key) => return self.star_package(key, cx),
            Choice::Operation(key, op) => return self.request_op(&key, op, cx),
            Choice::Batch(op) => return self.batch_op(op, false, cx),
            Choice::Copy(id) => return self.copy(id, cx),
            Choice::Home(k) => return self.package_home(&k, cx),
            Choice::Folder(k) => return self.package_folder(&k, cx),
            Choice::Details(k) => return self.package_details(&k, cx),
        }
        self.library.collapsed.clear();
        self.relist(true, cx);
    }
    pub(super) fn show_menu(
        &mut self,
        popup: Popup,
        point: Point<Pixels>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let items = self.menu_items(&popup);
        if items.is_empty() {
            return;
        }
        self.library.menu = Some(Menu {
            popup,
            point,
            items,
            hover: None,
            scroll: ScrollHandle::default(),
        });
        w.focus(&self.focus, cx);
        cx.notify();
    }
    pub(crate) fn menu_key(&mut self, key: &str, w: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = self.library.menu.as_mut() else {
            return false;
        };
        let len = menu.items.len();
        let next = match key {
            "escape" | "left"
                if matches!(
                    menu.popup,
                    Popup::Architecture | Popup::Source | Popup::Status | Popup::ScopeFilter
                ) =>
            {
                let pos = menu.point;
                self.show_menu(Popup::Filters, pos, w, cx);
                return true;
            }
            "escape" | "tab" => {
                self.library.menu = None;
                w.focus(&self.focus, cx);
                cx.notify();
                return true;
            }
            "down" => menu.hover.map_or(0, |n| (n + 1) % len),
            "up" => menu.hover.map_or(len - 1, |n| (n + len - 1) % len),
            "home" => 0,
            "end" => len - 1,
            "enter" | "space" | "right" => {
                let Some(ix) = menu.hover else { return true };
                let action = menu.items[ix].action.clone();
                if key != "right" || matches!(action, Choice::Open(_)) {
                    self.choose(action, w, cx)
                }
                return true;
            }
            _ => return true,
        };
        menu.hover = Some(next);
        menu.scroll.scroll_to_item(next);
        cx.notify();
        true
    }
    pub(crate) fn menu_layer(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let menu = self.library.menu.as_ref()?;
        let p = self.palette(cx);
        let available = w.viewport_size();
        let width = (74. + p.scale.scaled(if self.zh() { 134. } else { 183. }))
            .min(f32::from(available.width) - 18.);
        let item_height = p.scale.control(33.);
        let height = (menu.items.len() as f32 * f32::from(item_height) + 12.)
            .min(f32::from(available.height) - 20.);
        let left = (f32::from(menu.point.x) - 22.).clamp(
            8.,
            (f32::from(w.viewport_size().width) - width - 10.).max(8.),
        );
        let target_y = f32::from(menu.point.y);
        let top = target_y.clamp(
            8.,
            (f32::from(w.viewport_size().height) - height - 9.).max(8.),
        );
        let mut list = col()
            .id("popup")
            .role(Role::Menu)
            .occlude()
            .absolute()
            .top(px(top))
            .left(px(left))
            .w(px(width))
            .h(px(height))
            .bg(p.canvas)
            .p(px(5.))
            .rounded(px(9.))
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .overflow_y_scroll()
            .track_scroll(&menu.scroll);
        for (i, item) in menu.items.iter().enumerate() {
            let action = item.action.clone();
            let dangerous = matches!(
                action,
                Choice::Operation(_, Op::Uninstall) | Choice::Batch(Op::Uninstall)
            );
            let color = if dangerous {
                p.danger
            } else if item.checked {
                p.link
            } else {
                p.secondary
            };
            list = list.child(
                row()
                    .id(("choice", i))
                    .role(Role::MenuItem)
                    .when(matches!(action, Choice::Check), |s| {
                        labelled(s, self.check_hint())
                    })
                    .aria_label(item.name.clone())
                    .control_id(format!("choice-{i}"))
                    .aria_selected(item.checked)
                    .w_full()
                    .h(item_height)
                    .flex_none()
                    .px(px(9.))
                    .gap(px(9.))
                    .rounded(px(5.))
                    .text_size(text_px(13.))
                    .cursor_pointer()
                    .when(menu.hover == Some(i), |s| s.bg(p.selected))
                    .hover(move |s| s.bg(p.hover))
                    .child(icon(item.icon, 16., color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if dangerous { p.danger } else { p.text })
                            .child(item.name.clone()),
                    )
                    .when(item.checked, |s| s.child(icon("check", 15., p.link)))
                    .when(matches!(action, Choice::Open(_)), |s| {
                        s.child(icon("chevron-right", 14., p.secondary))
                    })
                    .on_click(
                        cx.listener(move |this, _, w, cx| this.choose(action.clone(), w, cx)),
                    ),
            );
        }
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("under-menu")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.library.menu = None;
                                cx.stop_propagation();
                                cx.notify()
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.library.menu = None;
                                cx.stop_propagation();
                                cx.notify()
                            }),
                        ),
                )
                .child(list),
        )
    }
}
