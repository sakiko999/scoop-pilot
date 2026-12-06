//! Maps Argus `resources/theme.json` Fluent Design Tokens onto `egui::Visuals`.

use egui::{Color32, Context, CornerRadius, FontId, Shadow, Stroke, TextStyle, Visuals};
use scoop_view_logic::{ColorRgba, Palette};

pub fn to_color32(c: ColorRgba) -> Color32 {
    Color32::from_rgba_unmultiplied(c.r, c.g, c.b, c.a)
}

pub fn apply_fluent_style(ctx: &Context, palette: &Palette, dark: bool, mica_active: bool) {
    let mut visuals = if dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };

    visuals.panel_fill = if mica_active {
        Color32::TRANSPARENT
    } else {
        to_color32(palette.window_bg)
    };
    visuals.window_fill = to_color32(palette.flyout);
    visuals.faint_bg_color = to_color32(palette.layer);
    visuals.extreme_bg_color = to_color32(palette.on_card(palette.control));
    visuals.override_text_color = Some(to_color32(palette.ink));

    // Argus Guide §10: Disable flyout/tooltip drop shadows to prevent bright halos over Mica.
    visuals.popup_shadow = Shadow::NONE;
    visuals.window_shadow = Shadow::NONE;

    visuals.window_stroke = Stroke::new(1.0_f32, to_color32(palette.stroke));
    visuals.window_corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = to_color32(palette.accent);
    visuals.selection.stroke = Stroke::new(1.0_f32, to_color32(palette.on_accent));

    visuals.widgets.noninteractive.bg_fill = to_color32(palette.layer);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, to_color32(palette.stroke));
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, to_color32(palette.ink));
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(6);

    visuals.widgets.inactive.bg_fill = to_color32(palette.control);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, to_color32(palette.stroke));
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, to_color32(palette.ink));
    visuals.widgets.inactive.corner_radius = CornerRadius::same(6);

    visuals.widgets.hovered.bg_fill = to_color32(palette.control_hover);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, to_color32(palette.stroke_strong));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, to_color32(palette.ink));
    visuals.widgets.hovered.corner_radius = CornerRadius::same(6);

    visuals.widgets.active.bg_fill = to_color32(palette.control_checked);
    visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, to_color32(palette.accent));
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, to_color32(palette.ink));
    visuals.widgets.active.corner_radius = CornerRadius::same(6);

    ctx.set_visuals(visuals);

    // Argus Guide §8.2: 13 px body text, 12 px captions, 26 px page headings.
    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(TextStyle::Body, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Button, FontId::proportional(13.0));
    style.text_styles.insert(TextStyle::Small, FontId::proportional(12.0));
    style.text_styles.insert(TextStyle::Monospace, FontId::monospace(12.5));
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(24.0));
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    ctx.set_style(style);
}
