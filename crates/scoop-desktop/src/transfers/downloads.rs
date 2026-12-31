use super::*;
use std::{
    collections::VecDeque,
    time::{SystemTime, UNIX_EPOCH},
};

#[derive(Clone, Copy)]
struct Entry {
    task: usize,
    download: usize,
    key: (u64, u64),
    started: u64,
}

fn entries(tasks: &VecDeque<Task>, query: &str, zh: bool) -> Vec<Entry> {
    let query = query.trim().to_lowercase();
    let mut list = Vec::new();
    for (task, job) in tasks.iter().enumerate() {
        if job.downloads.is_empty() {
            continue;
        }
        let request = &job.request;
        let prefix = if query.is_empty() {
            String::new()
        } else {
            format!("{} {}", target_name(request, zh), request.manager.name())
        };
        for (download, file) in job.downloads.iter().enumerate() {
            if !query.is_empty() {
                let haystack = format!("{prefix} {} {}", file.file, transport(file));
                if !haystack.to_lowercase().contains(&query) {
                    continue;
                }
            }
            list.push(Entry {
                task,
                download,
                key: (job.id, file.id),
                started: file.started,
            });
        }
    }
    list.sort_by_key(|e| std::cmp::Reverse(e.started));
    list
}

fn selection(list: &[Entry], selected: Option<(u64, u64)>, origin: Option<u64>) -> Option<usize> {
    list.iter()
        .position(|e| Some(e.key) == selected)
        .or_else(|| list.iter().position(|e| Some(e.key.0) == origin))
        .or_else(|| (!list.is_empty()).then_some(0))
}

fn transport(download: &Download) -> String {
    if download.via_proxy {
        format!("{} · GHProxy", download.transport)
    } else {
        download.transport.into()
    }
}

fn file_badge(state: DownloadState, zh: bool, p: Palette) -> Div {
    let (glyph, cn, en, color) = match state {
        DownloadState::Downloading => ("download", "下载中", "Downloading", p.link),
        DownloadState::Verifying => ("loader-circle", "校验中", "Verifying", p.link),
        DownloadState::Verified => ("circle-check", "已校验", "Verified", p.success),
        DownloadState::Failed => ("circle-alert", "失败", "Failed", p.danger),
        DownloadState::Cancelled => ("circle-x", "已取消", "Cancelled", p.secondary),
    };
    badge(glyph, if zh { cn } else { en }, color)
}

impl Pilot {
    pub(crate) fn downloads_page(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette(cx);
        let list = entries(&self.tasks, &self.query, self.zh());
        let selected = selection(&list, self.transfers.transfer, self.transfers.origin);
        let key = selected.map(|index| list[index].key);
        if self.transfers.displayed != key {
            self.transfers.chart = chart::Chart::default();
            self.transfers.displayed = key;
        }
        let layout = self.layout(window);
        let single = layout.capacity() < 690.;
        let show_queue = !single || self.transfers.show_list;
        let mut controls = toolbar(p)
            .when(single && selected.is_some(), |s| {
                s.child(self.list_switch(p, cx))
            })
            .child(title(self.t("下载", "Downloads")))
            .child(spacer());
        let body = if let Some(index) = selected {
            let entry = list[index];
            self.transfers.reveal_selection(index);
            let task = &self.tasks[entry.task];
            let download = &task.downloads[entry.download];
            if task.phase.active()
                && matches!(
                    download.state,
                    DownloadState::Downloading | DownloadState::Verifying
                )
            {
                controls = controls.child(self.cancel_control(task, p, cx));
            }
            let width = if single {
                layout.content
            } else {
                (layout.content * 0.28).clamp(p.scale.scaled(237.), p.scale.scaled(390.))
            };
            let session_header = row()
                .h(p.scale.control(42.))
                .flex_none()
                .px(px(16.))
                .gap(px(9.))
                .text_size(text_px(13.))
                .text_color(p.secondary)
                .child(self.t("本次会话", "This session"))
                .child(caption(list.len().to_string(), p));
            let handle = &self.transfers.list;
            let items = uniform_list(
                "transfer-entries",
                list.len(),
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|ix| {
                            let entry = list[ix];
                            let task = this.tasks.get(entry.task)?;
                            let download = task.downloads.get(entry.download)?;
                            Some(this.transfer_tile(task, download, ix == index, p, cx))
                        })
                        .collect::<Vec<_>>()
                }),
            )
            .track_scroll(handle)
            .size_full();
            let sidebar = col()
                .h_full()
                .w(px(width))
                .flex_none()
                .border_r_1()
                .bg(p.inset)
                .border_color(p.border)
                .child(session_header)
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_h_0()
                        .child(items)
                        .child(Scrollbar::vertical(handle).viewport_from_layout()),
                );
            div()
                .flex()
                .min_h_0()
                .flex_1()
                .w_full()
                .when(show_queue, |s| s.child(sidebar))
                .when(!single || !show_queue, |s| {
                    s.child(self.transfer_detail(entry, window, cx))
                })
        } else if self.query.trim().is_empty() {
            empty_panel("empty-downloads", empty("download",self.t("本次会话暂无下载记录","No downloads this session"),
                self.t("通过 MDM 或 curl 下载文件时，可在这里查看实时速度和进度。包管理器自行下载时，请查看任务日志。",
                    "Live speed and progress appear here for MDM and curl transfers. Check the task log for manager-native downloads."),p)
                .child(self.browse_control(p,cx)))
        } else {
            empty_panel(
                "empty-download-search",
                empty(
                    "search",
                    self.t("没有匹配的下载", "No matching downloads"),
                    self.t(
                        "试试文件名、包名或下载器。",
                        "Try a file, package or downloader name.",
                    ),
                    p,
                )
                .child(
                    button(
                        "clear-download-search",
                        self.t("清空搜索", "Clear search"),
                        Kind::Normal,
                        p,
                    )
                    .control_id("clear-download-search")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.transfers.reveal = true;
                        this.set_query("", window, cx);
                    })),
                ),
            )
        };
        let label = if key.is_some() {
            self.t("查看任务日志", "View task log")
        } else {
            self.t("查看任务", "View tasks")
        };
        let jump = button("view-task-log", "", Kind::Normal, p)
            .control_id("view-task-log")
            .aria_label(label)
            .child(icon(
                if key.is_some() {
                    "square-terminal"
                } else {
                    "list-todo"
                },
                16.,
                p.secondary,
            ))
            .when(layout.capacity() >= 385., |b| b.child(label))
            .when(layout.capacity() < 385., |b| {
                labelled(b.size(px(36.)).px_0(), label)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.go(Page::Tasks, window, cx);
                if let Some((id, _)) = key {
                    this.transfers.focus_task(id);
                    cx.notify();
                }
            }));
        col()
            .size_full()
            .child(controls.child(jump))
            .child(body)
            .into_any_element()
    }

    fn transfer_tile(
        &self,
        task: &Task,
        file: &Download,
        selected: bool,
        p: Palette,
        cx: &Context<Self>,
    ) -> Div {
        let key = (task.id, file.id);
        let name = target_name(&task.request, self.zh());
        let source = format!("{} · {}", task.request.manager.name(), transport(file));
        let id = format!("transfer-{}-{}", task.id, file.id);
        let item = col()
            .id(id.clone())
            .control_id(id)
            .role(Role::Button)
            .aria_label(format!("{} · {} · {}", name, file.file, source))
            .aria_selected(selected)
            .tab_index(0)
            .border_1()
            .border_color(gpui::transparent_black())
            .rounded(px(7.))
            .p(px(10.))
            .gap(px(4.))
            .w_full()
            .min_w_0()
            .cursor_pointer()
            .when(selected, |el| el.bg(p.selected))
            .when(!selected, |el| el.hover(move |s| s.bg(p.hover)))
            .focus_visible(move |s| s.border_color(p.accent))
            .child(
                row()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .truncate()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(name),
                    )
                    .child(file_badge(file.state, self.zh(), p)),
            )
            .child(caption(file.file.clone(), p))
            .child(
                row()
                    .gap(px(6.))
                    .child(caption(source, p).min_w_0().flex_1())
                    .child(caption(clock(file.started), p).flex_none()),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.transfers.transfer = Some(key);
                this.transfers.show_list = false;
                cx.notify();
            }));
        div()
            .w_full()
            .h(p.scale.extent(91., 58.))
            .px(px(8.))
            .child(item)
    }

    fn transfer_detail(
        &mut self,
        entry: Entry,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.palette(cx);
        let zh = self.zh();
        let task = &self.tasks[entry.task];
        let file = &task.downloads[entry.download];
        let progress = file.progress.as_ref();
        let samples = self.samples(task.id, file.id);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis() as u64;
        let readings = Readings::new(
            file.state,
            file.elapsed,
            now.saturating_sub(file.started),
            progress,
            samples.last(),
        );
        let elapsed = readings.elapsed;
        let series = Series::new(samples, elapsed);
        let layout = self.layout(window);
        let compact = p.scale.capacity(layout.height) < 660. || layout.capacity() < 860.;
        let gap = if compact { 12. } else { 21. };
        let chart = if series.points.is_empty() {
            let message = if file.peak.is_some() {
                self.t(
                    "最近 60 秒没有速度样本",
                    "No speed samples in the last 60 seconds",
                )
            } else if readings.active {
                self.t(
                    "正在等待下载器上报速度…",
                    "Waiting for the downloader to report speed…",
                )
            } else {
                self.t("这次传输没有速度样本", "No speed samples for this transfer")
            };
            row()
                .justify_center()
                .flex_1()
                .min_h(px(100.))
                .bg(p.inset)
                .rounded(px(6.))
                .text_color(p.muted)
                .child(message)
                .into_any_element()
        } else {
            self.transfers.chart.view(series, p, zh, window, cx)
        };

        let identity = format!(
            "{} · {} · {} · {}",
            target_name(&task.request, zh),
            task.request.manager.name(),
            transport(file),
            clock(file.started)
        );
        let head = col()
            .flex_none()
            .gap(px(4.))
            .child(
                row()
                    .gap(px(12.))
                    .child(labelled(
                        div()
                            .id("transfer-filename")
                            .role(Role::Heading)
                            .text_size(text_px(18.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(file.file.clone()),
                        file.file.clone(),
                    ))
                    .child(file_badge(file.state, zh, p)),
            )
            .child(labelled(
                div()
                    .id("transfer-info")
                    .text_size(text_px(13.))
                    .text_color(p.secondary)
                    .truncate()
                    .child(identity.clone()),
                identity,
            ));
        let unknown = if readings.active {
            self.t("大小未知", "Size unknown")
        } else {
            ""
        };
        let progress_info = col()
            .flex_none()
            .gap(px(8.))
            .child(
                row()
                    .text_size(text_px(13.))
                    .text_color(p.secondary)
                    .child(progress_text(progress, unknown))
                    .child(spacer())
                    .when_some(fraction(progress), |el, (_, label)| {
                        el.child(
                            div()
                                .text_color(p.link)
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(label),
                        )
                    }),
            )
            .when(
                readings.active || progress.is_some_and(|r| r.total.unwrap_or_default() > 0),
                |el| {
                    el.child(progress_bar(
                        progress,
                        self.t("下载进度", "Download progress"),
                        p,
                    ))
                },
            );

        let span = if elapsed >= WINDOW_MS {
            self.t("最近 60 秒", "Last 60 seconds")
        } else {
            self.t("本次传输", "This transfer")
        };
        let speed = col()
            .flex_1()
            .min_h(p.scale.extent(192., 128.))
            .gap(px(if compact { 9. } else { 17. }))
            .border_y_1()
            .border_color(p.divider)
            .py(px(if compact { 10. } else { 18. }))
            .child(
                row()
                    .gap(px(8.))
                    .min_h(p.scale.control(24.))
                    .flex_wrap()
                    .flex_none()
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(self.t("下载速度", "Download speed")),
                    )
                    .when(layout.capacity() >= 430., |s| s.child(caption(span, p)))
                    .child(spacer())
                    .when(readings.active, |el| {
                        el.child(
                            div()
                                .text_color(p.link)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(text_px(if compact { 14. } else { 17. }))
                                .child(rate(readings.speed)),
                        )
                    }),
            )
            .child(chart);
        let stat = |label: &'static str, text: String| {
            col()
                .min_w(text_px(91.))
                .flex_1()
                .gap(px(5.))
                .child(caption(label, p))
                .child(
                    div()
                        .text_size(text_px(if compact { 13. } else { 15. }))
                        .font_weight(FontWeight::SEMIBOLD)
                        .whitespace_nowrap()
                        .child(text),
                )
        };
        let stats = row()
            .id("transfer-stats")
            .control_id("transfer-stats")
            .w_full()
            .flex_wrap()
            .flex_none()
            .gap(px(if compact { 6. } else { 12. }))
            .child(stat(self.t("平均速度", "Average"), rate(readings.average)))
            .child(stat(self.t("峰值速度", "Peak"), rate(file.peak)))
            .child(stat(
                self.t("连接数", "Connections"),
                readings
                    .connections
                    .map_or_else(|| "—".into(), |v| v.to_string()),
            ))
            .child(stat(
                self.t("传输用时", "Elapsed"),
                if elapsed < 10_000 {
                    format!("{:.2} s", elapsed as f64 / 1_000.)
                } else {
                    duration(elapsed)
                },
            ))
            .when(readings.active, |el| {
                el.child(stat(
                    self.t("预计剩余", "Remaining"),
                    readings.remaining.map_or_else(|| "—".into(), duration),
                ))
            });
        col()
            .id("transfer-details")
            .min_w_0()
            .flex_1()
            .h_full()
            .gap(px(gap))
            .px(px(if compact {
                18.
            } else {
                (f32::from(window.viewport_size().width) * 0.024).clamp(20., 40.)
            }))
            .py(px(if compact { 14. } else { 25. }))
            .child(head)
            .child(progress_info)
            .child(speed)
            .child(stats)
            .overflow_y_scrollbar()
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use scoop_engine::{Action, ManagerId};

    fn task(id: u64, name: &str, times: &[u64]) -> Task {
        let mut task = Task::new(id, Action::Install { id: name.into() }.on(ManagerId::Scoop));
        for (ix, started) in times.iter().enumerate() {
            let mut d = Download::new(ix as u64 + 1, "shared.zip".into(), "curl", ix == 0);
            d.started = *started;
            task.downloads.push_front(d);
        }
        task
    }

    #[test]
    fn retry_keeps_an_inspected_file_distinct_from_other_tasks_and_attempts() {
        let queue = VecDeque::from([task(2, "alpha", &[20]), task(1, "beta", &[10, 15, 15])]);
        let list = entries(&queue, "", false);
        assert_eq!(
            list.iter().map(|e| e.key).collect::<Vec<_>>(),
            [(2, 1), (1, 3), (1, 2), (1, 1)]
        );
        assert_eq!(selection(&list, None, None), Some(0));
        assert_eq!(selection(&list, None, Some(1)), Some(1));
        assert_eq!(selection(&list, Some((1, 1)), Some(1)), Some(3));
        assert_eq!(selection(&list, Some((2, 1)), Some(1)), Some(0));
    }

    #[test]
    fn filter_by_package_transport_or_filename_without_losing_identity() {
        let queue = VecDeque::from([task(2, "alpha", &[20]), task(1, "beta", &[10, 15])]);
        let filtered = entries(&queue, "  Beta ", true);
        assert_eq!(filtered.len(), 2);
        assert_eq!(selection(&filtered, Some((1, 1)), None), Some(1));
        assert_eq!(entries(&queue, "ghproxy", false).len(), 2);
        assert_eq!(entries(&queue, "Shared.Zip", false).len(), 3);
        assert_eq!(entries(&queue, "SCOOP", true).len(), 3);
        assert_eq!(
            selection(&entries(&queue, "missing", true), Some((2, 1)), None),
            None
        );
    }
}
