#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod catalog;
mod chrome;
mod cleanup;
mod demo;
mod dialogs;
mod files;
mod host;
mod packages;
mod preferences;
mod runtime;
mod scale;
mod transfers;
mod ui;
#[cfg(feature = "ui-test")]
mod walkthrough;

use catalog::{Inventories, View};
use dialogs::Dialog;
use gpui::{App, AppContext as _, Context, Entity, FocusHandle, Window, WindowAppearance};
use gpui_component::{
    Root, ThemeMode,
    input::{InputEvent, InputState},
};
use host::{Geometry, Native};
use packages::Workspace;
use scale::TextScale;
use scoop_engine::{Catalog, Engine, Language, ManagerId, Settings, Task, Theme};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    path::PathBuf,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use ui::{Assets, Palette};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Page {
    #[default]
    Packages,
    Tasks,
    Downloads,
    Sources,
    Cache,
    Settings,
    About,
}
impl Page {
    const ALL: [Self; 7] = [
        Self::Packages,
        Self::Tasks,
        Self::Downloads,
        Self::Sources,
        Self::Cache,
        Self::Settings,
        Self::About,
    ];
}
fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn diagnostics(message: impl AsRef<str>) {
    if std::env::args_os().any(|arg| arg == "--diagnostics") {
        eprintln!("[Scoop Pilot] {}", message.as_ref())
    }
}
struct Toast {
    message: String,
    task: Option<u64>,
    failed: bool,
    expires: Instant,
}
struct Pilot {
    dir: Option<PathBuf>,
    demo: bool,
    preview: demo::Demo,
    settings: Settings,
    engine: Option<Arc<Engine>>,
    catalog: Option<Arc<Catalog>>,
    inventories: Inventories,
    tasks: VecDeque<Task>,
    pending: HashSet<ManagerId>,
    errors: HashMap<ManagerId, String>,
    generations: HashMap<ManagerId, u64>,
    startup_error: Option<String>,
    refreshing: bool,
    visible: bool,
    last_refresh: Instant,
    last_downloader_check: Option<Instant>,
    loading: bool,
    library: Workspace,
    online: runtime::Search,
    preferences: preferences::Preferences,
    transfers: transfers::Transfers,
    cleanup: cleanup::Cleanup,
    page: Page,
    query: String,
    search: Entity<InputState>,
    search_hint: &'static str,
    focus: FocusHandle,
    modal: FocusHandle,
    dialog: Option<Dialog>,
    toast: Option<Toast>,
    geometry: Geometry,
    host: Native,
    text_scale: TextScale,
    force_opaque: bool,
}
impl Pilot {
    fn new(
        dir: Option<PathBuf>,
        settings: Settings,
        geometry: Geometry,
        force_opaque: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let demo = dir.is_none();
        let search = cx.new(|cx| InputState::new(window, cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        cx.subscribe_in(
            &search,
            window,
            |this, input, event: &InputEvent, window, cx| match event {
                InputEvent::Change => {
                    let q = input.read(cx).value().to_string();
                    if this.query != q {
                        if matches!(this.page, Page::Settings | Page::About) {
                            this.page = Page::Packages;
                            this.library.reset_view(View::Installed);
                        }
                        this.query = q;
                        this.query_changed(cx);
                    }
                }
                InputEvent::PressEnter { .. }
                    if this.page == Page::Cache && this.cleanup.on_leftovers() =>
                {
                    this.scan_by_name(window, cx);
                }
                InputEvent::PressEnter { .. } if this.page == Page::Packages => {
                    if this.library.filters.view != View::Updates {
                        this.search_online(cx);
                    }
                    window.focus(&this.focus, cx);
                }
                _ => {}
            },
        )
        .detach();
        let host = Native::new(window, demo, cx);
        let text_scale = host.text_scale().unwrap_or_default();
        let mut this = Self {
            library: Workspace::new(dir.as_deref()),
            dir,
            demo,
            preview: Default::default(),
            settings,
            geometry,
            force_opaque,
            host,
            text_scale,
            search,
            search_hint: "",
            focus,
            modal: cx.focus_handle(),
            dialog: None,
            toast: None,
            query: String::new(),
            page: Page::Packages,
            preferences: Default::default(),
            transfers: Default::default(),
            cleanup: Default::default(),
            engine: None,
            catalog: None,
            inventories: Default::default(),
            tasks: VecDeque::new(),
            pending: Default::default(),
            errors: Default::default(),
            generations: Default::default(),
            online: Default::default(),
            startup_error: None,
            refreshing: false,
            visible: window.is_visible(),
            loading: !demo,
            last_refresh: Instant::now(),
            last_downloader_check: Some(Instant::now()),
        };
        cx.set_reduce_motion(this.settings.reduce_motion);
        this.apply_theme(cx);
        this.connect(cx);
        this.start_clock(cx);
        let view = cx.weak_entity();
        window.on_window_should_close(cx, move |_, cx| {
            view.update(cx, |this, cx| this.may_close(false, cx))
                .unwrap_or(true)
        });
        // A queued operation can remove the focused button. Keep the next
        // keystroke routed to this window or to its open confirmation.
        cx.on_focus_lost(window, |this, w, cx| {
            let target = if this.dialog.is_some() {
                &this.modal
            } else {
                &this.focus
            };
            w.focus(target, cx);
            w.defer(cx, |w, _| w.refresh());
        })
        .detach();
        cx.observe_window_bounds(window, |this, w, cx| {
            this.geometry.track(w);
            this.library.menu = None;
            cx.notify();
        })
        .detach();
        cx.observe_window_visibility(window, |this, visibility, _, _| {
            this.visible = visibility.is_visible();
        })
        .detach();
        cx.observe_window_appearance(window, |this, _, cx| {
            if this.settings.theme == Theme::System {
                this.apply_theme(cx);
                cx.notify();
            }
        })
        .detach();
        this
    }
    fn zh(&self) -> bool {
        self.settings.language == Language::Zh
    }
    fn t(&self, zh: &'static str, en: &'static str) -> &'static str {
        if self.zh() { zh } else { en }
    }
    fn palette(&self, cx: &App) -> Palette {
        Palette::new(
            self.text_scale,
            match self.settings.theme {
                Theme::Dark => true,
                Theme::Light => false,
                Theme::System => matches!(
                    cx.window_appearance(),
                    WindowAppearance::Dark | WindowAppearance::VibrantDark
                ),
            },
        )
    }
    fn apply_theme(&self, cx: &mut Context<Self>) {
        gpui_component::set_locale(if self.zh() { "zh-CN" } else { "en" });
        let dark = self.palette(cx).dark;
        gpui_component::Theme::change(
            if dark {
                ThemeMode::Dark
            } else {
                ThemeMode::Light
            },
            None,
            cx,
        );
        self.text_scale.apply(cx);
        self.host.apply(&self.settings, dark, self.force_opaque);
    }
    #[cfg(windows)]
    fn refresh_text_scale(&mut self, cx: &mut Context<Self>) {
        if let Some(scale) = self.host.text_scale() {
            self.change_text_scale(scale, cx);
        }
    }
    #[cfg(any(windows, feature = "ui-test"))]
    fn change_text_scale(&mut self, scale: TextScale, cx: &mut Context<Self>) {
        if self.text_scale != scale {
            self.text_scale = scale;
            self.library.menu = None;
            if let Some(dialog) = &self.dialog {
                dialog.remeasure(scale);
            }
            scale.apply(cx);
            cx.notify();
        }
    }
    fn notify(&mut self, message: impl Into<String>, cx: &mut Context<Self>) {
        self.toast = Some(Toast {
            message: message.into(),
            task: None,
            failed: false,
            expires: Instant::now() + Duration::from_secs(5),
        });
        cx.notify();
    }
    fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(text));
        self.notify(self.t("已复制到剪贴板", "Copied to clipboard"), cx)
    }
    fn set_query(&mut self, value: impl Into<String>, window: &mut Window, cx: &mut Context<Self>) {
        self.query = value.into();
        self.search
            .update(cx, |s, cx| s.set_value(self.query.clone(), window, cx));
        self.query_changed(cx);
    }
    fn go(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        self.toast = None;
        self.page = page;
        if page == Page::Cache {
            self.cleanup.enter();
        }
        self.library.reset_view(View::Installed);
        self.transfers.reset(page);
        self.preferences.reset();
        self.set_query("", window, cx);
        window.focus(&self.focus, cx);
    }
    fn browse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.go(Page::Packages, window, cx);
        self.change_view(View::Catalog, cx);
    }
    fn browse_source(
        &mut self,
        manager: ManagerId,
        source: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.browse(window, cx);
        self.library.filters.manager = Some(manager);
        if !source.is_empty() {
            self.library.filters.source = Some((manager, source))
        }
        self.relist(true, cx);
    }
    fn open_package(
        &mut self,
        manager: ManagerId,
        id: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go(Page::Packages, window, cx);
        self.library.filters.manager = Some(manager);
        self.set_query(id.clone(), window, cx);
        if let Some(row) = self
            .library
            .index
            .rows
            .iter()
            .find(|r| r.id == id && r.manager == manager)
        {
            self.library.focused = Some(row.key.clone());
            self.relist(true, cx);
        }
    }
    fn may_close(&mut self, exit: bool, cx: &mut Context<Self>) -> bool {
        self.geometry.save(self.dir.as_deref());
        if !exit && self.settings.minimize_to_tray && self.host.hide() {
            return false;
        }
        if !self.demo
            && (self.cleanup.busy || self.engine.as_ref().is_some_and(|engine| engine.busy()))
        {
            self.host.show();
            self.notify(
                self.t(
                    "仍有任务在执行，请等待完成或取消任务后退出。",
                    "Finish or cancel pending tasks before quitting.",
                ),
                cx,
            );
            return false;
        }
        true
    }
}

fn configuration(demo: bool) -> (Option<PathBuf>, Settings) {
    if demo {
        return (None, Settings::default());
    }
    #[cfg(feature = "ui-test")]
    if walkthrough::scoop::requested() {
        let (dir, settings) = walkthrough::scoop::profile().expect("Isolated Windows fixture");
        return (Some(dir), settings);
    }
    let dir = Settings::directory().expect("Scoop Pilot configuration directory");
    let settings = Settings::load(&dir).unwrap_or_default();
    (Some(dir), settings)
}

fn main() {
    let args = std::env::args_os().collect::<Vec<_>>();
    let flag = |name: &str| args.iter().any(|v| v == name);
    let demo = !cfg!(windows) || flag("--demo");
    let force_opaque = flag("--opaque-window");
    let Some(_instance) = host::single_instance(demo) else {
        return;
    };
    let (dir, settings) = configuration(demo);
    let geometry = Geometry::load(dir.as_deref());
    diagnostics("Starting GPUI");
    gpui_platform::application()
        .with_assets(Assets)
        .run(move |cx| {
            gpui_component::init(cx);
            cx.on_window_closed(|cx, _| cx.quit()).detach();
            let options = geometry.options(&settings, force_opaque, cx);
            let window = cx.open_window(options, move |window, cx| {
                let pilot =
                    cx.new(|cx| Pilot::new(dir, settings, geometry, force_opaque, window, cx));
                #[cfg(feature = "ui-test")]
                if demo || walkthrough::scoop::requested() {
                    walkthrough::start(&pilot, window, cx);
                }
                diagnostics("GPUI window initialized");
                cx.new(|cx| Root::new(pilot, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = window.await {
                    eprintln!("Could not open Scoop Pilot: {err:#}");
                    cx.update(|cx| cx.quit());
                    std::process::exit(1);
                }
            })
            .detach();
            cx.activate(true);
        });
}
