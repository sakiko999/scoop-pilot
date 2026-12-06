//! Custom 48px Fluent titlebar (Argus Guide §2.2 & §9.1):
//! - Total height: 48 px
//! - Right window buttons: 46 × 32 px each (Pin, Minimize, Maximize/Restore, Close)
//! - Remaining 16 px below buttons + blank bar act as window drag strip
//! - Search input: 30% of window width, capped at 480 px

use crate::ui::style::to_color32;
use egui::{Align, Context, CornerRadius, Layout, RichText, Sense, Stroke, Ui, Vec2, ViewportCommand};
use scoop_view_logic::{MdmEnvironmentStatus, Palette, Strings};

pub struct TitlebarOutput {
    pub search_changed: bool,
    pub toggle_pin: bool,
}

pub fn render_titlebar(
    ctx: &Context,
    ui: &mut Ui,
    palette: &Palette,
    strings: &Strings,
    search_query: &mut String,
    always_on_top: bool,
    mdm_status: &MdmEnvironmentStatus,
) -> TitlebarOutput {
    let mut out = TitlebarOutput {
        search_changed: false,
        toggle_pin: false,
    };

    let bar_rect = ui.available_rect_before_wrap();
    let drag_resp = ui.interact(bar_rect, ui.id().with("titlebar_drag"), Sense::click_and_drag());
    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
        ctx.send_viewport_cmd(ViewportCommand::StartDrag);
    }
    if drag_resp.double_clicked() {
        let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
    }

    let win_width = bar_rect.width();
    let search_width = (win_width * 0.30).clamp(180.0, 480.0);

    ui.horizontal(|ui| {
        ui.set_height(48.0);
        ui.add_space(16.0);

        // App icon badge + title
        ui.label(
            RichText::new("◈")
                .size(16.0)
                .color(to_color32(palette.accent)),
        );
        ui.label(
            RichText::new(strings.app_title)
                .size(13.5)
                .strong()
                .color(to_color32(palette.ink)),
        );

        ui.add_space(16.0);

        // Centered/left search box (30% up to 480px)
        let search_resp = ui.add_sized(
            Vec2::new(search_width, 28.0),
            egui::TextEdit::singleline(search_query)
                .hint_text(strings.search_placeholder)
                .margin(egui::Margin::symmetric(10, 5)),
        );
        if search_resp.changed() {
            out.search_changed = true;
        }

        ui.add_space(10.0);

        // MDM engine readiness pill
        let mdm_ready = mdm_status.cli_path.is_some() || mdm_status.ipc_available;
        let pill_color = if mdm_ready {
            to_color32(palette.success)
        } else {
            to_color32(palette.ink_3)
        };
        let pill_label = if mdm_ready { "MDM Ready" } else { "Scoop Native" };
        egui::Frame::NONE
            .fill(to_color32(palette.layer))
            .stroke(Stroke::new(1.0_f32, to_color32(palette.stroke)))
            .corner_radius(CornerRadius::same(12))
            .inner_margin(egui::Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    ui.label(RichText::new("●").size(9.0).color(pill_color));
                    ui.label(
                        RichText::new(pill_label)
                            .size(11.5)
                            .color(to_color32(palette.ink_2)),
                    );
                });
            });

        // Right-aligned 46 x 32 px Windows native-sized caption buttons
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().item_spacing = Vec2::ZERO;

            if caption_button(ui, "✕", palette, true, false).clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }

            let is_max = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            let max_glyph = if is_max { "❐" } else { "□" };
            if caption_button(ui, max_glyph, palette, false, false).clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!is_max));
            }

            if caption_button(ui, "—", palette, false, false).clicked() {
                ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }

            if caption_button(ui, "📌", palette, false, always_on_top).clicked() {
                out.toggle_pin = true;
            }
        });
    });

    out
}

fn caption_button(
    ui: &mut Ui,
    glyph: &str,
    palette: &Palette,
    is_close: bool,
    active: bool,
) -> egui::Response {
    let size = Vec2::new(46.0, 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if resp.hovered() {
        if is_close {
            to_color32(palette.danger)
        } else {
            to_color32(palette.hover_strong)
        }
    } else if active {
        to_color32(palette.control_checked)
    } else {
        egui::Color32::TRANSPARENT
    };
    let fg = if resp.hovered() && is_close {
        to_color32(palette.on_danger)
    } else if active {
        to_color32(palette.accent)
    } else {
        to_color32(palette.ink)
    };

    ui.painter().rect_filled(rect, 0.0, bg);
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        glyph,
        egui::FontId::proportional(12.5),
        fg,
    );
    resp
}
