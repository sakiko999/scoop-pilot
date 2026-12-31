use super::*;
use gpui_component::checkbox::Checkbox;
use model::{By, CacheView};
use scoop_engine::CacheFile;
use std::sync::Weak;

/// The catalog can contain tens of thousands of manifests. Compute the
/// obsolete set once per snapshot and render just the visible cache rows.
#[derive(Default)]
pub(super) struct CacheState {
    snapshot: Weak<Catalog>,
    obsolete: HashSet<usize>,
    selected: HashSet<usize>,
    view: CacheView,
    visible: Rc<[usize]>,
    total: u64,
    scroll: UniformListScrollHandle,
    dirty: bool,
}

impl CacheState {
    fn set_filter(&mut self, old: bool) {
        self.selected.clear();
        self.view.old = old;
        self.dirty = true;
    }

    fn update(&mut self, catalog: &Arc<Catalog>, query: &str) {
        let snapshot = Arc::downgrade(catalog);
        let changed = !self.snapshot.ptr_eq(&snapshot);
        if changed {
            self.snapshot = snapshot;
            self.obsolete = model::obsolete_files(
                &catalog.cache,
                catalog.packages.iter().map(|p| {
                    (
                        p.name.as_str(),
                        p.installed.as_ref().map(|i| i.version.as_str()),
                        p.latest.as_deref(),
                    )
                }),
            );
        }
        if changed || query != self.view.query {
            self.selected.clear();
            self.view.query = query.to_owned();
            self.dirty = true;
        }
        if self.dirty {
            self.visible = self.view.indices(&catalog.cache, &self.obsolete).into();
            self.total = self.visible.iter().map(|&i| catalog.cache[i].size).sum();
            if !self.visible.is_empty() {
                self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
            }
            self.dirty = false;
        }
    }

    fn toggle(&mut self, index: usize) {
        if !self.selected.remove(&index) {
            self.selected.insert(index);
        }
    }

    fn targets(&self, catalog: &Arc<Catalog>) -> Vec<CacheFile> {
        if !self.snapshot.ptr_eq(&Arc::downgrade(catalog)) {
            return Vec::new();
        }
        self.visible
            .iter()
            .filter(|i| self.selected.is_empty() || self.selected.contains(i))
            .map(|&i| catalog.cache[i].clone())
            .collect()
    }
}

impl Pilot {
    pub(crate) fn cache_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let manager = ManagerId::Scoop;
        let bar = toolbar(p).child(title(self.t("缓存", "Cache")).mr(px(8.)));
        let Some(catalog) = self
            .catalog
            .clone()
            .filter(|c| enabled(manager, &self.settings) && c.environment.tool(manager).is_some())
        else {
            return col()
                .size_full()
                .child(bar)
                .child(
                    col()
                        .flex_1()
                        .items_center()
                        .justify_center()
                        .gap(px(12.))
                        .child(hint(self.t("未连接缓存源", "No cache source"), p))
                        .child(
                            button(
                                "cache-settings",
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
        };
        self.preferences.cache.update(&catalog, &self.query);
        let cache = &self.preferences.cache;
        let old = cache.view.old;
        let show_date = window.viewport_size().width >= px(920.);
        let show_count = window.viewport_size().width >= px(840.);
        let query = !cache.view.query.trim().is_empty();
        let size = cache.visible.len();
        let count = cache.selected.len();
        let selected_bytes = cache.selected.iter().map(|&i| catalog.cache[i].size).sum();
        let label = if count > 0 {
            self.t("删除所选", "Delete selected")
        } else if query {
            self.t("删除搜索结果", "Delete matches")
        } else if old {
            self.t("清理旧缓存", "Clear old files")
        } else {
            self.t("清空缓存", "Clear cache")
        };
        let path = catalog.environment.cache.clone();
        let bar = bar
            .child(
                button(
                    "cache-all",
                    self.t("全部", "All"),
                    if old { Kind::Quiet } else { Kind::Selected },
                    p,
                )
                .accessibility_id("cache-all")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preferences.cache.set_filter(false);
                    cx.notify();
                })),
            )
            .child(
                button(
                    "cache-old",
                    format!(
                        "{} ({})",
                        self.t("旧版本", "Old versions"),
                        cache.obsolete.len()
                    ),
                    if old { Kind::Selected } else { Kind::Quiet },
                    p,
                )
                .accessibility_id("cache-old")
                .on_click(cx.listener(|this, _, _, cx| {
                    this.preferences.cache.set_filter(true);
                    cx.notify();
                })),
            )
            .when(!self.demo, |r| {
                r.child(
                    labelled(
                        tool("cache-folder", "folder-open", p),
                        self.t("打开缓存目录", "Open cache folder"),
                    )
                    .on_click(
                        cx.listener(move |this, _, _, cx| this.open_folder(path.clone(), cx)),
                    ),
                )
            })
            .child(spacer())
            .when(count == 0 || show_count, |r| {
                r.child(caption(
                    format!(
                        "{size} {} · {}",
                        self.t("个文件", "files"),
                        bytes(cache.total)
                    ),
                    p,
                ))
            })
            .when(count > 0, |r| {
                r.child(
                    hint(
                        format!(
                            "{} {count} · {}",
                            self.t("已选", "Selected"),
                            bytes(selected_bytes)
                        ),
                        p,
                    )
                    .text_color(p.link),
                )
            })
            .child(
                optional_button("delete-cache", label, Kind::Danger, size > 0, p)
                    .accessibility_id("delete-cache")
                    .when(size > 0, |b| {
                        b.on_click(cx.listener(move |this, _, _, cx| {
                            let Some(snapshot) = this.catalog.as_ref() else {
                                return;
                            };
                            let files = this.preferences.cache.targets(snapshot);
                            if !files.is_empty() {
                                this.submit(vec![Action::ClearCache { files }.on(manager)], cx);
                            }
                        }))
                    }),
            );
        if size == 0 {
            let empty = if query {
                self.t("没有匹配的文件", "No matches")
            } else if old {
                self.t("没有可清理的旧缓存", "No old downloads")
            } else {
                self.t("缓存为空", "Cache is empty")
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
                        .child(icon("hard-drive", 24., p.muted))
                        .child(hint(empty, p)),
                )
                .into_any_element();
        }
        let mut head = row()
            .h(px(36.))
            .flex_none()
            .bg(p.inset)
            .px(px(14.))
            .gap(px(10.))
            .border_b_1()
            .border_color(p.border)
            .child(
                Checkbox::new("all-files")
                    .checked(count == size)
                    .accessibility_label(self.t("全选文件", "Select all files"))
                    .indeterminate(count > 0 && count < size)
                    .on_change(cx.listener(|this, _, _, cx| {
                        let cache = &mut this.preferences.cache;
                        if cache.selected.len() == cache.visible.len() {
                            cache.selected.clear();
                        } else {
                            cache.selected = cache.visible.iter().copied().collect();
                        }
                        cx.notify();
                    })),
            );
        let mut columns = row().flex_1().min_w_0().gap(px(14.));
        for (by, name) in [
            (By::App, self.t("软件包", "Package")),
            (By::Version, self.t("版本", "Version")),
            (By::File, self.t("缓存文件", "Cached file")),
            (By::Modified, self.t("修改时间", "Modified")),
            (By::Size, self.t("大小", "Size")),
        ] {
            if by == By::Modified && !show_date {
                continue;
            }
            let sorted = cache.view.by == by;
            let cell = cache_column(by)
                .id(format!("cache-sort-{by:?}"))
                .role(gpui::Role::Button)
                .tab_index(0)
                .aria_label(name)
                .h_full()
                .cursor_pointer()
                .gap(px(4.))
                .text_size(px(12.))
                .text_color(if sorted { p.text } else { p.secondary })
                .hover(move |s| s.text_color(p.link))
                .focus_visible(move |s| s.bg(p.selected))
                .child(name)
                .when(sorted, |cell| {
                    cell.child(icon(
                        if cache.view.descending {
                            "arrow-down"
                        } else {
                            "arrow-up"
                        },
                        13.,
                        p.secondary,
                    ))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    let model = &mut this.preferences.cache;
                    model.view.sort(by);
                    model.dirty = true;
                    cx.notify();
                }));
            columns = columns.child(cell);
        }
        head = head.child(columns).child(div().w(px(30.)).flex_none());
        let indices = cache.visible.clone();
        let list = uniform_list(
            "cache-list",
            size,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let i = indices[index];
                        this.cache_entry(i, &catalog.cache[i], show_date, cx)
                    })
                    .collect::<Vec<_>>()
            }),
        )
        .size_full()
        .track_scroll(&cache.scroll);
        col()
            .size_full()
            .child(bar)
            .child(head)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(list)
                    .vertical_scrollbar(&cache.scroll),
            )
            .into_any_element()
    }

    fn cache_entry(
        &self,
        index: usize,
        file: &CacheFile,
        show_date: bool,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        let selected = self.preferences.cache.selected.contains(&index);
        let one = file.clone();
        let checkbox = Checkbox::new(("file", index))
            .checked(selected)
            .accessibility_label(format!("{} {}", self.t("选择", "Select"), file.file))
            .on_change(cx.listener(move |this, _, _, cx| {
                this.preferences.cache.toggle(index);
                cx.notify();
            }));
        let content = row()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(14.))
            .id(("cache-file", index))
            .cursor_pointer()
            .text_size(px(13.))
            .child(
                cache_column(By::App)
                    .gap(px(8.))
                    .child(package_icon(&file.app, &file.app, 18.))
                    .child(
                        div()
                            .truncate()
                            .flex_1()
                            .min_w_0()
                            .font_weight(FontWeight::MEDIUM)
                            .child(file.app.clone()),
                    ),
            )
            .child(cache_column(By::Version).child(div().truncate().child(file.version.clone())))
            .child(cache_column(By::File).child(div().truncate().child(file.file.clone())))
            .when(show_date, |r| {
                r.child(
                    cache_column(By::Modified)
                        .text_color(p.secondary)
                        .child(date(file.modified)),
                )
            })
            .child(cache_column(By::Size).child(bytes(file.size)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.preferences.cache.toggle(index);
                cx.notify();
            }));
        let delete = labelled(
            tool(("cache-delete", index), "trash", p),
            format!("{} {}", self.t("删除", "Delete"), file.file),
        )
        .accessibility_id(format!("cache-delete-{}", file.file))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.submit(
                vec![
                    Action::ClearCache {
                        files: vec![one.clone()],
                    }
                    .on(ManagerId::Scoop),
                ],
                cx,
            )
        }));
        row()
            .w_full()
            .h(px(if self.settings.compact { 33. } else { 42. }))
            .flex_none()
            .gap(px(10.))
            .px(px(14.))
            .border_b_1()
            .border_color(p.divider)
            .when(selected, |row| row.bg(p.selected))
            .when(!selected, |row| row.hover(move |s| s.bg(p.hover)))
            .child(checkbox)
            .child(labelled(content, file.file.clone()))
            .child(delete)
    }
}

fn cache_column(column: By) -> Div {
    let row = row().min_w_0().overflow_hidden();
    match column {
        By::App => row.w(px(164.)).flex_none(),
        By::Version => row.w(px(109.)).flex_none(),
        By::File => row.flex_1(),
        By::Modified => row.w(px(100.)).flex_none(),
        By::Size => row.w(px(84.)).flex_none().justify_end(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Demo;

    #[test]
    fn cleanup_scope_tracks_selection_filters_and_catalog() {
        let catalog = Arc::new(Demo::default().load().0);
        let mut state = CacheState::default();
        state.update(&catalog, "");
        assert_eq!(state.targets(&catalog).len(), catalog.cache.len());
        let first = state.visible[0];
        state.toggle(first);
        state.view.sort(By::App);
        state.dirty = true;
        state.update(&catalog, "");
        assert_eq!(state.targets(&catalog), [catalog.cache[first].clone()]);
        state.update(&catalog, "vscode");
        assert!(state.selected.is_empty());
        let matches = state.targets(&catalog);
        assert!(!matches.is_empty());
        assert!(matches.iter().all(|f| f.app == "vscode"));
        state.set_filter(true);
        state.update(&catalog, "vscode");
        let old = state.targets(&catalog);
        assert!(!old.is_empty() && old.len() < matches.len());
        let replacement = Arc::new((*catalog).clone());
        assert!(state.targets(&replacement).is_empty());
        state.update(&replacement, "no known file");
        assert!(state.targets(&replacement).is_empty());
    }
}
