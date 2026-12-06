use crate::runtime::{NativeRuntime, UiCommand, save_preferences};
use crate::ui::style::{apply_fluent_style, to_color32};
use crate::ui::titlebar::render_titlebar;
use crate::ui::widgets::{download_task_card, fluent_card, kpi_card, status_badge};
use egui::{
    Align, CentralPanel, Context, CornerRadius, Frame, Layout, Margin, RichText, ScrollArea,
    Sense, SidePanel, Stroke, TopBottomPanel, Ui, Vec2,
};
use scoop_engine::EngineEvent;
use scoop_view_logic::{
    AppPage, AppPreferences, BucketSummary, CacheEntry, ColumnWidths, DownloadBackend,
    DownloadStatus, DownloadTask, Language, MdmEnvironmentStatus, MdmIntegrationMode,
    OverviewMetrics, PackageFilter, PackageRow, PackageTableState, Palette, SortColumn,
    ThemeCatalog, ThemePreference, format_bytes, format_speed,
};
use std::collections::BTreeMap;

pub struct ScoopPilotApp {
    runtime: NativeRuntime,
    catalog: ThemeCatalog,
    prefs: AppPreferences,
    dark: bool,
    mica_active: bool,
    page: AppPage,
    packages: Vec<PackageRow>,
    buckets: Vec<BucketSummary>,
    cache_entries: Vec<CacheEntry>,
    mdm_status: MdmEnvironmentStatus,
    table: PackageTableState,
    columns: ColumnWidths,
    downloads: BTreeMap<String, DownloadTask>,
    logs: Vec<String>,
    status_banner: Option<(String, bool)>,
    new_bucket_name: String,
    new_bucket_url: String,
    mdm_proxy_buf: String,
    mdm_dns_buf: String,
    mdm_adapter_buf: String,
    mdm_cli_buf: String,
    scoop_root_buf: String,
}

impl ScoopPilotApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        prefs: AppPreferences,
        dark: bool,
        mica_active: bool,
    ) -> Self {
        let catalog = ThemeCatalog::load_embedded().expect("embedded theme.json must parse");
        apply_fluent_style(&cc.egui_ctx, catalog.palette(dark), dark, mica_active);

        let runtime = NativeRuntime::spawn(prefs.clone(), cc.egui_ctx.clone());

        let mdm_proxy_buf = prefs.mdm_proxy.clone().unwrap_or_default();
        let mdm_dns_buf = prefs.mdm_dns.clone().unwrap_or_default();
        let mdm_adapter_buf = prefs.mdm_adapter.clone().unwrap_or_default();
        let mdm_cli_buf = prefs.mdm_cli_override.clone().unwrap_or_default();
        let scoop_root_buf = prefs.scoop_root_override.clone().unwrap_or_default();

        Self {
            runtime,
            catalog,
            prefs,
            dark,
            mica_active,
            page: AppPage::Packages,
            packages: Vec::new(),
            buckets: Vec::new(),
            cache_entries: Vec::new(),
            mdm_status: MdmEnvironmentStatus::default(),
            table: PackageTableState::default(),
            columns: ColumnWidths::default(),
            downloads: BTreeMap::new(),
            logs: Vec::new(),
            status_banner: None,
            new_bucket_name: String::new(),
            new_bucket_url: String::new(),
            mdm_proxy_buf,
            mdm_dns_buf,
            mdm_adapter_buf,
            mdm_cli_buf,
            scoop_root_buf,
        }
    }

    fn process_events(&mut self) {
        for ev in self.runtime.drain_events() {
            match ev {
                EngineEvent::WorkspaceLoaded {
                    packages,
                    buckets,
                    cache,
                    mdm,
                } => {
                    self.packages = packages;
                    self.buckets = buckets;
                    self.cache_entries = cache;
                    self.mdm_status = mdm;
                    self.table.recompute(&self.packages);
                }
                EngineEvent::DownloadUpdated(task) => {
                    self.downloads.insert(task.id.clone(), task);
                }
                EngineEvent::LogLine(line) => {
                    self.logs.push(line);
                    if self.logs.len() > 400 {
                        let excess = self.logs.len() - 400;
                        self.logs.drain(0..excess);
                    }
                }
                EngineEvent::OperationFinished { summary, succeeded } => {
                    self.status_banner = Some((summary, succeeded));
                }
            }
        }
    }

    fn overview_metrics(&self) -> OverviewMetrics {
        let installed_count = self.packages.iter().filter(|p| p.is_installed()).count();
        let updatable_count = self.packages.iter().filter(|p| p.has_update()).count();
        let cache_size_bytes: u64 = self.cache_entries.iter().map(|c| c.size_bytes).sum();
        let active_downloads = self
            .downloads
            .values()
            .filter(|d| matches!(d.status, DownloadStatus::Downloading | DownloadStatus::Queued))
            .count();
        let aggregate_speed_bps: u64 = self
            .downloads
            .values()
            .filter(|d| d.status == DownloadStatus::Downloading)
            .map(|d| d.speed_bps)
            .sum();

        OverviewMetrics {
            total_packages: self.packages.len(),
            installed_count,
            updatable_count,
            bucket_count: self.buckets.len(),
            cache_size_bytes,
            active_downloads,
            aggregate_speed_bps,
        }
    }

    fn selected_package(&self) -> Option<&PackageRow> {
        let id = self.table.selected_id.as_deref()?;
        self.packages.iter().find(|p| p.canonical_id() == id)
    }

    fn apply_theme_now(&mut self, ctx: &Context) {
        self.dark = match self.prefs.theme {
            ThemePreference::Dark => true,
            ThemePreference::Light => false,
            ThemePreference::System => crate::platform::dwm::system_uses_dark_mode(),
        };
        let palette = *self.catalog.palette(self.dark);
        apply_fluent_style(ctx, &palette, self.dark, self.mica_active);
    }

    fn render_sidebar(&mut self, ui: &mut Ui, palette: &Palette, metrics: OverviewMetrics) {
        let s = self.prefs.language.strings();
        ui.add_space(8.0);

        let nav_items = [
            (AppPage::Packages, s.nav_packages, Some(metrics.installed_count)),
            (
                AppPage::Downloads,
                s.nav_downloads,
                if metrics.active_downloads > 0 {
                    Some(metrics.active_downloads)
                } else {
                    None
                },
            ),
            (AppPage::Buckets, s.nav_buckets, Some(metrics.bucket_count)),
            (AppPage::Cache, s.nav_cache, None),
            (AppPage::Settings, s.nav_settings, None),
        ];

        for (target_page, label, badge) in nav_items {
            let active = self.page == target_page;
            let (rect, resp) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), 34.0), Sense::click());
            let bg = if active {
                to_color32(palette.control_checked)
            } else if resp.hovered() {
                to_color32(palette.hover)
            } else {
                egui::Color32::TRANSPARENT
            };
            ui.painter().rect_filled(rect, CornerRadius::same(6), bg);

            // Argus Guide §9.1: 3 x 16 px rounded accent pill on active sidebar item.
            if active {
                let pill = egui::Rect::from_center_size(
                    egui::pos2(rect.left() + 4.5, rect.center().y),
                    Vec2::new(3.0, 16.0),
                );
                ui.painter()
                    .rect_filled(pill, CornerRadius::same(2), to_color32(palette.accent));
            }

            ui.painter().text(
                egui::pos2(rect.left() + 16.0, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                egui::FontId::proportional(13.0),
                if active {
                    to_color32(palette.ink)
                } else {
                    to_color32(palette.ink_2)
                },
            );

            if let Some(count) = badge {
                ui.painter().text(
                    egui::pos2(rect.right() - 12.0, rect.center().y),
                    egui::Align2::RIGHT_CENTER,
                    count.to_string(),
                    egui::FontId::proportional(12.0),
                    to_color32(palette.ink_3),
                );
            }

            if resp.clicked() {
                self.page = target_page;
            }
            ui.add_space(2.0);
        }

        ui.add_space(16.0);
        ui.label(
            RichText::new("Buckets")
                .size(11.5)
                .color(to_color32(palette.ink_3)),
        );
        ui.add_space(4.0);
        let bucket_names: Vec<(String, usize)> = self
            .buckets
            .iter()
            .map(|b| (b.name.clone(), b.manifest_count))
            .collect();
        for (bname, count) in bucket_names {
            let active = self.page == AppPage::Packages
                && matches!(&self.table.filter, PackageFilter::Bucket(cur) if cur == &bname);
            let label = format!("{bname}  ({count})");
            if ui.selectable_label(active, label).clicked() {
                self.page = AppPage::Packages;
                self.table.filter = PackageFilter::Bucket(bname);
                self.table.recompute(&self.packages);
            }
        }
    }

    fn render_packages_page(&mut self, ui: &mut Ui, palette: &Palette, metrics: OverviewMetrics) {
        let s = self.prefs.language.strings();

        // Overview KPI strip (Argus Guide §9.1)
        ui.horizontal_wrapped(|ui| {
            kpi_card(
                ui,
                palette,
                s.kpi_installed,
                &metrics.installed_count.to_string(),
                palette.series_installed,
            );
            kpi_card(
                ui,
                palette,
                s.kpi_updatable,
                &metrics.updatable_count.to_string(),
                palette.series_update,
            );
            kpi_card(
                ui,
                palette,
                s.kpi_buckets,
                &metrics.bucket_count.to_string(),
                palette.series_bucket,
            );
            kpi_card(
                ui,
                palette,
                s.kpi_cache,
                &format_bytes(metrics.cache_size_bytes),
                palette.series_cache,
            );
            kpi_card(
                ui,
                palette,
                s.kpi_download_speed,
                &format_speed(metrics.aggregate_speed_bps),
                palette.series_download,
            );
        });

        ui.add_space(12.0);

        // Filter segmented controls & page toolbar
        ui.horizontal(|ui| {
            let filters = [
                (PackageFilter::Installed, s.filter_installed),
                (PackageFilter::Updatable, s.filter_updatable),
                (PackageFilter::All, s.filter_all),
                (PackageFilter::Held, s.filter_held),
            ];
            for (f, label) in filters {
                let selected = self.table.filter == f;
                if ui.selectable_label(selected, label).clicked() {
                    self.table.filter = f;
                    self.table.recompute(&self.packages);
                }
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.button(s.btn_refresh).clicked() {
                    self.runtime.send(UiCommand::RefreshWorkspace);
                }
                let updatable: Vec<PackageRow> = self
                    .packages
                    .iter()
                    .filter(|p| p.has_update() && !p.is_held)
                    .cloned()
                    .collect();
                if !updatable.is_empty() && ui.button(s.btn_update_all).clicked() {
                    self.page = AppPage::Downloads;
                    self.runtime.send(UiCommand::UpdateAll(updatable));
                }
            });
        });

        ui.add_space(8.0);

        // Virtualized high-density package table (O(visible) row rendering)
        fluent_card(palette)
            .inner_margin(Margin::same(0))
            .show(ui, |ui| {
                // Header row
                Frame::NONE
                    .fill(to_color32(palette.layer_strong))
                    .inner_margin(Margin::symmetric(12, 8))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            if ui
                                .add_sized(
                                    Vec2::new(self.columns.name, 18.0),
                                    egui::Button::new(s.col_name).frame(false),
                                )
                                .clicked()
                            {
                                self.table.toggle_sort(SortColumn::Name);
                                self.table.recompute(&self.packages);
                            }
                            if ui
                                .add_sized(
                                    Vec2::new(self.columns.bucket, 18.0),
                                    egui::Button::new(s.col_bucket).frame(false),
                                )
                                .clicked()
                            {
                                self.table.toggle_sort(SortColumn::Bucket);
                                self.table.recompute(&self.packages);
                            }
                            ui.add_sized(
                                Vec2::new(self.columns.installed, 18.0),
                                egui::Label::new(
                                    RichText::new(s.col_installed)
                                        .size(12.0)
                                        .color(to_color32(palette.ink_2)),
                                ),
                            );
                            ui.add_sized(
                                Vec2::new(self.columns.latest, 18.0),
                                egui::Label::new(
                                    RichText::new(s.col_latest)
                                        .size(12.0)
                                        .color(to_color32(palette.ink_2)),
                                ),
                            );
                            ui.label(
                                RichText::new(s.col_status)
                                    .size(12.0)
                                    .color(to_color32(palette.ink_2)),
                            );
                        });
                    });

                let row_height = 30.0;
                let total_rows = self.table.visible_indices.len();
                let mut clicked_id: Option<String> = None;

                ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show_rows(ui, row_height, total_rows, |ui, row_range| {
                        for vis_idx in row_range {
                            let pkg_idx = self.table.visible_indices[vis_idx];
                            let pkg = &self.packages[pkg_idx];
                            let cid = pkg.canonical_id();
                            let is_selected = self.table.selected_id.as_deref() == Some(cid.as_str());

                            let (rect, resp) = ui.allocate_exact_size(
                                Vec2::new(ui.available_width(), row_height),
                                Sense::click(),
                            );
                            let bg = if is_selected {
                                to_color32(palette.control_checked)
                            } else if resp.hovered() {
                                to_color32(palette.hover)
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, 0.0, bg);

                            let y = rect.center().y;
                            let mut x = rect.left() + 12.0;

                            ui.painter().text(
                                egui::pos2(x, y),
                                egui::Align2::LEFT_CENTER,
                                &pkg.name,
                                egui::FontId::proportional(13.0),
                                to_color32(palette.ink),
                            );
                            x += self.columns.name + 8.0;

                            ui.painter().text(
                                egui::pos2(x, y),
                                egui::Align2::LEFT_CENTER,
                                &pkg.bucket,
                                egui::FontId::proportional(12.5),
                                to_color32(palette.ink_2),
                            );
                            x += self.columns.bucket + 8.0;

                            ui.painter().text(
                                egui::pos2(x, y),
                                egui::Align2::LEFT_CENTER,
                                pkg.installed_version.as_deref().unwrap_or("—"),
                                egui::FontId::monospace(12.0),
                                to_color32(palette.ink_2),
                            );
                            x += self.columns.installed + 8.0;

                            ui.painter().text(
                                egui::pos2(x, y),
                                egui::Align2::LEFT_CENTER,
                                &pkg.latest_version,
                                egui::FontId::monospace(12.0),
                                to_color32(palette.ink),
                            );
                            x += self.columns.latest + 8.0;

                            let (status_label, status_color) = if pkg.has_update() {
                                (s.status_updatable, palette.warning)
                            } else if pkg.is_held {
                                (s.status_held, palette.series_bucket)
                            } else if pkg.is_installed() {
                                (s.status_installed, palette.success)
                            } else {
                                (s.status_available, palette.ink_3)
                            };
                            ui.painter().text(
                                egui::pos2(x, y),
                                egui::Align2::LEFT_CENTER,
                                status_label,
                                egui::FontId::proportional(12.0),
                                to_color32(status_color),
                            );

                            if resp.clicked() {
                                clicked_id = Some(cid);
                            }
                        }
                    });

                if let Some(cid) = clicked_id {
                    self.table.selected_id = Some(cid);
                }
            });
    }

    fn render_detail_pane(&mut self, ui: &mut Ui, palette: &Palette) {
        let s = self.prefs.language.strings();
        let Some(pkg) = self.selected_package().cloned() else {
            ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(s.detail_empty)
                        .size(12.5)
                        .color(to_color32(palette.ink_3)),
                );
            });
            return;
        };

        ScrollArea::vertical().show(ui, |ui| {
            ui.add_space(4.0);
            ui.label(
                RichText::new(&pkg.name)
                    .size(20.0)
                    .strong()
                    .color(to_color32(palette.ink)),
            );
            ui.label(
                RichText::new(format!("{}  •  {}", pkg.bucket, pkg.architecture))
                    .size(12.0)
                    .color(to_color32(palette.ink_2)),
            );
            ui.add_space(8.0);

            if !pkg.description.is_empty() {
                ui.label(
                    RichText::new(&pkg.description)
                        .size(13.0)
                        .color(to_color32(palette.ink)),
                );
                ui.add_space(10.0);
            }

            // Primary action buttons
            ui.horizontal_wrapped(|ui| {
                if !pkg.is_installed() {
                    if ui.button(s.btn_install).clicked() {
                        self.page = AppPage::Downloads;
                        self.runtime.send(UiCommand::Install(pkg.clone()));
                    }
                } else {
                    if pkg.has_update() && ui.button(s.btn_update).clicked() {
                        self.page = AppPage::Downloads;
                        self.runtime.send(UiCommand::Update(pkg.clone()));
                    }
                    let hold_label = if pkg.is_held { s.btn_unhold } else { s.btn_hold };
                    if ui.button(hold_label).clicked() {
                        self.runtime.send(UiCommand::SetHold {
                            name: pkg.name.clone(),
                            hold: !pkg.is_held,
                        });
                    }
                    if ui.button(s.btn_uninstall).clicked() {
                        self.runtime.send(UiCommand::Uninstall(pkg.name.clone()));
                    }
                }
            });

            ui.add_space(12.0);
            fluent_card(palette).show(ui, |ui| {
                detail_kv(
                    ui,
                    palette,
                    s.col_installed,
                    pkg.installed_version.as_deref().unwrap_or("—"),
                );
                detail_kv(ui, palette, s.col_latest, &pkg.latest_version);
                if let Some(lic) = &pkg.license {
                    detail_kv(ui, palette, "License", lic);
                }
                if let Some(home) = &pkg.homepage {
                    ui.add_space(4.0);
                    ui.hyperlink_to(home, home);
                }
            });

            if !pkg.download_urls.is_empty() {
                ui.add_space(10.0);
                fluent_card(palette).show(ui, |ui| {
                    ui.label(
                        RichText::new("Download Sources (MDM Accelerated)")
                            .size(12.0)
                            .strong()
                            .color(to_color32(palette.ink_2)),
                    );
                    ui.add_space(4.0);
                    for url in &pkg.download_urls {
                        ui.label(
                            RichText::new(url)
                                .monospace()
                                .size(11.5)
                                .color(to_color32(palette.ink_2)),
                        );
                    }
                });
            }
        });
    }

    fn render_downloads_page(&mut self, ui: &mut Ui, palette: &Palette) {
        let s = self.prefs.language.strings();

        // MDM Engine Status Banner
        fluent_card(palette)
            .fill(to_color32(palette.layer_strong))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let ready = self.mdm_status.cli_path.is_some() || self.mdm_status.ipc_available;
                    if ready {
                        status_badge(ui, s.mdm_connected, palette.success, palette.success);
                        if let Some(ver) = &self.mdm_status.cli_version {
                            ui.label(
                                RichText::new(ver)
                                    .monospace()
                                    .size(12.0)
                                    .color(to_color32(palette.ink_2)),
                            );
                        }
                        if self.mdm_status.ipc_available {
                            ui.label(
                                RichText::new(format!(
                                    "IPC :{}",
                                    self.mdm_status.ipc_port.unwrap_or(0)
                                ))
                                .monospace()
                                .size(12.0)
                                .color(to_color32(palette.series_download)),
                            );
                        }
                    } else {
                        status_badge(ui, s.mdm_missing, palette.warning, palette.warning);
                        if ui.button("Install MDM (winget)").clicked() {
                            self.runtime.send(UiCommand::InstallMdmViaWinget);
                        }
                    }
                });
            });

        ui.add_space(10.0);

        ScrollArea::vertical().show(ui, |ui| {
            if self.downloads.is_empty() {
                fluent_card(palette).show(ui, |ui| {
                    ui.label(
                        RichText::new("No active downloads yet. Install or update a package to see multi-connection MDM progress here.")
                            .color(to_color32(palette.ink_2)),
                    );
                });
            } else {
                let tasks: Vec<DownloadTask> = self.downloads.values().cloned().collect();
                for task in tasks.iter().rev() {
                    if download_task_card(ui, palette, task) {
                        self.runtime.send(UiCommand::CancelActiveDownload);
                    }
                    ui.add_space(8.0);
                }
            }

            if !self.logs.is_empty() {
                ui.add_space(10.0);
                fluent_card(palette).show(ui, |ui| {
                    ui.label(
                        RichText::new("Scoop / MDM Output Log")
                            .size(12.5)
                            .strong()
                            .color(to_color32(palette.ink_2)),
                    );
                    ui.add_space(4.0);
                    for line in self.logs.iter().rev().take(60).rev() {
                        ui.label(
                            RichText::new(line)
                                .monospace()
                                .size(11.5)
                                .color(to_color32(palette.ink_2)),
                        );
                    }
                });
            }
        });
    }

    fn render_buckets_page(&mut self, ui: &mut Ui, palette: &Palette) {
        let s = self.prefs.language.strings();

        fluent_card(palette).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_sized(
                    Vec2::new(160.0, 26.0),
                    egui::TextEdit::singleline(&mut self.new_bucket_name)
                        .hint_text("Bucket name (e.g. extras)"),
                );
                ui.add_sized(
                    Vec2::new(320.0, 26.0),
                    egui::TextEdit::singleline(&mut self.new_bucket_url)
                        .hint_text("Optional Git URL (e.g. https://github.com/sakiko999/scoop-overlay)"),
                );
                if ui.button(s.btn_add_bucket).clicked() && !self.new_bucket_name.trim().is_empty() {
                    self.runtime.send(UiCommand::AddBucket {
                        name: self.new_bucket_name.trim().to_owned(),
                        url: if self.new_bucket_url.trim().is_empty() {
                            None
                        } else {
                            Some(self.new_bucket_url.trim().to_owned())
                        },
                    });
                    self.new_bucket_name.clear();
                    self.new_bucket_url.clear();
                }
                if ui.button("scoop update").clicked() {
                    self.runtime.send(UiCommand::UpdateBuckets);
                }
            });
        });

        ui.add_space(10.0);
        ScrollArea::vertical().show(ui, |ui| {
            let buckets = self.buckets.clone();
            for b in buckets {
                fluent_card(palette).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("{}  ({} manifests)", b.name, b.manifest_count))
                                    .size(14.0)
                                    .strong()
                                    .color(to_color32(palette.ink)),
                            );
                            if let Some(url) = &b.remote_url {
                                ui.label(
                                    RichText::new(url)
                                        .monospace()
                                        .size(11.5)
                                        .color(to_color32(palette.ink_2)),
                                );
                            }
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(s.btn_remove_bucket).clicked() {
                                self.runtime.send(UiCommand::RemoveBucket(b.name.clone()));
                            }
                        });
                    });
                });
                ui.add_space(6.0);
            }
        });
    }

    fn render_cache_page(&mut self, ui: &mut Ui, palette: &Palette) {
        let s = self.prefs.language.strings();
        let total: u64 = self.cache_entries.iter().map(|c| c.size_bytes).sum();

        fluent_card(palette).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} files  •  {}",
                        self.cache_entries.len(),
                        format_bytes(total)
                    ))
                    .size(14.0)
                    .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(s.btn_cleanup_cache).clicked() {
                        self.runtime.send(UiCommand::ClearCache(None));
                    }
                });
            });
        });

        ui.add_space(10.0);
        ScrollArea::vertical().show(ui, |ui| {
            let entries = self.cache_entries.clone();
            for c in entries {
                fluent_card(palette).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new(format!("{} {}", c.app, c.version))
                                    .strong()
                                    .color(to_color32(palette.ink)),
                            );
                            ui.label(
                                RichText::new(&c.file_name)
                                    .monospace()
                                    .size(11.5)
                                    .color(to_color32(palette.ink_2)),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button("Delete").clicked() {
                                self.runtime.send(UiCommand::ClearCache(Some(c.app.clone())));
                            }
                            ui.label(
                                RichText::new(format_bytes(c.size_bytes))
                                    .monospace()
                                    .color(to_color32(palette.ink_2)),
                            );
                        });
                    });
                });
                ui.add_space(4.0);
            }
        });
    }

    fn render_settings_page(&mut self, ctx: &Context, ui: &mut Ui, palette: &Palette) {
        let mut changed = false;

        ScrollArea::vertical().show(ui, |ui| {
            fluent_card(palette).show(ui, |ui| {
                ui.label(RichText::new("Appearance & Window").size(15.0).strong());
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Theme:");
                    for (pref, label) in [
                        (ThemePreference::System, "System"),
                        (ThemePreference::Light, "Light"),
                        (ThemePreference::Dark, "Dark"),
                    ] {
                        if ui.selectable_value(&mut self.prefs.theme, pref, label).changed() {
                            self.apply_theme_now(ctx);
                            changed = true;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("Language:");
                    if ui
                        .selectable_value(&mut self.prefs.language, Language::ZhCn, "简体中文")
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .selectable_value(&mut self.prefs.language, Language::EnUs, "English")
                        .changed()
                    {
                        changed = true;
                    }
                });

                if ui
                    .checkbox(
                        &mut self.prefs.opaque_window,
                        "Opaque window (--opaque-window, disables Mica backdrop on next launch)",
                    )
                    .changed()
                {
                    changed = true;
                }
                if ui
                    .checkbox(&mut self.prefs.reduce_motion, "Reduce interface animations")
                    .changed()
                {
                    changed = true;
                }
            });

            ui.add_space(10.0);

            fluent_card(palette).show(ui, |ui| {
                ui.label(
                    RichText::new("Mister Download Manager (MDM) Acceleration")
                        .size(15.0)
                        .strong(),
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("Backend:");
                    for (b, label) in [
                        (DownloadBackend::AutoMdm, "Auto (MDM -> Scoop fallback)"),
                        (DownloadBackend::MdmOnly, "MDM Only"),
                        (DownloadBackend::ScoopNative, "Scoop Native"),
                    ] {
                        if ui
                            .selectable_value(&mut self.prefs.download_backend, b, label)
                            .changed()
                        {
                            changed = true;
                        }
                    }
                });

                ui.horizontal(|ui| {
                    ui.label("MDM Mode:");
                    if ui
                        .selectable_value(
                            &mut self.prefs.mdm_mode,
                            MdmIntegrationMode::HeadlessCli,
                            "Headless CLI (misterdownloadmanager-cli --json)",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                    if ui
                        .selectable_value(
                            &mut self.prefs.mdm_mode,
                            MdmIntegrationMode::RunningAppIpc,
                            "Running MDM App IPC (ipc.json)",
                        )
                        .changed()
                    {
                        changed = true;
                    }
                });

                let mut conns = self.prefs.mdm_connections as u32;
                if ui
                    .add(egui::Slider::new(&mut conns, 1..=128).text("Connections (-c)"))
                    .changed()
                {
                    self.prefs.mdm_connections = conns as u16;
                    changed = true;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.label("Proxy (--proxy):");
                    if ui
                        .text_edit_singleline(&mut self.mdm_proxy_buf)
                        .on_hover_text("e.g. http://127.0.0.1:7890, socks5h://127.0.0.1:1080, system, none")
                        .changed()
                    {
                        self.prefs.mdm_proxy = non_empty(&self.mdm_proxy_buf);
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("DNS (--dns):");
                    if ui
                        .text_edit_singleline(&mut self.mdm_dns_buf)
                        .on_hover_text("e.g. system, cloudflare-https, quad9-tls, 1.1.1.1")
                        .changed()
                    {
                        self.prefs.mdm_dns = non_empty(&self.mdm_dns_buf);
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Adapter (--adapter):");
                    if ui.text_edit_singleline(&mut self.mdm_adapter_buf).changed() {
                        self.prefs.mdm_adapter = non_empty(&self.mdm_adapter_buf);
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Custom MDM CLI Path:");
                    if ui.text_edit_singleline(&mut self.mdm_cli_buf).changed() {
                        self.prefs.mdm_cli_override = non_empty(&self.mdm_cli_buf);
                        changed = true;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Custom Scoop Root:");
                    if ui.text_edit_singleline(&mut self.scoop_root_buf).changed() {
                        self.prefs.scoop_root_override = non_empty(&self.scoop_root_buf);
                        changed = true;
                    }
                });
            });
        });

        if changed {
            let _ = save_preferences(&self.prefs);
            self.runtime.send(UiCommand::UpdatePrefs(self.prefs.clone()));
        }
    }
}

impl eframe::App for ScoopPilotApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        if self.mica_active {
            [0.0, 0.0, 0.0, 0.0]
        } else {
            let bg = self.catalog.palette(self.dark).window_bg;
            [
                bg.r as f32 / 255.0,
                bg.g as f32 / 255.0,
                bg.b as f32 / 255.0,
                1.0,
            ]
        }
    }

    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.process_events();
        let palette = *self.catalog.palette(self.dark);
        let strings = self.prefs.language.strings();
        let metrics = self.overview_metrics();

        // 1. Custom 48px Titlebar
        TopBottomPanel::top("titlebar")
            .exact_height(48.0)
            .frame(Frame::NONE)
            .show(ctx, |ui| {
                let tb = render_titlebar(
                    ctx,
                    ui,
                    &palette,
                    &strings,
                    &mut self.table.search_query,
                    self.prefs.always_on_top,
                    &self.mdm_status,
                );
                if tb.search_changed {
                    self.page = AppPage::Packages;
                    self.table.recompute(&self.packages);
                }
                if tb.toggle_pin {
                    self.prefs.always_on_top = !self.prefs.always_on_top;
                    let level = if self.prefs.always_on_top {
                        egui::WindowLevel::AlwaysOnTop
                    } else {
                        egui::WindowLevel::Normal
                    };
                    ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(level));
                    let _ = save_preferences(&self.prefs);
                }
            });

        // 2. Bottom Status Bar
        TopBottomPanel::bottom("statusbar")
            .exact_height(26.0)
            .frame(
                Frame::NONE
                    .fill(to_color32(palette.layer))
                    .stroke(Stroke::new(1.0_f32, to_color32(palette.stroke)))
                    .inner_margin(Margin::symmetric(12, 4)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Packages: {}  •  Installed: {}  •  Updates: {}",
                            metrics.total_packages, metrics.installed_count, metrics.updatable_count
                        ))
                        .size(11.5)
                        .color(to_color32(palette.ink_2)),
                    );
                    if let Some((msg, ok)) = &self.status_banner {
                        ui.separator();
                        ui.label(
                            RichText::new(msg).size(11.5).color(to_color32(if *ok {
                                palette.success
                            } else {
                                palette.danger
                            })),
                        );
                    }
                });
            });

        // 3. Left 248px Sidebar (Argus Guide §9.1)
        SidePanel::left("sidebar")
            .default_width(220.0)
            .width_range(180.0..=280.0)
            .frame(Frame::NONE.inner_margin(Margin::symmetric(10, 6)))
            .show(ctx, |ui| {
                self.render_sidebar(ui, &palette, metrics);
            });

        // 4. Right 348px Detail Inspector on Packages page (Argus Guide §9.1)
        if self.page == AppPage::Packages && self.prefs.show_detail_pane {
            SidePanel::right("detail_pane")
                .default_width(348.0)
                .width_range(280.0..=440.0)
                .frame(
                    Frame::NONE
                        .fill(to_color32(palette.layer))
                        .stroke(Stroke::new(1.0_f32, to_color32(palette.stroke)))
                        .inner_margin(Margin::same(14)),
                )
                .show(ctx, |ui| {
                    self.render_detail_pane(ui, &palette);
                });
        }

        // 5. Main Content Area
        CentralPanel::default()
            .frame(Frame::NONE.inner_margin(Margin::same(16)))
            .show(ctx, |ui| match self.page {
                AppPage::Packages => self.render_packages_page(ui, &palette, metrics),
                AppPage::Downloads => self.render_downloads_page(ui, &palette),
                AppPage::Buckets => self.render_buckets_page(ui, &palette),
                AppPage::Cache => self.render_cache_page(ui, &palette),
                AppPage::Settings => self.render_settings_page(ctx, ui, &palette),
            });
    }
}

fn detail_kv(ui: &mut Ui, palette: &Palette, key: &str, value: &str) {
    ui.horizontal(|ui| {
        ui.label(
            RichText::new(format!("{key}:"))
                .size(12.0)
                .color(to_color32(palette.ink_2)),
        );
        ui.label(
            RichText::new(value)
                .monospace()
                .size(12.0)
                .color(to_color32(palette.ink)),
        );
    });
}

fn non_empty(s: &str) -> Option<String> {
    let t = s.trim();
    if t.is_empty() {
        None
    } else {
        Some(t.to_owned())
    }
}
