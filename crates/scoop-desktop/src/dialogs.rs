//! Operations stay structured until the engine executes them. The strings in a
//! confirmation are for inspection and copying only.
use crate::{
    Pilot,
    catalog::{self, Row},
    files::ImportReview,
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{label::Label, scroll::ScrollableElement as _};
use scoop_engine::{Action, ManagerId, Request};
use std::{collections::BTreeMap, path::PathBuf, rc::Rc};

pub(crate) enum Dialog {
    Review(Review),
    Import(Box<ImportReview>),
    Cancel(u64),
    Clear,
    Text {
        heading: String,
        text: String,
        loading: Option<Rc<()>>,
    },
}

#[derive(Clone, PartialEq, Debug)]
struct Snapshot {
    key: String,
    installed: Option<String>,
    latest: Option<String>,
    location: Option<PathBuf>,
    source: String,
    held: bool,
}
impl From<&Row> for Snapshot {
    fn from(r: &Row) -> Self {
        Self {
            key: r.key.clone(),
            installed: r.installed.clone(),
            latest: r.latest.clone(),
            location: r.location.clone(),
            source: r.source.clone(),
            held: r.held,
        }
    }
}

pub(crate) struct Review {
    requests: Vec<Request>,
    snapshots: Vec<Option<Snapshot>>,
    commands: bool,
}

fn needs_review(requests: &[Request]) -> bool {
    requests.len() > 1
        || requests
            .iter()
            .any(|r| catalog::destructive(r) || catalog::notice(r, true).is_some())
}
impl Pilot {
    pub(crate) fn open_url(&mut self, url: &str, cx: &mut Context<Self>) {
        if let Some(url) = scoop_engine::web_address(url) {
            cx.open_url(url.as_str())
        } else {
            self.notify(self.t("无法打开此网址", "Cannot open this address"), cx)
        }
    }
    pub(crate) fn open_folder(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.demo {
            self.notify(
                self.t(
                    "预览目录仅供参考",
                    "Folder paths are examples in preview mode",
                ),
                cx,
            );
            return;
        }
        if path.is_absolute() && path.is_dir() {
            cx.open_with_system(&path)
        } else {
            self.notify(self.t("找不到此目录", "Folder unavailable"), cx)
        }
    }
    pub(crate) fn issue_messages(&self) -> Vec<String> {
        let mut messages = self.startup_error.iter().cloned().collect::<Vec<_>>();
        if let Some(c) = &self.catalog {
            messages.extend(c.warnings.iter().cloned())
        }
        for id in ManagerId::ALL {
            if !self.active_manager(id) {
                continue;
            }
            for text in [
                self.errors.get(&id),
                self.online.errors.get(&id),
                self.inventories.get(&id).and_then(|v| v.warning.as_ref()),
                self.online
                    .results
                    .get(&id)
                    .and_then(|v| v.warning.as_ref()),
            ]
            .into_iter()
            .flatten()
            {
                messages.push(format!("{}  ·  {text}", id.name()));
            }
            if let Some(inv) = self.inventories.get(&id)
                && inv.ignored > 0
            {
                let n = inv.ignored;
                let name = id.name();
                messages.push(if self.zh() {
                    format!("{name}  ·  跳过 {n} 项未识别的记录")
                } else {
                    format!("{name}  ·  Skipped {n} unrecognized entries")
                });
            }
        }
        messages.dedup();
        messages
    }
    fn message(
        &mut self,
        heading: impl Into<String>,
        text: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        self.dialog = Some(Dialog::Text {
            heading: heading.into(),
            text: text.into(),
            loading: None,
        });
        cx.notify();
    }
    pub(crate) fn show_issues(&mut self, cx: &mut Context<Self>) {
        self.message(
            self.t("扫描和搜索提示", "Scan and search messages"),
            self.issue_messages().join("\n\n"),
            cx,
        )
    }
    pub(crate) fn help(&mut self, cx: &mut Context<Self>) {
        let text=self.t("Ctrl + F     搜索当前页面\nEnter         在所选软件源搜索全部软件包\nCtrl + 1 / 2 / 3     已安装 / 全部软件包 / 可更新\nCtrl + 4 / J     任务 / 下载\nCtrl + 5 / 6     软件源 / 缓存\nCtrl + 7 / 8     设置 / 关于\nCtrl + Tab     切换页面\nF5     刷新软件包\n\n↑ / ↓ / Home / End     选择软件包\n空格     勾选或取消当前项\nShift + 单击     连续选择\nCtrl + A     选择当前列表\nDelete     查看卸载确认\nEsc     关闭弹窗或取消选择\n\n搜索条件可以组合使用\nmanager:winget  ·  ecosystem:npm  ·  source:main\nis:update  ·  is:held  ·  is:starred  ·  arch:x64",
            "Ctrl + F     Search this page\nEnter     Search all packages in the selected sources\nCtrl + 1 / 2 / 3     Installed / All packages / Updates\nCtrl + 4 / J     Tasks / Downloads\nCtrl + 5 / 6     Sources / Cache\nCtrl + 7 / 8     Settings / About\nCtrl + Tab     Switch page\nF5     Refresh packages\n\n↑ / ↓ / Home / End     Select a package\nSpace     Toggle selection\nShift + click     Select a range\nCtrl + A     Select the current list\nDelete     Review uninstallation\nEsc     Dismiss or clear selection\n\nCombine search operators\nmanager:winget  ·  ecosystem:npm  ·  source:main\nis:update  ·  is:held  ·  is:starred  ·  arch:x64");
        let text = if cfg!(target_os = "macos") {
            text.replace("Ctrl", "⌘")
        } else {
            text.to_owned()
        };
        self.message(self.t("键盘快捷键", "Keyboard shortcuts"), text, cx)
    }

    pub(crate) fn package_details(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(item) = self.library.index.find(key) else {
            return;
        };
        let id = item.id.clone();
        let manager = item.manager;
        let instance = item.instance.as_ref().map(|i| i.key.clone());
        let heading = format!("{}  ·  {id}", manager.name());
        if self.demo {
            let text = if manager.uses_catalog() {
                serde_json::to_string_pretty(&serde_json::json!({
                    "version":item.latest,"description":item.description,"homepage":item.homepage,"license":item.license,
                    "depends":item.depends,"notes":item.notes
                })).unwrap_or_default()
            } else {
                let command = match manager {
                    ManagerId::Winget => format!("winget show --id {id} --exact"),
                    ManagerId::Cargo => format!("cargo info {id}"),
                    _ => format!("{} view {id}", manager.id()),
                };
                format!(
                    "{command}\n\n{}\n{}\n\n{}",
                    item.name,
                    item.latest
                        .as_ref()
                        .or(item.installed.as_ref())
                        .map_or("—", String::as_str),
                    item.description
                )
            };
            return self.message(heading, text, cx);
        }
        let Some(engine) = self.engine.clone() else {
            return;
        };
        let ticket = Rc::new(());
        self.dialog = Some(Dialog::Text {
            heading,
            text: self.t("正在读取…", "Loading…").into(),
            loading: Some(ticket.clone()),
        });
        cx.notify();
        Self::worker(
            cx,
            move || engine.details(manager, &id, instance.as_deref()),
            move |this, result, cx| {
                if let Some(Dialog::Text { text, loading, .. }) = &mut this.dialog
                    && loading
                        .as_ref()
                        .is_some_and(|current| Rc::ptr_eq(current, &ticket))
                {
                    *loading = None;
                    *text = result.unwrap_or_else(|e| e);
                    cx.notify()
                }
            },
        );
    }

    fn target_row(&self, r: &Request) -> Option<&Row> {
        self.library.index.find(&catalog::request_key(r)?)
    }
    pub(crate) fn submit(&mut self, requests: Vec<Request>, cx: &mut Context<Self>) {
        if requests.is_empty() {
            return;
        }
        if requests.len() > 2000 {
            return self.notify(
                self.t(
                    "请每次选择不超过 2,000 项",
                    "Select at most 2,000 items at a time",
                ),
                cx,
            );
        }
        let rows = requests
            .iter()
            .filter_map(|req| self.target_row(req))
            .collect::<Vec<_>>();
        if let Some(name) = catalog::conflicting_destination(&rows) {
            let message = if self.zh() {
                format!("{name} 的安装目录重复，请只选择一个目标。")
            } else {
                format!("Several entries for {name} use one installation directory. Choose one.")
            };
            return self.notify(message, cx);
        }
        if needs_review(&requests) {
            let snapshots = requests
                .iter()
                .map(|r| self.target_row(r).map(Snapshot::from))
                .collect();
            let commands = requests.len() == 1;
            self.dialog = Some(Dialog::Review(Review {
                requests,
                snapshots,
                commands,
            }));
            cx.notify()
        } else {
            self.enqueue(requests, cx)
        }
    }
    fn accept_review(&mut self, review: Review, cx: &mut Context<Self>) {
        let same = review
            .requests
            .iter()
            .zip(&review.snapshots)
            .all(|(req, expected)| {
                let same_source = req.source.is_none()
                    || self.settings.manager_sources.get(&req.manager) == req.source.as_ref();
                same_source
                    && self.target_row(req).map(Snapshot::from) == *expected
                    && self.ready(req.manager)
            });
        if !same {
            return self.notify(
                self.t(
                    "软件包、安装位置或软件源已更改，请刷新后重试。",
                    "Package, installation or source changed. Refresh and review again.",
                ),
                cx,
            );
        }
        self.enqueue(review.requests, cx);
    }
    pub(crate) fn cancel(&mut self, id: u64, cx: &mut Context<Self>) {
        if self.tasks.iter().any(|t| t.id == id && t.phase.active()) {
            self.dialog = Some(Dialog::Cancel(id));
            cx.notify();
        }
    }
    pub(crate) fn clear_history(&mut self, cx: &mut Context<Self>) {
        if self.tasks.iter().any(|t| !t.phase.active()) {
            self.dialog = Some(Dialog::Clear);
            cx.notify()
        }
    }
    fn dismiss_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.dialog = None;
        w.focus(&self.focus, cx);
        cx.notify()
    }
    fn confirm_dialog(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        w.focus(&self.focus, cx);
        match self.dialog.take() {
            Some(Dialog::Review(review)) => self.accept_review(review, cx),
            Some(Dialog::Cancel(id)) => self.stop_task(id, cx),
            Some(Dialog::Clear) => self.purge_finished(cx),
            _ => {}
        }
        cx.notify()
    }
    fn review_body(&self, review: &Review, p: Palette, cx: &mut Context<Self>) -> Div {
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
        let summary = counts
            .into_iter()
            .map(|(id, n)| format!("{} × {n}", id.name()))
            .collect::<Vec<_>>()
            .join("    ");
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
                .child(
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
                    .h(px(27.))
                    .control_id("commands")
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(Dialog::Review(r)) = &mut this.dialog {
                            r.commands = !r.commands;
                            cx.notify()
                        }
                    })),
                ),
        );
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
                    .child(div().flex_1().min_w_0().line_height(px(19.)).child(warning)),
            );
        }
        for (n, request) in review.requests.iter().enumerate() {
            let entry = self.target_row(request);
            let target = if request.action.package_id().is_some()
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
                                .line_height(px(19.))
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
                        .text_size(px(12.5))
                        .when_some(prior, |s, v| s.child(v.to_owned()))
                        .when(prior.is_some() && dest.is_some(), |s| {
                            s.child(icon("arrow-right", 14., p.muted))
                        })
                        .when_some(dest, |s, v| {
                            s.child(div().text_color(p.link).child(v.to_owned()))
                        }),
                );
            }
            if let Some(inst) = entry.and_then(|r| r.instance.as_ref()) {
                item = item.child(
                    div()
                        .line_height(px(18.))
                        .text_size(px(12.))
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
            if let Action::ClearCache { files } = &request.action {
                for file in files.iter().take(50) {
                    item = item.child(caption(file.file.clone(), p));
                }
                if files.len() > 50 {
                    item = item.child(caption(format!("+ {}", files.len() - 50), p))
                }
            }
            if review.commands {
                let cmd = catalog::command(request);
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
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .font_family(if cfg!(windows) { "Consolas" } else { "Menlo" })
                                .child(Label::new(cmd.clone()).selectable(true)),
                        )
                        .child(
                            labelled(
                                tool(("copy-cmd", n), "copy", p),
                                self.t("复制命令", "Copy command"),
                            )
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.copy(cmd.clone(), cx)),
                            ),
                        ),
                );
            }
            body = body.child(item);
        }
        body
    }

    fn dialog_card(&self, d: &Dialog, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let zh = self.zh();
        let (name,body,height,confirm,danger)=match d{
            Dialog::Import(plan)=>return self.import_review(plan,w,cx),
            Dialog::Text{heading,text,..}=>{
                let output=col().child(div().flex_none().p(px(12.)).rounded(px(7.)).bg(p.inset)
                    .font_family(if cfg!(windows){"Consolas"}else{"Menlo"}).line_height(px(20.))
                    .child(Label::new(text.clone()).selectable(true)));
                (heading.clone(),output,(text.lines().count() as f32*22.+175.).clamp(280.,650.),false,false)
            }
            Dialog::Review(review)=>{
                let count=review.requests.len();
                let heading=if count>1{if zh{format!("确认 {count} 项操作")}else{format!("Review {count} operations")}}
                    else if zh{format!("确认{}",catalog::request_name(&review.requests[0],true))}
                    else{format!("Confirm {}",catalog::request_name(&review.requests[0],false).to_lowercase())};
                let warnings = review.requests.iter().any(|r|catalog::notice(r,zh).is_some());
                let command = if review.commands { 69.0 } else { 0.0 };
                let paths = review.requests.iter().filter(|r|r.instance.is_some()).count();
                let height=(177.0+if warnings {69.} else {0.}+(count as f32)*(78.+command)+paths as f32*48.).clamp(310.,680.);
                (heading,self.review_body(review,p,cx),height,true,review.requests.iter().any(catalog::destructive))
            }
            Dialog::Clear=>(
                self.t("清空任务记录","Clear task history").to_owned(),
                col().child(self.t("将删除已结束的任务、对应日志和下载记录，保留正在运行的任务和缓存文件。","Clear finished tasks, logs and transfer history. Active tasks and cached files will be kept.")),
                209.,true,true),
            Dialog::Cancel(id)=>{
                let name=self.tasks.iter().find(|t|t.id==*id).map(|t|t.request.target()).unwrap_or_default();
                (self.t("取消任务","Cancel task").to_owned(),col().gap(px(10.)).child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(self.t("停止此任务不会撤销已经完成的更改。","Stopping this task leaves completed changes in place.")),226.,true,true)
            }
        };
        let width = if height < 240. { 435. } else { 635. };
        let close = if confirm {
            self.t("取消", "Cancel")
        } else {
            self.t("关闭", "Close")
        };
        let mut footer = row()
            .gap(px(9.))
            .flex_none()
            .border_t_1()
            .border_color(p.divider)
            .px(px(20.))
            .h(px(67.));
        if let Dialog::Text {
            text,
            loading: None,
            ..
        } = d
        {
            let text = text.clone();
            footer = footer.child(
                button("copy-details", self.t("复制", "Copy"), Kind::Quiet, p)
                    .on_click(cx.listener(move |this, _, _, cx| this.copy(text.clone(), cx))),
            );
        }
        footer = footer.child(spacer()).child(
            button("dismiss", close, Kind::Normal, p)
                .min_w(px(78.))
                .control_id("dismiss")
                .on_click(cx.listener(|this, _, w, cx| this.dismiss_dialog(w, cx))),
        );
        if confirm {
            footer = footer.child(
                button(
                    "confirm",
                    self.t("确认", "Confirm"),
                    if danger { Kind::Danger } else { Kind::Primary },
                    p,
                )
                .min_w(px(82.))
                .control_id("confirm")
                .on_click(cx.listener(|this, _, w, cx| this.confirm_dialog(w, cx))),
            );
        }
        col()
            .id("dialog-card")
            .flex_none()
            .bg(p.canvas)
            .border_1()
            .border_color(p.border)
            .shadow_lg()
            .rounded(px(12.))
            .overflow_hidden()
            .w((w.viewport_size().width - px(46.)).min(px(width)))
            .h((w.viewport_size().height - px(54.)).min(px(height)))
            .child(
                row()
                    .gap(px(9.))
                    .px(px(20.))
                    .flex_none()
                    .h(px(61.))
                    .child(title(name).min_w_0().truncate())
                    .when(self.demo && confirm, |s| {
                        s.child(caption(self.t("交互预览", "Preview"), p).text_color(p.link))
                    }),
            )
            .child(
                div().flex_1().min_h_0().relative().child(
                    body.size_full()
                        .px(px(20.))
                        .pb(px(16.))
                        .overflow_y_scrollbar()
                        .id("review-body"),
                ),
            )
            .child(footer)
            .into_any_element()
    }
    pub(super) fn dialog_view(
        &self,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Stateful<Div>> {
        let d = self.dialog.as_ref()?;
        if !self.modal.contains_focused(w, cx) {
            w.focus(&self.modal, cx);
        }
        Some(
            row()
                .id("modal")
                .role(Role::Dialog)
                .track_focus(&self.modal)
                .tab_group()
                .absolute()
                .inset_0()
                .occlude()
                .bg(black().opacity(0.34))
                .justify_center()
                .text_size(px(13.))
                .child(self.dialog_card(d, w, cx)),
        )
    }
}
