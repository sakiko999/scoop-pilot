use super::*;
use std::{
    path::{Path, PathBuf},
    time::Instant,
};

pub(super) const INDEX_OWNER: ManagerId = ManagerId::Winget;

#[derive(Default)]
pub(super) enum Probe<K> {
    #[default]
    Idle,
    Checking(Rc<()>),
    Result(K, Result<Option<u64>, String>),
}

impl<K> Probe<K> {
    pub fn checking(&self) -> bool {
        matches!(self, Self::Checking(_))
    }

    pub fn start(&mut self) -> Rc<()> {
        let token = Rc::new(());
        *self = Self::Checking(token.clone());
        token
    }

    // The same URL can be edited, then reentered and tested again. A token
    // matches only the latest test even if both requests use the same URL.
    pub fn finish(&mut self, token: &Rc<()>, key: K, outcome: Result<u64, String>) -> bool {
        if matches!(self, Self::Checking(active) if Rc::ptr_eq(active,token)) {
            *self = Self::Result(key, outcome.map(Some));
            return true;
        }
        false
    }
}

struct IndexRead {
    executable: PathBuf,
    refreshed: Instant,
}

#[derive(Default)]
pub(super) struct IndexPicker {
    read: Option<Rc<IndexRead>>,
    loading: bool,
    options: Vec<PackageSource>,
    error: Option<String>,
    candidate: Option<PackageSource>,
    probe: Probe<PackageSource>,
}

impl IndexPicker {
    // A Scoop operation replaces the catalog, but has no bearing on the
    // WinGet executable or the user's pending index choice.
    fn start_read(
        &mut self,
        executable: &Path,
        refreshed: Instant,
        force: bool,
    ) -> Option<Rc<IndexRead>> {
        if !force
            && self
                .read
                .as_ref()
                .is_some_and(|read| read.executable == executable && read.refreshed == refreshed)
        {
            return None;
        }
        let read = Rc::new(IndexRead {
            executable: executable.to_owned(),
            refreshed,
        });
        *self = Self {
            read: Some(read.clone()),
            ..Self::default()
        };
        Some(read)
    }

    fn finish_read(
        &mut self,
        read: &Rc<IndexRead>,
        result: Result<Vec<PackageSource>, String>,
    ) -> bool {
        if !self
            .read
            .as_ref()
            .is_some_and(|current| Rc::ptr_eq(current, read))
        {
            return false;
        }
        self.loading = false;
        match result {
            Ok(options) => self.options = options,
            Err(e) => self.error = Some(e),
        }
        true
    }

    pub(super) fn default_source(&self) -> Option<&PackageSource> {
        self.options
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(INDEX_OWNER.id()))
    }

    fn current(&self, settings: &Settings) -> Option<&PackageSource> {
        self.candidate
            .as_ref()
            .or_else(|| {
                // Match the alias, but require explicit confirmation if its URL changed.
                settings
                    .manager_sources
                    .get(&INDEX_OWNER)
                    .and_then(|active| {
                        self.options
                            .iter()
                            .find(|s| s.name.eq_ignore_ascii_case(&active.name))
                    })
            })
            .or_else(|| self.default_source())
    }
}

impl Pilot {
    pub(super) fn copy_property(
        &self,
        id: impl Into<ElementId>,
        text: String,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let p = self.palette(cx);
        let label = format!("{} · {}", self.t("复制", "Copy"), text);
        labelled(
            row()
                .id(id)
                .role(gpui::Role::Button)
                .tab_index(0)
                .min_w_0()
                .flex_1()
                .gap(px(6.))
                .py(px(2.))
                .px(px(4.))
                .rounded(px(4.))
                .cursor_pointer()
                .hover(move |s| s.bg(p.hover))
                .focus_visible(move |s| s.bg(p.selected))
                .child(hint(text.clone(), p).flex_1().min_w_0().truncate())
                .child(icon("copy", 13., p.muted))
                .on_click(cx.listener(move |this, _, _, cx| this.copy(text.clone(), cx))),
            label,
        )
    }

    pub(super) fn manager_summary_text(&self, id: ManagerId) -> &'static str {
        match id {
            ManagerId::Scoop => self.t(
                "本地清单、软件源和下载缓存",
                "Local manifests, buckets and download cache",
            ),
            ManagerId::Winget => self.t(
                "从所选索引查询软件、更新和在线结果",
                "Installed apps, updates and search from the selected index",
            ),
            ManagerId::Npm => self.t(
                "当前 Node.js 环境的全局包",
                "Global tools in the active Node.js environment",
            ),
            ManagerId::Pnpm => self.t(
                "使用 pnpm 的全局目录和工具路径",
                "Global packages and executables managed by pnpm",
            ),
            ManagerId::Bun => self.t(
                "Bun 全局包，按完整包名在线查找",
                "Bun global tools. Search by exact package name.",
            ),
            ManagerId::Windows => self.t(
                "本机桌面程序和当前用户的 Microsoft Store 应用",
                "Installed desktop and Microsoft Store apps for this user",
            ),
            ManagerId::Cargo => self.t(
                "通过 cargo install 安装的命令行工具",
                "Executable crates installed with cargo install",
            ),
        }
    }

    pub(crate) fn manager_busy(&self, id: ManagerId) -> bool {
        self.tasks
            .iter()
            .any(|job| job.phase.active() && self.same_installation(job.request.manager, id))
    }

    fn manager_row(&self, manager: ManagerId, cx: &Context<Self>) -> Div {
        let p = self.palette(cx);
        let inventory = self.inventories.get(&manager);
        let env = self.catalog.as_ref().map(|c| &c.environment);
        let executable = env.and_then(|e| e.tool(manager));
        let on = enabled(manager, &self.settings);
        let (state, color) = self.manager_status(manager, p);
        let control = Switch::new(format!("enable-{}", manager.id()))
            .checked(on)
            .small()
            .color(p.accent)
            .accessibility_label(format!("{} {}", self.t("启用", "Enable"), manager.name()))
            .accessibility_id(format!("enable-{}", manager.id()))
            .disabled(self.refreshing || self.manager_busy(manager))
            .on_change(cx.listener(move |this, next, _, cx| {
                if manager == INDEX_OWNER {
                    this.preferences.index = IndexPicker::default();
                }
                this.change_setting(cx, |settings| {
                    model::enable_manager(settings, manager, *next)
                })
            }));
        let mut block =
            col()
                .w_full()
                .min_w_0()
                .flex_none()
                .gap(px(6.))
                .px(px(16.))
                .py(px(12.))
                .border_b_1()
                .border_color(p.divider)
                .child(
                    row()
                        .gap(px(9.))
                        .flex_wrap()
                        .child(dot(color))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(manager.name()),
                        )
                        .child(hint(state.to_string(), p).text_color(color))
                        .child(spacer())
                        .when(
                            manager == INDEX_OWNER
                                && self.active_manager(manager)
                                && !self.preferences.index_first,
                            |row| {
                                row.child(
                                    button(
                                        "manager-index",
                                        self.t("管理索引源", "Manage index"),
                                        Kind::Quiet,
                                        p,
                                    )
                                    .control_id("manager-index")
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.preferences.section("index-sources");
                                            cx.notify();
                                        },
                                    )),
                                )
                            },
                        )
                        .when(executable.is_none(), |row| {
                            row.child(
                                button(
                                    format!("guide-{}", manager.id()),
                                    self.t("安装说明", "Setup guide"),
                                    Kind::Quiet,
                                    p,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| this.open_url(manager.guide(), cx),
                                )),
                            )
                        })
                        .child(control),
                );
        if let Some(path) = executable.filter(|_| !manager.installed_only()) {
            block = block.child(self.manager_path(
                manager,
                "executable",
                self.t("执行文件", "Executable"),
                path.display().to_string(),
                cx,
            ));
        } else {
            block = block.child(hint(self.manager_summary_text(manager), p));
        }
        if on
            && let Some(error) = self
                .errors
                .get(&manager)
                .or_else(|| inventory.and_then(|i| i.warning.as_ref()))
        {
            block = block.child(hint(error.clone(), p).text_color(p.warning));
        }
        if on
            && !self.errors.contains_key(&manager)
            && let Some(instance) = inventory.and_then(|i| i.instance.as_ref())
        {
            block = block
                .child(self.manager_path(
                    manager,
                    "root",
                    self.t("全局目录", "Global root"),
                    instance.root.display().to_string(),
                    cx,
                ))
                .child(self.manager_path(
                    manager,
                    "bin",
                    self.t("命令目录", "Bin directory"),
                    instance.bin.display().to_string(),
                    cx,
                ));
            if let Some(url) = &instance.registry {
                block = block.child(self.manager_path(
                    manager,
                    "registry",
                    self.t("软件源", "Registry"),
                    url.clone(),
                    cx,
                ));
            }
        }
        block
    }

    fn manager_path(
        &self,
        manager: ManagerId,
        field: &str,
        label: &'static str,
        path: String,
        cx: &Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        row()
            .w_full()
            .min_w_0()
            .child(hint(label, p).w(text_px(97.)).flex_none())
            .child(self.copy_property(format!("{}-{field}", manager.id()), path, cx))
    }

    fn manager_status(&self, id: ManagerId, p: Palette) -> (&str, Hsla) {
        let env = self.catalog.as_ref().map(|c| &c.environment);
        if !enabled(id, &self.settings) {
            (self.t("已关闭", "Off"), p.muted)
        } else if env.is_none() || self.refreshing || self.pending.contains(&id) {
            (self.t("正在扫描", "Scanning"), p.link)
        } else if env.and_then(|e| e.tool(id)).is_none() {
            (self.t("未检测到", "Not detected"), p.muted)
        } else if self.errors.contains_key(&id) {
            (self.t("读取失败", "Read failed"), p.danger)
        } else if !self.ready(id) {
            (self.t("需要配置", "Setup required"), p.warning)
        } else {
            let version = self
                .inventories
                .get(&id)
                .map(|i| i.version.as_str())
                .or_else(|| {
                    env.filter(|_| id == ManagerId::Scoop)
                        .and_then(|e| e.scoop_version.as_deref())
                })
                .filter(|version| !version.is_empty());
            (version.unwrap_or(self.t("已连接", "Connected")), p.success)
        }
    }

    fn copy_managers(&mut self, cx: &mut Context<Self>) {
        let p = self.palette(cx);
        let mut lines = Vec::new();
        for manager in ManagerId::ALL {
            let (status, _) = self.manager_status(manager, p);
            lines.push(format!("{} · {status}", manager.name()));
            if let Some(path) = self
                .catalog
                .as_ref()
                .and_then(|c| c.environment.tool(manager))
            {
                lines.push(path.display().to_string());
            }
            if let Some(error) = self.errors.get(&manager) {
                lines.push(error.clone());
            } else if let Some(inventory) = self.inventories.get(&manager) {
                lines.push(format!(
                    "{} {}",
                    inventory.packages.len(),
                    self.t("个已安装", "installed")
                ));
                if let Some(instance) = &inventory.instance {
                    lines.push(format!(
                        "{} · {}",
                        self.t("全局目录", "Global root"),
                        instance.root.display()
                    ));
                    lines.push(format!(
                        "{} · {}",
                        self.t("命令目录", "Bin directory"),
                        instance.bin.display()
                    ));
                }
            }
        }
        self.copy(lines.join("\n"), cx)
    }

    pub(super) fn manager_settings(&mut self, cx: &mut Context<Self>) -> AnyElement {
        self.discover_indexes(false, cx);
        let p = self.palette(cx);
        let controls = row()
            .gap(px(8.))
            .child(
                heading(self.t("本机包管理器", "Local package managers"))
                    .flex_1()
                    .min_w_0(),
            )
            .child(
                labelled(
                    tool("copy-managers", "copy", p),
                    self.t("复制环境信息", "Copy environment info"),
                )
                .on_click(cx.listener(|this, _, _, cx| this.copy_managers(cx))),
            )
            .child(
                button(
                    "refresh-managers",
                    self.t("立即刷新", "Refresh now"),
                    Kind::Normal,
                    p,
                )
                .control_id("refresh-managers")
                .on_click(cx.listener(|this, _, _, cx| this.refresh(cx))),
            );
        let available = self.active_manager(INDEX_OWNER);
        let index_first = available && self.preferences.index_first;
        let body = col()
            .when(index_first, |body| body.child(self.index_settings(cx)))
            .child(controls)
            .child(hint(
                self.t(
                    "关闭管理器会停止其查询和操作，保留已安装的软件。按 F5 重新检测。",
                    "Disabling a manager stops queries and operations. Installed software stays in place. Press F5 to detect again.",
                ),
                p,
            ))
            .child(group(p).children(ManagerId::ALL.into_iter().map(|id| self.manager_row(id, cx))))
            .when(available && !index_first, |body| body.child(self.index_settings(cx)));
        settings_body(
            body,
            if index_first {
                "index-settings"
            } else {
                "manager-settings"
            },
        )
    }

    pub(super) fn discover_indexes(&mut self, force: bool, cx: &mut Context<Self>) {
        let manager = INDEX_OWNER;
        // A broken selected index can prevent inventory reads. Its setting must
        // remain available so users can restore the default source.
        if !self.active_manager(manager) || self.refreshing {
            return;
        }
        let Some(executable) = self
            .catalog
            .as_ref()
            .and_then(|c| c.environment.tool(manager))
        else {
            return;
        };
        let index = &mut self.preferences.index;
        let Some(read) = index.start_read(executable, self.last_refresh, force) else {
            return;
        };
        if self.demo {
            index.options = vec![
                PackageSource {
                    name: manager.id().into(),
                    url: "https://cdn.winget.microsoft.com/cache".into(),
                },
                PackageSource {
                    name: "demo-mirror".into(),
                    url: "https://example.org/winget".into(),
                },
            ];
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        index.loading = true;
        let task = cx.background_spawn(async move { engine.sources(manager) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |this, cx| {
                if this.preferences.index.finish_read(&read, result) {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn probe_index(&mut self, source: PackageSource, cx: &mut Context<Self>) {
        if self.demo {
            self.preferences.index.probe = Probe::Result(source, Ok(None));
            cx.notify();
            return;
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let token = self.preferences.index.probe.start();
        let target = source.clone();
        let task = cx.background_spawn(async move { engine.test_source(INDEX_OWNER, &target) });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            let _ = this.update(cx, move |this, cx| {
                if this.preferences.index.probe.finish(&token, source, result) {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    pub(super) fn probe_label<K: PartialEq>(
        &self,
        probe: &Probe<K>,
        key: &K,
        success: &'static str,
        p: Palette,
    ) -> Option<Div> {
        let Probe::Result(tested, result) = probe else {
            return None;
        };
        if key != tested {
            return None;
        }
        Some(match result {
            Err(e) => {
                hint(format!("{} · {e}", self.t("测试失败", "Test failed")), p).text_color(p.danger)
            }
            Ok(None) => hint(self.t("预览模式不会联网", "Preview is offline"), p),
            Ok(Some(ms)) => hint(format!("{success} · {ms} ms"), p).text_color(p.success),
        })
    }

    fn index_settings(&self, cx: &Context<Self>) -> Div {
        let p = self.palette(cx);
        let index = &self.preferences.index;
        let manager = INDEX_OWNER;
        let configured = self.settings.manager_sources.get(&manager);
        let active = configured.or_else(|| index.default_source());
        let candidate = index.current(&self.settings);
        let can_apply = !self.refreshing && !self.manager_busy(manager) && !index.probe.checking();
        let mut choices = col().gap(px(10.)).p(px(16.));
        if let Some(active) = active {
            choices = choices.child(hint(
                format!(
                    "{} · {} · {}",
                    self.t("当前", "Active"),
                    active.name,
                    active.url
                ),
                p,
            ));
            if !index.loading && index.error.is_none() && !index.options.contains(active) {
                choices = choices.child(
                    hint(
                        self.t(
                            "当前源未在本机源列表中找到，请重新选择。",
                            "The current index is unavailable. Choose a configured source.",
                        ),
                        p,
                    )
                    .text_color(p.warning),
                );
            }
        }
        let mut actions = row().gap(px(6.)).flex_wrap();
        if index.loading {
            choices = choices.child(hint(self.t("读取软件源…", "Reading sources…"), p));
        } else if let Some(error) = &index.error {
            choices = choices.child(hint(error.clone(), p).text_color(p.danger));
        } else if index.options.is_empty() {
            choices = choices.child(hint(
                self.t("未检测到可用索引", "No compatible index configured"),
                p,
            ));
        } else {
            choices = choices.child(row().flex_wrap().gap(px(6.)).children(
                index.options.iter().enumerate().map(|(i, source)| {
                    let pick = source.clone();
                    let label = if source.name.eq_ignore_ascii_case(manager.id()) {
                        format!("{} · {}", source.name, self.t("默认", "Default"))
                    } else {
                        source.name.clone()
                    };
                    button(
                        ("choose-index", i),
                        label,
                        if candidate == Some(source) {
                            Kind::Selected
                        } else {
                            Kind::Normal
                        },
                        p,
                    )
                    .control_id(format!("select-index-{}", source.name))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.preferences.index.candidate = Some(pick.clone());
                        this.preferences.index.probe = Probe::Idle;
                        cx.notify();
                    }))
                }),
            ));
        }
        if let Some(candidate) = candidate {
            if active != Some(candidate) {
                choices = choices.child(hint(
                    format!("{} · {}", self.t("待选", "Selected"), candidate.url),
                    p,
                ));
            }
            let target = candidate.clone();
            let checking = index.probe.checking();
            actions = actions.child(
                optional_button(
                    "test-index",
                    if checking {
                        self.t("测试中…", "Testing…")
                    } else {
                        self.t("测试索引", "Test index")
                    },
                    Kind::Normal,
                    !checking,
                    p,
                )
                .control_id("test-index")
                .when(!checking, |el| {
                    el.on_click(
                        cx.listener(move |this, _, _, cx| this.probe_index(target.clone(), cx)),
                    )
                }),
            );
            if active != Some(candidate) {
                let choice = candidate.clone();
                actions = actions.child(
                    optional_button(
                        "apply-index",
                        self.t("使用此源", "Use source"),
                        Kind::Primary,
                        can_apply,
                        p,
                    )
                    .control_id("apply-index")
                    .when(can_apply, |el| {
                        el.on_click(cx.listener(move |this, _, _, cx| {
                            this.change_setting(cx, |s| {
                                model::select_index(s, manager, Some(&choice))
                            });
                        }))
                    }),
                );
            }
            if let Some(result) = self.probe_label(
                &index.probe,
                candidate,
                self.t("索引可访问", "Index reachable"),
                p,
            ) {
                choices = choices.child(result);
            }
        }
        if configured.is_some() {
            actions = actions.child(
                optional_button(
                    "restore-index",
                    self.t("恢复默认源", "Restore default"),
                    Kind::Normal,
                    can_apply,
                    p,
                )
                .control_id("restore-index")
                .when(can_apply, |el| {
                    el.on_click(cx.listener(move |this, _, _, cx| {
                        this.preferences.index.candidate = None;
                        this.preferences.index.probe = Probe::Idle;
                        this.change_setting(cx, |s| model::select_index(s, manager, None));
                    }))
                }),
            );
        }
        let header = row()
            .gap(px(8.))
            .child(heading(format!(
                "{} {}",
                manager.name(),
                self.t("索引源", "index source")
            )))
            .child(spacer())
            .child(
                labelled(
                    tool("refresh-index", "refresh-cw", p),
                    self.t("重新读取软件源", "Refresh source list"),
                )
                .control_id("refresh-index")
                .when(!index.loading, |el| {
                    el.on_click(cx.listener(|this, _, _, cx| this.discover_indexes(true, cx)))
                }),
            );
        col().gap(px(8.)).child(header).child(group(p).child(choices.child(actions).child(hint(
            self.t(
                "测试不会保存设置。切换后会重新读取清单，系统软件源保持不变。",
                "Tests do not save settings. Switching reloads this inventory without changing system sources.",
            ),
            p,
        ))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn index_discovery_survives_unrelated_scans_and_ignores_late_reads() {
        let mut picker = IndexPicker::default();
        let path = Path::new("winget.exe");
        let refreshed = Instant::now();
        let source = PackageSource {
            name: "custom".into(),
            url: "https://example.org".into(),
        };
        let old = picker.start_read(path, refreshed, false).unwrap();
        picker.candidate = Some(source.clone());
        assert!(picker.start_read(path, refreshed, false).is_none());
        assert_eq!(picker.candidate, Some(source.clone()));
        let new = picker.start_read(path, refreshed, true).unwrap();
        assert!(picker.candidate.is_none());
        assert!(!picker.finish_read(&old, Err("stale".into())));
        assert!(picker.finish_read(&new, Ok(vec![source.clone()])));
        assert_eq!(picker.options, [source]);
        assert!(picker.error.is_none());
        assert!(
            picker
                .start_read(Path::new("other/winget.exe"), refreshed, false)
                .is_some()
        );
        assert!(!picker.finish_read(&new, Ok(vec![])));
    }

    #[test]
    fn a_late_probe_cannot_overwrite_a_new_test_of_the_same_prefix() {
        let mut probe = Probe::Idle;
        let old = probe.start();
        let current = probe.start();
        assert!(!probe.finish(&old, "example", Ok(800)));
        assert!(probe.finish(&current, "example", Ok(405)));
        assert!(matches!(probe, Probe::Result("example", Ok(Some(405)))));
    }

    #[test]
    fn changed_url_for_same_alias_is_only_a_candidate() {
        let mut settings = Settings::default();
        let mut choice = PackageSource {
            name: "custom".into(),
            url: "https://a.example.org".into(),
        };
        settings.manager_sources.insert(INDEX_OWNER, choice.clone());
        choice.url = "https://b.example.org".into();
        let picker = IndexPicker {
            options: vec![choice.clone()],
            ..IndexPicker::default()
        };
        assert_eq!(picker.current(&settings), Some(&choice));
        assert_ne!(settings.manager_sources.get(&INDEX_OWNER), Some(&choice));
    }
}
