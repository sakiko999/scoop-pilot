//! Operations stay structured until the engine executes them. The strings in a
//! confirmation are for inspection and copying only.
mod review;
mod validation;
use crate::{
    Pilot,
    catalog::{self, Row},
    files::ImportReview,
    ui::*,
};
use gpui::{prelude::*, *};
use gpui_component::{label::Label, scroll::ScrollableElement as _};
use scoop_engine::{Action, Catalog, ManagerId, Phase, Request};
use std::{
    collections::BTreeMap,
    path::PathBuf,
    rc::Rc,
    sync::{Arc, Weak},
};

pub(crate) enum Dialog {
    Review(Review),
    Cleanup(Box<crate::cleanup::Plan>),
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
    status: catalog::Status,
    local: bool,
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
            status: r.status,
            local: r.local,
        }
    }
}

pub(crate) struct Review {
    requests: Vec<Request>,
    snapshots: Vec<Option<Snapshot>>,
    commands: bool,
    pub(crate) scan: bool,
    catalog: Option<Weak<Catalog>>,
    scroll: ListState,
}

fn needs_review(requests: &[Request]) -> bool {
    requests.len() > 1
        || requests
            .iter()
            .any(|r| catalog::destructive(r) || catalog::notice(r, true).is_some())
}
#[cfg(any(windows, feature = "ui-test"))]
impl Dialog {
    pub(crate) fn remeasure(&self, scale: crate::TextScale) {
        match self {
            Self::Cleanup(plan) => plan.resize(scale),
            Self::Review(review) => reflow_rows(&review.scroll, review.row_estimate(scale)),
            Self::Import(review) => reflow_rows(&review.scroll, ImportReview::row_estimate(scale)),
            _ => {}
        }
    }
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
            for (list, label) in [
                (self.inventories.get(&id), self.t("安装清单", "Inventory")),
                (self.online.results.get(&id), self.t("搜索", "Search")),
            ] {
                let Some(list) = list else { continue };
                let prefix = format!("{} · {label}", id.name());
                if list.ignored > 0 {
                    let n = list.ignored;
                    messages.push(if self.zh() {
                        format!("{prefix}  ·  跳过 {n} 项未识别的记录")
                    } else {
                        format!("{prefix}  ·  Skipped {n} unrecognized entries")
                    });
                }
                if list.limited {
                    let reason = self.t(
                        "仅显示部分结果，请缩小范围。",
                        "Partial results. Narrow your search.",
                    );
                    messages.push(format!("{prefix}  ·  {reason}"));
                }
            }
        }
        messages.dedup();
        messages
    }
    pub(crate) fn message(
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
        let text = self.t(
            concat!(
                "Ctrl + F     搜索当前页面\n",
                "Enter     在所选软件源搜索全部软件包\n",
                "Ctrl + 1 / 2 / 3     已安装 / 全部软件包 / 可更新\n",
                "Ctrl + 4 / J     任务 / 下载\n",
                "Ctrl + 5 / 6     软件源 / 清理\n",
                "Ctrl + 7 / 8     设置 / 关于\n",
                "Ctrl + Tab     切换页面\n",
                "F5     刷新软件包\n\n",
                "↑ / ↓ / Home / End     选择软件包\n",
                "空格     勾选或取消当前项\n",
                "Shift + 单击     连续选择\n",
                "Ctrl + A     选择当前展开的行\n",
                "Delete     查看卸载确认\n",
                "Esc     关闭弹窗或取消选择\n\n",
                "搜索条件可以组合使用\n",
                "manager:winget  ·  ecosystem:npm  ·  source:main\n",
                "is:update  ·  is:held  ·  is:starred  ·  arch:x64",
            ),
            concat!(
                "Ctrl + F     Search this page\n",
                "Enter     Search all packages in the selected sources\n",
                "Ctrl + 1 / 2 / 3     Installed / All packages / Updates\n",
                "Ctrl + 4 / J     Tasks / Downloads\n",
                "Ctrl + 5 / 6     Sources / Cleanup\n",
                "Ctrl + 7 / 8     Settings / About\n",
                "Ctrl + Tab     Switch page\n",
                "F5     Refresh packages\n\n",
                "↑ / ↓ / Home / End     Select a package\n",
                "Space     Toggle selection\n",
                "Shift + click     Select a range\n",
                "Ctrl + A     Select all expanded rows\n",
                "Delete     Review uninstallation\n",
                "Esc     Dismiss or clear selection\n\n",
                "Combine search operators\n",
                "manager:winget  ·  ecosystem:npm  ·  source:main\n",
                "is:update  ·  is:held  ·  is:starred  ·  arch:x64",
            ),
        );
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
                    ManagerId::Windows => "Windows · HKCU".into(),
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
        if requests.iter().any(|req| !self.request_available(req)) {
            return self.changed_target(cx);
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
            let commands = requests.len() == 1 && !catalog::command(&requests[0]).is_empty();
            let catalog = self
                .catalog
                .as_ref()
                .filter(|_| requests.iter().any(|r| r.manager.uses_catalog()))
                .map(Arc::downgrade);
            let scroll = ListState::new(Review::row_count(&requests), ListAlignment::Top, px(128.));
            self.dialog = Some(Dialog::Review(Review {
                requests,
                snapshots,
                commands,
                scan: true,
                catalog,
                scroll,
            }));
            cx.notify()
        } else {
            self.enqueue(requests, cx)
        }
    }
    fn accept_review(&mut self, review: Review, cx: &mut Context<Self>) {
        let same = validation::unchanged_catalog(&review.catalog, self.catalog.as_ref())
            && review
                .requests
                .iter()
                .zip(&review.snapshots)
                .all(|(req, expected)| {
                    self.request_available(req)
                        && self.target_row(req).map(Snapshot::from) == *expected
                });
        if !same {
            return self.changed_target(cx);
        }
        self.enqueue_options(review.requests, review.scan, cx);
    }
    pub(crate) fn cancel(&mut self, id: u64, cx: &mut Context<Self>) {
        match self.tasks.iter().find(|t| t.id == id).map(|t| t.phase) {
            Some(Phase::Queued) => self.stop_task(id, cx),
            Some(Phase::Downloading | Phase::Running) => {
                self.dialog = Some(Dialog::Cancel(id));
                cx.notify();
            }
            _ => {}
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
            Some(Dialog::Cleanup(plan)) => self.apply_cleanup(*plan, cx),
            Some(Dialog::Cancel(id))
                if self.tasks.iter().any(|t| t.id == id && t.phase.active()) =>
            {
                self.stop_task(id, cx)
            }
            Some(Dialog::Clear) => self.purge_finished(cx),
            _ => {}
        }
        cx.notify()
    }
    fn dialog_card(&self, d: &Dialog, w: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let zh = self.zh();
        let (name, body, height, confirm, danger) = match d {
            Dialog::Import(plan) => return self.import_review(plan, w, cx),
            Dialog::Cleanup(plan) => (
                plan.heading(self.zh()),
                self.cleanup_review(plan, cx),
                476.,
                true,
                plan.permanent(),
            ),
            Dialog::Text { heading, text, .. } => {
                let output = col().child(
                    div()
                        .flex_none()
                        .p(px(12.))
                        .rounded(px(7.))
                        .bg(p.inset)
                        .font_family(if cfg!(windows) { "Consolas" } else { "Menlo" })
                        .line_height(text_px(20.))
                        .child(Label::new(text.clone()).selectable(true)),
                );
                let height = (text.lines().count() as f32 * 22. + 175.).clamp(280., 650.);
                (heading.clone(), output, height, false, false)
            }
            Dialog::Review(review) => (
                review.heading(zh),
                self.review_body(review, p, cx),
                review.height(zh),
                true,
                review.requests.iter().any(catalog::destructive),
            ),
            Dialog::Clear => {
                let message = self.t(
                    "将删除已结束的任务、对应日志和下载记录，保留正在运行的任务和缓存文件。",
                    "Clear finished tasks, logs and transfer history. Active tasks and cached files will be kept.",
                );
                (
                    self.t("清空任务记录", "Clear task history").to_owned(),
                    col().child(message),
                    209.,
                    true,
                    true,
                )
            }
            Dialog::Cancel(id) => {
                let name = self
                    .tasks
                    .iter()
                    .find(|t| t.id == *id)
                    .map(|t| t.request.target())
                    .unwrap_or_default();
                let body = col()
                    .gap(px(10.))
                    .child(div().font_weight(FontWeight::MEDIUM).child(name))
                    .child(self.t(
                        "停止此任务不会撤销已经完成的更改。",
                        "Stopping this task leaves completed changes in place.",
                    ));
                (
                    self.t("取消任务", "Cancel task").to_owned(),
                    body,
                    226.,
                    true,
                    true,
                )
            }
        };
        let body = body.size_full().px(px(20.)).pb(px(16.));
        let content = if matches!(d, Dialog::Review(_) | Dialog::Cleanup(_)) {
            body.into_any_element()
        } else {
            body.overflow_y_scrollbar()
                .id("review-body")
                .into_any_element()
        };
        let width = if height < 240. { 435. } else { 635. };
        let short = w.viewport_size().height < p.scale.control(500.);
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
            .h(p.scale.control(if short { 49. } else { 67. }));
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
                    match d {
                        Dialog::Cleanup(plan) => plan.label(zh),
                        _ => self.t("确认", "Confirm"),
                    },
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
            .w((w.viewport_size().width - px(32.)).min(p.scale.extent(width, width - 102.)))
            .h(
                (w.viewport_size().height - px(if short { 20. } else { 54. }))
                    .min(p.scale.extent(height, height - 54.)),
            )
            .child(
                row()
                    .gap(px(9.))
                    .px(px(20.))
                    .flex_none()
                    .h(p.scale.extent(if short { 46. } else { 61. }, 28.))
                    .child(title(name).min_w_0().truncate())
                    .when(self.demo && confirm, |s| {
                        s.child(caption(self.t("交互预览", "Preview"), p).text_color(p.link))
                    }),
            )
            .child(div().flex_1().min_h_0().relative().child(content))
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
                .text_size(text_px(13.))
                .child(self.dialog_card(d, w, cx)),
        )
    }
}
