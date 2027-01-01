use super::{
    table::{date, manager_tag, tone},
    *,
};
use crate::Page;
use gpui_component::label::Label;
use scoop_engine::Action;
use std::path::Path;

impl Workspace {
    fn select_target(&mut self, key: &str) -> bool {
        let Some(ix) = self.focused_index() else {
            return false;
        };
        let old = &self.index.rows[ix].key;
        if old == key
            || !self
                .listing
                .related
                .get(&ix)
                .is_some_and(|family| family.iter().any(|&i| self.index.rows[i].key == key))
        {
            return false;
        }
        // Only a merged offer replaces the checked row. In split views each
        // installation has its own checkbox, independent of inspector focus.
        if self.filters.combine_targets() || self.index.rows[ix].instance.is_none() {
            if self.marks.remove(old) {
                self.marks.insert(key.to_owned());
            }
            if self.anchor.as_ref() == Some(old) {
                self.anchor = Some(key.to_owned());
            }
        }
        self.focused = Some(key.to_owned());
        true
    }
}

impl Pilot {
    pub(super) fn package_home(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(row) = self.library.index.find(key) else {
            return;
        };
        let url = if let Some(engine) = &self.engine {
            engine.homepage(
                row.manager,
                &row.id,
                row.instance.as_ref().map(|i| i.key.as_str()),
            )
        } else {
            row.homepage
                .clone()
                .ok_or_else(|| self.t("没有项目主页", "No homepage").to_string())
        };
        match url {
            Ok(url) => self.open_url(&url, cx),
            Err(message) => self.notify(message, cx),
        }
    }
    pub(super) fn package_folder(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(row) = self.library.index.find(key) else {
            return;
        };
        let Some(engine) = &self.engine else { return };
        match engine.installed_path(
            row.manager,
            &row.id,
            row.instance.as_ref().map(|i| i.key.as_str()),
        ) {
            Ok(path) => self.open_folder(path, cx),
            Err(message) => self.notify(message, cx),
        }
    }
    fn package_action(&self, r: &Row, op: Op, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let key = r.key.clone();
        let label = if op == Op::Update
            && let Some(version) = &r.latest
        {
            format!("{} {version}", self.t("更新至", "Update to"))
        } else {
            op.label(self.zh()).to_owned()
        };
        let primary = matches!(op, Op::Install | Op::Update);
        let style = if primary {
            Kind::Primary
        } else if op == Op::Uninstall {
            Kind::Danger
        } else {
            Kind::Normal
        };
        button(("op", op as usize), "", style, p)
            .control_id(format!("op-{op:?}"))
            .aria_label(label.clone())
            .px(px(10.))
            .max_w_full()
            .when(primary, |s| {
                s.child(icon(
                    if op == Op::Update {
                        "circle-arrow-up"
                    } else {
                        "download"
                    },
                    15.,
                    p.on_accent,
                ))
            })
            .child(div().min_w_0().truncate().child(label))
            .on_click(cx.listener(move |this, _, w, cx| {
                w.focus(&this.focus, cx);
                this.request_op(&key, op, cx)
            }))
    }
    fn path_info(
        &self,
        id: &'static str,
        label: &'static str,
        path: &Path,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let path = path.to_string_lossy().into_owned();
        col()
            .w_full()
            .gap(px(3.))
            .flex_none()
            .child(
                row()
                    .w_full()
                    .child(caption(label, p))
                    .child(spacer())
                    .child(
                        labelled(
                            tool(id, "copy", p).size(px(24.)),
                            self.t("复制路径", "Copy path"),
                        )
                        .on_click({
                            let value = path.clone();
                            cx.listener(move |this, _, _, cx| this.copy(value.clone(), cx))
                        }),
                    ),
            )
            .child(
                div()
                    .text_size(text_px(12.5))
                    .line_height(text_px(18.))
                    .child(Label::new(path).selectable(true)),
            )
    }
    fn switch_target(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.library.select_target(key) {
            return;
        }
        self.relist(false, cx);
        self.library.reveal_focus();
    }
    fn targets(&self, ix: usize, r: &Row, p: Palette, cx: &Context<Self>) -> Option<Div> {
        let mut choices = row().gap(px(5.)).w_full().flex_wrap();
        let family = self.library.listing.related.get(&ix);
        if let Some(family) = family {
            for &i in family {
                let option = &self.library.index.rows[i];
                let key = option.key.clone();
                choices = choices.child(
                    button(
                        ("target", i),
                        option.manager.name(),
                        if i == ix {
                            Kind::Selected
                        } else {
                            Kind::Normal
                        },
                        p,
                    )
                    .control_id(format!("target-{}", option.manager.id()))
                    .h(p.scale.control(30.))
                    .px(px(10.))
                    .aria_selected(i == ix)
                    .when(option.installed.is_some(), |s| s.child(dot(p.success)))
                    .on_click(cx.listener(move |this, _, _, cx| this.switch_target(&key, cx))),
                );
            }
        }
        let Some(inst) = r.instance.as_ref() else {
            return family.map(|_| choices);
        };
        Some(
            col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(8.))
                .border_1()
                .border_color(p.border)
                .bg(p.inset)
                .flex_none()
                .child(
                    row()
                        .gap(px(7.))
                        .child(icon("hard-drive", 15., p.secondary))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(self.t("安装目标", "Installation target")),
                        )
                        .child(spacer())
                        .child(manager_tag(r.manager, p)),
                )
                .when(family.is_some(), |s| s.child(choices))
                .child(self.path_info(
                    "copy-root",
                    self.t("全局目录", "Global directory"),
                    &inst.root,
                    p,
                    cx,
                ))
                .child(self.path_info(
                    "copy-bin",
                    self.t("命令目录", "Command directory"),
                    &inst.bin,
                    p,
                    cx,
                ))
                .when_some(inst.registry.clone(), |s, url| {
                    s.child(
                        col()
                            .gap(px(4.))
                            .child(caption(self.t("注册表", "Registry"), p))
                            .child(
                                div()
                                    .text_size(text_px(12.))
                                    .child(Label::new(url).selectable(true)),
                            ),
                    )
                }),
        )
    }
    pub(super) fn inspector(
        &self,
        ix: usize,
        width: f32,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let r = &self.library.index.rows[ix];
        let key = r.key.clone();
        let starred = self.library.saved.stars.contains(&key);
        let busy = self.library.menu_disabled(r);
        let p = self.palette(cx);
        let zh = self.zh();
        let fg = tone(r.status, p);
        let heading = row()
            .px(px(16.))
            .gap(px(10.))
            .h(p.scale.extent(70., 45.))
            .w_full()
            .flex_none()
            .child(package_icon(&r.id, &r.name, 34.))
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(2.))
                    .child(title(r.name.clone()).truncate().text_size(text_px(17.)))
                    .child(
                        row()
                            .gap(px(6.))
                            .child(dot(fg))
                            .child(caption(r.status.label(zh), p).text_color(fg))
                            .child(caption(r.source_label(), p)),
                    ),
            )
            .child(
                labelled(
                    button("star-item", "", Kind::Quiet, p)
                        .size(px(29.))
                        .px_0()
                        .aria_selected(starred)
                        .child(icon(
                            if starred { "star-off" } else { "star" },
                            17.,
                            if starred { p.warning } else { p.secondary },
                        )),
                    if starred {
                        self.t("取消收藏", "Remove favorite")
                    } else {
                        self.t("收藏", "Add favorite")
                    },
                )
                .control_id("star-item")
                .on_click({
                    let key = key.clone();
                    cx.listener(move |this, _, _, cx| this.star_package(key.clone(), cx))
                }),
            )
            .child(
                labelled(
                    tool("close-inspector", "x", p),
                    self.t("关闭详情", "Close details"),
                )
                .control_id("close-inspector")
                .on_click(cx.listener(|this, _, w, cx| {
                    this.library.focused = None;
                    w.focus(&this.focus, cx);
                    cx.notify()
                })),
            );
        let description = || {
            div()
                .text_color(p.secondary)
                .line_height(text_px(20.))
                .child(Label::new(r.description.clone()).selectable(true))
        };
        let mut content = col()
            .w_full()
            .min_w_0()
            .gap(px(13.))
            .px(px(17.))
            .pb(px(20.))
            .text_size(text_px(13.))
            .when(!compact && !r.description.is_empty(), |s| {
                s.child(description())
            })
            .children(self.targets(ix, r, p, cx));
        if let Some(warning) = r.warning(zh) {
            content = content.child(
                row()
                    .w_full()
                    .items_start()
                    .p(px(10.))
                    .gap(px(8.))
                    .bg(p.warning.opacity(0.08))
                    .rounded(px(6.))
                    .child(icon("triangle-alert", 15., p.warning))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(p.warning)
                            .line_height(text_px(18.))
                            .child(Label::new(warning).selectable(true)),
                    ),
            );
        }
        if busy {
            let job = self
                .tasks
                .iter()
                .find(|t| {
                    t.phase.active() && catalog::request_key(&t.request).as_deref() == Some(&key)
                })
                .map(|t| t.id);
            content = content.child(
                button(
                    "show-job",
                    self.t("查看进行中的任务", "View active task"),
                    Kind::Selected,
                    p,
                )
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.go(Page::Tasks, w, cx);
                    if let Some(id) = job {
                        this.transfers.focus_task(id);
                    }
                })),
            );
        } else {
            let main = [Op::Install, Op::Update, Op::Download, Op::Uninstall];
            if main.into_iter().any(|op| r.can(op)) {
                content = content.child(
                    row().gap(px(7.)).flex_wrap().children(
                        main.into_iter()
                            .filter(|&op| r.can(op))
                            .map(|op| self.package_action(r, op, p, cx)),
                    ),
                );
            }
        }
        if r.manager.installed_only() && !self.demo {
            content = content.child(
                button(
                    "windows-app-settings",
                    self.t("在 Windows 设置中查看", "Open Windows Settings"),
                    Kind::Quiet,
                    p,
                )
                .child(icon("external-link", 14., p.secondary))
                .on_click(|_, _, cx| cx.open_url("ms-settings:appsfeatures")),
            );
        }
        if compact && !r.description.is_empty() {
            content = content.child(description());
        }
        if let Some(command) = r.primary_command() {
            content = content.child(
                row()
                    .gap(px(6.))
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .bg(p.inset)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(text_px(12.))
                            .line_height(text_px(18.))
                            .text_color(p.secondary)
                            .font_family(if cfg!(windows) { "Consolas" } else { "Menlo" })
                            .child(Label::new(command.clone()).selectable(true)),
                    )
                    .child(
                        labelled(
                            tool("copy-command", "copy", p).size(px(24.)),
                            self.t("复制命令", "Copy command"),
                        )
                        .control_id("copy-command")
                        .on_click(
                            cx.listener(move |this, _, _, cx| this.copy(command.clone(), cx)),
                        ),
                    ),
            );
        }
        let id = r.display_id().to_owned();
        let pair = |label: &'static str, value: String| {
            row()
                .w_full()
                .min_h(px(24.))
                .gap(px(7.))
                .child(caption(label, p).min_w(text_px(if zh { 72. } else { 81. })))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .line_height(text_px(19.))
                        .child(Label::new(value).selectable(true)),
                )
        };
        let mut properties = col()
            .border_t_1()
            .border_color(p.divider)
            .pt(px(11.))
            .gap(px(5.))
            .child(
                pair(self.t("标识符", "Package ID"), id.clone()).child(
                    labelled(
                        tool("copy-id", "copy", p).size(px(24.)),
                        self.t("复制标识符", "Copy ID"),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(id.clone(), cx))),
                ),
            )
            .child(pair(self.t("来源", "Source"), r.source_label()))
            .when_some(r.program.as_ref(), |mut s, app| {
                if app.broken {
                    let name = r.name.clone();
                    s = s.child(
                        button(
                            "scan-broken",
                            self.t("检查失效卸载项", "Check broken entry"),
                            Kind::Normal,
                            p,
                        )
                        .control_id("scan-broken")
                        .child(icon("scan-search", 15., p.secondary))
                        .on_click(
                            cx.listener(move |this, _, w, cx| this.scan_registered(&name, w, cx)),
                        ),
                    );
                }
                if !app.publisher.is_empty() {
                    s = s.child(pair(self.t("发布者", "Publisher"), app.publisher.clone()));
                }
                s
            })
            .when_some(r.installed_on, |s, date| {
                s.child(pair(self.t("安装日期", "Installed on"), date.to_string()))
            })
            .when_some(r.installed.clone(), |s, v| {
                s.child(pair(self.t("当前版本", "Installed"), v))
            })
            .when_some(r.latest.clone(), |s, v| {
                s.child(pair(self.t("最新版本", "Latest"), v))
            })
            .when_some(r.pin.clone(), |s, v| {
                s.child(pair(self.t("锁定规则", "Pin"), v))
            })
            .when(!r.arch.is_empty(), |s| {
                s.child(pair(
                    self.t("架构", "Architecture"),
                    catalog::arch_label(&r.arch).to_owned(),
                ))
            })
            .when_some(r.license.clone(), |s, v| {
                s.child(pair(self.t("许可证", "License"), v))
            })
            .when(r.size > 0, |s| {
                let label = if r.manager.uses_catalog() {
                    self.t("缓存", "Cache")
                } else {
                    self.t("估算大小", "Est. size")
                };
                s.child(pair(label, catalog::bytes(r.size)))
            })
            .when(r.updated > 0, |s| {
                s.child(pair(self.t("更新日期", "Modified"), date(r.updated)))
            })
            .when(r.local, |s| {
                s.child(pair(
                    self.t("安装类型", "Origin"),
                    self.t("本地或外部来源", "Local or external").into(),
                ))
            })
            .when(!r.depends.is_empty(), |s| {
                s.child(pair(self.t("依赖", "Depends on"), r.depends.join(", ")))
            });
        if !r.installations.is_empty() {
            for item in &r.installations {
                let text = format!(
                    "{}   {}\n{}",
                    item.version,
                    item.arch.as_deref().unwrap_or(""),
                    item.location
                        .as_ref()
                        .map(|p| p.display().to_string())
                        .unwrap_or_default()
                );
                properties = properties.child(
                    div()
                        .p(px(9.))
                        .bg(p.inset)
                        .rounded(px(6.))
                        .child(Label::new(text).selectable(true)),
                );
            }
        }
        content = content.child(properties);
        if let Some(location) = &r.location {
            content = content.child(self.path_info(
                "location",
                self.t("安装位置", "Location"),
                location,
                p,
                cx,
            ));
        }
        let info = if r.manager.uses_catalog() {
            self.t("查看清单", "Manifest")
        } else {
            self.t("软件包信息", "Details")
        };
        let mut links = row().gap(px(6.)).flex_wrap().child(
            button("details", info, Kind::Normal, p)
                .control_id("details")
                .px(px(9.))
                .child(icon("file-text", 14., p.secondary))
                .on_click({
                    let k = key.clone();
                    cx.listener(move |this, _, _, cx| this.package_details(&k, cx))
                }),
        );
        if r.homepage.is_some() {
            let k = key.clone();
            links = links.child(
                button("site", self.t("项目主页", "Website"), Kind::Normal, p)
                    .px(px(9.))
                    .child(icon("external-link", 14., p.secondary))
                    .on_click(cx.listener(move |this, _, _, cx| this.package_home(&k, cx))),
            );
        }
        if r.location.is_some() && !self.demo {
            links = links.child(
                button("folder", self.t("打开目录", "Open folder"), Kind::Normal, p)
                    .px(px(9.))
                    .child(icon("folder-open", 14., p.secondary))
                    .on_click(cx.listener(move |this, _, _, cx| this.package_folder(&key, cx))),
            );
        }
        content = content.child(links);
        if !busy {
            let ops = [Op::Hold, Op::Unhold, Op::Reset, Op::Cleanup];
            if ops.iter().any(|&op| r.can(op)) {
                content = content.child(
                    row()
                        .gap(px(7.))
                        .flex_wrap()
                        .pt(px(12.))
                        .border_t_1()
                        .border_color(p.divider)
                        .children(
                            ops.into_iter()
                                .filter(|&op| r.can(op))
                                .map(|op| self.package_action(r, op, p, cx)),
                        ),
                );
            }
            if !r.previous.is_empty() && r.can(Op::Reset) {
                let mut choices = col().gap(px(4.)).child(caption(
                    self.t("切换到已安装的旧版本", "Switch to an installed version"),
                    p,
                ));
                for (i, version) in r.previous.iter().enumerate() {
                    let version = version.clone();
                    let key = r.key.clone();
                    choices = choices.child(
                        button(("switch", i), version.clone(), Kind::Quiet, p)
                            .justify_between()
                            .h(p.scale.control(28.))
                            .child(icon("rotate-ccw-clock", 14., p.secondary))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(r) = this.library.index.find(&key)
                                    && r.previous.contains(&version)
                                    && let Some(mut req) = r.request(Op::Reset)
                                {
                                    req.action = Action::Reset {
                                        id: r.id.clone(),
                                        version: Some(version.clone()),
                                    };
                                    this.submit(vec![req], cx)
                                }
                            })),
                    );
                }
                content = content.child(choices)
            }
        }
        if !r.notes.is_empty() {
            content = content.child(
                col()
                    .gap(px(7.))
                    .child(caption(self.t("安装说明", "Notes"), p))
                    .child(
                        div()
                            .p(px(9.))
                            .rounded(px(6.))
                            .bg(p.inset)
                            .child(Label::new(r.notes.join("\n")).selectable(true)),
                    ),
            );
        }
        col()
            .flex_none()
            .w(px(width))
            .h_full()
            .bg(p.canvas)
            .border_l_1()
            .border_color(p.border)
            .child(heading)
            .child(
                div().relative().flex_1().min_h_0().child(
                    content
                        .size_full()
                        .overflow_y_scrollbar()
                        .id(format!("inspector-{}", r.key)),
                ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Group, Index, Settings, View, Workspace};
    use scoop_engine::{
        ManagerId::{Bun, Npm, Pnpm},
        Record,
    };

    #[test]
    fn checked_offers_keep_their_independent_global_targets() {
        let (_, mut inventories) = crate::demo::Demo::default().load();
        inventories.retain(|id, _| matches!(id, Npm | Bun | Pnpm));
        let mut offers = inventories.clone();
        for list in inventories.values_mut() {
            list.packages.clear();
        }
        for list in offers.values_mut() {
            list.packages = ["alpha", "beta"]
                .map(|id| Record {
                    id: id.into(),
                    name: id.into(),
                    version: "1.2.3".into(),
                    ..Record::default()
                })
                .into();
        }
        let mut w = Workspace::new(None);
        w.index = Index::build(None, &Settings::default(), &inventories, &offers);
        w.switch(View::Catalog);
        w.list("");
        let alpha = w.shown_index("npm:preview-npm:alpha").unwrap();
        w.select(alpha, false, false);
        w.toggle(alpha);
        assert!(!w.select_target("bun:preview-bun:beta"));
        assert!(w.select_target("bun:preview-bun:alpha"));
        w.list("");
        assert_eq!(w.checked, [w.focused_index().unwrap()]);
        let beta = w.shown_index("npm:preview-npm:beta").unwrap();
        w.select(beta, false, false);
        assert!(w.select_target("pnpm:preview-pnpm:beta"));
        w.list("");
        w.toggle(w.focused_index().unwrap());
        w.list("");
        let commands = w
            .checked
            .iter()
            .filter_map(|&ix| w.index.rows[ix].primary_command())
            .collect::<Vec<_>>();
        assert_eq!(
            commands,
            [
                "bun add --global alpha@1.2.3",
                "pnpm add --global beta@1.2.3"
            ]
        );
        w.filters.group = Group::Manager;
        w.list("");
        assert!(w.select_target("npm:preview-npm:beta"));
        w.list("");
        assert_eq!(w.checked.len(), 2);
        assert!(w.marks.contains("pnpm:preview-pnpm:beta"));
        w.index.block(Bun);
        assert_eq!(
            w.index
                .find("bun:preview-bun:alpha")
                .unwrap()
                .primary_command(),
            None
        );
    }
}
