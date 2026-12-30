use crate::Session;
use scoop_engine::{Language, Settings, Theme};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};
use tauri::{
    App, AppHandle, Emitter, Manager, WebviewWindow, Window, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

/// Store logical dimensions, never absolute screen coordinates. A laptop
/// can lose an external monitor or change its scale while Pilot is closed.
#[derive(Debug, Serialize, Deserialize)]
pub(crate) struct Geometry {
    width: u32,
    height: u32,
    maximized: bool,
}

impl Geometry {
    fn read(dir: &Path) -> Option<Self> {
        let read = |name: &str| fs::read(dir.join(name)).ok();
        if let Some(bytes) = read("window.json")
            && let Ok(saved) = serde_json::from_slice(&bytes)
        {
            return Some(saved);
        }
        let old: serde_json::Value = serde_json::from_slice(&read("preferences.json")?).ok()?;
        serde_json::from_value(old.get("window_rect")?.clone()).ok()
    }

    fn limit(&mut self, width: u32, height: u32) {
        self.width = self.width.clamp(780, width.max(780));
        self.height = self.height.clamp(560, height.max(560));
    }

    pub(crate) fn restore(window: &WebviewWindow, dir: Option<&Path>) -> Self {
        let mut saved = dir.and_then(Self::read).unwrap_or(Self {
            width: 1320,
            height: 840,
            maximized: false,
        });
        if let Ok(Some(monitor)) = window.current_monitor() {
            let area = monitor
                .work_area()
                .size
                .to_logical::<u32>(monitor.scale_factor());
            saved.limit(area.width, area.height);
        } else {
            saved.limit(1320, 840);
        }
        let _ = window.set_size(tauri::LogicalSize::new(saved.width, saved.height));
        let _ = window.center();
        if saved.maximized {
            let _ = window.maximize();
        }
        saved
    }

    fn save(session: &Session) {
        if let Some(dir) = &session.dir
            && let Ok(geometry) = session.geometry.lock()
            && let Ok(data) = serde_json::to_vec(&*geometry)
            && fs::create_dir_all(dir).is_ok()
        {
            let _ = fs::write(dir.join("window.json"), data);
        }
    }
}

pub fn show(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
}

pub fn apply(window: &WebviewWindow, settings: &Settings, force_opaque: bool) -> bool {
    let theme = match settings.theme {
        Theme::System => None,
        Theme::Light => Some(tauri::Theme::Light),
        Theme::Dark => Some(tauri::Theme::Dark),
    };
    let _ = window.set_theme(theme);
    let _ = window.set_always_on_top(settings.pinned);
    if force_opaque || settings.opaque {
        #[cfg(windows)]
        let _ = window_vibrancy::clear_mica(window);
        return false;
    }
    #[cfg(windows)]
    {
        // Tauri's set_effects result only signals whether the call was
        // scheduled. Use the DWM result before making the WebView translucent.
        let dark = match settings.theme {
            Theme::Light => Some(false),
            Theme::Dark => Some(true),
            Theme::System => None,
        };
        window_vibrancy::apply_mica(window, dark).is_ok()
    }
    #[cfg(not(windows))]
    false
}

pub fn event(window: &Window, event: &WindowEvent) {
    let Some(session) = window.try_state::<Session>() else {
        return;
    };
    if let WindowEvent::Resized(size) = event
        && size.width > 0
        && size.height > 0
        && let Ok(scale) = window.scale_factor()
        && let Ok(maximized) = window.is_maximized()
        && !window.is_minimized().unwrap_or(true)
        && let Ok(mut geometry) = session.geometry.lock()
    {
        // Hold the last normal size while maximized. Write once on close.
        geometry.maximized = maximized;
        if !maximized {
            let logical = size.to_logical::<u32>(scale);
            geometry.width = logical.width;
            geometry.height = logical.height;
        }
    }
    if let WindowEvent::CloseRequested { api, .. } = event
        && let Some(engine) = session.engine.get()
    {
        Geometry::save(&session);
        if engine.settings().minimize_to_tray {
            api.prevent_close();
            let _ = window.hide();
        } else if engine.busy() {
            api.prevent_close();
            let _ = window.emit("pilot:busy", ());
        }
    }
}

fn menu(app: &AppHandle, language: Language) -> tauri::Result<Menu<tauri::Wry>> {
    let zh = language == Language::Zh;
    let open = MenuItem::with_id(
        app,
        "show",
        if zh {
            "打开 Scoop Pilot"
        } else {
            "Open Scoop Pilot"
        },
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(
        app,
        "exit",
        if zh { "退出" } else { "Quit" },
        true,
        None::<&str>,
    )?;
    Menu::with_items(app, &[&open, &quit])
}

pub fn set_language(app: &AppHandle, language: Language) -> tauri::Result<()> {
    if let Some(icon) = app.tray_by_id("pilot") {
        icon.set_menu(Some(menu(app, language)?))?;
    }
    Ok(())
}

pub fn tray(app: &App, language: Language) -> tauri::Result<()> {
    let Some(icon) = app.default_window_icon().cloned() else {
        return Ok(());
    };
    TrayIconBuilder::with_id("pilot")
        .icon(icon)
        .tooltip("Scoop Pilot")
        .menu(&menu(app.handle(), language)?)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                show(tray.app_handle());
            }
        })
        .on_menu_event(|app, event| match event.id.as_ref() {
            "show" => show(app),
            "exit" => {
                if app
                    .state::<Session>()
                    .engine
                    .get()
                    .is_some_and(|engine| engine.busy())
                {
                    show(app);
                    let _ = app.emit("pilot:busy", ());
                } else {
                    Geometry::save(&app.state::<Session>());
                    app.exit(0);
                }
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}
