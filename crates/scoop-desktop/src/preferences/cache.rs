use super::*;
use gpui_component::checkbox::Checkbox;
use model::{By, CacheView};
use scoop_engine::CacheFile;
use std::{path::PathBuf, sync::Weak};

/// The catalog can contain tens of thousands of manifests. Compute the
/// obsolete set once per snapshot and render just the visible cache rows.
#[derive(Default)]
pub(super) struct CacheState {
    snapshot: Weak<Catalog>,
    directory: PathBuf,
    obsolete: HashSet<usize>,
    // Keep the exact metadata accepted by the engine. Indices and filenames
    // alone can refer to different downloads after a refresh.
    selected: HashSet<CacheFile>,
    view: CacheView,
    visible: Rc<[usize]>,
    total: u64,
    scroll: UniformListScrollHandle,
    dirty: bool,
}

impl CacheState {
    fn set_filter(&mut self, old: bool) {
        if self.view.old != old {
            self.view.old = old;
            self.dirty = true;
        }
    }

    fn update(&mut self, catalog: &Arc<Catalog>, query: &str) {
        let snapshot = Arc::downgrade(catalog);
        let changed = !self.snapshot.ptr_eq(&snapshot);
        if changed {
            self.snapshot = snapshot;
            if self.directory != catalog.environment.cache {
                self.selected.clear();
                self.directory.clone_from(&catalog.environment.cache);
            }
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
            self.view.query = query.to_owned();
            self.dirty = true;
        }
        if self.dirty {
            self.visible = self.view.indices(&catalog.cache, &self.obsolete).into();
            self.total = self.visible.iter().map(|&i| catalog.cache[i].size).sum();
            if !self.selected.is_empty() {
                let shown: HashSet<_> = self.visible.iter().map(|&i| &catalog.cache[i]).collect();
                self.selected.retain(|file| shown.contains(file));
            }
            if !self.visible.is_empty() {
                self.scroll.scroll_to_item_strict(0, ScrollStrategy::Top);
            }
            self.dirty = false;
        }
    }

    fn toggle(&mut self, file: &CacheFile) {
        if !self.selected.remove(file) {
            self.selected.insert(file.clone());
        }
    }

    fn toggle_all(&mut self) {
        if self.selected.len() == self.visible.len() {
            self.selected.clear();
        } else if let Some(catalog) = self.snapshot.upgrade() {
            self.selected = self
                .visible
                .iter()
                .map(|&i| catalog.cache[i].clone())
                .collect();
        }
    }

    fn targets(&self, catalog: &Arc<Catalog>) -> Vec<CacheFile> {
        if self.selected.is_empty() || !self.snapshot.ptr_eq(&Arc::downgrade(catalog)) {
            return Vec::new();
        }
        self.visible
            .iter()
            .map(|&i| &catalog.cache[i])
            .filter(|file| self.selected.contains(*file))
            .cloned()
            .collect()
    }
}

impl Pilot {
    pub(crate) fn cache_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let manager = ManagerId::Scoop;
        let capacity = self.layout(window).capacity();
        let columns = CacheColumns::new(capacity);
        let bar = toolbar(p).when(capacity >= 410., |bar| {
            bar.child(title(self.t("缓存", "Cache")).mr(px(8.)))
        });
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
        let show_count = capacity >= 760.;
        let query = !cache.view.query.trim().is_empty();
        let size = cache.visible.len();
        let count = cache.selected.len();
        let selected_bytes = cache.selected.iter().map(|file| file.size).sum();
        let select_label = if capacity < 455. {
            self.t("全选", "Select all")
        } else if query {
            self.t("全选搜索结果", "Select matches")
        } else if old {
            self.t("全选旧版本", "Select old files")
        } else {
            self.t("全选文件", "Select all")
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
                .control_id("cache-all")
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
                .control_id("cache-old")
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
            .when((count == 0 && capacity >= 570.) || show_count, |r| {
                r.child(caption(
                    format!(
                        "{size} {} · {}",
                        self.t("个文件", "files"),
                        bytes(cache.total)
                    ),
                    p,
                ))
            })
            .when(count > 0 && capacity >= 575., |r| {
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
            .child(if count == 0 {
                optional_button("cache-select-all", select_label, Kind::Normal, size > 0, p)
                    .control_id("cache-select-all")
                    .when(size > 0, |b| {
                        b.on_click(cx.listener(|this, _, _, cx| {
                            this.preferences.cache.toggle_all();
                            cx.notify();
                        }))
                    })
            } else {
                button(
                    "delete-cache",
                    if capacity < 575. {
                        format!("{} ({count})", self.t("删除", "Delete"))
                    } else {
                        self.t("删除所选", "Delete selected").to_owned()
                    },
                    Kind::Danger,
                    p,
                )
                .control_id("delete-cache")
                .on_click(cx.listener(move |this, _, _, cx| {
                    let Some(snapshot) = this.catalog.as_ref() else {
                        return;
                    };
                    let files = this.preferences.cache.targets(snapshot);
                    if !files.is_empty() {
                        this.submit(vec![Action::ClearCache { files }.on(manager)], cx);
                    }
                }))
            });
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
            .h(p.scale.control(36.))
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
                        this.preferences.cache.toggle_all();
                        cx.notify();
                    })),
            );
        let mut headings = row().flex_1().min_w_0().gap(px(14.));
        for (by, name) in [
            (By::App, self.t("软件包", "Package")),
            (By::Version, self.t("版本", "Version")),
            (By::File, self.t("缓存文件", "Cached file")),
            (By::Modified, self.t("修改时间", "Modified")),
            (By::Size, self.t("大小", "Size")),
        ] {
            if !columns.show(by) {
                continue;
            }
            let sorted = cache.view.by == by;
            let cell = columns
                .cell(by)
                .id(format!("cache-sort-{by:?}"))
                .role(gpui::Role::Button)
                .tab_index(0)
                .aria_label(name)
                .h_full()
                .cursor_pointer()
                .gap(px(4.))
                .text_size(text_px(12.))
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
            headings = headings.child(cell);
        }
        head = head.child(headings).child(div().w(px(30.)).flex_none());
        let indices = cache.visible.clone();
        let list = uniform_list(
            "cache-list",
            size,
            cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                range
                    .map(|index| {
                        let i = indices[index];
                        this.cache_entry(i, &catalog.cache[i], columns, cx)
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
        columns: CacheColumns,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        let selected = self.preferences.cache.selected.contains(file);
        let one = Rc::new(file.clone());
        let choice = one.clone();
        let checkbox = Checkbox::new(("file", index))
            .checked(selected)
            .accessibility_label(format!("{} {}", self.t("选择", "Select"), file.file))
            .on_change(cx.listener(move |this, _, _, cx| {
                this.preferences.cache.toggle(&choice);
                cx.notify();
            }));
        let choice = one.clone();
        let content = row()
            .flex_1()
            .min_w_0()
            .h_full()
            .gap(px(14.))
            .id(("cache-file", index))
            .control_id(format!("cache-file-{}", file.file))
            .cursor_pointer()
            .text_size(text_px(13.))
            .child(
                columns
                    .cell(By::App)
                    .gap(px(8.))
                    .child(package_icon(&file.app, &file.app, 18.))
                    .child(
                        col()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(file.app.clone()),
                            )
                            .when(columns.stacked, |s| {
                                s.child(caption(file.version.clone(), p))
                            }),
                    ),
            )
            .when(columns.show(By::Version), |r| {
                r.child(
                    columns
                        .cell(By::Version)
                        .child(div().truncate().child(file.version.clone())),
                )
            })
            .when(columns.show(By::File), |r| {
                r.child(
                    columns
                        .cell(By::File)
                        .child(div().truncate().child(file.file.clone())),
                )
            })
            .when(columns.show(By::Modified), |r| {
                r.child(
                    columns
                        .cell(By::Modified)
                        .text_color(p.secondary)
                        .child(date(file.modified)),
                )
            })
            .child(
                columns
                    .cell(By::Size)
                    .child(div().truncate().child(bytes(file.size))),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.preferences.cache.toggle(&choice);
                cx.notify();
            }));
        let delete = labelled(
            tool(("cache-delete", index), "trash", p),
            format!("{} {}", self.t("删除", "Delete"), file.file),
        )
        .control_id(format!("cache-delete-{}", file.file))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.submit(
                vec![
                    Action::ClearCache {
                        files: vec![(*one).clone()],
                    }
                    .on(ManagerId::Scoop),
                ],
                cx,
            )
        }));
        row()
            .w_full()
            .h(if columns.stacked {
                p.scale.extent(55., 40.)
            } else {
                p.scale
                    .control(if self.settings.compact { 33. } else { 42. })
            })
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

#[derive(Clone, Copy)]
struct CacheColumns {
    stacked: bool,
    file: bool,
    date: bool,
}

impl CacheColumns {
    fn new(capacity: f32) -> Self {
        Self {
            stacked: capacity < 415.,
            file: capacity >= 615.,
            date: capacity >= 840.,
        }
    }
    fn show(self, by: By) -> bool {
        match by {
            By::Version => !self.stacked,
            By::File => self.file,
            By::Modified => self.date,
            _ => true,
        }
    }
    fn cell(self, column: By) -> Div {
        let row = row().min_w_0().overflow_hidden();
        match column {
            By::App if !self.file => row.flex_1(),
            By::App => row.w(text_px(164.)).flex_none(),
            By::Version => row.w(text_px(109.)).flex_none(),
            By::File => row.flex_1(),
            By::Modified => row.w(text_px(100.)).flex_none(),
            By::Size => row.w(text_px(84.)).flex_none().justify_end(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::demo::Demo;

    #[test]
    fn cleanup_requires_an_explicit_visible_selection() {
        let catalog = Arc::new(Demo::default().load().0);
        let mut state = CacheState::default();
        state.update(&catalog, "");
        assert!(state.targets(&catalog).is_empty());
        state.toggle_all();
        assert_eq!(state.targets(&catalog).len(), catalog.cache.len());
        state.toggle_all();
        assert!(state.targets(&catalog).is_empty());
        state.update(&catalog, "vscode");
        assert!(state.targets(&catalog).is_empty());
        state.toggle_all();
        let matches = state.targets(&catalog);
        assert!(!matches.is_empty());
        assert!(matches.iter().all(|f| f.app == "vscode"));
        state.set_filter(true);
        state.update(&catalog, "vscode");
        let old = state.targets(&catalog);
        assert!(!old.is_empty() && old.len() < matches.len());
        state.set_filter(false);
        state.update(&catalog, "");
        assert_eq!(state.targets(&catalog), old);
        state.update(&catalog, "git");
        assert!(state.targets(&catalog).is_empty());
        assert!(!state.visible.is_empty());
    }

    #[test]
    fn sorting_filtering_and_rescanning_only_keep_unchanged_files_in_the_same_directory() {
        let catalog = Arc::new(Demo::default().load().0);
        let mut state = CacheState::default();
        state.update(&catalog, "");
        let first = &catalog.cache[0];
        state.toggle(first);
        state.set_filter(false);
        state.view.sort(By::App);
        state.dirty = true;
        state.update(&catalog, &first.app);
        assert_eq!(state.targets(&catalog), std::slice::from_ref(first));
        let mut changed = (*catalog).clone();
        changed.cache.swap(0, 1);
        let reordered = Arc::new(changed.clone());
        assert!(state.targets(&reordered).is_empty());
        state.update(&reordered, "");
        assert_eq!(state.targets(&reordered), std::slice::from_ref(first));
        changed.cache[1].modified += 1;
        let replaced = Arc::new(changed.clone());
        state.update(&replaced, "");
        assert!(state.targets(&replaced).is_empty());
        state.toggle_all();
        changed.environment.cache.push("other");
        let moved = Arc::new(changed);
        state.update(&moved, "");
        assert!(state.targets(&moved).is_empty());
    }

    #[test]
    fn cache_versions_sort_by_numeric_components() {
        let mut catalog = Demo::default().load().0;
        catalog.cache.truncate(2);
        catalog.cache[0].version = "1.10".into();
        catalog.cache[1].version = "1.2".into();
        let mut view = CacheView::default();
        view.sort(By::Version);
        assert_eq!(view.indices(&catalog.cache, &HashSet::new()), [1, 0]);
        view.sort(By::Version);
        assert_eq!(view.indices(&catalog.cache, &HashSet::new()), [0, 1]);
    }
}
