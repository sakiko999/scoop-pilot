use super::*;
use scoop_engine::{ghproxy_prefix, test_ghproxy};

impl Pilot {
    pub(super) fn download_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette(cx);
        let backend = self.choices(
            "backend",
            self.settings.backend,
            &[
                (Backend::Auto, self.t("自动", "Auto")),
                (Backend::Native, self.t("包管理器原生", "Manager default")),
                (Backend::Mdm, self.t("仅 MDM", "MDM only")),
            ],
            |s, v| s.backend = v,
            cx,
        );
        let connection = self.choices(
            "connection",
            self.settings.mode,
            &[
                (Mode::Cli, self.t("命令行 CLI", "Headless CLI")),
                (Mode::Ipc, self.t("桌面版 IPC", "Desktop IPC")),
            ],
            |s, v| s.mode = v,
            cx,
        );
        let env = self.catalog.as_ref().map(|c| &c.environment);
        let cli = env.and_then(|env| env.mdm.as_deref());
        let has_ipc = env.is_some_and(|env| env.ipc);
        let status = format!(
            "CLI · {}     IPC · {}",
            if cli.is_some() {
                self.t("已检测到", "Detected")
            } else {
                self.t("未检测到", "Missing")
            },
            if has_ipc {
                self.t("已连接", "Connected")
            } else {
                self.t("未连接", "Offline")
            }
        );
        let action = if cli.is_none() && self.ready(ManagerId::Winget) {
            let mut request = Action::InstallMdm.on(ManagerId::Winget);
            request.source = self.settings.manager_sources.get(&request.manager).cloned();
            button(
                "install-mdm",
                self.t("通过 WinGet 安装", "Install via WinGet"),
                Kind::Normal,
                p,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.submit(vec![request.clone()], cx)))
        } else {
            button("mdm-home", self.t("项目主页", "Homepage"), Kind::Normal, p).on_click(
                cx.listener(|this, _, _, cx| {
                    this.open_url("https://github.com/anefzaoui/misterdownloadmanager", cx)
                }),
            )
        };
        let options = group(p)
            .child(setting(
                self.t("下载方式", "Downloader"),
                self.t(
                    "自动模式优先使用 MDM，预下载失败时交回包管理器。适用于 Scoop 和 WinGet。",
                    "Auto prefers MDM, then falls back to Scoop or WinGet if prefetching fails.",
                ),
                backend,
                p,
            ))
            .when(self.settings.backend != Backend::Native, |block| {
                block.child(setting(
                    self.t("MDM 连接方式", "MDM connection"),
                    if self.settings.mode == Mode::Ipc {
                        self.t(
                            "请先启动 MDM，再运行 misterdownloadmanager-cli api on。",
                            "Start MDM, then run misterdownloadmanager-cli api on.",
                        )
                    } else {
                        self.t(
                            "通过独立命令行进程下载并校验文件。",
                            "Download and verify files with the command-line client.",
                        )
                    },
                    connection,
                    p,
                ))
            })
            .child(
                line(p)
                    .child(
                        col()
                            .flex_1()
                            .min_w(text_px(153.))
                            .gap(px(4.))
                            .child("Mister Download Manager")
                            .child(hint(status, p)),
                    )
                    .child(action),
            );

        let cli_path = cli
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "misterdownloadmanager-cli.exe".into());
        let mut fields = group(p);
        for (field, name, hint) in [
            (
                Field::Cli,
                self.t("MDM CLI 路径", "MDM CLI path"),
                cli_path.as_str(),
            ),
            (
                Field::Connections,
                self.t("并行连接数", "Parallel connections"),
                "1 – 128",
            ),
            (
                Field::Proxy,
                self.t("代理地址（不含密码）", "Proxy URL (no password)"),
                "http://127.0.0.1:7890",
            ),
            (Field::Dns, "DNS", "system"),
            (
                Field::Adapter,
                self.t("网络适配器", "Network adapter"),
                "Ethernet",
            ),
        ] {
            fields = fields.child(self.path_line(field, name, hint, window, cx));
        }
        settings_body(
            col()
                .child(heading(self.t("下载引擎", "Download engine")))
                .child(options)
                .child(heading(self.t("路径与网络参数", "Paths and network options")).mt(px(8.)))
                .child(
                    fields.child(
                        line(p)
                            .child(
                                hint(
                                    self.t(
                                        "连接数、代理、DNS 和适配器仅用于 MDM CLI。",
                                        "Network options apply only to MDM CLI.",
                                    ),
                                    p,
                                )
                                .flex_1()
                                .min_w(text_px(138.)),
                            )
                            .child(
                                button(
                                    "save-network",
                                    self.t("保存参数", "Save options"),
                                    Kind::Primary,
                                    p,
                                )
                                .accessibility_id("save-network")
                                .on_click(cx.listener(
                                    |this, _, _, cx| this.save_paths(Section::Downloads, cx),
                                )),
                            ),
                    ),
                ),
            "downloads-settings",
        )
    }

    pub(super) fn scoop_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette(cx);
        let root = self
            .catalog
            .as_ref()
            .map(|c| c.environment.root.display().to_string())
            .unwrap_or_default();
        let path = self.path_line(
            Field::Root,
            self.t("Scoop 根目录", "Scoop root"),
            &root,
            window,
            cx,
        );
        let can_import = self.ready(ManagerId::Scoop);
        let can_export = enabled(ManagerId::Scoop, &self.settings)
            && self
                .catalog
                .as_ref()
                .is_some_and(|c| c.packages.iter().any(|pkg| pkg.installed.is_some()));
        let mut paths = group(p).child(path).child(
            line(p)
                .child(
                    hint(
                        if self.demo {
                            self.t(
                                "预览模式不访问本机目录。",
                                "Preview does not access local folders.",
                            )
                        } else {
                            self.t(
                                "留空自动检测，保存后重新扫描。",
                                "Leave blank for automatic detection. Saving rescans the catalog.",
                            )
                        },
                        p,
                    )
                    .min_w(text_px(138.))
                    .flex_1(),
                )
                .when(!self.demo, |line| {
                    line.child(
                        button(
                            "save-root",
                            self.t("保存目录", "Save folder"),
                            Kind::Primary,
                            p,
                        )
                        .accessibility_id("save-root")
                        .on_click(
                            cx.listener(|this, _, _, cx| this.save_paths(Section::Scoop, cx)),
                        ),
                    )
                }),
        );
        if let Some(catalog) = &self.catalog {
            let env = &catalog.environment;
            for (id, title, path) in [
                ("effective", self.t("当前目录", "Current root"), &env.root),
                ("global", self.t("全局目录", "Global root"), &env.global),
                ("cache", self.t("缓存目录", "Cache folder"), &env.cache),
            ] {
                let path = path.clone();
                paths = paths.child(
                    line(p)
                        .child(div().w(text_px(128.)).child(title))
                        .child(self.copy_property(id, path.display().to_string(), cx))
                        .when(!self.demo, |line| {
                            line.child(
                                labelled(
                                    tool(format!("open-{id}"), "folder-open", p),
                                    self.t("打开目录", "Open folder"),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| this.open_folder(path.clone(), cx),
                                )),
                            )
                        }),
                );
            }
        }
        let actions = group(p)
            .child(setting(
                self.t("从清单补装软件", "Restore Scoop apps"),
                self.t("预览清单，选择从本地软件源补装的软件。", "Choose missing packages from the local buckets."),
                optional_button("import-list", self.t("导入 Scoopfile", "Import Scoopfile"), Kind::Normal, can_import, p)
                    .accessibility_id("import-scoopfile")
                    .when(can_import, |button| button.on_click(cx.listener(|this, _, _, cx| this.import_list(cx)))),
                p,
            ))
            .child(setting(
                self.t("导出当前清单", "Export Scoop apps"),
                self.t(
                    "包含软件源、版本、架构和锁定状态，不含本机配置。",
                    "Exports buckets, versions, architectures and holds. Local settings are omitted.",
                ),
                optional_button("export-list", self.t("导出 Scoopfile", "Export Scoopfile"), Kind::Normal, can_export, p)
                    .accessibility_id("export-scoopfile")
                    .when(can_export, |button| button.on_click(cx.listener(|this, _, _, cx| this.export_list(cx)))),
                p,
            ));
        settings_body(
            col()
                .child(heading(self.t("安装位置", "Installation folders")))
                .child(paths)
                .child(heading("Scoopfile").mt(px(8.)))
                .child(actions),
            "scoop-settings",
        )
    }

    fn path_line(
        &mut self,
        field: Field,
        label: &'static str,
        placeholder: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let p = self.palette(cx);
        let path = matches!(field, Field::Root | Field::Cli);
        let input = self
            .pref_input(field, label, placeholder.to_owned(), window, cx)
            .disabled(self.demo && path);
        line(p)
            .child(div().w(text_px(180.)).flex_none().child(label))
            .child(
                row()
                    .flex_1()
                    .gap(px(8.))
                    .min_w(text_px(210.))
                    .child(div().min_w_0().flex_1().child(input))
                    .when(path && !self.demo, |line| {
                        line.child(
                            labelled(
                                tool(format!("browse-{field:?}"), "folder-open", p),
                                self.t("浏览", "Browse"),
                            )
                            .on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.choose_path(field, label, window, cx)
                                },
                            )),
                        )
                    }),
            )
    }

    fn choose_path(
        &mut self,
        field: Field,
        title: &'static str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.demo {
            return;
        }
        let revision = self.preferences.revision;
        let prompt = cx.prompt_for_paths(PathPromptOptions {
            directories: field == Field::Root,
            files: field == Field::Cli,
            multiple: false,
            prompt: Some(title.into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(result) = prompt.await else {
                return;
            };
            let _ = this.update_in(cx, move |this, window, cx| {
                if revision != this.preferences.revision {
                    return;
                }
                match result {
                    Ok(Some(paths)) => {
                        if let Some(path) = paths.first() {
                            this.preferences
                                .replace(field, path.display().to_string(), window, cx);
                            cx.notify();
                        }
                    }
                    Err(error) => this.notify(error.to_string(), cx),
                    Ok(None) => {}
                }
            });
        })
        .detach();
    }

    pub(super) fn save_paths(&mut self, section: Section, cx: &mut Context<Self>) {
        let next = model::path_settings(&self.settings, section, |field| {
            self.preferences.text(field, cx)
        });
        if let Some(next) = next {
            self.save_draft(next, cx);
        } else {
            self.notify(
                self.t(
                    "连接数应为 1 至 128 的整数",
                    "Enter a whole number between 1 and 128.",
                ),
                cx,
            )
        }
    }

    pub(super) fn mirror_settings(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette(cx);
        let label = self.t("加速地址前缀", "Mirror prefix");
        let input = self.pref_input(
            Field::Mirror,
            label,
            "https://proxy.example.org/gh/",
            window,
            cx,
        );
        let candidate = ghproxy_prefix(&self.preferences.text(Field::Mirror, cx)).ok();
        let changed = candidate.as_deref() != self.settings.ghproxy_url.as_deref();
        let active = self.settings.ghproxy_enabled;
        let pending = self.preferences.mirror.checking();
        let test = candidate.is_some() && !pending;
        let save = candidate.is_some() && changed;
        let toggle = Switch::new("ghproxy-enabled")
            .accessibility_id("ghproxy-enabled")
            .accessibility_label(self.t("启用 GHProxy", "Enable GHProxy"))
            .checked(active)
            .small()
            .color(p.accent)
            .disabled(!active && candidate.is_none())
            .on_change(cx.listener(|this, checked, window, cx| {
                this.save_mirror(Some(*checked), window, cx)
            }));
        let controls = setting(
            "GHProxy",
            self.t(
                "仅转发带 SHA-256 或 SHA-512 校验的公开 GitHub 下载。代理可以看到文件地址，失败后使用原下载方式。",
                "The mirror sees public GitHub URLs. Only files with SHA-256 or SHA-512 checksums are eligible. Failed transfers use the original downloader.",
            ),
            row().id("ghproxy-toggle").control_id("ghproxy-toggle").flex_none().child(toggle),
            p,
        );
        let mut edit =
            col()
                .p(px(16.))
                .gap(px(10.))
                .child(label)
                .child(input)
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            optional_button(
                                "test-ghproxy",
                                if pending {
                                    self.t("测试中…", "Testing…")
                                } else {
                                    self.t("测试连接", "Test URL")
                                },
                                Kind::Normal,
                                test,
                                p,
                            )
                            .control_id("test-ghproxy")
                            .when(test, |button| {
                                button.on_click(cx.listener(|this, _, _, cx| this.probe_mirror(cx)))
                            }),
                        )
                        .child(
                            optional_button(
                                "save-ghproxy",
                                self.t("保存地址", "Save URL"),
                                Kind::Primary,
                                save,
                                p,
                            )
                            .control_id("save-ghproxy")
                            .when(save, |button| {
                                button.on_click(cx.listener(|this, _, window, cx| {
                                    this.save_mirror(None, window, cx)
                                }))
                            }),
                        ),
                );
        if let Some(prefix) = &candidate {
            if let Some(status) = self.probe_label(
                &self.preferences.mirror,
                prefix,
                self.t("测试文件 SHA-256 校验通过", "Test file SHA-256 verified"),
                p,
            ) {
                edit = edit.child(status);
            }
            if active
                && changed
                && let Some(address) = &self.settings.ghproxy_url
            {
                edit = edit.child(
                    hint(
                        format!("{} · {address}", self.t("当前仍在使用", "Currently using")),
                        p,
                    )
                    .text_color(p.warning),
                );
            }
            edit = edit
                .child(
                    hint(
                        if prefix == model::EXAMPLE {
                            self.t("第三方服务示例", "Third-party example")
                        } else {
                            self.t("请求示例", "Request example")
                        },
                        p,
                    )
                    .mt(px(4.)),
                )
                .child(self.copy_property(
                    "mirror-preview",
                    format!("{prefix}https://github.com/sakiko999/scoop-pilot/releases/download/v0.1.0/SHA256SUMS.txt"),
                    cx,
                ));
        } else {
            edit = edit.child(
                hint(
                    self.t(
                        "请输入不含账号、查询参数或片段的 HTTPS 地址。仅本机回环地址可用 HTTP。",
                        "Use an HTTPS URL without credentials, query or fragment. HTTP is for loopback only.",
                    ),
                    p,
                )
                .text_color(p.danger),
            );
        }
        let notice = self.t(
            "支持 Scoop、MDM 和 WinGet。测试只校验一个 174 字节的文件，不会启用加速或更改设置。",
            "Works with Scoop, MDM and WinGet. The test checks one 174-byte file and leaves settings unchanged.",
        );
        settings_body(
            col()
                .child(heading(
                    self.t("GitHub 下载加速", "GitHub download acceleration"),
                ))
                .child(group(p).child(controls).child(edit))
                .child(hint(notice, p)),
            "ghproxy-settings",
        )
    }

    pub(super) fn save_mirror(
        &mut self,
        toggle: Option<bool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let candidate = if toggle == Some(false) {
            self.settings.ghproxy_url.clone()
        } else {
            match ghproxy_prefix(&self.preferences.text(Field::Mirror, cx)) {
                Ok(prefix) => Some(prefix),
                Err(error) => {
                    self.notify(error, cx);
                    return;
                }
            }
        };
        let mut next = self.settings.clone();
        next.ghproxy_enabled = toggle.unwrap_or(next.ghproxy_enabled);
        next.ghproxy_url = candidate;
        if self.save_draft(next, cx) {
            self.preferences.replace(
                Field::Mirror,
                Field::Mirror.value(&self.settings),
                window,
                cx,
            );
        }
    }

    fn probe_mirror(&mut self, cx: &mut Context<Self>) {
        let Ok(prefix) = ghproxy_prefix(&self.preferences.text(Field::Mirror, cx)) else {
            return;
        };
        if self.demo {
            self.preferences.mirror = Probe::Result(prefix, Ok(None));
            cx.notify();
            return;
        }
        let revision = self.preferences.revision;
        let token = self.preferences.mirror.start();
        let address = prefix.clone();
        let task = cx.background_spawn(async move { test_ghproxy(&address) });
        cx.spawn(async move |this, cx| {
            let outcome = task.await;
            let _ = this.update(cx, move |this, cx| {
                if revision == this.preferences.revision
                    && this.preferences.mirror.finish(&token, prefix, outcome)
                {
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }
}
