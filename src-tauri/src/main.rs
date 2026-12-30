#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod window;

use scoop_engine::{Engine, Settings};
use tauri::{Emitter, Manager};

pub(crate) struct Session {
    engine: Option<Engine>,
    opaque: bool,
    mica: std::sync::atomic::AtomicBool,
}

impl Session {
    fn engine(&self) -> Result<&Engine, String> {
        self.engine.as_ref().ok_or_else(|| "Preview mode".into())
    }
}

fn startup(message: &str) {
    if std::env::args_os().any(|arg| arg == "--diagnostics") {
        eprintln!("[Scoop Pilot] {message}");
    }
}

fn main() {
    startup("Starting desktop");
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| {
            window::show(app)
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .on_page_load(|_, payload| {
            if payload.event() == tauri::webview::PageLoadEvent::Finished {
                startup("WebView content loaded");
            }
        })
        .setup(|app| {
            startup("Window initialized");
            let demo = !cfg!(windows) || std::env::args().any(|arg| arg == "--demo");
            let opaque = std::env::args().any(|arg| arg == "--opaque-window");
            let app_handle = app.handle().clone();
            let engine = if demo {
                None
            } else {
                let dir = Settings::directory()?;
                let settings = Settings::load(&dir).unwrap_or_default();
                Some(Engine::new(dir, settings, move |notice| {
                    let _ = app_handle.emit("pilot:changed", notice);
                })?)
            };
            startup("Catalog initialized");
            let settings = engine.as_ref().map(Engine::settings).unwrap_or_default();
            let view = app
                .get_webview_window("main")
                .ok_or("Missing main window")?;
            let mica = window::apply(&view, &settings, opaque);
            app.manage(Session {
                engine,
                opaque,
                mica: mica.into(),
            });
            window::tray(app, settings.language)?;
            view.show()?;
            startup("Window shown");
            Ok(())
        })
        .on_window_event(window::event)
        .invoke_handler(tauri::generate_handler![
            commands::mode,
            commands::settings,
            commands::configure,
            commands::catalog,
            commands::tasks,
            commands::enqueue,
            commands::cancel,
            commands::clear_history,
            commands::refresh,
            commands::open_target,
            commands::manifest,
            commands::choose_path,
            commands::export_list,
        ])
        .run(tauri::generate_context!())
        .expect("Scoop Pilot could not start");
}
