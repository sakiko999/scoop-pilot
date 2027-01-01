//! The review is a virtual list. Both cache files and mixed operations can be
//! inspected to the last item without building thousands of native controls.
use super::*;
use scoop_engine::CacheFile;

fn visible_command(request: &Request) -> Option<String> {
    let cmd = catalog::command(request);
    (!cmd.is_empty()).then_some(cmd)
}

impl Review {
    pub(super) fn row_estimate(&self, scale: crate::TextScale) -> Pixels {
        if self.cache_files().is_some() {
            scale.control(36.)
        } else if self.commands {
            scale.extent(146., 86.)
        } else {
            scale.extent(80., 48.)
        }
    }

    fn cache_files(&self) -> Option<&[CacheFile]> {
        match self.requests.as_slice() {
            [
                Request {
                    action: Action::ClearCache { files },
                    ..
                },
            ] => Some(files),
            _ => None,
        }
    }
    pub(super) fn row_count(requests: &[Request]) -> usize {
        match requests {
            [
                Request {
                    action: Action::ClearCache { files },
                    ..
                },
            ] => files.len() + 1,
            _ => requests.len() + 1,
        }
    }
    fn has_removals(&self) -> bool {
        self.requests
            .iter()
            .any(|r| matches!(r.action, Action::Uninstall { .. }))
    }
    fn has_commands(&self) -> bool {
        self.requests.iter().any(|r| visible_command(r).is_some())
    }
    pub(super) fn heading(&self, zh: bool) -> String {
        let count = self.requests.len();
        if count > 1 {
            if zh {
                format!("确认 {count} 项操作")
            } else {
                format!("Review {count} operations")
            }
        } else if zh {
            format!("确认{}", catalog::request_name(&self.requests[0], true))
        } else {
            format!(
                "Confirm {}",
                catalog::request_name(&self.requests[0], false).to_lowercase()
            )
        }
    }
    pub(super) fn height(&self, zh: bool) -> f32 {
        if let Some(files) = self.cache_files() {
            return (250. + files.len() as f32 * 36.).clamp(320., 620.);
        }
        let mut height: f32 = if self.has_removals() { 236. } else { 188. };
        if self
            .requests
            .iter()
            .any(|r| catalog::notice(r, zh).is_some())
        {
            height += 70.;
        }
        for (r, snapshot) in self.requests.iter().zip(&self.snapshots) {
            height += 80.;
            if self.commands {
                height += 66.;
            }
            if r.instance.is_some() {
                height += 48.;
            }
            if snapshot.as_ref().is_some_and(|s| s.location.is_some()) {
                height += 27.;
            }
        }
        height.clamp(310., 680.)
    }
}

impl Pilot {
    pub(super) fn review_body(&self, review: &Review, p: Palette, cx: &mut Context<Self>) -> Div {
        virtual_rows(
            &review.scroll,
            review.row_estimate(p.scale),
            cx.processor(move |this, n: usize, _, cx| {
                let Some(Dialog::Review(review)) = &this.dialog else {
                    return div().into_any_element();
                };
                if n == 0 {
                    return this
                        .review_header(review, p, cx)
                        .w_full()
                        .pb(px(10.))
                        .into_any_element();
                }
                if let Some(files) = review.cache_files() {
                    let Some(file) = files.get(n - 1) else {
                        return div().into_any_element();
                    };
                    return row()
                        .w_full()
                        .gap(px(10.))
                        .h(p.scale.control(36.))
                        .px(px(10.))
                        .when(n % 2 == 1, |r| r.bg(p.inset))
                        .child(labelled(
                            div()
                                .id(("cache-filename", n))
                                .truncate()
                                .min_w_0()
                                .flex_1()
                                .child(file.file.clone()),
                            file.file.clone(),
                        ))
                        .child(caption(catalog::bytes(file.size), p).flex_none())
                        .into_any_element();
                }
                if n > review.requests.len() {
                    return div().into_any_element();
                }
                div()
                    .w_full()
                    .pb(px(10.))
                    .child(this.review_item(review, n - 1, p, cx))
                    .into_any_element()
            }),
        )
    }

    fn review_header(&self, review: &Review, p: Palette, cx: &mut Context<Self>) -> Div {
        let zh = self.zh();
        let mut counts = BTreeMap::new();
        let mut warnings = Vec::new();
        for request in &review.requests {
            *counts.entry(request.manager).or_insert(0) += 1;
            if let Some(text) = catalog::notice(request, zh)
                && !warnings.iter().any(|s| s == text)
            {
                warnings.push(text.to_owned());
            }
        }
        let summary = if review.cache_files().is_some() {
            catalog::target_name(&review.requests[0], zh)
        } else {
            counts
                .into_iter()
                .map(|(id, n)| format!("{} × {n}", id.name()))
                .collect::<Vec<_>>()
                .join("    ")
        };
        warnings.extend(catalog::shared_directories(
            &review.requests,
            &self.inventories,
            zh,
        ));
        let mut body = col().gap(px(10.)).child(
            row()
                .gap(px(8.))
                .flex_none()
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(p.secondary)
                        .child(summary),
                )
                .when(review.has_commands(), |line| {
                    line.child(
                        button(
                            "commands",
                            if review.commands {
                                self.t("收起执行命令", "Hide commands")
                            } else {
                                self.t("查看执行命令", "Show commands")
                            },
                            Kind::Quiet,
                            p,
                        )
                        .text_color(p.link)
                        .h(p.scale.control(27.))
                        .control_id("commands")
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(Dialog::Review(r)) = &mut this.dialog {
                                r.commands = !r.commands;
                                reflow_rows(&r.scroll, r.row_estimate(this.text_scale));
                                cx.notify()
                            }
                        })),
                    )
                }),
        );
        if review.has_removals() {
            let label = self.t(
                "卸载成功后扫描残留，清理前逐项确认",
                "Scan after uninstall. Review before cleanup.",
            );
            body = body.child(
                row()
                    .gap(px(9.))
                    .child(
                        gpui_component::checkbox::Checkbox::new("scan-after-uninstall")
                            .checked(review.scan)
                            .accessibility_label(label)
                            .on_change(cx.listener(|this, value: &bool, _, cx| {
                                if let Some(Dialog::Review(r)) = &mut this.dialog {
                                    r.scan = *value;
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .id("toggle-leftovers")
                            .control_id("toggle-leftovers")
                            .cursor_pointer()
                            .min_w_0()
                            .flex_1()
                            .line_height(text_px(20.))
                            .child(label)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if let Some(Dialog::Review(r)) = &mut this.dialog {
                                    r.scan = !r.scan;
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        for warning in warnings {
            body = body.child(
                row()
                    .flex_none()
                    .items_start()
                    .p(px(10.))
                    .rounded(px(7.))
                    .bg(p.warning.opacity(0.084))
                    .text_color(p.warning)
                    .gap(px(9.))
                    .child(icon("triangle-alert", 15., p.warning).mt(px(2.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .line_height(text_px(19.))
                            .child(warning),
                    ),
            );
        }
        body
    }

    fn review_item(&self, review: &Review, n: usize, p: Palette, cx: &mut Context<Self>) -> Div {
        let zh = self.zh();
        let request = &review.requests[n];
        let entry = self.target_row(request);
        let target = if !request.manager.installed_only()
            && request.action.package_id().is_some()
            && !matches!(
                request.action,
                Action::Reset {
                    version: Some(_),
                    ..
                }
            ) {
            request.action.package_id().unwrap_or_default().to_owned()
        } else {
            catalog::target_name(request, zh)
        };
        let prior = review.snapshots[n]
            .as_ref()
            .and_then(|r| r.installed.as_deref());
        let dest = match &request.action {
            Action::Install { .. } | Action::Update { .. } | Action::Download { .. } => {
                request.target_version.as_deref().or_else(|| {
                    review.snapshots[n]
                        .as_ref()
                        .and_then(|r| r.latest.as_deref())
                })
            }
            _ => None,
        };
        let mut item = col()
            .flex_none()
            .gap(px(6.))
            .py(px(10.))
            .px(px(12.))
            .bg(p.inset)
            .rounded(px(7.))
            .child(
                row()
                    .gap(px(9.))
                    .when_some(entry, |s, r| s.child(package_icon(&r.id, &r.name, 19.)))
                    .child(caption(request.manager.name(), p).flex_none())
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .line_height(text_px(19.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(target),
                    )
                    .child(caption(catalog::request_name(request, zh), p).text_color(
                        if catalog::destructive(request) {
                            p.danger
                        } else {
                            p.link
                        },
                    )),
            );
        if prior.is_some() || dest.is_some() {
            item = item.child(
                row()
                    .gap(px(9.))
                    .text_size(text_px(12.5))
                    .when_some(prior, |s, v| s.child(v.to_owned()))
                    .when(prior.is_some() && dest.is_some(), |s| {
                        s.child(icon("arrow-right", 14., p.muted))
                    })
                    .when_some(dest, |s, v| {
                        s.child(div().text_color(p.link).child(v.to_owned()))
                    }),
            );
        }
        if let Some(program) = entry.and_then(|r| r.program.as_ref()) {
            let publisher = if program.publisher.is_empty() {
                self.t("未注明发布者", "Unknown publisher")
            } else {
                &program.publisher
            };
            item = item.child(
                div()
                    .text_size(text_px(12.))
                    .text_color(p.secondary)
                    .line_height(text_px(18.))
                    .child(format!(
                        "{}  ·  {}  ·  {}",
                        publisher,
                        program.source(),
                        program.identifier()
                    )),
            );
        }
        if let Some(location) = review.snapshots[n]
            .as_ref()
            .and_then(|s| s.location.as_ref())
        {
            item = item.child(div().text_size(text_px(12.)).text_color(p.secondary).child(
                format!(
                    "{}  ·  {}",
                    self.t("安装位置", "Location"),
                    location.display()
                ),
            ));
        }
        if let Some(inst) = self
            .inventories
            .get(&request.manager)
            .and_then(|inv| inv.instance.as_ref())
            .filter(|i| Some(&i.key) == request.instance.as_ref())
        {
            item = item.child(
                div()
                    .line_height(text_px(18.))
                    .text_size(text_px(12.))
                    .text_color(p.secondary)
                    .child(format!(
                        "{}  ·  {}\n{}  ·  {}",
                        self.t("全局目录", "Global"),
                        inst.root.display(),
                        self.t("命令目录", "Commands"),
                        inst.bin.display()
                    )),
            );
        }
        if let Some(source) = &request.source {
            item = item.child(
                div()
                    .text_color(p.secondary)
                    .child(format!("{}  ·  {}", source.name, source.url)),
            );
        }
        if let Action::AddBucket { url: Some(url), .. } = &request.action {
            item = item.child(div().text_color(p.secondary).child(url.clone()));
        }
        if let Action::RemoveBucket { name } = &request.action
            && let Some(url) = self
                .catalog
                .as_ref()
                .and_then(|catalog| catalog.buckets.iter().find(|b| &b.name == name))
                .and_then(|b| b.source.as_ref())
        {
            item = item.child(div().text_color(p.secondary).child(url.clone()));
        }
        if review.commands
            && let Some(cmd) = visible_command(request)
        {
            item = item.child(
                row()
                    .gap(px(8.))
                    .p(px(8.))
                    .rounded(px(6.))
                    .bg(p.canvas)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(p.secondary)
                            .text_size(text_px(12.))
                            .line_height(text_px(18.))
                            .font_family(if cfg!(windows) { "Consolas" } else { "Menlo" })
                            .child(Label::new(cmd.clone()).selectable(true)),
                    )
                    .child(
                        labelled(
                            tool(("copy-cmd", n), "copy", p),
                            self.t("复制命令", "Copy command"),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.copy(cmd.clone(), cx))),
                    ),
            );
        }
        item
    }
}
