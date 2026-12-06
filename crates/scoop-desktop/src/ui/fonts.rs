//! Loads Windows native typography (Argus Guide §8.1):
//! `Segoe UI Variable Text`, `Segoe UI`, `Microsoft YaHei UI`, and `Cascadia Mono`.

use egui::{Context, FontData, FontDefinitions, FontFamily};
use std::fs;
use std::path::Path;
use std::sync::Arc;

pub fn install_windows_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();

    let proportional_candidates = [
        ("segoe_ui_var", r"C:\Windows\Fonts\SegUIVar.ttf"),
        ("segoe_ui", r"C:\Windows\Fonts\segoeui.ttf"),
        ("msyh", r"C:\Windows\Fonts\msyh.ttc"),
    ];

    let mut prop_order = Vec::new();
    for (name, path) in proportional_candidates {
        if let Ok(bytes) = fs::read(Path::new(path)) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            prop_order.push(name.to_owned());
        }
    }

    if !prop_order.is_empty() {
        let family = fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default();
        for (i, name) in prop_order.into_iter().enumerate() {
            family.insert(i, name);
        }
    }

    let mono_candidates = [
        ("cascadia_mono", r"C:\Windows\Fonts\CascadiaMono.ttf"),
        ("consolas", r"C:\Windows\Fonts\consola.ttf"),
    ];
    for (name, path) in mono_candidates {
        if let Ok(bytes) = fs::read(Path::new(path)) {
            fonts
                .font_data
                .insert(name.to_owned(), Arc::new(FontData::from_owned(bytes)));
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .insert(0, name.to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}
