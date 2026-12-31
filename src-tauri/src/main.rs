#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod commands;
mod window;

use scoop_engine::{Engine, Settings};
use std::{path::PathBuf, sync::OnceLock};
use tauri::Manager;

pub(crate) struct Session {
    dir: Option<PathBuf>,
    engine: OnceLock<Engine>,
    geometry: std::sync::Mutex<window::Geometry>,
    opaque: bool,
    mica: std::sync::atomic::AtomicBool,
}

impl Session {
    fn engine(&self) -> Result<&Engine, String> {
        self.engine
            .get()
            .ok_or_else(|| "Package engine is not connected".into())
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
            let dir = (!demo).then(Settings::directory).transpose()?;
            let settings = dir
                .as_deref()
                .and_then(|path| Settings::load(path).ok())
                .unwrap_or_default();
            let view = app
                .get_webview_window("main")
                .ok_or("Missing main window")?;
            let mica = window::apply(&view, &settings, opaque);
            let geometry = window::Geometry::restore(&view, dir.as_deref());
            app.manage(Session {
                geometry: geometry.into(),
                dir,
                engine: OnceLock::new(),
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
            commands::test_ghproxy,
            commands::manager_sources,
            commands::test_manager_source,
            commands::manager_inventory,
            commands::manager_search,
            commands::manager_details,
            commands::tasks,
            commands::download_samples,
            commands::enqueue,
            commands::cancel,
            commands::clear_history,
            commands::refresh,
            commands::open_target,
            commands::choose_path,
            commands::export_list,
        ])
        .run(tauri::generate_context!())
        .expect("Scoop Pilot could not start");
}
