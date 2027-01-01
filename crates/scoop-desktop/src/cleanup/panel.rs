use super::*;
use crate::{catalog::bytes, ui::Kind};
use gpui::{AnyElement, Div, FontWeight, Stateful, div, prelude::*};
use gpui_component::{Disableable as _, checkbox::Checkbox};
use scoop_engine::leftovers::{Evidence, Finding, Kind as ItemKind};

fn caption_for(item: &Finding, zh: bool) -> &'static str {
    let (cn, en) = match item.kind {
        ItemKind::Cache => ("下载缓存", "Download cache"),
        ItemKind::Data => ("应用数据", "App data"),
        ItemKind::Install => ("安装目录", "App folder"),
        ItemKind::Config => ("配置文件", "Config file"),
        ItemKind::Persist => ("持久化数据", "Persisted data"),
        ItemKind::Registry => ("注册表", "Registry"),
        ItemKind::Shortcut => ("快捷方式", "Shortcut"),
        ItemKind::Startup => ("启动项", "Startup entry"),
        ItemKind::AppPath => ("程序路径", "App path"),
        ItemKind::Registration => ("失效卸载项", "Broken registration"),
    };
    if zh { cn } else { en }
}

fn category(item: &Finding) -> &'static str {
    match item.kind {
        ItemKind::Cache => "archive",
        ItemKind::Install => "package",
        ItemKind::Config => "file-text",
        ItemKind::Data | ItemKind::Persist => "folder",
        ItemKind::Shortcut => "external-link",
        ItemKind::Startup => "power",
        ItemKind::Registration => "triangle-alert",
        ItemKind::AppPath | ItemKind::Registry => "database",
    }
}
fn evidence(item: &Finding, zh: bool) -> String {
    if let Some(when) = item.archived_at {
        return crate::packages::date(when);
    }
    let (cn, en) = match item.evidence {
        Evidence::Package => ("管理器记录", "Package record"),
        Evidence::Location => ("安装位置一致", "Install location"),
        Evidence::Name => ("名称一致", "Exact name"),
        Evidence::Publisher => ("发布者和名称一致", "Publisher and name"),
        Evidence::Broken => ("卸载器已丢失", "Missing uninstaller"),
    };
    if zh { cn } else { en }.into()
}

impl Pilot {
    pub(crate) fn cleanup_page(&mut self, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let layout = self.layout(w);
        let capacity = layout.capacity();
        let tiny = capacity < 490.;
        let compact = capacity < 670.;
        let mut tabs = row()
            .w_full()
            .flex_none()
            .gap(px(if tiny { 3. } else { 6. }))
            .px(px(if tiny { 9. } else { 18. }))
            .py(px(if layout.short() { 6. } else { 11. }))
            .border_b_1()
            .border_color(p.border)
            .when(!compact, |s| {
                s.child(title(self.t("清理", "Cleanup")).mr(px(13.)))
            });
        for (part, id, label, glyph) in [
            (
                Tab::Leftovers,
                "cleanup-leftovers",
                self.t("卸载残留", "Leftovers"),
                "scan-search",
            ),
            (
                Tab::Cache,
                "cleanup-cache",
                self.t("安装包缓存", "Package cache"),
                "hard-drive",
            ),
            (
                Tab::Quarantine,
                "cleanup-history",
                self.t("隔离区", "Quarantine"),
                "archive-restore",
            ),
        ] {
            let on = self.cleanup.tab == part;
            let label2 = if compact && part == Tab::Cache {
                self.t("缓存", "Cache")
            } else {
                label
            };
            let item = button(id, "", if on { Kind::Selected } else { Kind::Quiet }, p)
                .px(px(if tiny { 9. } else { 12. }))
                .control_id(id)
                .aria_selected(on)
                .child(icon(glyph, 16., if on { p.link } else { p.secondary }))
                .when(!tiny || on, |s| s.child(label2))
                .when(
                    part == Tab::Leftovers && !tiny && self.cleanup.count() > 0,
                    |s| s.child(caption(self.cleanup.count().to_string(), p).text_color(p.link)),
                )
                .on_click(cx.listener(move |this, _, w, cx| this.show_part(part, w, cx)));
            tabs = tabs.child(labelled(item, label))
        }
        let body = if self.cleanup.tab == Tab::Cache {
            self.cache_page(w, cx)
        } else {
            self.cleanup_list(capacity, layout.short(), cx)
                .into_any_element()
        };
        col()
            .size_full()
            .child(tabs)
            .child(div().flex_1().relative().min_h_0().child(body))
            .into_any_element()
    }

    fn scan_button(
        &self,
        broken: bool,
        compact: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let (id, label, glyph, kind) = if broken {
            (
                "find-broken",
                self.t("检查失效卸载项", "Find broken entries"),
                "file-search",
                Kind::Normal,
            )
        } else {
            (
                "find-leftovers",
                self.t("按名称扫描", "Scan by name"),
                "scan-search",
                Kind::Primary,
            )
        };
        let b = button(id, "", kind, p)
            .control_id(id)
            .child(icon(
                glyph,
                15.,
                if broken { p.secondary } else { p.on_accent },
            ))
            .when(!compact, |s| s.child(label))
            .when(self.cleanup.busy, |s| s.opacity(0.47).cursor_default())
            .when(!self.cleanup.busy, |s| {
                s.on_click(cx.listener(move |this, _, w, cx| {
                    if broken {
                        this.set_query("", w, cx);
                        this.start_scan(Scan::Broken, cx)
                    } else {
                        this.scan_by_name(w, cx)
                    }
                }))
            });
        labelled(b, label)
    }

    fn cleanup_list(&self, capacity: f32, short: bool, cx: &Context<Self>) -> Div {
        let p = self.palette(cx);
        let c = &self.cleanup;
        let tiny = capacity < 485.;
        let narrow = capacity < 720.;
        let history = c.in_history();
        let count = c.visible.len();
        let report = c.report();
        let mut body = col().size_full().min_h_0();
        let actions = |mut s: Div, compact| {
            if history {
                s = s.child(
                    labelled(
                        tool("reload-vault", "refresh-cw", p),
                        self.t("刷新隔离区", "Refresh quarantine"),
                    )
                    .control_id("reload-vault")
                    .on_click(cx.listener(|this, _, _, cx| this.start_scan(Scan::History, cx))),
                )
            } else {
                s = s
                    .child(self.scan_button(true, compact, p, cx))
                    .child(self.scan_button(false, compact, p, cx))
            }
            s
        };
        if !report.items.is_empty() {
            let mut filters = row()
                .w_full()
                .gap(px(if tiny { 2. } else { 5. }))
                .flex_none()
                .px(px(if tiny { 8. } else { 16. }))
                .py(px(if short { 5. } else { 11. }))
                .border_b_1()
                .border_color(p.divider);
            for (filter, id, label, glyph) in [
                (Filter::All, "cleanup-all", self.t("全部", "All"), "layers"),
                (
                    Filter::Files,
                    "cleanup-files",
                    self.t("文件", "Files"),
                    "folder",
                ),
                (
                    Filter::Registry,
                    "cleanup-registry",
                    self.t("注册表", "Registry"),
                    "database",
                ),
            ] {
                let active = c.filter == filter;
                filters = filters.child(labelled(
                    button(id, "", if active { Kind::Selected } else { Kind::Quiet }, p)
                        .control_id(id)
                        .aria_selected(active)
                        .px(px(if tiny { 7. } else { 10. }))
                        .h(p.scale.control(29.))
                        .when(tiny && !active, |s| s.child(icon(glyph, 15., p.secondary)))
                        .when(!tiny || active, |s| s.child(label))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cleanup.filter = filter;
                            this.cleanup.rebuild();
                            cx.notify()
                        })),
                    label,
                ));
            }
            filters = filters.child(spacer());
            if !narrow && let Some(info) = &c.info {
                filters = filters.child(caption(info.clone(), p).mr(px(7.)));
            }
            filters = actions(filters, narrow);
            body = body.child(filters);
        }
        if count == 0 {
            let blank = report.items.is_empty();
            let (heading, hint) = if c.busy {
                (
                    self.t("正在检查…", "Checking…"),
                    self.t("请稍候", "Please wait"),
                )
            } else if !blank {
                (
                    self.t("没有匹配项", "No matching entries"),
                    self.t(
                        "请更换关键词或切换筛选条件。",
                        "Try another search or filter.",
                    ),
                )
            } else if history {
                (self.t("隔离区为空","Quarantine is empty"),self.t("被隔离的文件和注册表项可以在这里恢复或永久删除。","Quarantined files and registry entries can be restored or permanently deleted here."))
            } else {
                (self.t("检查卸载残留","Check for leftovers"),self.t("卸载后，扫描结果会出现在这里。也可以在顶部搜索框输入已卸载软件的完整名称，再按 Enter。","Results appear here after uninstalling. To scan another app, type its exact name in the search box above and press Enter."))
            };
            let hint = if short && tiny && blank && !history && !c.busy {
                self.t(
                    "在顶部输入软件全名，按 Enter 扫描。",
                    "Enter the full app name above and press Enter.",
                )
            } else {
                hint
            };
            let note = if blank {
                c.info.clone().unwrap_or_else(|| hint.to_string())
            } else {
                hint.to_string()
            };
            let empty = col()
                .items_center()
                .justify_center()
                .gap(px(if short { 7. } else { 12. }))
                .p(px(if short { 8. } else { 17. }))
                .when(!short, |s| {
                    s.child(
                        div()
                            .rounded(px(16.))
                            .size(px(58.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(p.selected)
                            .child(icon(
                                if history {
                                    "archive-restore"
                                } else {
                                    "scan-search"
                                },
                                26.,
                                p.link,
                            )),
                    )
                })
                .when(!short || !tiny || !blank || history || c.busy, |s| {
                    s.child(title(heading))
                })
                .child(
                    div()
                        .w_full()
                        .max_w(text_px(440.))
                        .text_center()
                        .text_color(p.secondary)
                        .line_height(text_px(21.))
                        .child(note),
                )
                .when(!c.busy && blank && !history, |s| {
                    s.child(actions(
                        row()
                            .max_w_full()
                            .flex_wrap()
                            .justify_center()
                            .gap(px(9.))
                            .mt(px(5.)),
                        tiny && !self.zh(),
                    ))
                })
                .when(!c.busy && !blank, |s| {
                    s.child(
                        button(
                            "reset-cleanup-filter",
                            self.t("清除筛选", "Reset filters"),
                            Kind::Normal,
                            p,
                        )
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.cleanup.filter = Filter::All;
                            this.set_query("", w, cx);
                            this.cleanup.rebuild();
                        })),
                    )
                });
            body = body.child(empty_panel("empty-residue", empty));
        } else {
            let height = p.scale.extent(62., 40.);
            body = body.child(
                virtual_rows(
                    &c.scroll,
                    height,
                    cx.processor(move |this, n: usize, _, cx| this.finding_row(n, capacity, p, cx)),
                )
                .flex_1()
                .min_h_0(),
            );
        }
        if count > 0 || report.skipped > 0 {
            body = body.child(self.cleanup_controls(capacity, p, cx));
        }
        body
    }

    fn finding_row(&self, n: usize, capacity: f32, p: Palette, cx: &Context<Self>) -> AnyElement {
        let c = &self.cleanup;
        let Some(item) = c.visible.get(n).and_then(|&i| c.report().items.get(i)) else {
            return div().into_any_element();
        };
        let id = item.identifier().to_owned();
        let checked = c.marks.contains(&id);
        let enabled = !item.needs_admin && !c.busy;
        let tiny = capacity < 500.;
        let glyph = category(item);
        let color = if item.needs_admin || item.kind == ItemKind::Registration {
            p.warning
        } else if item.is_registry() {
            p.link
        } else {
            p.secondary
        };
        let label = caption_for(item, self.zh());
        let reason = evidence(item, self.zh());
        let path = item.path.clone();
        let info = format!(
            "{}   ·   {}   ·   {}\n\n{}\n\n{}   ·   {}",
            item.app,
            label,
            reason,
            path,
            bytes(item.bytes),
            if self.zh() {
                format!("{} 个条目", item.entries)
            } else {
                format!("{} entries", item.entries)
            }
        );
        let action_id = id.clone();
        let toggle = move |this: &mut Self, cx: &mut Context<Self>| {
            this.cleanup.toggle(&action_id);
            cx.notify()
        };
        let name = item.app.clone();
        let heading = row()
            .min_w_0()
            .w_full()
            .gap(px(9.))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .min_w_0()
                    .truncate()
                    .child(name.clone()),
            )
            .when(!tiny, |s| {
                s.child(caption(label, p).flex_none().text_color(color))
            })
            .when(tiny, |s| {
                s.child(spacer())
                    .child(caption(bytes(item.bytes), p).flex_none())
            });
        let inner = row()
            .id(("residue-line", n))
            .control_id(format!("residue-line-{n}"))
            .min_w_0()
            .flex_1()
            .gap(px(11.))
            .when(enabled, |s| {
                s.cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| toggle(this, cx)))
            })
            .when(!tiny, |s| s.child(icon(glyph, 18., color)))
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(2.))
                    .child(heading)
                    .child(caption(path.clone(), p).w_full()),
            )
            .when(capacity >= 740. || item.needs_admin, |s| {
                if item.needs_admin {
                    s.child(icon("shield-alert", 16., p.warning))
                        .when(!tiny, |s| {
                            s.child(
                                caption(self.t("需要管理员权限", "Admin required"), p)
                                    .text_color(p.warning),
                            )
                        })
                } else {
                    s.child(caption(reason, p).w(text_px(162.)).flex_none())
                }
            })
            .when(!tiny, |s| {
                s.child(
                    div()
                        .w(text_px(85.))
                        .flex_none()
                        .text_right()
                        .text_size(text_px(13.))
                        .child(bytes(item.bytes)),
                )
            });
        row()
            .w_full()
            .h(p.scale.extent(62., 40.))
            .px(px(if tiny { 9. } else { 17. }))
            .gap(px(if tiny { 8. } else { 13. }))
            .border_b_1()
            .border_color(p.divider)
            .when(checked, |s| s.bg(p.selected))
            .when(!checked, |s| s.hover(|s| s.bg(p.hover)))
            .child(
                Checkbox::new(("residue-check", n))
                    .checked(checked)
                    .disabled(!enabled)
                    .accessibility_label(path.clone())
                    .on_change(cx.listener(move |this, _, _, cx| {
                        this.cleanup.toggle(&id);
                        cx.notify()
                    })),
            )
            .child(labelled(inner, path))
            .child(
                labelled(
                    tool(("residue-details", n), "info", p),
                    self.t("查看完整路径和匹配依据", "Inspect path and reason"),
                )
                .control_id(format!("residue-details-{n}"))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.message(name.clone(), info.clone(), cx)),
                ),
            )
            .into_any_element()
    }

    fn cleanup_controls(&self, capacity: f32, p: Palette, cx: &Context<Self>) -> Div {
        let c = &self.cleanup;
        let tiny = capacity < 520.;
        let n = c.marks.len();
        let available = c.selectable().min(2000);
        let full = n > 0 && n == available;
        let size = c
            .selected()
            .fold(0u64, |total, v| total.saturating_add(v.bytes));
        let report = c.report();
        let summary = if self.zh() {
            format!("已选 {n} / {}", c.visible.len())
        } else {
            format!("{n} / {} selected", c.visible.len())
        };
        let pick = if full {
            self.t("取消全选", "Clear selection")
        } else if c.visible.len() > 2000 {
            self.t("选择前 2000 项", "First 2000")
        } else {
            self.t("全选", "Select all")
        };
        let mut bar = row()
            .w_full()
            .flex_none()
            .gap(px(if tiny { 5. } else { 10. }))
            .bg(p.inset)
            .border_t_1()
            .border_color(p.border)
            .py(px(8.))
            .px(px(if tiny { 7. } else { 16. }))
            .child(
                Checkbox::new("select-residue")
                    .disabled(c.busy || available == 0)
                    .checked(full)
                    .accessibility_label(pick)
                    .on_change(cx.listener(|this, _, _, cx| {
                        this.cleanup.toggle_all();
                        cx.notify()
                    })),
            )
            .child(labelled(
                div()
                    .id("cleanup-select-all")
                    .control_id("cleanup-select-all")
                    .min_w_0()
                    .truncate()
                    .text_size(text_px(13.))
                    .text_color(p.secondary)
                    .child(if tiny {
                        format!("{n}/{}", c.visible.len())
                    } else {
                        summary
                    })
                    .when(available > 0 && !c.busy, |s| {
                        s.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                            this.cleanup.toggle_all();
                            cx.notify()
                        }))
                    }),
                pick,
            ))
            .when(!tiny && n > 0, |s| s.child(caption(bytes(size), p)))
            .child(spacer())
            .when(c.busy && !tiny, |s| {
                s.child(caption(self.t("正在处理…", "Working…"), p))
            });
        if report.skipped > 0 {
            let label = if self.zh() {
                format!("已跳过 {} 项", report.skipped)
            } else {
                format!("{} skipped", report.skipped)
            };
            let info = report.issues.join("\n\n");
            bar = bar.child(labelled(
                button("cleanup-issues", "", Kind::Quiet, p)
                    .px(px(5.))
                    .text_color(p.warning)
                    .child(icon("triangle-alert", 15., p.warning))
                    .when(capacity >= 690., |s| s.child(label.clone()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.message(label.clone(), info.clone(), cx)
                    })),
                self.t("查看跳过原因", "View skipped items"),
            ))
        }
        let action =
            |id: &'static str, label: &'static str, glyph: &'static str, change: Change| {
                let danger = change == Change::Purge;
                let enabled = !c.busy && (1..=2000).contains(&n);
                labelled(
                    button(id, "", if danger { Kind::Danger } else { Kind::Primary }, p)
                        .control_id(id)
                        .px(px(if tiny { 8. } else { 12. }))
                        .when(tiny || capacity > 720., |s| {
                            s.child(icon(
                                glyph,
                                15.,
                                if danger { p.danger } else { p.on_accent },
                            ))
                        })
                        .when(!tiny, |s| s.child(label))
                        .when(!enabled, |s| s.opacity(0.44).cursor_default())
                        .when(enabled, |s| {
                            s.on_click(
                                cx.listener(move |this, _, _, cx| this.review_cleanup(change, cx)),
                            )
                        }),
                    label,
                )
            };
        if c.in_history() {
            bar.child(action(
                "purge",
                self.t("永久删除", "Delete forever"),
                "trash-2",
                Change::Purge,
            ))
            .child(action(
                "restore",
                self.t("恢复", "Restore"),
                "archive-restore",
                Change::Restore,
            ))
        } else {
            let label = if n > 0 {
                self.t("保留所选", "Keep selected")
            } else {
                self.t("清空当前列表", "Dismiss results")
            };
            let tip = if n > 0 {
                self.t(
                    "保留所选文件和注册表项，仅从列表移除",
                    "Keep the selected data and dismiss these results",
                )
            } else {
                self.t(
                    "仅清空当前显示的结果，保留原始数据",
                    "Dismiss the visible results without changing any data",
                )
            };
            bar.when(!c.visible.is_empty(), |bar| {
                bar.child(labelled(
                    button("keep-residue", "", Kind::Quiet, p)
                        .control_id("keep-residue")
                        .px(px(if tiny { 7. } else { 10. }))
                        .when(tiny, |s| s.child(icon("list-minus", 16., p.secondary)))
                        .when(!tiny, |s| s.child(label))
                        .when(!c.busy, |s| {
                            s.on_click(cx.listener(|this, _, _, cx| {
                                this.cleanup.keep();
                                cx.notify()
                            }))
                        })
                        .when(c.busy, |s| s.opacity(0.4).cursor_default()),
                    tip,
                ))
            })
            .child(action(
                "quarantine",
                self.t("移入隔离区", "Quarantine"),
                "archive",
                Change::Quarantine,
            ))
        }
    }

    pub(crate) fn cleanup_review(&self, plan: &Plan, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        virtual_rows(
            &plan.scroll,
            p.scale.extent(74., 42.),
            cx.processor(move |this, n: usize, _, _| {
                let Some(Dialog::Cleanup(plan)) = &this.dialog else {
                    return div().into_any_element();
                };
                if n == 0 {
                    let color = if plan.permanent() {
                        p.danger
                    } else {
                        p.warning
                    };
                    return row()
                        .items_start()
                        .w_full()
                        .p(px(12.))
                        .rounded(px(7.))
                        .gap(px(10.))
                        .bg(color.opacity(0.09))
                        .text_color(color)
                        .child(icon("triangle-alert", 16., color).mt(px(2.)))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .line_height(text_px(20.))
                                .child(plan.warning(this.zh())),
                        )
                        .into_any_element();
                }
                let Some(item) = plan.items.get(n - 1) else {
                    return div().into_any_element();
                };
                col()
                    .w_full()
                    .py(px(11.))
                    .gap(px(5.))
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        row()
                            .gap(px(9.))
                            .child(icon(category(item), 16., p.secondary))
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(item.app.clone()),
                            )
                            .child(caption(caption_for(item, this.zh()), p))
                            .child(caption(bytes(item.bytes), p)),
                    )
                    .child(
                        div()
                            .text_size(text_px(13.))
                            .line_height(text_px(19.))
                            .text_color(p.secondary)
                            .child(item.path.clone()),
                    )
                    .into_any_element()
            }),
        )
    }
}
