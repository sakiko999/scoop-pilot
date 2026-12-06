use crate::ui::style::to_color32;
use egui::{CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2};
use scoop_view_logic::{
    ColorRgba, DownloadStatus, DownloadTask, Palette, format_bytes, format_eta, format_speed,
};

pub fn fluent_card(palette: &Palette) -> Frame {
    Frame::NONE
        .fill(to_color32(palette.layer))
        .stroke(Stroke::new(1.0_f32, to_color32(palette.stroke)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(14))
}

pub fn kpi_card(ui: &mut Ui, palette: &Palette, title: &str, value: &str, accent: ColorRgba) {
    fluent_card(palette)
        .fill(to_color32(palette.layer_strong))
        .show(ui, |ui| {
            ui.set_min_width(136.0);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new(title)
                        .size(12.0)
                        .color(to_color32(palette.ink_2)),
                );
                ui.add_space(4.0);
                ui.label(
                    RichText::new(value)
                        .size(26.0)
                        .strong()
                        .color(to_color32(accent)),
                );
            });
        });
}

pub fn status_badge(ui: &mut Ui, text: &str, fg: ColorRgba, bg_alpha_source: ColorRgba) {
    let mut bg = bg_alpha_source;
    bg.a = 38;
    Frame::NONE
        .fill(to_color32(bg))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(8, 2))
        .show(ui, |ui| {
            ui.label(RichText::new(text).size(11.5).color(to_color32(fg)));
        });
}

pub fn download_task_card(ui: &mut Ui, palette: &Palette, task: &DownloadTask) -> bool {
    let mut cancel_clicked = false;
    fluent_card(palette).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} {}", task.app_name, task.version))
                            .size(14.0)
                            .strong()
                            .color(to_color32(palette.ink)),
                    );
                    let (badge_text, badge_color) = match task.status {
                        DownloadStatus::Queued => ("Queued", palette.ink_2),
                        DownloadStatus::Downloading => ("MDM Downloading", palette.series_download),
                        DownloadStatus::Paused => ("Paused", palette.warning),
                        DownloadStatus::Verifying => ("Verifying Hash", palette.series_bucket),
                        DownloadStatus::Installing => ("Scoop Installing", palette.accent),
                        DownloadStatus::Completed => ("Completed", palette.success),
                        DownloadStatus::Failed => ("Failed", palette.danger),
                    };
                    status_badge(ui, badge_text, badge_color, badge_color);
                });
                ui.label(
                    RichText::new(&task.url)
                        .size(11.5)
                        .color(to_color32(palette.ink_2)),
                );
            });

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if matches!(task.status, DownloadStatus::Downloading | DownloadStatus::Queued) {
                    if ui.button("Cancel").clicked() {
                        cancel_clicked = true;
                    }
                }
            });
        });

        ui.add_space(8.0);
        let frac = task.progress_fraction().unwrap_or(0.0);
        let progress_bar = egui::ProgressBar::new(frac)
            .desired_height(6.0)
            .fill(to_color32(palette.series_download));
        ui.add_sized(Vec2::new(ui.available_width(), 6.0), progress_bar);

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let downloaded = format_bytes(task.downloaded_bytes);
            let total = task
                .total_bytes
                .map(format_bytes)
                .unwrap_or_else(|| "?".to_owned());
            ui.label(
                RichText::new(format!("{downloaded} / {total}"))
                    .size(12.0)
                    .color(to_color32(palette.ink_2)),
            );
            if task.speed_bps > 0 {
                ui.label(
                    RichText::new(format!("•  {}", format_speed(task.speed_bps)))
                        .size(12.0)
                        .color(to_color32(palette.series_download)),
                );
            }
            if task.connections > 0 {
                ui.label(
                    RichText::new(format!(
                        "•  {} conn / {} seg",
                        task.connections, task.segments
                    ))
                    .size(12.0)
                    .color(to_color32(palette.ink_2)),
                );
            }
            if let Some(eta) = task.eta_seconds() {
                ui.label(
                    RichText::new(format!("•  ETA {}", format_eta(eta)))
                        .size(12.0)
                        .color(to_color32(palette.ink_2)),
                );
            }
        });

        if let Some(err) = &task.error {
            ui.add_space(4.0);
            ui.label(
                RichText::new(err)
                    .size(12.0)
                    .color(to_color32(palette.danger)),
            );
        }
    });
    cancel_clicked
}
