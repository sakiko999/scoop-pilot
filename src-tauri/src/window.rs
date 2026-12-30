use crate::Session;
use scoop_engine::{Language, Settings, Theme};
use tauri::{
    App, AppHandle, Emitter, Manager, WebviewWindow, Window, WindowEvent,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};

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
    if let WindowEvent::CloseRequested { api, .. } = event
        && let Some(session) = window.try_state::<Session>()
        && let Some(engine) = &session.engine
    {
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
                    .as_ref()
                    .is_some_and(|engine| engine.busy())
                {
                    show(app);
                    let _ = app.emit("pilot:busy", ());
                } else {
                    app.exit(0);
                }
            }
            _ => {}
        })
        .build(app)?;
    Ok(())
}
