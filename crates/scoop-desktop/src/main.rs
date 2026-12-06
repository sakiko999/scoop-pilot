#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod platform;
mod runtime;
mod ui;

use platform::dwm;
use platform::tray;
use platform::win32_host::SingleInstanceGuard;
use scoop_view_logic::ThemePreference;

fn main() -> eframe::Result<()> {
    let _single_instance = match SingleInstanceGuard::acquire() {
        Some(guard) => guard,
        None => return Ok(()),
    };

    let cli_opaque = std::env::args().any(|a| a == "--opaque-window");
    let mut prefs = runtime::load_preferences();
    if cli_opaque {
        prefs.opaque_window = true;
    }

    let dark = match prefs.theme {
        ThemePreference::Dark => true,
        ThemePreference::Light => false,
        ThemePreference::System => dwm::system_uses_dark_mode(),
    };
    let use_transparent = !prefs.opaque_window && dwm::supports_mica();

    let _tray = tray::spawn_tray_thread();

    let viewport = egui::ViewportBuilder::default()
        .with_title("Scoop Pilot")
        .with_inner_size([
            prefs.window_rect.width.max(640) as f32,
            prefs.window_rect.height.max(480) as f32,
        ])
        .with_min_inner_size([640.0, 480.0])
        .with_decorations(false)
        .with_transparent(use_transparent)
        .with_maximized(prefs.window_rect.maximized);

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Scoop Pilot",
        options,
        Box::new(move |cc| {
            ui::fonts::install_windows_fonts(&cc.egui_ctx);

            #[allow(unused_mut)]
            let mut mica_active = false;
            #[cfg(windows)]
            if let Some(hwnd) = dwm::extract_hwnd(cc) {
                mica_active = dwm::apply_window_backdrop(hwnd, dark, prefs.opaque_window);
                if prefs.always_on_top {
                    platform::win32_host::set_always_on_top(hwnd, true);
                }
            }

            Ok(Box::new(ui::app::ScoopPilotApp::new(
                cc,
                prefs,
                dark,
                mica_active,
            )))
        }),
    )
}
