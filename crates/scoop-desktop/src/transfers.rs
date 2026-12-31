//! Task execution and per-file transfers share identity, but not state. A
//! verified copy can be followed by a failed installation or an explicit retry.
mod chart;
mod downloads;
mod tasks;
mod telemetry;

use crate::{
    Page, Pilot,
    catalog::{command, request_name, target_name},
    ui::*,
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Hsla, Role, ScrollHandle, ScrollStrategy, Stateful,
    UniformListScrollHandle, Window, div, prelude::*, px, relative, rgb, uniform_list,
};
use gpui_component::{
    label::Label,
    scroll::{ScrollableElement as _, Scrollbar},
};
use scoop_engine::{Download, DownloadState, Phase, Progress, Task};
use telemetry::{Readings, Series, WINDOW_MS, duration, fraction, progress_text, rate};
use time::{OffsetDateTime, UtcOffset};

#[derive(Default, PartialEq, Eq, Clone, Copy)]
enum Filter {
    #[default]
    Active,
    All,
    Failed,
}

#[derive(Default)]
pub(crate) struct Transfers {
    filter: Filter,
    task: Option<u64>,
    // From a task, follow its latest attempt until the user picks one.
    origin: Option<u64>,
    transfer: Option<(u64, u64)>,
    displayed: Option<(u64, u64)>,
    chart: chart::Chart,
    reveal: bool,
    show_list: bool,
    list: UniformListScrollHandle,
    log: ScrollHandle,
    log_task: Option<u64>,
}

impl Transfers {
    pub(crate) fn reset(&mut self, page: Page) {
        if matches!(page, Page::Tasks | Page::Downloads) {
            *self = Self::default();
        }
    }

    pub(crate) fn focus_task(&mut self, id: u64) {
        self.filter = Filter::All;
        self.task = Some(id);
        self.reveal = true;
    }

    pub(crate) fn focus_download(&mut self, task_id: u64) {
        self.transfer = None;
        self.origin = Some(task_id);
        self.reveal = true;
    }

    fn reveal_selection(&mut self, index: usize) {
        if self.reveal {
            self.list.scroll_to_item(index, ScrollStrategy::Center);
            self.reveal = false;
        }
    }
}

fn clock(timestamp: u64) -> String {
    let Ok(time) = OffsetDateTime::from_unix_timestamp_nanos(i128::from(timestamp) * 1_000_000)
    else {
        return "—".into();
    };
    let time = time.to_offset(UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC));
    format!(
        "{:02}:{:02}:{:02}",
        time.hour(),
        time.minute(),
        time.second()
    )
}

fn badge(name: &'static str, text: &'static str, color: Hsla) -> Div {
    row()
        .gap(px(5.))
        .flex_shrink_0()
        .whitespace_nowrap()
        .text_size(text_px(12.))
        .text_color(color)
        .child(icon(name, 14., color))
        .child(text)
}

fn empty(glyph: &'static str, title: &'static str, message: &'static str, p: Palette) -> Div {
    col()
        .gap(px(12.))
        .items_center()
        .justify_center()
        .p(px(18.))
        .text_center()
        .child(icon(glyph, 32., p.muted))
        .child(
            div()
                .text_size(text_px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(title),
        )
        .when(!message.is_empty(), |el| {
            el.child(
                div()
                    .max_w(text_px(442.))
                    .text_size(text_px(13.))
                    .text_color(p.secondary)
                    .child(message),
            )
        })
}

fn progress_bar(progress: Option<&Progress>, label: &'static str, p: Palette) -> Stateful<Div> {
    // If the total is unknown, the bytes and status remain visible but we
    // intentionally leave the track indeterminate.
    div()
        .id("download-progress")
        .control_id("download-progress")
        .role(Role::ProgressIndicator)
        .aria_label(label)
        .w_full()
        .h(px(6.))
        .flex_none()
        .rounded_full()
        .overflow_hidden()
        .bg(p.border)
        .when_some(fraction(progress), |el, (ratio, text)| {
            el.aria_min_numeric_value(0.)
                .aria_max_numeric_value(1.)
                .aria_numeric_value(ratio.into())
                .aria_value(text)
                .child(
                    div()
                        .h_full()
                        .w(relative(ratio))
                        .rounded_full()
                        .bg(p.accent),
                )
        })
}

impl Pilot {
    fn list_switch(&self, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let (glyph, label) = if self.transfers.show_list {
            ("arrow-left", self.t("返回详情", "Back to details"))
        } else if self.page == Page::Downloads {
            ("list", self.t("下载列表", "Downloads list"))
        } else {
            ("list-todo", self.t("任务队列", "Task queue"))
        };
        labelled(tool("transfer-list", glyph, p).size(px(36.)), label)
            .control_id("transfer-list")
            .aria_expanded(self.transfers.show_list)
            .on_click(cx.listener(|this, _, _, cx| {
                this.transfers.show_list = !this.transfers.show_list;
                this.transfers.reveal = true;
                cx.notify();
            }))
    }

    fn cancel_control(&self, task: &Task, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        let id = task.id;
        let disabled = task.phase == Phase::Cancelling;
        let label = self.t("取消任务", "Cancel task");
        button("cancel-task", "", Kind::Normal, p)
            .control_id("cancel-task")
            .aria_label(label)
            .child(icon("square", 14., p.secondary))
            .child(label)
            .when(disabled, |el| el.opacity(0.45).cursor_default())
            .when(!disabled, |el| {
                el.on_click(cx.listener(move |this, _, _, cx| this.cancel(id, cx)))
            })
    }

    fn browse_control(&self, p: Palette, cx: &Context<Self>) -> Stateful<Div> {
        button(
            "browse-packages",
            self.t("浏览软件包", "Browse packages"),
            Kind::Normal,
            p,
        )
        .control_id("browse-packages")
        .on_click(cx.listener(|this, _, window, cx| this.browse(window, cx)))
    }
}
