use super::*;
use crate::catalog::{Source, natural, sources};
use gpui::Focusable as _;
use model::BucketError;
use scoop_engine::{Bucket, Request};

#[derive(Default)]
pub(super) struct SourceState {
    pub adding: bool,
    details_open: bool,
    selected: Option<(ManagerId, String)>,
    collapsed: HashSet<ManagerId>,
    shown: Option<(ManagerId, String)>,
    scroll: UniformListScrollHandle,
}

impl SourceState {
    fn selected<'a>(&mut self, list: &'a [Source]) -> Option<&'a Source> {
        let mut visible = list.iter().filter(|s| !self.collapsed.contains(&s.manager));
        let selection = visible
            .clone()
            .find(|s| {
                self.selected
                    .as_ref()
                    .is_some_and(|(manager, name)| s.manager == *manager && s.name == *name)
            })
            .or_else(|| visible.next());
        let shown = selection.map(|source| (source.manager, source.name.clone()));
        if self.shown != shown {
            self.shown = shown;
            self.scroll = UniformListScrollHandle::default();
        }
        selection
    }
}

fn source_command_available(manager: ManagerId, catalog: &Catalog) -> bool {
    manager != ManagerId::Scoop || catalog.environment.powershell.is_some()
}

impl Pilot {
    // An index read can fail precisely because the source needs a sync.
    // Source commands require the executable, not a successful inventory.
    pub(crate) fn can_manage_source(&self, manager: ManagerId) -> bool {
        self.active_manager(manager)
            && !self.refreshing
            && !self.manager_busy(manager)
            && self
                .catalog
                .as_ref()
                .is_some_and(|catalog| source_command_available(manager, catalog))
    }

    pub(crate) fn source_sync(&self, manager: ManagerId) -> Option<Request> {
        if !self.can_manage_source(manager) {
            return None;
        }
        sync_request(manager, &self.settings)
    }

    pub(crate) fn sources_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if self.preferences.sources.adding {
            return self.add_bucket_page(window, cx);
        }
        self.discover_indexes(false, cx);
        let p = self.palette(cx);
        let layout = self.layout(window);
        let capacity = layout.capacity();
        let show_date = capacity >= 920.;
        let narrow = capacity < 620.;
        let panel_width = if narrow {
            layout.content
        } else {
            p.scale.scaled(if capacity > 960. { 330. } else { 256. })
        };
        let can_add = self.can_manage_source(ManagerId::Scoop);
        let sync: Vec<_> = ManagerId::ALL
            .into_iter()
            .filter_map(|m| self.source_sync(m))
            .collect();
        let query = self.query.trim().to_lowercase();
        let mut list = sources(self.catalog.as_deref(), &self.settings, &self.inventories);
        for source in &mut list {
            if source.manager == managers::INDEX_OWNER
                && !self.settings.manager_sources.contains_key(&source.manager)
                && let Some(default) = self.preferences.index.default_source()
            {
                source.url = Some(default.url.clone());
            }
        }
        if !query.is_empty() {
            list.retain(|source| {
                [
                    source.manager.name(),
                    &source.name,
                    source.url.as_deref().unwrap_or_default(),
                ]
                .into_iter()
                .any(|v| v.to_lowercase().contains(&query))
            });
        }
        let selected = self.preferences.sources.selected(&list);
        let state = &self.preferences.sources;
        let bar = toolbar(p)
            .child(title(self.t("软件源", "Sources")))
            .child(caption(list.len().to_string(), p))
            .when(capacity > 820., |row| {
                let count: usize = list.iter().filter_map(|s| s.count).sum();
                row.child(caption(
                    format!("· {count} {}", self.t("个本地清单", "local manifests")),
                    p,
                ))
            })
            .child(spacer())
            .child(
                optional_button(
                    "sync-sources",
                    if capacity < 330. {
                        self.t("同步", "Sync")
                    } else {
                        self.t("同步软件源", "Sync sources")
                    },
                    Kind::Normal,
                    !sync.is_empty(),
                    p,
                )
                .aria_label(self.t("同步软件源", "Sync sources"))
                .control_id("sync-sources")
                .when(!sync.is_empty(), |b| {
                    b.on_click(cx.listener(move |this, _, _, cx| this.submit(sync.clone(), cx)))
                }),
            )
            .child(
                optional_button(
                    "add-bucket",
                    self.t("添加软件源", "Add bucket"),
                    Kind::Primary,
                    can_add,
                    p,
                )
                .control_id("add-bucket")
                .when(can_add, |b| {
                    b.on_click(cx.listener(|this, _, _, cx| {
                        this.preferences.fields.remove(&Field::BucketName);
                        this.preferences.fields.remove(&Field::BucketUrl);
                        this.preferences.sources.adding = true;
                        cx.notify()
                    }))
                }),
            );
        if list.is_empty() {
            let empty = if query.is_empty() {
                self.t("尚未添加软件源", "No sources yet")
            } else {
                self.t("没有匹配的软件源", "No matching sources")
            };
            return col()
                .size_full()
                .child(bar)
                .child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(px(12.))
                        .child(hint(empty, p))
                        .child(
                            button(
                                "manage-sources",
                                self.t("管理包管理器", "Manage package managers"),
                                Kind::Normal,
                                p,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.go(Page::Settings, window, cx);
                                    this.preferences.section("package-managers");
                                },
                            )),
                        ),
                )
                .into_any_element();
        }
        let head = row()
            .h(p.scale.extent(36., 19.))
            .flex_none()
            .px(px(17.))
            .bg(p.inset)
            .border_b_1()
            .border_color(p.divider)
            .child(caption(self.t("名称", "Name"), p).flex_1())
            .child(
                caption(self.t("清单", "Manifests"), p)
                    .w(text_px(86.))
                    .text_right(),
            )
            .child(
                caption(self.t("已安装", "Installed"), p)
                    .w(text_px(82.))
                    .text_right(),
            )
            .when(show_date, |row| {
                row.child(
                    caption(self.t("最后变更", "Last change"), p)
                        .w(text_px(110.))
                        .text_right(),
                )
            });
        let mut rows = col().w_full();
        for manager in ManagerId::ALL {
            let entries: Vec<_> = list.iter().filter(|s| s.manager == manager).collect();
            if entries.is_empty() {
                continue;
            }
            let closed = state.collapsed.contains(&manager);
            rows = rows.child(
                row()
                    .id(format!("source-group-{}", manager.id()))
                    .role(gpui::Role::Button)
                    .tab_index(0)
                    .aria_label(manager.name())
                    .aria_expanded(!closed)
                    .control_id(format!("source-group-{}", manager.id()))
                    .h(p.scale.control(34.))
                    .flex_none()
                    .gap(px(9.))
                    .px(px(15.))
                    .cursor_pointer()
                    .bg(p.inset)
                    .hover(move |s| s.bg(p.hover))
                    .focus_visible(move |s| s.bg(p.selected))
                    .child(icon(
                        if closed {
                            "chevron-right"
                        } else {
                            "chevron-down"
                        },
                        14.,
                        p.muted,
                    ))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(text_px(13.))
                            .child(manager.name()),
                    )
                    .child(caption(entries.len().to_string(), p))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let groups = &mut this.preferences.sources.collapsed;
                        if !groups.remove(&manager) {
                            groups.insert(manager);
                        }
                        cx.notify();
                    })),
            );
            if !closed {
                rows = rows.children(entries.into_iter().map(|source| {
                    self.source_line(
                        source,
                        selected.is_some_and(|s| std::ptr::eq(s, source)),
                        show_date,
                        cx,
                    )
                }));
            }
        }
        let left = col().flex_1().min_w_0().h_full().child(head).child(
            div()
                .min_h_0()
                .flex_1()
                .child(rows.h_full().overflow_y_scrollbar().id("source-list")),
        );
        let show_panel = selected.is_some() && (!narrow || state.details_open);
        let body = row()
            .flex_1()
            .min_h_0()
            .w_full()
            .when(!narrow || !show_panel, |s| s.child(left))
            .when_some(selected.filter(|_| show_panel), |s, item| {
                s.child(self.source_details(item, panel_width, narrow, cx))
            });
        col().size_full().child(bar).child(body).into_any_element()
    }

    fn source_line(
        &self,
        source: &Source,
        selected: bool,
        show_date: bool,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette(cx);
        let manager = source.manager;
        let name = source.name.clone();
        let subtitle = source
            .url
            .clone()
            .or_else(|| source.path.as_ref().map(|path| path.display().to_string()))
            .unwrap_or_else(|| self.t("管理器默认设置", "Manager default").into());
        row()
            .id(format!("src-{}-{name}", manager.id()))
            .role(gpui::Role::Button)
            .tab_index(0)
            .aria_label(name.clone())
            .control_id(format!("source-{}-{name}", manager.id()))
            .w_full()
            .min_w_0()
            .flex_none()
            .h(p.scale.extent(61., 39.))
            .px(px(17.))
            .text_size(text_px(13.))
            .cursor_pointer()
            .border_b_1()
            .border_color(p.divider)
            .when(selected, |s| s.bg(p.selected))
            .when(!selected, |s| s.hover(move |s| s.bg(p.hover)))
            .focus_visible(move |s| s.bg(p.selected))
            .child(icon(
                "database",
                18.,
                if selected { p.link } else { p.secondary },
            ))
            .child(
                col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(3.))
                    .ml(px(12.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::MEDIUM)
                            .child(name.clone()),
                    )
                    .child(caption(subtitle, p)),
            )
            .child(
                div().w(text_px(86.)).text_right().child(
                    source
                        .count
                        .map(|count| count.to_string())
                        .unwrap_or_else(|| self.t("在线", "Online").into()),
                ),
            )
            .child(
                div()
                    .w(text_px(82.))
                    .text_right()
                    .child(source.installed.to_string()),
            )
            .when(show_date, |row| {
                row.child(
                    div()
                        .w(text_px(110.))
                        .text_right()
                        .child(date(source.updated)),
                )
            })
            .on_click(
                cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                    this.preferences.sources.selected = Some((manager, name.clone()));
                    this.preferences.sources.details_open = true;
                    if event.click_count() == 2 {
                        this.browse_source(manager, name.clone(), window, cx);
                    }
                    cx.notify()
                }),
            )
    }

    fn source_details(&self, source: &Source, width: f32, narrow: bool, cx: &Context<Self>) -> Div {
        let p = self.palette(cx);
        let manager = source.manager;
        let name = source.name.clone();
        let mut head = row()
            .gap(px(7.))
            .when(narrow, |s| {
                s.child(
                    labelled(
                        tool("close-source", "arrow-left", p),
                        self.t("返回软件源", "Back to sources"),
                    )
                    .control_id("close-source")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preferences.sources.details_open = false;
                        cx.notify();
                    })),
                )
            })
            .child(icon("database", 20., p.link))
            .child(heading(name.clone()).truncate().flex_1().min_w_0())
            .when(!name.eq_ignore_ascii_case(manager.id()), |head| {
                head.child(caption(manager.name(), p).flex_none())
            });
        if source.path.is_some() && self.can_manage_source(manager) {
            let action = Action::RemoveBucket { name: name.clone() }.on(manager);
            head = head.child(
                labelled(
                    tool("remove-source", "trash", p),
                    self.t("移除软件源", "Remove bucket"),
                )
                .control_id("remove-bucket")
                .on_click(cx.listener(move |this, _, _, cx| this.submit(vec![action.clone()], cx))),
            );
        }
        let mut actions = row().gap(px(6.)).flex_wrap().child(
            button(
                "browse-source",
                self.t("浏览软件包", "Browse packages"),
                Kind::Primary,
                p,
            )
            .control_id("browse-source")
            .on_click(cx.listener(move |this, _, window, cx| {
                this.browse_source(manager, name.clone(), window, cx)
            })),
        );
        if let Some(sync) = self.source_sync(manager) {
            let label = if self.zh() {
                format!("同步 {} 软件源", manager.name())
            } else {
                format!("Sync {} sources", manager.name())
            };
            actions = actions.child(
                labelled(tool("sync-current", "refresh-cw", p), label)
                    .control_id("sync-current")
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.submit(vec![sync.clone()], cx)),
                    ),
            );
        }
        if !self.demo
            && let Some(path) = source.path.clone()
        {
            actions = actions.child(
                labelled(
                    tool("open-source", "folder-open", p),
                    self.t("打开目录", "Open folder"),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.open_folder(path.clone(), cx))),
            );
        }
        let mut details = col().gap(px(10.)).p(px(16.)).child(head).child(actions);
        let properties = [
            ("src-url", self.t("软件源", "Source"), source.url.clone()),
            (
                "src-path",
                self.t("本地目录", "Local folder"),
                source.path.as_ref().map(|path| path.display().to_string()),
            ),
        ];
        for (id, label, value) in properties {
            if let Some(value) = value {
                details = details.child(
                    col()
                        .gap(px(4.))
                        .child(hint(label, p))
                        .child(row().w_full().child(self.copy_property(id, value, cx))),
                );
            }
        }
        if manager == managers::INDEX_OWNER {
            details = details.child(
                button(
                    "source-picker",
                    self.t("管理索引源", "Manage index"),
                    Kind::Normal,
                    p,
                )
                .on_click(cx.listener(|this, _, window, cx| {
                    this.go(Page::Settings, window, cx);
                    this.preferences.section("index-sources");
                })),
            );
        }
        if source.installed > 0 {
            // Look up every manager in the same index as the package list. Keep only
            // row positions here and build elements for the visible range.
            let rows = &self.library.index.rows;
            let mut packages: Vec<_> = rows
                .iter()
                .enumerate()
                .filter(|(_, r)| {
                    r.manager == manager && r.installed.is_some() && r.source == source.name
                })
                .map(|(i, _)| i)
                .collect();
            packages.sort_unstable_by(|&a, &b| natural(&rows[a].name, &rows[b].name));
            let count = packages.len();
            let list = uniform_list(
                "source-installed",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|i| {
                            let package = this.library.index.rows.get(packages[i])?;
                            let id = package.id.clone();
                            let name = package.name.clone();
                            Some(
                                row()
                                    .id(("installed-entry", i))
                                    .role(gpui::Role::Button)
                                    .tab_index(0)
                                    .aria_label(name.clone())
                                    .h(p.scale.control(34.))
                                    .px(px(6.))
                                    .cursor_pointer()
                                    .rounded(px(5.))
                                    .hover(move |s| s.bg(p.hover))
                                    .focus_visible(move |s| s.bg(p.selected))
                                    .gap(px(8.))
                                    .child(package_icon(&id, &name, 16.))
                                    .child(div().truncate().text_size(text_px(13.)).child(name))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.open_package(manager, id.clone(), window, cx)
                                    })),
                            )
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .size_full()
            .track_scroll(&self.preferences.sources.scroll);
            details = details
                .child(
                    hint(
                        format!(
                            "{} · {count}",
                            self.t("来自此源的已安装软件", "Installed from this source")
                        ),
                        p,
                    )
                    .mt(px(6.)),
                )
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h(text_px(116.))
                        .child(list)
                        .vertical_scrollbar(&self.preferences.sources.scroll),
                );
        }
        div()
            .h_full()
            .w(px(width))
            .flex_none()
            .border_l_1()
            .border_color(p.border)
            .child(
                details
                    .size_full()
                    .overflow_y_scrollbar()
                    .id(format!("source-{}", source.name)),
            )
    }

    fn buckets(&self) -> &[Bucket] {
        self.catalog
            .as_ref()
            .map_or(&[], |catalog| &catalog.buckets)
    }

    fn bucket_request(&self, cx: &App) -> Result<Action, BucketError> {
        model::add_bucket(
            &self.preferences.text(Field::BucketName, cx),
            &self.preferences.text(Field::BucketUrl, cx),
            self.buckets(),
        )
    }

    pub(super) fn finish_bucket(&mut self, cx: &mut Context<Self>) {
        if !self.preferences.sources.adding || !self.can_manage_source(ManagerId::Scoop) {
            return;
        }
        let Ok(action) = self.bucket_request(cx) else {
            return;
        };
        self.preferences.sources.adding = false;
        self.submit(vec![action.on(ManagerId::Scoop)], cx)
    }

    fn add_bucket_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let name_label = self.t("名称", "Name");
        let url_label = self.t(
            "Git 仓库地址（官方已知软件源可留空）",
            "Git URL (optional for known buckets)",
        );
        let opening = !self.preferences.fields.contains_key(&Field::BucketName);
        let name_input = self.pref_input(Field::BucketName, name_label, "extras", window, cx);
        if opening && let Some((name, _)) = self.preferences.fields.get(&Field::BucketName) {
            window.focus(&name.focus_handle(cx), cx);
        }
        let url_input = self.pref_input(
            Field::BucketUrl,
            url_label,
            "https://github.com/owner/bucket.git",
            window,
            cx,
        );
        let name = self.preferences.text(Field::BucketName, cx);
        let validation = self.bucket_request(cx);
        let valid = validation.is_ok() && self.can_manage_source(ManagerId::Scoop);
        let suggestions = [
            "main",
            "extras",
            "versions",
            "java",
            "games",
            "nerd-fonts",
            "nonportable",
        ]
        .into_iter()
        .filter(|s| {
            !self
                .buckets()
                .iter()
                .any(|b| b.name.eq_ignore_ascii_case(s))
        });
        let mut body = col()
            .gap(px(14.))
            .p(px(18.))
            .child(
                row()
                    .gap(px(5.))
                    .flex_wrap()
                    .children(suggestions.map(|choice| {
                        button(
                            format!("bucket-{choice}"),
                            choice,
                            if name == choice {
                                Kind::Selected
                            } else {
                                Kind::Normal
                            },
                            p,
                        )
                        .control_id(format!("bucket-{choice}"))
                        .on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.preferences.replace(
                                    Field::BucketName,
                                    choice.into(),
                                    window,
                                    cx,
                                );
                                this.preferences.replace(
                                    Field::BucketUrl,
                                    String::new(),
                                    window,
                                    cx,
                                );
                                cx.notify();
                            },
                        ))
                    })),
            )
            .child(name_label)
            .child(name_input)
            .child(url_label)
            .child(url_input);
        let error = match validation {
            Err(BucketError::Name) if !name.is_empty() => {
                Some(self.t("请输入有效的软件源名称", "Enter a valid bucket name"))
            }
            Err(BucketError::Exists) => {
                Some(self.t("该软件源已存在", "This bucket already exists"))
            }
            Err(BucketError::Url) => Some(self.t(
                "请输入不带凭据和查询参数的 HTTPS 地址",
                "Enter an HTTPS repository URL without credentials or query parameters",
            )),
            _ => None,
        };
        if let Some(error) = error {
            body = body.child(hint(error, p).text_color(p.danger));
        }
        let actions = row()
            .gap(px(8.))
            .justify_end()
            .child(
                button("cancel-bucket", self.t("取消", "Cancel"), Kind::Normal, p)
                    .control_id("cancel-bucket")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preferences.sources.adding = false;
                        cx.notify();
                    })),
            )
            .child(
                optional_button(
                    "continue-bucket",
                    self.t("下一步", "Continue"),
                    Kind::Primary,
                    valid,
                    p,
                )
                .control_id("continue-bucket")
                .when(valid, |b| {
                    b.on_click(cx.listener(|this, _, _, cx| this.finish_bucket(cx)))
                }),
            );
        let content = settings_body(
            col().child(group(p).child(body.child(actions))),
            "bucket-edit",
        );
        col()
            .size_full()
            .id("add-bucket-form")
            .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    this.preferences.sources.adding = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(toolbar(p).child(title(self.t("添加 Scoop 软件源", "Add Scoop bucket"))))
            .child(div().min_h_0().flex_1().child(content))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Demo;

    #[test]
    fn only_scoop_source_writes_require_powershell() {
        let (mut catalog, _) = Demo::default().load();
        assert!(source_command_available(ManagerId::Scoop, &catalog));
        catalog.environment.powershell = None;
        assert!(!source_command_available(ManagerId::Scoop, &catalog));
        assert!(source_command_available(ManagerId::Winget, &catalog));
    }

    #[test]
    fn pick_source_by_manager_and_name_and_skip_collapsed_groups() {
        let (catalog, inventories) = Demo::default().load();
        let mut list = sources(Some(&catalog), &Settings::default(), &inventories);
        let mut state = SourceState::default();
        let first = state.selected(&list).unwrap();
        assert_eq!(first.manager, ManagerId::Scoop);
        let name = first.name.clone();
        let other = ManagerId::Npm;
        list.iter_mut().find(|s| s.manager == other).unwrap().name = name.clone();
        state.selected = Some((other, name));
        assert_eq!(state.selected(&list).unwrap().manager, other);
        state.collapsed.insert(other);
        assert_eq!(state.selected(&list).unwrap().manager, ManagerId::Scoop);
        state.collapsed.extend(ManagerId::ALL);
        assert!(state.selected(&list).is_none());
        state.collapsed.clear();
        assert_eq!(state.selected(&list).unwrap().manager, other);
        assert!(state.selected(&[]).is_none());
    }
}
