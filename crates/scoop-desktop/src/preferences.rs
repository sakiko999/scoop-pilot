//! Settings and maintenance views. All filesystem changes go through the
//! same reviewed requests as the package workspace.
mod cache;
mod downloads;
mod managers;
mod model;
mod sources;

use crate::{
    Page, Pilot,
    catalog::{bytes, enabled, sync_request},
    ui::*,
};
use gpui::{
    AnyElement, App, AppContext as _, Context, Div, ElementId, Entity, FontWeight, Hsla,
    PathPromptOptions, ScrollStrategy, SharedString, Stateful, Subscription,
    UniformListScrollHandle, Window, div, img, prelude::*, px, uniform_list,
};
use gpui_component::{
    Disableable as _, Sizable as _,
    input::{Input, InputEvent, InputState},
    scroll::ScrollableElement as _,
    switch::Switch,
};
use scoop_engine::{
    Action, Backend, Catalog, Language, ManagerId, Mode, PackageSource, Settings, Theme,
};
use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
};
use time::{OffsetDateTime, UtcOffset};

use cache::CacheState;
use managers::{IndexPicker, Probe};
use model::{Field, Section};
use sources::SourceState;

#[derive(Default)]
pub(crate) struct Preferences {
    section: Section,
    fields: HashMap<Field, (Entity<InputState>, Subscription)>,
    mirror: Probe<String>,
    index: IndexPicker,
    index_first: bool,
    sources: SourceState,
    cache: CacheState,
    // Never apply a network result to a different draft after navigation.
    revision: u64,
}

impl Preferences {
    pub(crate) fn reset(&mut self) {
        *self = Self {
            revision: self.revision.wrapping_add(1),
            ..Self::default()
        };
    }

    pub(crate) fn section(&mut self, id: &str) {
        self.index_first = id == "index-sources";
        self.section = match id {
            "index-sources" | "package-managers" => Section::Managers,
            "github-acceleration" => Section::Acceleration,
            "downloads" => Section::Downloads,
            "scoop" => Section::Scoop,
            _ => Section::General,
        };
    }

    fn text(&self, key: Field, cx: &App) -> String {
        self.fields
            .get(&key)
            .map(|(entity, _)| entity.read(cx).value().to_string())
            .unwrap_or_default()
    }

    fn replace(&self, key: Field, value: String, window: &mut Window, cx: &mut Context<Pilot>) {
        if let Some((entity, _)) = self.fields.get(&key) {
            entity.update(cx, |input, cx| input.set_value(value, window, cx));
        }
    }
}

fn hint(text: impl Into<SharedString>, p: Palette) -> Div {
    div()
        .text_size(text_px(12.))
        .text_color(p.secondary)
        .child(text.into())
}

fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(text_px(15.))
        .child(text.into())
}

fn group(p: Palette) -> Div {
    col()
        .w_full()
        .min_w_0()
        .flex_none()
        .border_1()
        .border_color(p.border)
        .rounded(px(9.))
        .bg(p.canvas)
        .overflow_hidden()
}

fn line(p: Palette) -> Div {
    row()
        .flex_wrap()
        .w_full()
        .min_w_0()
        .flex_none()
        .gap_x(px(16.))
        .gap_y(px(8.))
        .px(px(16.))
        .py(px(13.))
        .border_b_1()
        .border_color(p.divider)
}

fn setting(name: &'static str, detail: &'static str, control: impl IntoElement, p: Palette) -> Div {
    line(p)
        .child(
            col()
                .min_w(text_px(142.))
                .flex_1()
                .gap(px(4.))
                .child(div().font_weight(FontWeight::MEDIUM).child(name))
                .when(!detail.is_empty(), |column| column.child(hint(detail, p))),
        )
        .child(control)
}

fn optional_button(
    id: impl Into<ElementId>,
    label: &'static str,
    kind: Kind,
    allowed: bool,
    p: Palette,
) -> Stateful<Div> {
    button(id, label, kind, p).when(!allowed, |el| {
        el.opacity(0.43).tab_stop(false).cursor_default()
    })
}

fn date(timestamp: u64) -> String {
    if timestamp == 0 {
        return "—".into();
    }
    OffsetDateTime::from_unix_timestamp_nanos(i128::from(timestamp) * 1_000_000)
        .ok()
        .map(|time| {
            time.to_offset(UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC))
                .date()
                .to_string()
        })
        .unwrap_or_else(|| "—".into())
}

fn settings_body(content: Div, id: &'static str) -> AnyElement {
    col()
        .size_full()
        .items_center()
        .child(
            content
                .max_w(text_px(940.))
                .w_full()
                .min_w_0()
                .flex_none()
                .px(px(26.))
                .py(px(22.))
                .gap(px(14.)),
        )
        .overflow_y_scrollbar()
        .id(id)
        .into_any_element()
}

impl Pilot {
    fn pref_input(
        &mut self,
        field: Field,
        label: &'static str,
        placeholder: impl Into<SharedString>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Input {
        let p = self.palette(cx);
        let placeholder = placeholder.into();
        let (entity, _) = self.preferences.fields.entry(field).or_insert_with(|| {
            let value = field.value(&self.settings);
            let input = cx.new(|cx| {
                InputState::new(window, cx)
                    .default_value(value)
                    .placeholder(placeholder.clone())
            });
            let subscription = cx.subscribe_in(
                &input,
                window,
                move |this, _, event: &InputEvent, window, cx| match event {
                    InputEvent::Change => {
                        if field == Field::Mirror {
                            this.preferences.mirror = Probe::default();
                        }
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => match field {
                        Field::BucketName | Field::BucketUrl => this.finish_bucket(cx),
                        Field::Mirror => this.save_mirror(None, window, cx),
                        Field::Root => this.save_paths(Section::Scoop, cx),
                        _ => this.save_paths(Section::Downloads, cx),
                    },
                    _ => {}
                },
            );
            (input, subscription)
        });
        // Detection can finish after the editor opens. Update the path hint
        // without replacing an unsaved value or disturbing the selection.
        if entity.read(cx).presentation().placeholder() != &placeholder {
            entity.update(cx, |input, cx| {
                input.set_placeholder(placeholder, window, cx)
            });
        }
        Input::new(entity)
            .text_size(text_px(14.))
            .max_h(p.scale.control(34.))
            .py(px(5.))
            .bg(if p.dark { p.base } else { p.canvas })
            .text_color(p.text)
            .border_color(p.border)
            .aria_label(label)
            .accessibility_id(format!("prefs-{field:?}").to_ascii_lowercase())
    }

    fn change_setting(&mut self, cx: &mut Context<Self>, patch: impl FnOnce(&mut Settings)) {
        let mut next = self.settings.clone();
        patch(&mut next);
        self.configure(next, cx);
    }

    fn save_draft(&mut self, next: Settings, cx: &mut Context<Self>) -> bool {
        if next == self.settings {
            self.notify(self.t("设置没有变化", "No changes to save"), cx);
            return true;
        }
        self.configure(next.clone(), cx);
        if self.settings != next {
            // configure already reported the engine's validation error.
            return false;
        }
        self.notify(self.t("已保存设置", "Settings saved"), cx);
        true
    }

    fn setting_toggle(
        &self,
        id: &'static str,
        name: &'static str,
        detail: &'static str,
        value: bool,
        set: fn(&mut Settings, bool),
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        setting(
            name,
            detail,
            Switch::new(id)
                .accessibility_label(name)
                .accessibility_id(id)
                .checked(value)
                .small()
                .color(p.accent)
                .on_change(cx.listener(move |this, value, _, cx| {
                    this.change_setting(cx, |s| set(s, *value))
                })),
            p,
        )
    }

    fn choices<T: Copy + PartialEq + 'static>(
        &self,
        id: &'static str,
        current: T,
        entries: &[(T, &'static str)],
        set: fn(&mut Settings, T),
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        row()
            .gap(px(4.))
            .max_w_full()
            .flex_wrap()
            .flex_none()
            .children(entries.iter().enumerate().map(|(i, &(value, label))| {
                button(
                    (id, i),
                    label,
                    if value == current {
                        Kind::Selected
                    } else {
                        Kind::Quiet
                    },
                    p,
                )
                .control_id(format!("{id}-{i}"))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.change_setting(cx, |s| set(s, value))),
                )
            }))
    }

    pub(crate) fn settings_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette(cx);
        let sections = [
            (Section::General, "general", self.t("常规", "General")),
            (
                Section::Managers,
                "package-managers",
                self.t("包管理器", "Managers"),
            ),
            (Section::Downloads, "downloads", self.t("下载", "Downloads")),
            (Section::Acceleration, "github-acceleration", "GHProxy"),
            (Section::Scoop, "scoop", "Scoop"),
        ];
        let section = self.preferences.section;
        let content = match section {
            Section::General => self.general_settings(cx),
            Section::Managers => self.manager_settings(cx),
            Section::Downloads => self.download_settings(window, cx),
            Section::Acceleration => self.mirror_settings(window, cx),
            Section::Scoop => self.scoop_settings(window, cx),
        };
        let capacity = self.layout(window).capacity();
        let compact = capacity < if self.zh() { 425. } else { 530. };
        let bar = toolbar(p)
            .gap(px(6.))
            .when(capacity >= 645., |bar| {
                bar.child(title(self.t("设置", "Settings")).mr(px(10.)))
            })
            .children(sections.into_iter().map(|(key, id, label)| {
                let active = key == section;
                let glyph = match key {
                    Section::General => "settings-2",
                    Section::Managers => "boxes",
                    Section::Downloads => "download",
                    Section::Acceleration => "globe",
                    Section::Scoop => "folder-open",
                };
                let control = if compact && !active {
                    labelled(tool(format!("prefs-{id}"), glyph, p).size(px(38.)), label)
                } else {
                    button(
                        format!("prefs-{id}"),
                        label,
                        if active { Kind::Selected } else { Kind::Quiet },
                        p,
                    )
                    .when(compact, |s| s.child(icon(glyph, 17., p.link)))
                };
                control
                    .aria_selected(active)
                    .control_id(format!("settings-{id}"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preferences.section(id);
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(
                labelled(
                    tool("settings-shortcuts", "keyboard", p),
                    self.t("快捷键", "Shortcuts"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.help(cx))),
            );
        col()
            .size_full()
            .child(bar)
            .child(div().flex_1().min_h_0().child(content))
            .into_any_element()
    }

    fn general_settings(&self, cx: &Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let theme = self.choices(
            "theme",
            self.settings.theme,
            &[
                (Theme::System, self.t("跟随系统", "System")),
                (Theme::Light, self.t("浅色", "Light")),
                (Theme::Dark, self.t("深色", "Dark")),
            ],
            |s, v| s.theme = v,
            cx,
        );
        let language = self.choices(
            "language",
            self.settings.language,
            &[(Language::Zh, "简体中文"), (Language::En, "English")],
            |s, v| s.language = v,
            cx,
        );
        let general = group(p)
            .child(setting(self.t("主题", "Theme"), "", theme, p))
            .child(setting(self.t("界面语言", "Language"), "", language, p))
            .child(self.setting_toggle(
                "inspector",
                self.t("显示详情栏", "Show details panel"),
                "",
                self.settings.inspector,
                |s, v| s.inspector = v,
                cx,
            ))
            .child(self.setting_toggle(
                "compact",
                self.t("紧凑行高", "Compact rows"),
                "",
                self.settings.compact,
                |s, v| s.compact = v,
                cx,
            ))
            .child(self.setting_toggle(
                "reduce-motion",
                self.t("减少动画", "Reduce motion"),
                "",
                self.settings.reduce_motion,
                |s, v| s.reduce_motion = v,
                cx,
            ))
            .when(!self.demo && cfg!(windows), |block| {
                block
                    .child(self.setting_toggle(
                        "pinned",
                        self.t("窗口置顶", "Always on top"),
                        "",
                        self.settings.pinned,
                        |s, v| s.pinned = v,
                        cx,
                    ))
                    .child(self.setting_toggle(
                        "opaque",
                        self.t("不透明窗口", "Opaque window"),
                        self.t(
                            "关闭 Windows 11 的 Mica 背景效果。",
                            "Turn off Mica on Windows 11.",
                        ),
                        self.settings.opaque,
                        |s, v| s.opaque = v,
                        cx,
                    ))
                    .child(self.setting_toggle(
                        "close-to-tray",
                        self.t("关闭时最小化到托盘", "Close to system tray"),
                        self.t("可从托盘菜单退出。", "Quit from the tray menu."),
                        self.settings.minimize_to_tray,
                        |s, v| s.minimize_to_tray = v,
                        cx,
                    ))
            });
        let interval = self.choices(
            "refresh-interval",
            self.settings.refresh_minutes,
            &[
                (0, self.t("手动", "Manual")),
                (1, self.t("1 分钟", "1 min")),
                (5, self.t("5 分钟", "5 min")),
                (15, self.t("15 分钟", "15 min")),
                (30, self.t("30 分钟", "30 min")),
                (60, self.t("60 分钟", "60 min")),
            ],
            |s, v| s.refresh_minutes = v,
            cx,
        );
        settings_body(
            col()
                .child(heading(self.t("外观与窗口", "Appearance & window")))
                .child(general)
                .child(heading(self.t("列表刷新", "Package refresh")).mt(px(8.)))
                .child(
                    group(p).child(
                        col()
                            .gap(px(9.))
                            .p(px(16.))
                            .child(hint(
                                self.t(
                                    "按间隔刷新已启用的管理器，可能联网。不会自动安装更新。",
                                    "Scheduled refreshes may use the network. Updates are never installed automatically.",
                                ),
                                p,
                            ))
                            .child(interval),
                    ),
                ),
            "general-settings",
        )
    }

    pub(crate) fn about_page(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let banner = row()
            .gap(px(16.))
            .py(px(10.))
            .child(img("pilot.png").size(px(58.)).flex_none())
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(4.))
                    .child(title("Scoop Pilot"))
                    .child(div().child(self.t(
                        "统一管理 Windows 应用和全局命令行工具",
                        "Manage Windows apps and global tools together",
                    )))
                    .child(hint(
                        format!(
                            "v{}  ·  Rust + GPUI  ·  MIT{}",
                            env!("CARGO_PKG_VERSION"),
                            if self.demo {
                                self.t("  ·  交互预览", "  ·  Preview")
                            } else {
                                ""
                            }
                        ),
                        p,
                    )),
            )
            .child(button("about-repo", "GitHub", Kind::Primary, p).on_click(
                cx.listener(|this, _, _, cx| this.open_url(env!("CARGO_PKG_REPOSITORY"), cx)),
            ));
        let mut entries = group(p);
        for manager in ManagerId::ALL {
            entries = entries.child(self.about_link(
                manager.name(),
                self.manager_summary_text(manager),
                manager.guide(),
                cx,
            ));
        }
        entries = entries
            .child(self.about_link(
                "Mister Download Manager",
                self.t(
                    "可选的多连接下载加速",
                    "Optional multi-connection downloads",
                ),
                "https://github.com/anefzaoui/misterdownloadmanager",
                cx,
            ))
            .child(self.about_link(
                "Argus",
                self.t("界面设计参考", "Interface design reference"),
                "https://github.com/Ray-lea/Argus",
                cx,
            ));
        let body = settings_body(
            col()
                .child(banner)
                .child(heading(self.t("项目与文档", "Projects and documentation")))
                .child(entries)
                .child(hint(
                    self.t(
                        "在线搜索、软件包详情和下载会访问相应软件源。全局命令行工具仅在手动检查时查询更新。",
                        "Online searches, package details and downloads use the configured sources. Global tools check for updates on request.",
                    ),
                    p,
                )),
            "about-scroll",
        );
        col()
            .size_full()
            .child(
                toolbar(p)
                    .child(title(self.t("关于", "About")))
                    .child(div().flex_1())
                    .child(
                        button("about-help", self.t("快捷键", "Shortcuts"), Kind::Normal, p)
                            .on_click(cx.listener(|this, _, _, cx| this.help(cx))),
                    ),
            )
            .child(div().flex_1().min_h_0().child(body))
            .into_any_element()
    }

    fn about_link(
        &self,
        name: &'static str,
        description: &'static str,
        link: &'static str,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        line(p)
            .child(
                div()
                    .font_weight(FontWeight::MEDIUM)
                    .w(text_px(192.))
                    .child(name),
            )
            .child(hint(description, p).flex_1().min_w(text_px(150.)))
            .child(
                labelled(tool(format!("link-{name}"), "external-link", p), name)
                    .on_click(cx.listener(move |this, _, _, cx| this.open_url(link, cx))),
            )
    }
}
