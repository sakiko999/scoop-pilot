use super::*;
use std::collections::VecDeque;

fn phase_badge(phase: Phase, zh: bool, p: Palette) -> Div {
    let (name, cn, en, color) = match phase {
        Phase::Queued => ("hourglass", "排队中", "Queued", p.secondary),
        Phase::Running => ("loader-circle", "执行中", "Running", p.link),
        Phase::Downloading => ("download", "下载中", "Downloading", p.link),
        Phase::Cancelling => ("loader-circle", "取消中", "Cancelling", p.secondary),
        Phase::Succeeded => ("circle-check", "已完成", "Completed", p.success),
        Phase::Failed => ("circle-alert", "失败", "Failed", p.danger),
        Phase::Cancelled => ("circle-x", "已取消", "Cancelled", p.secondary),
    };
    badge(name, if zh { cn } else { en }, color)
}

fn task_rows(tasks: &VecDeque<Task>, filter: Filter, query: &str, zh: bool) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    tasks
        .iter()
        .enumerate()
        .filter_map(|(ix, task)| {
            if (filter == Filter::Active && !task.phase.active())
                || (filter == Filter::Failed && task.phase != Phase::Failed)
            {
                return None;
            }
            if query.is_empty() {
                return Some(ix);
            }
            let req = &task.request;
            let search = format!(
                "{} {} {} {} {}",
                target_name(req, zh),
                req.manager.name(),
                command(req),
                request_name(req, zh),
                task.error.as_deref().unwrap_or("")
            );
            search.to_lowercase().contains(&query).then_some(ix)
        })
        .collect()
}

fn selection(tasks: &VecDeque<Task>, rows: &[usize], id: Option<u64>) -> Option<usize> {
    rows.iter()
        .position(|ix| Some(tasks[*ix].id) == id)
        .or_else(|| {
            rows.iter().position(|ix| {
                let phase = tasks[*ix].phase;
                phase.active() && phase != Phase::Queued
            })
        })
        .or_else(|| (!rows.is_empty()).then_some(0))
}

impl Pilot {
    pub(crate) fn tasks_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let p = self.palette(cx);
        let zh = self.zh();
        let filter = self.transfers.filter;
        let rows = task_rows(&self.tasks, filter, &self.query, zh);
        let active = self.tasks.iter().filter(|task| task.phase.active()).count();
        let finished = active < self.tasks.len();
        let selected = selection(&self.tasks, &rows, self.transfers.task);
        let mut controls = row().gap(px(2.)).rounded(px(7.)).bg(p.inset).p(px(2.));
        for (mode, id, label) in [
            (
                Filter::Active,
                "task-filter-active",
                self.t("进行中", "Active"),
            ),
            (Filter::All, "task-filter-all", self.t("全部", "All")),
            (
                Filter::Failed,
                "task-filter-failed",
                self.t("失败", "Failed"),
            ),
        ] {
            let kind = if mode == filter {
                Kind::Selected
            } else {
                Kind::Quiet
            };
            controls = controls.child(
                button(id, label, kind, p)
                    .h(p.scale.control(28.))
                    .control_id(id)
                    .aria_selected(mode == filter)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.transfers.filter = mode;
                        this.transfers.reveal = true;
                        cx.notify();
                    })),
            );
        }
        let clear = labelled(
            tool("clear-history", "trash", p),
            self.t("清空已结束的任务记录", "Clear finished tasks"),
        )
        .control_id("clear-history")
        .when(finished, |el| {
            el.on_click(cx.listener(|this, _, _, cx| this.clear_history(cx)))
        })
        .when(!finished, |el| el.opacity(0.4).cursor_default());
        let layout = self.layout(window);
        let single = layout.capacity() < 690.;
        let show_queue = !single || self.transfers.show_list;
        let toolbar = toolbar(p)
            .when(single && selected.is_some(), |s| {
                s.child(self.list_switch(p, cx))
            })
            .when(layout.capacity() >= 370., |s| {
                s.child(title(self.t("任务", "Tasks")))
            })
            .child(spacer())
            .child(controls)
            .child(clear);
        let width = if single {
            layout.content
        } else {
            (layout.content * 0.34).clamp(p.scale.scaled(290.), p.scale.scaled(480.))
        };
        let queue = col()
            .w(px(width))
            .flex_none()
            .h_full()
            .border_r_1()
            .border_color(p.border)
            .child(
                row()
                    .flex_none()
                    .h(p.scale.control(46.))
                    .px(px(16.))
                    .gap(px(10.))
                    .border_b_1()
                    .border_color(p.divider)
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.t("任务队列", "Task queue")),
                    )
                    .child(caption(
                        format!("{} {}", active, self.t("项进行中", "active")),
                        p,
                    )),
            );
        let body = div().flex().flex_1().min_h_0().w_full();
        let body = if let Some(row) = selected {
            self.transfers.reveal_selection(row);
            let task = &self.tasks[rows[row]];
            // The open detail already shows this outcome. A second success
            // notice with a link to itself would cover most of a magnified log.
            if (!single || !show_queue)
                && self
                    .toast
                    .as_ref()
                    .is_some_and(|toast| !toast.failed && toast.task == Some(task.id))
            {
                self.toast = None;
            }
            if self.transfers.log_task != Some(task.id) {
                self.transfers.log = ScrollHandle::new();
                self.transfers.log_task = Some(task.id);
            }
            let handle = &self.transfers.list;
            let entries = uniform_list(
                "task-entries",
                rows.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|index| {
                            let task = this.tasks.get(rows[index])?;
                            Some(this.task_tile(task, index == row, p, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(handle)
            .size_full();
            body.when(show_queue, |body| {
                body.child(
                    queue.child(
                        div()
                            .relative()
                            .flex_1()
                            .min_h_0()
                            .child(entries)
                            .child(Scrollbar::vertical(handle).viewport_from_layout()),
                    ),
                )
            })
            .when(!single || !show_queue, |body| {
                body.child(self.task_details(task, p, cx))
            })
        } else {
            let idle = filter == Filter::Active && active == 0 && !self.tasks.is_empty();
            let no_rows = if self.tasks.is_empty() {
                empty(
                    "list-todo",
                    self.t("暂无任务", "No tasks yet"),
                    self.t(
                        "本次会话的安装、更新和维护记录会显示在这里。",
                        "Installs, updates and maintenance from this session will appear here.",
                    ),
                    p,
                )
                .child(self.browse_control(p, cx))
            } else {
                let message = if idle {
                    self.t("没有进行中的任务", "No active tasks")
                } else {
                    self.t("没有匹配的任务", "No matching tasks")
                };
                empty("list-todo", message, "", p).child(
                    button(
                        "show-all",
                        format!(
                            "{} ({})",
                            self.t("查看全部任务", "View all tasks"),
                            self.tasks.len()
                        ),
                        Kind::Normal,
                        p,
                    )
                    .control_id("show-all")
                    .on_click(cx.listener(|this, _, window, cx| {
                        // Keep an explicitly chosen task pinned after it leaves
                        // the active filter, even if another task was queued later.
                        this.transfers.filter = Filter::All;
                        this.transfers.reveal = true;
                        this.set_query("", window, cx);
                    })),
                )
            };
            body.child(queue.child(empty_panel("empty-task-list", no_rows)))
                .when(!single, |b| {
                    b.child(empty_panel(
                        "empty-task-details",
                        empty(
                            "square-terminal",
                            self.t("任务详情", "Task details"),
                            self.t(
                                "选中任务查看下载进度、执行结果和命令输出。",
                                "Select a task for progress, results and command output.",
                            ),
                            p,
                        ),
                    ))
                })
        };

        col()
            .size_full()
            .child(toolbar)
            .child(body)
            .into_any_element()
    }

    fn task_tile(
        &self,
        task: &Task,
        selected: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let id = task.id;
        let req = &task.request;
        let zh = self.zh();
        let name = target_name(req, zh);
        let description = format!(
            "{} · {} · {}",
            req.manager.name(),
            request_name(req, zh),
            clock(task.created)
        );
        let glyph = match req.action.package_id() {
            Some(id) => package_icon(
                id,
                id.rsplit('/')
                    .next()
                    .unwrap_or(id)
                    .trim_end_matches("@global"),
                25.,
            ),
            None => icon("list-restart", 24., p.secondary).into_any_element(),
        };
        row()
            .id(("task", id))
            .control_id(format!("task-{id}"))
            .role(Role::Button)
            .tab_index(0)
            .aria_label(format!("{name} · {description}"))
            .aria_selected(selected)
            .h(p.scale.extent(66., 40.))
            .w_full()
            .pr(px(17.))
            .gap(px(11.))
            .border_b_1()
            .border_color(p.divider)
            .cursor_pointer()
            .when(selected, |el| el.bg(p.selected))
            .when(!selected, |el| el.hover(move |s| s.bg(p.hover)))
            .focus_visible(move |s| s.border_color(p.accent))
            .child(
                div()
                    .w(px(3.))
                    .h(px(38.))
                    .rounded_full()
                    .when(selected, |el| el.bg(p.accent)),
            )
            .child(glyph)
            .child(
                col()
                    .min_w_0()
                    .flex_1()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate()
                            .child(name),
                    )
                    .child(caption(description, p)),
            )
            .child(phase_badge(task.phase, zh, p))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.transfers.task = Some(id);
                this.transfers.show_list = false;
                cx.notify();
            }))
    }

    fn task_details(&self, task: &Task, p: Palette, cx: &Context<Self>) -> Div {
        let id = task.id;
        let zh = self.zh();
        let req = &task.request;
        let name = format!(
            "{} · {} · {}",
            req.manager.name(),
            request_name(req, zh),
            target_name(req, zh)
        );
        let mut heading = row()
            .w_full()
            .flex_none()
            .h(p.scale.control(56.))
            .gap(px(10.))
            .child(labelled(
                div()
                    .id("task-title")
                    .min_w_0()
                    .flex_1()
                    .text_size(text_px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .truncate()
                    .child(name.clone()),
                name,
            ));
        if task.phase.active() {
            heading = heading.child(self.cancel_control(task, p, cx));
        } else if matches!(task.phase, Phase::Failed | Phase::Cancelled) {
            let ready = self.ready(req.manager);
            let request = req.clone();
            heading = heading.child(
                button("retry-task", self.t("重试", "Retry"), Kind::Normal, p)
                    .control_id("retry-task")
                    .child(icon("rotate-cw", 14., p.secondary))
                    .when(!ready, |el| el.opacity(0.45).cursor_default())
                    .when(ready, |el| {
                        el.on_click(cx.listener(move |this, _, window, cx| {
                            this.retry_task(request.clone(), window, cx);
                        }))
                    }),
            );
        }
        let summary = row()
            .w_full()
            .flex_none()
            .gap(px(10.))
            .flex_wrap()
            .text_size(text_px(12.))
            .text_color(p.secondary)
            .child(phase_badge(task.phase, zh, p))
            .when(
                !task.phase.active()
                    && matches!(req.action, scoop_engine::Action::Uninstall { .. }),
                |s| {
                    s.child(
                        button(
                            "scan-task",
                            self.t("扫描残留", "Scan leftovers"),
                            Kind::Normal,
                            p,
                        )
                        .control_id("scan-task")
                        .child(icon("scan-search", 14., p.secondary))
                        .on_click(cx.listener(move |this, _, w, cx| this.scan_task(id, w, cx))),
                    )
                },
            )
            .when_some(task.started, |el, start| {
                el.child(format!("{} {}", self.t("开始", "Started"), clock(start)))
            })
            .when_some(task.finished, |el, end| {
                el.child(format!("{} {}", self.t("结束", "Finished"), clock(end)))
            })
            .when_some(task.started.zip(task.finished), |el, (start, end)| {
                el.child(format!("{:.1} s", end.saturating_sub(start) as f64 / 1000.))
            });

        let detail = col()
            .id(("task-detail", id))
            .h_full()
            .flex_1()
            .min_w_0()
            .px(px(18.))
            .pb(px(18.))
            .child(heading)
            .child(summary)
            .when(!task.downloads.is_empty(), |el| {
                let target = self.t("查看下载详情", "Download details");
                let progress = task.progress.as_ref();
                el.child(
                    col()
                        .flex_none()
                        .gap(px(5.))
                        .mt(px(9.))
                        .child(
                            row()
                                .gap(px(6.))
                                .child(icon("download", 16., p.secondary))
                                .when(progress.is_some(), |el| {
                                    el.child(caption(progress_text(progress, ""), p).min_w_0())
                                })
                                .child(spacer())
                                .child(
                                    button("view-download", target, Kind::Quiet, p)
                                        .control_id("view-download")
                                        .text_color(p.link)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.go(Page::Downloads, window, cx);
                                            this.transfers.focus_download(id);
                                            cx.notify();
                                        })),
                                ),
                        )
                        .when(task.phase == Phase::Downloading, |el| {
                            el.child(progress_bar(
                                progress,
                                self.t("下载进度", "Download progress"),
                                p,
                            ))
                        }),
                )
            })
            .when_some(task.error.as_ref(), |el, error| {
                el.child(
                    row()
                        .mt(px(12.))
                        .flex_none()
                        .gap(px(8.))
                        .rounded(px(6.))
                        .bg(p.danger.opacity(0.08))
                        .px(px(12.))
                        .py(px(9.))
                        .text_color(p.danger)
                        .child(icon("circle-alert", 15., p.danger))
                        .child(labelled(
                            div()
                                .id("error")
                                .min_w_0()
                                .flex_1()
                                .truncate()
                                .child(error.clone()),
                            error.clone(),
                        )),
                )
            })
            .child(self.task_output(task, p, cx).min_h(text_px(142.)))
            .overflow_y_scrollbar();
        col().min_w_0().min_h_0().flex_1().child(detail)
    }

    fn task_output(&self, task: &Task, p: Palette, cx: &Context<Self>) -> Div {
        let logs = task
            .logs
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join("\n");
        let populated = !logs.is_empty();
        let content = if populated {
            logs.clone()
        } else {
            self.t("等待执行…", "Waiting…").to_owned()
        };
        let scroll = &self.transfers.log;
        // Scroll offsets are negative. Read the previous layout before
        // appending text so scrolling up suspends automatic following.
        let following = scroll.max_offset().y + scroll.offset().y <= px(12.);
        if following {
            scroll.scroll_to_bottom();
        }
        let controls = row()
            .w_full()
            .flex_none()
            .h(p.scale.control(46.))
            .mt(px(14.))
            .gap(px(8.))
            .border_t_1()
            .border_color(p.divider)
            .child(icon("square-terminal", 17., p.secondary))
            .child(self.t("命令输出", "Command output"))
            .child(spacer())
            .when(!following, |el| {
                el.child(
                    labelled(
                        tool("follow-log", "arrow-down-to-line", p),
                        self.t("回到最新输出", "Jump to latest output"),
                    )
                    .control_id("follow-log")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.transfers.log.scroll_to_bottom();
                        cx.notify();
                    })),
                )
            })
            .child(
                labelled(tool("copy-log", "copy", p), self.t("复制日志", "Copy log"))
                    .control_id("copy-log")
                    .when(!populated, |el| el.opacity(0.4).cursor_default())
                    .when(populated, |el| {
                        el.on_click(cx.listener(move |this, _, _, cx| this.copy(logs.clone(), cx)))
                    }),
            );
        let output = div()
            .id(("task-log", task.id))
            .control_id("task-log")
            .role(Role::Log)
            .aria_label(self.t("命令输出", "Command output"))
            .relative()
            .flex_1()
            .min_h_0()
            .min_w_0()
            .rounded(px(6.))
            .bg(rgb(if p.dark { 0x191b1e } else { 0x1f252e }))
            .track_scroll(scroll)
            .overflow_y_scroll()
            .child(
                div().w_full().p(px(14.)).child(
                    Label::new(content)
                        .selectable(true)
                        .text_color(rgb(0xd3e2f2))
                        .text_size(text_px(12.5))
                        .line_height(text_px(21.))
                        .font_family(if cfg!(target_os = "windows") {
                            "Consolas"
                        } else {
                            "Menlo"
                        }),
                ),
            )
            .vertical_scrollbar(scroll);
        col().min_h_0().flex_1().child(controls).child(output)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoop_engine::{Action, ManagerId};

    fn job(id: u64, manager: ManagerId, phase: Phase) -> Task {
        let mut job = Task::new(id, Action::Install { id: "tool".into() }.on(manager));
        job.phase = phase;
        job
    }

    #[test]
    fn active_filter_follows_the_running_job_until_a_row_is_chosen() {
        let queue = VecDeque::from([
            job(7, ManagerId::Npm, Phase::Failed),
            job(6, ManagerId::Npm, Phase::Queued),
            job(5, ManagerId::Cargo, Phase::Running),
            job(4, ManagerId::Cargo, Phase::Cancelled),
        ]);
        let active = task_rows(&queue, Filter::Active, "", false);
        assert_eq!(active, [1, 2]);
        assert_eq!(selection(&queue, &active, None), Some(1));
        assert_eq!(selection(&queue, &active, Some(6)), Some(0));
        assert_eq!(selection(&queue, &active, Some(4)), Some(1));
        let all = task_rows(&queue, Filter::All, "", true);
        assert_eq!(selection(&queue, &all, Some(4)), Some(3));
    }

    #[test]
    fn manager_and_error_search_respect_the_phase_filter() {
        let mut failed = job(3, ManagerId::Cargo, Phase::Failed);
        failed.error = Some("checksum mismatch".into());
        let queue = VecDeque::from([failed, job(2, ManagerId::Npm, Phase::Running)]);
        assert_eq!(task_rows(&queue, Filter::All, "  NPM  ", true), [1]);
        assert_eq!(task_rows(&queue, Filter::Failed, "CHECKSUM", false), [0]);
        let empty = task_rows(&queue, Filter::Failed, "npm", true);
        assert_eq!(selection(&queue, &empty, Some(3)), None);
    }
}
