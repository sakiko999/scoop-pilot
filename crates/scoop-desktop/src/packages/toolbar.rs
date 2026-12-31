use super::{menu::Popup, *};
use scoop_engine::Inventory;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ToolCheck {
    Unchecked,
    Checked,
}

fn tool_check(list: &Inventory) -> Option<ToolCheck> {
    list.instance.as_ref()?;
    let mut state = None;
    for package in list.packages.iter().filter(|r| !r.local && !r.multiple) {
        if !package.version_checked {
            return Some(ToolCheck::Unchecked);
        }
        state = Some(ToolCheck::Checked);
    }
    state
}

impl View {
    pub(super) fn label(self, zh: bool) -> &'static str {
        let (cn, en) = match self {
            Self::Installed => ("已安装", "Installed"),
            Self::Catalog => ("全部软件包", "All packages"),
            Self::Updates => ("可更新", "Updates"),
        };
        if zh { cn } else { en }
    }
}
impl Filters {
    pub(super) fn extra(&self) -> bool {
        self.source.is_some()
            || self.status.is_some()
            || self.global.is_some()
            || !self.arch.is_empty()
    }
}
impl Pilot {
    pub(super) fn package_toolbar(&self, width: f32, cx: &mut Context<Self>) -> Div {
        let p = self.palette(cx);
        let f = &self.library.filters;
        let scope = f.view;
        let tight = width < 850.;
        let narrow = width < 615.;
        let minimal = width < 425.;
        let mid = width < 1030.;
        let count = self.library.listing.visible.len();
        let num = self.library.updates.len();
        let jump = if scope == View::Updates {
            View::Installed
        } else {
            View::Updates
        };
        let label = if scope == View::Updates {
            self.t("返回已安装", "Back to installed")
        } else {
            self.t("可更新", "Show updates")
        };
        let show_tools = |id, glyph, on, description: &'static str| {
            labelled(
                button(id, "", if on { Kind::Selected } else { Kind::Quiet }, p)
                    .size(px(31.))
                    .px_0()
                    .aria_selected(on)
                    .child(icon(glyph, 17., if on { p.link } else { p.secondary })),
                description,
            )
            .control_id(id)
        };
        let select = |popup: Popup| {
            cx.listener(move |this, e: &ClickEvent, w, cx| {
                this.show_menu(popup.clone(), e.position(), w, cx)
            })
        };
        let manager = f
            .manager
            .map_or(self.t("全部管理器", "All managers"), ManagerId::name);
        let filter_active = f.manager.is_some() || f.extra() || f.starred || !self.query.is_empty();
        let update_label = if self.refreshing
            || self.pending.iter().any(|&id| self.in_scope(id))
            || self.scope_warning().is_some()
        {
            self.t("更新就绪项", "Update ready")
        } else if filter_active {
            self.t("更新筛选结果", "Update filtered")
        } else {
            self.t("全部更新", "Update all")
        };
        let mut bar = toolbar(p)
            .px(px(if tight { 9. } else { 16. }))
            .gap(px(if mid { 3. } else { 6. }))
            .child(
                labelled(
                    button("scope", "", Kind::Quiet, p)
                        .px(px(6.))
                        .h(p.scale.extent(36., 26.))
                        .gap(px(7.))
                        .child(
                            title(scope.label(self.zh()))
                                .text_color(p.text)
                                .text_size(text_px(if tight { 17. } else { 19. })),
                        )
                        .when(!minimal, |s| {
                            s.child(caption(count.to_string(), p).text_size(text_px(14.)))
                        })
                        .child(icon("chevron-down", 15., p.secondary)),
                    self.t("软件包范围", "Package scope"),
                )
                .control_id("scope")
                .on_click(select(Popup::Scope)),
            )
            .child(
                labelled(
                    button(
                        "manager",
                        if narrow { "" } else { manager },
                        if f.manager.is_some() {
                            Kind::Selected
                        } else {
                            Kind::Normal
                        },
                        p,
                    )
                    .px(px(if tight { 7. } else { 10. }))
                    .when(narrow, |s| s.h(px(34.)))
                    .ml(px(if mid { 2. } else { 6. }))
                    .when(narrow, |s| s.child(icon("boxes", 17., p.secondary)))
                    .when(!minimal, |s| {
                        s.child(icon("chevron-down", 13., p.secondary))
                    }),
                    if narrow {
                        manager
                    } else {
                        self.t("包管理器", "Package manager")
                    },
                )
                .control_id("manager")
                .on_click(select(Popup::Manager)),
            )
            .child(
                labelled(
                    button("jump", "", Kind::Normal, p)
                        .px(px(if tight { 8. } else { 10. }))
                        .when(tight, |s| s.h(px(34.)))
                        .child(icon(
                            if jump == View::Updates {
                                "circle-arrow-up"
                            } else {
                                "arrow-left"
                            },
                            15.,
                            p.secondary,
                        ))
                        .when(!tight, |s| {
                            s.child(if jump == View::Installed {
                                self.t("返回已安装", "Installed")
                            } else {
                                self.t("可更新", "Updates")
                            })
                        }),
                    label,
                )
                .control_id("jump")
                .on_click(cx.listener(move |this, _, w, cx| {
                    this.change_view(jump, cx);
                    w.focus(&this.focus, cx)
                })),
            );
        if !mid && f.extra() {
            let name = f
                .source
                .as_ref()
                .map(|v| v.1.clone())
                .unwrap_or_else(|| self.t("清除筛选", "Clear filters").into());
            bar = bar.child(
                button("reset-filter", "", Kind::Quiet, p)
                    .max_w(px(155.))
                    .text_color(p.link)
                    .child(div().truncate().child(name))
                    .child(icon("x", 13., p.link))
                    .on_click(cx.listener(|this, _, _, cx| this.clear_filters(cx))),
            );
        }
        bar = bar.child(spacer());
        if self.library.focused.is_some() && !tight {
            bar = bar.child(
                show_tools(
                    "inspector",
                    "panel-right",
                    self.settings.inspector,
                    self.t("详细信息面板", "Details panel"),
                )
                .on_click(
                    cx.listener(|this, _, _, cx| this.set_inspector(!this.settings.inspector, cx)),
                ),
            );
        }
        bar = bar
            .child(
                show_tools("group", "layers", false, self.t("分组方式", "Group by"))
                    .on_click(select(Popup::Group)),
            )
            .child(
                show_tools(
                    "stars",
                    "star",
                    f.starred,
                    self.t("仅收藏", "Favorites only"),
                )
                .on_click(cx.listener(|this, _, w, cx| {
                    this.library.filters.starred = !this.library.filters.starred;
                    this.relist(true, cx);
                    w.focus(&this.focus, cx)
                })),
            )
            .child(
                show_tools(
                    "filters",
                    "list-filter",
                    f.extra(),
                    self.t("筛选", "Filters"),
                )
                .on_click(select(Popup::Filters)),
            )
            .child(
                show_tools(
                    "refresh",
                    "refresh-cw",
                    self.refreshing || self.loading,
                    self.t("刷新  ·  F5", "Refresh  ·  F5"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            )
            .child(
                show_tools(
                    "more",
                    "ellipsis",
                    false,
                    self.t("更多选项", "More options"),
                )
                .on_click(select(Popup::More)),
            );
        if num > 0 {
            bar = bar.child(
                labelled(
                    button("update-all", "", Kind::Primary, p)
                        .ml(px(if tight { 0. } else { 5. }))
                        .px(px(if tight { 9. } else { 12. }))
                        .when(minimal, |s| s.size(px(36.)).px_0())
                        .when(!tight || minimal, |s| {
                            s.child(icon("circle-arrow-up", 15., p.on_accent))
                        })
                        .when(!minimal, |s| {
                            s.child(format!(
                                "{} ({num})",
                                if tight {
                                    self.t("更新", "Update")
                                } else {
                                    update_label
                                }
                            ))
                        }),
                    format!("{update_label} ({num})"),
                )
                .control_id("update-all")
                .on_click(cx.listener(|this, _, _, cx| this.batch_op(Op::Update, true, cx))),
            );
        } else if self.can_check_tools() && scope != View::Catalog {
            bar = bar.child(
                labelled(
                    button(
                        "check-tools",
                        if narrow {
                            ""
                        } else {
                            self.t("检查更新", "Check updates")
                        },
                        Kind::Normal,
                        p,
                    )
                    .when(narrow, |s| s.child(icon("circle-arrow-up", 17., p.link))),
                    self.check_hint(),
                )
                .control_id("check-tools")
                .on_click(cx.listener(|this, _, _, cx| this.check_updates(cx))),
            );
        } else if scope == View::Catalog
            && !self.query.trim().is_empty()
            && !catalog::search_text(&self.query).is_empty()
            && self.online.term.is_empty()
        {
            bar = bar.child(
                labelled(
                    button(
                        "find-online",
                        if narrow {
                            ""
                        } else {
                            self.t("在线搜索", "Search online")
                        },
                        Kind::Primary,
                        p,
                    )
                    .when(narrow, |s| s.child(icon("search", 17., p.on_accent))),
                    self.t("在线搜索", "Search online"),
                )
                .on_click(cx.listener(|this, _, w, cx| {
                    this.search_online(cx);
                    w.focus(&this.focus, cx)
                })),
            );
        }
        bar
    }
    fn tool_status(&self, id: ManagerId) -> Option<ToolCheck> {
        if !id.requires_instance() || !self.in_scope(id) {
            return None;
        }
        tool_check(self.inventories.get(&id)?)
    }
    pub(crate) fn can_check_manager(&self, id: ManagerId) -> bool {
        self.ready(id) && self.tool_status(id).is_some()
    }
    pub(super) fn can_check_tools(&self) -> bool {
        ManagerId::ALL
            .into_iter()
            .any(|id| self.can_check_manager(id))
    }
    fn unchecked_tools(&self) -> bool {
        ManagerId::ALL
            .into_iter()
            .any(|id| self.tool_status(id) == Some(ToolCheck::Unchecked))
    }
    pub(super) fn check_hint(&self) -> &'static str {
        self.t(
            "检查全局工具更新会将包名发送到对应的软件源。",
            "Checking global tools sends package names to their registries.",
        )
    }
    fn scope_warning(&self) -> Option<&'static str> {
        if self.startup_error.is_some()
            || self
                .errors
                .keys()
                .chain(self.online.errors.keys())
                .any(|&id| self.in_scope(id))
        {
            return Some(self.t(
                "部分管理器读取失败，结果不完整",
                "Some managers failed to load. Results are incomplete.",
            ));
        }
        if self
            .catalog
            .as_ref()
            .is_some_and(|c| !c.warnings.is_empty())
            && ManagerId::ALL
                .into_iter()
                .any(|id| id.uses_catalog() && self.in_scope(id))
        {
            return Some(self.t(
                "本地清单扫描有警告",
                "The local catalog scan reported warnings.",
            ));
        }
        let mut limited = false;
        let mut skipped = false;
        for (&manager, list) in self.inventories.iter().chain(&self.online.results) {
            if !self.in_scope(manager) {
                continue;
            }
            if list.warning.is_some() {
                return Some(self.t(
                    "部分软件包信息未能获取",
                    "Some package information is unavailable.",
                ));
            }
            limited |= list.limited;
            skipped |= list.ignored > 0;
        }
        if limited {
            Some(self.t(
                "未显示全部结果，请缩小搜索范围。",
                "Some results were omitted. Narrow your search.",
            ))
        } else if skipped {
            Some(self.t(
                "已跳过不完整的软件包记录",
                "Incomplete package records were skipped.",
            ))
        } else {
            None
        }
    }
    pub(super) fn feedback(&self, short: bool, cx: &mut Context<Self>) -> Option<Div> {
        let p = self.palette(cx);
        let f = &self.library.filters;
        let warning = self.scope_warning();
        let failures = warning.is_some();
        let searching = self.online.pending.iter().any(|&id| self.in_scope(id));
        let pending = if searching {
            &self.online.pending
        } else {
            &self.pending
        };
        let mut names = pending
            .iter()
            .copied()
            .filter(|&id| self.in_scope(id))
            .map(ManagerId::name)
            .collect::<Vec<_>>();
        let tools = f.view == View::Updates && self.can_check_tools();
        let unchecked = tools && self.unchecked_tools();
        let offers = f.view == View::Catalog && !self.online.term.is_empty();
        let skipped = if f.view == View::Updates {
            self.library
                .listing
                .visible
                .len()
                .saturating_sub(self.library.updates.len())
        } else {
            0
        };
        let separate_hint = !short && unchecked && (failures || !names.is_empty() || skipped > 0);
        let message = if let Some(warning) = warning {
            warning.to_owned()
        } else if !names.is_empty() {
            names.sort();
            format!(
                "{}  {}",
                if searching {
                    self.t("正在搜索", "Searching")
                } else {
                    self.t("正在读取", "Reading")
                },
                names.join(", ")
            )
        } else if skipped > 0 {
            if self.zh() {
                format!("已跳过 {skipped} 项锁定、受限或正在处理的软件包")
            } else {
                format!("{skipped} held, unavailable or busy packages skipped")
            }
        } else if unchecked {
            self.check_hint().to_owned()
        } else if tools {
            self.t(
                "已检查全局工具的可用更新",
                "Global tools have been checked for updates.",
            )
            .to_owned()
        } else if offers {
            let count = self.online.results.len();
            if count == 0 {
                return None;
            }
            if self.zh() {
                format!("已搜索 {count} 个在线来源和本地清单")
            } else {
                format!("Searched {count} online sources and local manifests")
            }
        } else {
            return None;
        };
        let brief = if short && !failures && !searching && skipped > 0 {
            if self.zh() {
                format!("已跳过 {skipped} 项")
            } else {
                format!("{skipped} skipped")
            }
        } else {
            message.clone()
        };
        let color = if failures { p.warning } else { p.secondary };
        Some(
            row()
                .min_h(px(36.))
                .px(px(17.))
                .bg(if failures {
                    p.warning.opacity(0.06)
                } else {
                    p.inset
                })
                .flex_none()
                .gap(px(8.))
                .border_b_1()
                .border_color(p.divider)
                .child(icon(
                    if failures {
                        "triangle-alert"
                    } else if offers {
                        "globe"
                    } else {
                        "info"
                    },
                    15.,
                    color,
                ))
                .child(
                    col()
                        .flex_1()
                        .min_w_0()
                        .py(px(6.))
                        .child(labelled(
                            caption(brief, p).id("summary").text_color(color),
                            message,
                        ))
                        .when(separate_hint, |s| {
                            s.child(caption(self.check_hint(), p).text_color(p.secondary))
                        }),
                )
                .when(failures, |s| {
                    s.child(
                        button("show-errors", self.t("查看详情", "Details"), Kind::Quiet, p)
                            .h(p.scale.control(26.))
                            .text_color(p.link)
                            .on_click(cx.listener(|this, _, _, cx| this.show_issues(cx))),
                    )
                })
                .when(tools && !self.library.updates.is_empty(), |s| {
                    s.child(
                        labelled(
                            button(
                                "check-tools",
                                if short {
                                    self.t("检查工具", "Check CLI")
                                } else {
                                    self.t("检查工具更新", "Check CLI updates")
                                },
                                Kind::Quiet,
                                p,
                            ),
                            self.check_hint(),
                        )
                        .h(p.scale.control(26.))
                        .text_color(p.link)
                        .control_id("check-tools")
                        .on_click(cx.listener(|this, _, _, cx| this.check_updates(cx))),
                    )
                }),
        )
    }
    pub(super) fn batch_toolbar(&self, width: f32, cx: &mut Context<Self>) -> Option<Div> {
        let lib = &self.library;
        let n = lib.checked.len();
        if n == 0 {
            return None;
        }
        let p = self.palette(cx);
        let mut bar = row()
            .flex_none()
            .min_h(p.scale.control(46.))
            .py(px(6.))
            .flex_wrap()
            .gap(px(6.))
            .px(px(16.))
            .bg(p.selected)
            .border_b_1()
            .border_color(p.border)
            .child(
                div()
                    .text_color(p.link)
                    .text_size(text_px(13.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(if self.zh() {
                        format!("已选 {n} 项")
                    } else {
                        format!("{n} selected")
                    }),
            )
            .child(spacer());
        for op in [
            Op::Install,
            Op::Update,
            Op::Download,
            Op::Hold,
            Op::Unhold,
            Op::Cleanup,
            Op::Uninstall,
        ] {
            let count = lib
                .checked
                .iter()
                .filter(|&&i| {
                    let r = &lib.index.rows[i];
                    !lib.active.contains(&r.key) && r.can(op)
                })
                .count();
            if count == 0
                || matches!(op, Op::Hold | Op::Unhold | Op::Cleanup) && width < 1110.
                || width < 860. && op == Op::Download
                || width < 520.
                    && op == Op::Uninstall
                    && lib.checked.iter().any(|&i| {
                        lib.index.rows[i].can(Op::Update) || lib.index.rows[i].can(Op::Install)
                    })
            {
                continue;
            }
            let style = match op {
                Op::Install | Op::Update => Kind::Primary,
                Op::Uninstall => Kind::Danger,
                _ => Kind::Normal,
            };
            bar = bar.child(
                button(
                    ("batch", op as usize),
                    format!("{} {count}", op.label(self.zh())),
                    style,
                    p,
                )
                .control_id(format!("batch-{op:?}"))
                .h(p.scale.control(28.))
                .px(px(9.))
                .on_click(cx.listener(move |this, _, _, cx| this.batch_op(op, false, cx))),
            );
        }
        Some(
            bar.when(width < 1110., |s| {
                s.child(
                    labelled(
                        tool("batch-more", "ellipsis", p),
                        self.t("批量操作", "Batch actions"),
                    )
                    .on_click(cx.listener(|this, e: &ClickEvent, w, cx| {
                        this.show_menu(Popup::Batch, e.position(), w, cx)
                    })),
                )
            })
            .child(
                labelled(
                    tool("clear-selection", "x", p),
                    self.t("取消多选", "Clear selection"),
                )
                .control_id("clear-selection")
                .on_click(cx.listener(|this, _, w, cx| {
                    this.library.marks.clear();
                    this.library.update_selection();
                    w.focus(&this.focus, cx);
                    cx.notify()
                })),
            ),
        )
    }
    pub(super) fn package_empty(&self, p: Palette, cx: &mut Context<Self>) -> Div {
        let f = &self.library.filters;
        let filtered =
            f.starred || f.extra() || f.manager.is_some() || !self.query.trim().is_empty();
        let offline = !ManagerId::ALL.into_iter().any(|id| self.active_manager(id));
        let loading = self.loading
            || self
                .pending
                .iter()
                .chain(&self.online.pending)
                .any(|&id| self.in_scope(id))
            || self.refreshing;
        let discover = !self.query.is_empty()
            && self.online.term.is_empty()
            && !catalog::search_text(&self.query).is_empty();
        let text = if loading {
            self.t("正在读取软件包…", "Loading packages…")
        } else if offline {
            self.t("未检测到可用的包管理器", "No active package manager")
        } else if self.scope_warning().is_some() {
            self.t("部分结果不可用", "Some results are unavailable")
        } else if f.view == View::Updates && self.unchecked_tools() {
            self.t("尚未检查全局工具", "Global tools have not been checked")
        } else if filtered {
            self.t("没有符合条件的软件包", "No matching packages")
        } else if f.view == View::Updates {
            self.t("当前清单没有可用更新", "No available updates in this list")
        } else {
            self.t("还没有软件包", "No packages yet")
        };
        let mut actions = row().flex_wrap().justify_center().gap(px(9.));
        if !loading {
            if offline {
                actions =
                    actions
                        .child(
                            button(
                                "empty-settings",
                                self.t("管理包管理器", "Manage package managers"),
                                Kind::Primary,
                                p,
                            )
                            .on_click(cx.listener(|this, _, w, cx| {
                                this.settings_at("package-managers", w, cx)
                            })),
                        )
                        .child(
                            button("retry-load", self.t("重新检测", "Retry"), Kind::Normal, p)
                                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
                        );
            } else {
                if discover {
                    actions = actions.child(
                        button(
                            "search-all",
                            self.t("搜索全部软件包", "Search all packages"),
                            Kind::Primary,
                            p,
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.search_online(cx))),
                    );
                } else if f.view == View::Installed {
                    actions = actions.child(
                        button(
                            "discover",
                            self.t("浏览软件包", "Browse packages"),
                            Kind::Primary,
                            p,
                        )
                        .on_click(cx.listener(|this, _, w, cx| this.browse(w, cx))),
                    );
                }
                if filtered {
                    actions = actions.child(
                        button(
                            "reset",
                            self.t("清除搜索和筛选", "Clear search and filters"),
                            Kind::Normal,
                            p,
                        )
                        .control_id("reset-empty")
                        .on_click(cx.listener(|this, _, w, cx| {
                            this.clear_filters(cx);
                            this.set_query("", w, cx)
                        })),
                    );
                } else if f.view == View::Updates {
                    actions = actions.child(
                        button(
                            "installed",
                            self.t("返回已安装", "Back to installed"),
                            Kind::Normal,
                            p,
                        )
                        .on_click(
                            cx.listener(|this, _, _, cx| this.change_view(View::Installed, cx)),
                        ),
                    );
                }
            }
        }
        col()
            .items_center()
            .justify_center()
            .px(px(14.))
            .py(px(10.))
            .text_center()
            .gap(px(15.))
            .child(icon(
                if loading {
                    "loader"
                } else if offline {
                    "plug"
                } else if filtered {
                    "search-x"
                } else {
                    "package-check"
                },
                32.,
                p.muted,
            ))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(text_px(16.))
                    .child(text),
            )
            .child(actions)
    }
}

#[cfg(test)]
mod tests {
    use super::{ManagerId, ToolCheck, tool_check};
    use scoop_engine::Record;

    #[test]
    fn only_registry_packages_with_an_instance_are_checked() {
        let (_, mut inventories) = crate::demo::Demo::default().load();
        let list = inventories.get_mut(&ManagerId::Npm).unwrap();
        list.packages = vec![
            Record {
                local: true,
                ..Record::default()
            },
            Record {
                multiple: true,
                ..Record::default()
            },
        ];
        assert_eq!(tool_check(list), None);
        list.packages.push(Record {
            version_checked: true,
            ..Record::default()
        });
        assert_eq!(tool_check(list), Some(ToolCheck::Checked));
        list.packages.push(Record::default());
        assert_eq!(tool_check(list), Some(ToolCheck::Unchecked));
        list.instance = None;
        assert_eq!(tool_check(list), None);
    }
}
