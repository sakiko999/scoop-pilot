use crate::{Page, Pilot, catalog::View, ui::*};
use gpui::{prelude::*, *};
use gpui_component::input::Input;
use scoop_engine::{Backend, Environment, ManagerId, Mode, Settings, Theme};
use time::{OffsetDateTime, UtcOffset};

// Native caption hit testing is handled by the Windows shell. Build these
// controls directly so that every state, including close, has one hover style.
fn caption_button(id: &'static str, glyph: &'static str, p: Palette) -> Stateful<Div> {
    let close = id == "close-window";
    row()
        .id(id)
        .group(id)
        .control_id(id)
        .role(Role::Button)
        .tab_index(0)
        .justify_center()
        .flex_none()
        .w(px(44.))
        .h(px(34.))
        .cursor_pointer()
        .hover(move |style| {
            if close {
                style.bg(p.danger)
            } else {
                style.bg(p.hover)
            }
        })
        .focus_visible(move |style| style.bg(p.selected))
        .child(icon(glyph, 17., p.secondary).when(close, |svg| {
            svg.group_hover(id, |style| style.text_color(white()))
        }))
        .when(cfg!(windows), |s| {
            s.on_mouse_down(MouseButton::Left, |_, w, _| w.prevent_default())
        })
}

/// Policy and availability are different: forced MDM may be missing,
/// and an installed CLI does not indicate that desktop IPC is connected.
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
enum MdmStatus {
    Disabled,
    Checking,
    Cli,
    Ipc,
    Missing,
    Offline,
    Unavailable,
}

impl MdmStatus {
    fn read(settings: &Settings, env: Option<&Environment>, checking: bool) -> Self {
        if settings.backend == Backend::Native {
            return Self::Disabled;
        }
        if checking {
            return Self::Checking;
        }
        let Some(env) = env else {
            return Self::Unavailable;
        };
        match settings.mode {
            Mode::Cli if env.mdm.is_some() => Self::Cli,
            Mode::Cli => Self::Missing,
            Mode::Ipc if env.ipc => Self::Ipc,
            Mode::Ipc => Self::Offline,
        }
    }

    fn label(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Disabled => ("已关闭", "Off"),
            Self::Checking => ("检测中", "Checking"),
            Self::Cli => ("CLI 就绪", "CLI ready"),
            Self::Ipc => ("IPC 已连接", "IPC connected"),
            Self::Missing => ("未找到 CLI", "CLI missing"),
            Self::Offline => ("IPC 未连接", "IPC offline"),
            Self::Unavailable => ("不可用", "Unavailable"),
        };
        if zh { cn } else { en }
    }
}

impl Page {
    pub fn label(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Packages => ("软件包", "Packages"),
            Self::Tasks => ("任务", "Tasks"),
            Self::Downloads => ("下载", "Downloads"),
            Self::Sources => ("软件源", "Sources"),
            Self::Cache => ("清理", "Cleanup"),
            Self::Settings => ("设置", "Settings"),
            Self::About => ("关于", "About"),
        };
        if zh { cn } else { en }
    }
    fn icon(self) -> &'static str {
        match self {
            Self::Packages => "boxes",
            Self::Tasks => "list-todo",
            Self::Downloads => "download",
            Self::Sources => "inbox",
            Self::Cache => "brush-cleaning",
            Self::Settings => "settings-2",
            Self::About => "info",
        }
    }
    fn id(self) -> &'static str {
        match self {
            Self::Packages => "packages",
            Self::Tasks => "tasks",
            Self::Downloads => "downloads",
            Self::Sources => "sources",
            Self::Cache => "cache",
            Self::Settings => "settings",
            Self::About => "about",
        }
    }
    fn shortcut(self) -> &'static str {
        match self {
            Self::Packages => "1",
            Self::Tasks => "4",
            Self::Downloads => "J",
            Self::Sources => "5",
            Self::Cache => "6",
            Self::Settings => "7",
            Self::About => "8",
        }
    }
}
pub(super) fn time_label(stamp: u64) -> String {
    let Ok(time) = OffsetDateTime::from_unix_timestamp_nanos(i128::from(stamp) * 1_000_000) else {
        return "—".into();
    };
    let t = time.to_offset(UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
    format!("{:02}:{:02}:{:02}", t.hour(), t.minute(), t.second())
}
impl Pilot {
    fn key_down(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let m = e.keystroke.modifiers;
        let cmd = m.control || m.platform;
        if e.prefer_character_input || m.alt {
            return;
        }
        if self.dialog.is_some() {
            if key == "escape" {
                self.dialog = None;
                w.focus(&self.focus, cx);
                cx.notify()
            } else if key == "tab" {
                if m.shift {
                    w.focus_prev(cx)
                } else {
                    w.focus_next(cx)
                }
                if !self.modal.contains_focused(w, cx) {
                    w.focus(&self.modal, cx);
                }
            } else {
                return;
            }
        } else if self.library.menu.is_some() {
            if !self.menu_key(key, w, cx) {
                return;
            }
        } else if (cmd && key == "f")
            || (!cmd && key == "/" && w.focused(cx) == Some(self.focus.clone()))
        {
            self.search.update(cx, |s, cx| {
                s.focus(w, cx);
                s.select_all(w, cx)
            });
        } else if key == "f5" || (cmd && key == "r") {
            self.refresh(cx);
        } else if key == "f1" {
            self.help(cx)
        } else if cmd && matches!(key, "1" | "2" | "3") {
            if self.page != Page::Packages {
                self.go(Page::Packages, w, cx);
            }
            self.change_view(
                match key {
                    "1" => View::Installed,
                    "2" => View::Catalog,
                    _ => View::Updates,
                },
                cx,
            );
            w.focus(&self.focus, cx);
        } else if cmd && key == "tab" {
            let i = Page::ALL.iter().position(|v| *v == self.page).unwrap_or(0);
            self.go(Page::ALL[(i + if m.shift { 6 } else { 1 }) % 7], w, cx);
        } else if cmd
            && let Some(to) = Page::ALL
                .into_iter()
                .find(|v| v.shortcut().eq_ignore_ascii_case(key))
        {
            self.go(to, w, cx)
        } else if key == "escape" {
            if self.search.read(cx).focus_handle(cx).is_focused(w) {
                self.set_query("", w, cx);
                w.focus(&self.focus, cx);
            } else if self.page == Page::Packages {
                if self.library.focused.take().is_none() {
                    if self.library.marks.is_empty() {
                        self.set_query("", w, cx)
                    } else {
                        self.library.clear_marks()
                    }
                }
                w.focus(&self.focus, cx);
                cx.notify();
            } else {
                return;
            }
        } else if self.page != Page::Packages
            || !self.focus.is_focused(w)
            || !self.package_key(key, cmd, m.shift, cx)
        {
            return;
        }
        w.prevent_default();
        cx.stop_propagation();
    }
    fn search_hint(&self) -> &'static str {
        match self.page {
            Page::Packages if self.library.filters.view == View::Updates => {
                self.t("筛选可更新的软件包", "Filter updates")
            }
            Page::Packages
                if !ManagerId::ALL
                    .iter()
                    .copied()
                    .any(|id| !id.uses_catalog() && self.in_scope(id)) =>
            {
                self.t(
                    "搜索软件包，按 Enter 搜索全部",
                    "Filter packages, Enter to search all",
                )
            }
            Page::Packages => self.t(
                "搜索软件包，按 Enter 在线搜索",
                "Filter packages, Enter to search online",
            ),
            Page::Tasks => self.t("搜索任务、软件包或命令", "Find tasks, packages or commands"),
            Page::Downloads => self.t(
                "搜索下载文件、软件包或下载器",
                "Find files, packages or downloaders",
            ),
            Page::Sources => self.t("搜索软件源或仓库地址", "Find sources or repositories"),
            Page::Cache if self.cleanup.on_leftovers() => self.t(
                "输入完整软件名，按 Enter 扫描残留",
                "Type an exact app name and press Enter to scan",
            ),
            Page::Cache if self.cleanup.in_history() => {
                self.t("搜索隔离的文件或注册表项", "Find quarantined files or keys")
            }
            Page::Cache => self.t("搜索缓存文件或软件包", "Find cache files or packages"),
            _ => self.t("搜索软件包", "Search packages"),
        }
    }
    fn title_bar(&mut self, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let mac = cfg!(target_os = "macos");
        let layout = self.layout(w);
        let width = layout.width;
        let theme = mac || width > 900.;
        let status_in_title = !layout.has_status_bar();
        let margin = if mac {
            if status_in_title { 153. } else { 135. }
        } else if theme {
            211.
        } else {
            175.
        };
        let search_width = (width * 0.44)
            .max(p.scale.scaled(276.))
            .min(p.scale.scaled(600.))
            .min((width - margin * 2.).max(120.));
        let show_brand =
            (width - search_width) / 2. >= (if mac { 118. } else { 56. }) + p.scale.scaled(90.);
        let hint = if p.scale.capacity(search_width) < 270. {
            self.t("搜索", "Search")
        } else {
            self.search_hint()
        };
        if self.search_hint != hint {
            self.search_hint = hint;
            self.search
                .update(cx, |s, cx| s.set_placeholder(hint, w, cx));
        }
        let focused = self.search.read(cx).focus_handle(cx).is_focused(w);
        let can_search = self.page == Page::Packages && self.library.filters.view != View::Updates;
        let search = row()
            .w(px(search_width))
            .h(p.scale.control(35.))
            .id("search-area")
            .control_id("search")
            .role(Role::Search)
            .px(px(8.))
            .gap(px(6.))
            .rounded(px(7.))
            .border_1()
            .border_color(if focused { p.accent } else { p.border })
            .bg(if focused {
                p.canvas
            } else {
                p.canvas.opacity(0.72)
            })
            .child(icon("search", 16., p.secondary))
            .child(
                div().flex_1().min_w_0().child(
                    Input::new(&self.search)
                        .appearance(false)
                        .bordered(false)
                        .focus_bordered(false)
                        .cleanable(false)
                        .py_0()
                        .max_h(p.scale.control(32.))
                        .text_size(text_px(13.)),
                ),
            )
            .when(
                self.query.is_empty() && p.scale.capacity(search_width) > 400.,
                |s| {
                    s.child(
                        caption(if mac { "⌘ F" } else { "Ctrl+F" }, p)
                            .border_1()
                            .border_color(p.border)
                            .rounded(px(4.))
                            .px(px(4.))
                            .text_size(text_px(11.)),
                    )
                },
            )
            .when(!self.query.is_empty(), |s| {
                s.when(can_search, |s| {
                    s.child(
                        labelled(
                            tool("search-online", "arrow-right", p).size(px(25.)),
                            self.t("搜索全部软件包", "Search all packages"),
                        )
                        .control_id("search-online")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.search_online(cx);
                            w.focus(&this.focus, cx)
                        })),
                    )
                })
                .child(
                    labelled(
                        tool("clear-search", "x", p).size(px(25.)),
                        self.t("清空搜索", "Clear search"),
                    )
                    .on_click(cx.listener(|this, _, w, cx| {
                        this.set_query("", w, cx);
                        this.search.update(cx, |s, cx| s.focus(w, cx))
                    })),
                )
            });
        let brand = row()
            .h_full()
            .flex_1()
            .min_w_0()
            .pl(px(if mac && !w.is_fullscreen() { 82. } else { 17. }))
            .gap(px(9.))
            .window_control_area(WindowControlArea::Drag)
            .child(img("pilot.png").size(px(23.)).flex_shrink_0())
            .when(show_brand && (mac || !status_in_title), |s| {
                s.child(
                    div()
                        .text_size(text_px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Scoop Pilot"),
                )
            });
        let brand = if !mac && status_in_title {
            // Keep the interactive status outside the draggable region.
            row()
                .h_full()
                .min_w_0()
                .flex_1()
                .child(brand.flex_none())
                .child(self.mdm_indicator(true, cx))
                .child(
                    spacer()
                        .h_full()
                        .window_control_area(WindowControlArea::Drag),
                )
        } else {
            brand
        };
        let controls = row()
            .h_full()
            .flex_1()
            .min_w_0()
            .items_start()
            .child(
                spacer()
                    .h_full()
                    .window_control_area(WindowControlArea::Drag),
            )
            .when(mac && status_in_title, |s| {
                s.child(self.mdm_indicator(true, cx))
            })
            .when(theme, |s| {
                s.child(
                    labelled(
                        tool("theme", if p.dark { "sun" } else { "moon" }, p).mt(px(3.)),
                        self.t("切换主题", "Switch theme"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        let theme = if this.palette(cx).dark {
                            Theme::Light
                        } else {
                            Theme::Dark
                        };
                        this.configure(
                            scoop_engine::Settings {
                                theme,
                                ..this.settings.clone()
                            },
                            cx,
                        )
                    })),
                )
            })
            .when(mac, |s| s.pr(px(14.)).items_center())
            .when(!mac, |s| {
                // Windows handles mouse clicks in caption areas via WM_NCLBUTTONUP.
                s.when(cfg!(windows), |s| {
                    s.child(
                        labelled(
                            tool(
                                "pin-window",
                                if self.settings.pinned {
                                    "pin-off"
                                } else {
                                    "pin"
                                },
                                p,
                            )
                            .mt(px(2.)),
                            self.t("窗口置顶", "Always on top"),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.configure(
                                scoop_engine::Settings {
                                    pinned: !this.settings.pinned,
                                    ..this.settings.clone()
                                },
                                cx,
                            )
                        })),
                    )
                })
                .child(
                    caption_button("minimize", "minus", p)
                        .aria_label(self.t("最小化", "Minimize"))
                        .window_control_area(WindowControlArea::Min)
                        .on_click(|e, w, _| {
                            if !cfg!(windows) || e.is_keyboard() {
                                w.minimize_window()
                            }
                        }),
                )
                .child(
                    caption_button(
                        "maximize",
                        if w.is_maximized() { "copy" } else { "square" },
                        p,
                    )
                    .aria_label(self.t("最大化或还原", "Maximize or restore"))
                    .window_control_area(WindowControlArea::Max)
                    .on_click(|e, w, _| {
                        if !cfg!(windows) || e.is_keyboard() {
                            w.zoom_window()
                        }
                    }),
                )
                .child(
                    caption_button("close-window", "x", p)
                        .aria_label(self.t("关闭", "Close"))
                        .window_control_area(WindowControlArea::Close)
                        .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                            if (!cfg!(windows) || e.is_keyboard()) && this.may_close(false, cx) {
                                w.remove_window()
                            }
                        })),
                )
            });
        row()
            .flex_none()
            .w_full()
            .h(layout.title_height())
            .child(brand)
            .child(search)
            .child(controls)
    }
    fn rail(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let layout = self.layout(w);
        let room = layout.height - f32::from(layout.title_height()) - 30.;
        let item_height = (room / Page::ALL.len() as f32).floor().clamp(
            28.,
            if layout.labels {
                f32::from(p.scale.control(59.))
            } else {
                52.
            },
        );
        let mut rail = col()
            .w(px(layout.rail))
            .pt(px(6.))
            .pb(px(9.))
            .px(px(8.))
            .h_full()
            .flex_none()
            .gap(px(2.));
        for to in Page::ALL {
            if to == Page::Settings {
                rail = rail.child(spacer());
            }
            let selected = self.page == to;
            let fg = if selected { p.link } else { p.secondary };
            let count = if to == Page::Tasks {
                self.tasks.iter().filter(|t| t.phase.active()).count()
            } else if to == Page::Cache {
                self.cleanup.count()
            } else {
                0
            };
            let transfer = to == Page::Downloads
                && self
                    .tasks
                    .iter()
                    .any(|t| t.phase == scoop_engine::Phase::Downloading);
            let text = to.label(self.zh());
            let name = format!(
                "{}  ·  {}{}",
                text,
                if cfg!(target_os = "macos") {
                    "⌘"
                } else {
                    "Ctrl+"
                },
                to.shortcut()
            );
            rail = rail.child(
                labelled(
                    col()
                        .id(to.id())
                        .role(Role::Button)
                        .aria_selected(selected)
                        .tab_index(0)
                        .relative()
                        .cursor_pointer()
                        .items_center()
                        .justify_center()
                        .gap(px(4.))
                        .flex_none()
                        .w_full()
                        .h(px(item_height))
                        .rounded(px(8.))
                        .border_1()
                        .border_color(transparent_black())
                        .bg(if selected {
                            p.selected
                        } else {
                            transparent_black()
                        })
                        .when(!selected, |s| s.hover(move |s| s.bg(p.hover)))
                        .focus_visible(move |s| s.border_color(p.link))
                        .active(move |s| s.bg(p.pressed))
                        .child(icon(to.icon(), 19., fg))
                        .when(layout.labels, |s| {
                            s.child(
                                div()
                                    .text_color(fg)
                                    .whitespace_nowrap()
                                    .text_size(text_px(if self.zh() { 12. } else { 11. }))
                                    .font_weight(if selected {
                                        FontWeight::SEMIBOLD
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .child(text),
                            )
                        })
                        .when(transfer, |s| {
                            s.child(dot(p.success).absolute().right(px(8.)).top(px(9.)))
                        })
                        .when(count > 0 && !layout.labels, |s| {
                            s.child(dot(p.accent).absolute().right(px(3.)).top(px(4.)))
                        })
                        .when(count > 0 && layout.labels, |s| {
                            s.child(
                                row()
                                    .absolute()
                                    .right(px(2.))
                                    .top(px(2.))
                                    .min_w(px(16.))
                                    .h(p.scale.extent(16., 15.))
                                    .px(px(3.))
                                    .rounded_full()
                                    .bg(p.accent)
                                    .text_color(p.on_accent)
                                    .text_size(text_px(10.))
                                    .justify_center()
                                    .child(count.to_string()),
                            )
                        }),
                    name,
                )
                .aria_label(text)
                .control_id(to.id())
                .on_click(cx.listener(move |this, _, w, cx| this.go(to, w, cx))),
            );
        }
        rail
    }

    pub(crate) fn settings_at(&mut self, section: &str, w: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Settings, w, cx);
        self.preferences.section(section);
        cx.notify();
    }
    fn mdm_indicator(&self, compact: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let p = self.palette(cx);
        let status = MdmStatus::read(
            &self.settings,
            self.catalog.as_deref().map(|c| &c.environment),
            self.loading || self.refreshing,
        );
        let (color, detail) = match status {
            MdmStatus::Disabled => (
                p.muted,
                self.t("使用包管理器原生下载", "Using the manager's downloader"),
            ),
            MdmStatus::Checking => (p.link, self.t("正在检测下载器", "Detecting downloader")),
            MdmStatus::Cli | MdmStatus::Ipc => (
                p.success,
                if self.settings.backend == Backend::Auto {
                    self.t("自动模式，预下载失败时回退", "Auto mode with fallback")
                } else {
                    self.t("仅 MDM", "MDM only")
                },
            ),
            _ if self.settings.backend == Backend::Mdm => (
                p.danger,
                self.t("仅 MDM 模式下无法预下载", "MDM-only prefetch unavailable"),
            ),
            _ => (
                p.warning,
                self.t(
                    "自动模式将使用备用下载方式",
                    "Auto mode will use a fallback downloader",
                ),
            ),
        };
        let label = format!("MDM · {}", status.label(self.zh()));
        let hint = format!(
            "{label} · {detail} · {}",
            self.t("打开下载设置", "Open download settings")
        );
        labelled(
            button("mdm-status", "", Kind::Quiet, p)
                .h(p.scale.extent(24., 18.))
                .px(px(5.))
                .text_color(p.muted)
                .text_size(text_px(12.))
                .font_weight(FontWeight::NORMAL)
                .child(dot(color))
                .child(if compact { "MDM".to_string() } else { label }),
            hint,
        )
        .control_id("mdm-status")
        .on_click(cx.listener(|this, _, w, cx| this.settings_at("downloads", w, cx)))
    }
    fn status_bar(&self, w: &Window, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let room = self.layout(w).capacity();
        let narrow = room < 886.;
        let short = room < 615.;
        let tiny = room < 430.;
        let busy = self.loading || self.refreshing || !self.pending.is_empty();
        let count = ManagerId::ALL
            .into_iter()
            .filter(|&id| self.active_manager(id))
            .count();
        let warnings = self.issue_messages();
        let pending = self.tasks.iter().filter(|t| t.phase.active()).count();
        let last = self
            .inventories
            .values()
            .map(|inv| inv.checked_at)
            .chain(self.catalog.as_ref().map(|c| c.scanned_at))
            .max()
            .unwrap_or_default();
        let item = |id| {
            button(id, "", Kind::Quiet, p)
                .h(p.scale.extent(24., 18.))
                .px(px(5.))
                .text_color(p.muted)
                .text_size(text_px(12.))
                .font_weight(FontWeight::NORMAL)
        };
        row()
            .h(p.scale.extent(31., 18.))
            .flex_none()
            .border_t_1()
            .border_color(p.border)
            .px(px(10.))
            .gap(px(4.))
            .text_size(text_px(12.))
            .text_color(p.muted)
            .when(!narrow, |s| {
                s.child(
                    item("status-about")
                        .child(concat!("v", env!("CARGO_PKG_VERSION")))
                        .on_click(cx.listener(|this, _, w, cx| this.go(Page::About, w, cx))),
                )
            })
            .when(
                self.demo && (!tiny || warnings.is_empty() && pending == 0),
                |s| {
                    s.child(
                        div()
                            .text_color(p.link)
                            .px(px(4.))
                            .child(self.t("交互预览", "Preview")),
                    )
                },
            )
            .child(
                item("manager-status")
                    .when(!short, |s| {
                        s.child(format!("{} {count}", self.t("包管理器", "Managers")))
                    })
                    .when(short, |s| {
                        labelled(
                            s.child(icon("boxes", 15., p.secondary))
                                .child(count.to_string()),
                            self.t("包管理器", "Managers"),
                        )
                    })
                    .on_click(
                        cx.listener(|this, _, w, cx| this.settings_at("package-managers", w, cx)),
                    ),
            )
            .when(!warnings.is_empty(), |s| {
                s.child(
                    item("issues")
                        .child(icon("triangle-alert", 14., p.warning))
                        .text_color(p.warning)
                        .child(if short {
                            warnings.len().to_string()
                        } else {
                            format!("{} {}", warnings.len(), self.t("条提示", "warnings"))
                        })
                        .on_click(cx.listener(|this, _, _, cx| this.show_issues(cx))),
                )
            })
            .when(pending > 0, |s| {
                s.child(
                    item("active-jobs")
                        .text_color(p.link)
                        .child(icon("list-todo", 14., p.link))
                        .child(if short {
                            pending.to_string()
                        } else {
                            format!("{pending} {}", self.t("项任务", "active"))
                        })
                        .on_click(cx.listener(|this, _, w, cx| this.go(Page::Tasks, w, cx))),
                )
            })
            .child(spacer())
            .when(!tiny, |s| {
                s.child(
                    item("ghproxy-status")
                        .child(format!(
                            "GHProxy · {}",
                            if self.settings.ghproxy_enabled {
                                self.t("已开启", "On")
                            } else {
                                self.t("已关闭", "Off")
                            }
                        ))
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.settings_at("github-acceleration", w, cx)
                        })),
                )
            })
            .when(!tiny, |s| {
                s.child(dot(if busy {
                    p.link
                } else if warnings.is_empty() && count > 0 {
                    p.success
                } else {
                    p.warning
                }))
                .child(if busy {
                    self.t("扫描中", "Scanning").to_string()
                } else if last == 0 {
                    self.t("未就绪", "Not ready").to_string()
                } else {
                    if short {
                        time_label(last)
                    } else {
                        format!("{} {}", time_label(last), self.t("已刷新", "refreshed"))
                    }
                })
            })
            .child(self.mdm_indicator(short, cx))
    }
    fn toast_view(&self, w: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let toast = self.toast.as_ref()?;
        let p = self.palette(cx);
        let task = toast.task;
        let scan = task
            .and_then(|id| self.tasks.iter().find(|t| t.id == id))
            .and_then(|t| t.leftovers.as_ref())
            .is_some_and(|r| !r.items.is_empty())
            && self.cleanup.count() > 0;
        let layout = self.layout(w);
        Some(
            row()
                .absolute()
                .bottom(if layout.short() {
                    px(10.)
                } else {
                    p.scale.extent(44., 18.)
                })
                .left(px(layout.rail))
                .right_0()
                .justify_center()
                .child(
                    row()
                        .id("notification")
                        .control_id("notification")
                        .max_w(px((layout.content - 24.).min(p.scale.scaled(760.))))
                        .gap(px(12.))
                        .pl(px(16.))
                        .pr(px(6.))
                        .py(px(7.))
                        .rounded(px(9.))
                        .border_1()
                        .border_color(p.border)
                        .bg(p.canvas)
                        .shadow_md()
                        .occlude()
                        .text_size(text_px(13.))
                        .child(icon(
                            if toast.failed {
                                "triangle-alert"
                            } else if task.is_some() {
                                "circle-check"
                            } else {
                                "info"
                            },
                            16.,
                            if toast.failed { p.danger } else { p.link },
                        ))
                        .child(
                            div()
                                .min_w_0()
                                .line_clamp(if layout.short() { 2 } else { 3 })
                                .child(toast.message.clone()),
                        )
                        .when(scan, |s| {
                            s.child(
                                button(
                                    "view-leftovers",
                                    self.t("查看残留", "Leftovers"),
                                    Kind::Quiet,
                                    p,
                                )
                                .text_color(p.link)
                                .control_id("view-leftovers")
                                .on_click(cx.listener(|this, _, w, cx| this.open_leftovers(w, cx))),
                            )
                        })
                        .when_some(
                            task.filter(|_| !scan || layout.capacity() >= 480.),
                            |s, id| {
                                s.child(
                                    button(
                                        "view-task",
                                        self.t("查看任务", "View task"),
                                        Kind::Quiet,
                                        p,
                                    )
                                    .text_color(p.link)
                                    .control_id("view-task")
                                    .on_click(cx.listener(
                                        move |this, _, w, cx| {
                                            this.go(Page::Tasks, w, cx);
                                            this.transfers.focus_task(id);
                                            cx.notify()
                                        },
                                    )),
                                )
                            },
                        )
                        .child(
                            labelled(tool("dismiss", "x", p), self.t("关闭", "Dismiss")).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.toast = None;
                                    cx.notify()
                                }),
                            ),
                        ),
                ),
        )
    }
}

impl Render for Pilot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette(cx);
        let page = match self.page {
            Page::Packages => self.packages_page(window, cx),
            Page::Tasks => self.tasks_page(window, cx),
            Page::Downloads => self.downloads_page(window, cx),
            Page::Sources => self.sources_page(window, cx),
            Page::Cache => self.cleanup_page(window, cx),
            Page::Settings => self.settings_page(window, cx),
            Page::About => self.about_page(window, cx),
        };
        col()
            .id("scoop-pilot")
            .key_context("Pilot")
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_down))
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(if self.host.mica() {
                p.base.opacity(0.68)
            } else {
                p.base
            })
            .text_size(text_px(14.))
            .text_color(p.text)
            .when(cfg!(windows), |s| s.font_family("Segoe UI"))
            .child(self.title_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.rail(window, cx))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .bg(p.canvas)
                            .rounded_tl(px(12.))
                            .border_l_1()
                            .border_t_1()
                            .border_color(p.border)
                            .child(
                                col()
                                    .relative()
                                    .flex_1()
                                    .w_full()
                                    .min_h_0()
                                    .overflow_hidden()
                                    .child(page),
                            )
                            .when(self.layout(window).has_status_bar(), |s| {
                                s.child(self.status_bar(window, cx))
                            }),
                    ),
            )
            .when(self.dialog.is_none(), |s| {
                s.children(self.toast_view(window, cx))
                    .children(self.menu_layer(window, cx))
            })
            .children(self.dialog_view(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::{Palette, caption_button};

    #[test]
    fn native_caption_buttons_build_with_one_hover_style_on_all_platforms() {
        for dark in [true, false] {
            let p = Palette::new(Default::default(), dark);
            for (id, glyph) in [
                ("minimize", "minus"),
                ("maximize", "square"),
                ("maximize", "copy"),
                ("close-window", "x"),
            ] {
                let _ = caption_button(id, glyph, p);
            }
        }
    }
}

#[cfg(test)]
mod status_tests {
    use super::{Backend, Environment, MdmStatus, Mode, Settings};

    #[test]
    fn mdm_indicator_tracks_selected_transport_and_download_policy() {
        let mut env = Environment::default();
        let mut settings = Settings::default();
        let status = |s: &Settings, e: &Environment| MdmStatus::read(s, Some(e), false);
        assert_eq!(MdmStatus::read(&settings, None, true), MdmStatus::Checking);
        assert_eq!(
            MdmStatus::read(&settings, None, false),
            MdmStatus::Unavailable
        );
        assert_eq!(status(&settings, &env), MdmStatus::Missing);
        env.mdm = Some("mdm.exe".into());
        assert_eq!(status(&settings, &env), MdmStatus::Cli);
        settings.mode = Mode::Ipc;
        assert_eq!(status(&settings, &env), MdmStatus::Offline);
        env.ipc = true;
        assert_eq!(status(&settings, &env), MdmStatus::Ipc);
        settings.backend = Backend::Mdm;
        env.ipc = false;
        assert_eq!(status(&settings, &env), MdmStatus::Offline);
        settings.backend = Backend::Native;
        assert_eq!(
            MdmStatus::read(&settings, Some(&env), true),
            MdmStatus::Disabled
        );
    }
}
