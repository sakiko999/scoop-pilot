//! The chart is drawn into the GPUI scene. Its hit area and its curves share
//! the same measured bounds, including after a resize or DPI change.
use super::telemetry::{Series, rate};
use crate::{
    Pilot,
    catalog::bytes,
    ui::{ControlId, Palette, col, row, text_px},
};
use gpui::{
    AccessibleAction, AnyElement, Bounds, CursorStyle, FocusHandle, FontWeight, KeyDownEvent,
    MouseMoveEvent, PathBuilder, Pixels, Role, Window, canvas, div, fill, linear_color_stop,
    linear_gradient, point, prelude::*, px, relative, size,
};
use std::{cell::Cell, rc::Rc};

#[derive(Clone, Copy, PartialEq)]
enum Cursor {
    Pointer(f32),
    Sample(u64),
}

#[derive(Default)]
pub(super) struct Chart {
    focus: Option<FocusHandle>,
    cursor: Option<Cursor>,
}

impl Chart {
    pub fn view(
        &mut self,
        series: Series,
        p: Palette,
        zh: bool,
        window: &Window,
        cx: &mut Context<Pilot>,
    ) -> AnyElement {
        let focus = self
            .focus
            .get_or_insert_with(|| cx.focus_handle().tab_index(0));
        if !focus.is_focused(window) && matches!(self.cursor, Some(Cursor::Sample(_))) {
            self.cursor = None;
        }

        let last = series.points.len() - 1;
        let index = match self.cursor {
            Some(Cursor::Pointer(x)) => series.nearest(x).unwrap_or(last),
            Some(Cursor::Sample(ms)) => series
                .points
                .partition_point(|pt| pt.elapsed < ms)
                .min(last),
            None => last,
        };
        let tip = self.cursor.is_some();
        let narrow = window.viewport_size().width < px(p.scale.scaled(930.));
        let ticks = if narrow { 2 } else { 4 };
        let bounds = Rc::new(Cell::new(Bounds::default()));
        let rect = bounds.clone();
        let graph = Rc::new(series);
        let for_keys = graph.clone();
        let for_paint = graph.clone();
        let sample = &graph.points[index];
        let time = graph.time(sample.elapsed);
        let downloaded = bytes(sample.downloaded);
        let value_text = rate(Some(sample.speed));
        let connections = sample.connections.map(|n| {
            if zh {
                format!("{n} 个连接")
            } else {
                format!("{n} connections")
            }
        });
        let x = graph.x(sample);
        let y = graph.y(sample);
        let mut plot = div()
            .id("speed-chart")
            .control_id("speed-chart")
            .role(Role::Slider)
            .aria_label(if zh {
                "查看速度采样"
            } else {
                "Inspect speed sample"
            })
            .aria_value(format!("{time} · {value_text} · {downloaded}"))
            .aria_numeric_value(index as f64)
            .aria_min_numeric_value(0.)
            .aria_max_numeric_value(last as f64)
            .aria_numeric_value_step(1.)
            .track_focus(focus)
            .relative()
            .size_full()
            .border_1()
            .border_color(gpui::transparent_black())
            .focus_visible(move |s| s.border_color(p.link))
            .cursor(CursorStyle::Crosshair)
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                let bounds = bounds.get();
                if bounds.size.width > px(0.) {
                    let x = ((event.position.x - bounds.left()) / bounds.size.width).clamp(0., 1.);
                    let next = Some(Cursor::Pointer(x));
                    if this.transfers.chart.cursor != next {
                        this.transfers.chart.cursor = next;
                        cx.notify();
                    }
                }
            }))
            .on_hover(cx.listener(|this, hovered: &bool, _, cx| {
                if !hovered && matches!(this.transfers.chart.cursor, Some(Cursor::Pointer(_))) {
                    this.transfers.chart.cursor = None;
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let next = match event.keystroke.key.as_str() {
                    "left" | "down" => index.saturating_sub(1),
                    "right" | "up" => (index + 1).min(last),
                    "home" => 0,
                    "end" => last,
                    "escape" => {
                        this.transfers.chart.cursor = None;
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                    _ => return,
                };
                this.transfers.chart.cursor = Some(Cursor::Sample(for_keys.points[next].elapsed));
                cx.stop_propagation();
                cx.notify();
            }))
            .child(
                canvas(
                    move |bounds, _, _| rect.set(bounds),
                    move |bounds, (), window, _| paint(&for_paint, index, tip, p, bounds, window),
                )
                .size_full(),
            );

        for (action, ix) in [
            (AccessibleAction::Increment, (index + 1).min(last)),
            (AccessibleAction::Decrement, index.saturating_sub(1)),
        ] {
            let time = graph.points[ix].elapsed;
            let pilot = cx.entity().downgrade();
            plot = plot.on_a11y_action(action, move |_, window, cx| {
                let _ = pilot.update(cx, |this, cx| {
                    let chart = &mut this.transfers.chart;
                    if let Some(focus) = &chart.focus {
                        focus.focus(window, cx);
                    }
                    chart.cursor = Some(Cursor::Sample(time));
                    cx.notify();
                });
            });
        }

        for ix in 0..=ticks {
            let label = div()
                .absolute()
                .top_full()
                .mt(px(7.))
                .whitespace_nowrap()
                .child(graph.tick(ix, ticks));
            plot = plot.child(if ix == 0 {
                label.left_0()
            } else if ix == ticks {
                label.right_0()
            } else {
                label
                    .left(relative(ix as f32 / ticks as f32))
                    .w(text_px(70.))
                    .ml(text_px(-35.))
                    .text_center()
            });
        }
        if tip {
            let width = p.scale.scaled(if narrow { 144. } else { 162. });
            plot = plot.child(
                col()
                    .absolute()
                    .left(relative(x))
                    .ml(px(-width * x))
                    .w(px(width))
                    .when(y > 0.48, |el| el.top(px(5.)))
                    .when(y <= 0.48, |el| el.bottom(px(5.)))
                    .rounded(px(6.))
                    .bg(p.canvas)
                    .border_1()
                    .border_color(p.border)
                    .shadow_sm()
                    .px(px(10.))
                    .py(px(7.))
                    .gap(px(2.))
                    .text_color(p.secondary)
                    .text_size(text_px(11.))
                    .child(div().truncate().child(format!("{time} · {downloaded}")))
                    .child(
                        div()
                            .text_color(p.text)
                            .text_size(text_px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(value_text),
                    )
                    .children(connections),
            );
        }

        row()
            .w_full()
            .flex_1()
            .min_h(p.scale.extent(130., 104.))
            .gap(px(10.))
            .text_size(text_px(11.5))
            .line_height(text_px(16.))
            .text_color(p.muted)
            .child(
                col()
                    .h_full()
                    .pb(text_px(18.))
                    .w(text_px(76.))
                    .justify_between()
                    .items_end()
                    .whitespace_nowrap()
                    .children((0..=4).map(|i| {
                        let tick = graph.top * (1. - i as f64 / 4.);
                        div().child(rate(Some(tick.round() as u64)))
                    })),
            )
            .child(
                div()
                    .h_full()
                    .min_w_0()
                    .flex_1()
                    .pt(px(7.))
                    .pr(px(6.))
                    .pb(text_px(25.))
                    .child(plot),
            )
            .into_any_element()
    }
}

fn paint(
    graph: &Series,
    selected: usize,
    tip: bool,
    p: Palette,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let pos = |x: f32, y: f32| {
        point(
            bounds.left() + bounds.size.width * x,
            bounds.top() + bounds.size.height * y,
        )
    };
    let point_at = |pt| pos(graph.x(pt), graph.y(pt));
    let dot = |window: &mut Window, center: gpui::Point<Pixels>, radius: f32, color| {
        let r = px(radius);
        let bounds = Bounds::new(center - point(r, r), size(r * 2., r * 2.));
        window.paint_quad(fill(bounds, color).corner_radii(r));
    };
    let mut grid = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(3.)]);
    for ix in 0..4 {
        let y = ix as f32 / 4.;
        grid.move_to(pos(0., y));
        grid.line_to(pos(1., y));
    }
    if let Ok(path) = grid.build() {
        window.paint_path(path, p.border);
    }
    window.paint_quad(fill(
        Bounds::new(pos(0., 1.), size(bounds.size.width, px(1.))),
        p.border,
    ));

    for segment in graph.segments() {
        let first = point_at(&segment[0]);
        if segment.len() == 1 {
            dot(window, first, 3., p.accent);
            continue;
        }
        let mut area = PathBuilder::fill();
        let mut line = PathBuilder::stroke(px(2.));
        area.move_to(point(first.x, bounds.bottom()));
        area.line_to(first);
        line.move_to(first);
        for pt in &segment[1..] {
            let v = point_at(pt);
            line.line_to(v);
            area.line_to(v);
        }
        let last = point_at(&segment[segment.len() - 1]);
        area.line_to(point(last.x, bounds.bottom()));
        area.close();
        if let Ok(path) = area.build() {
            window.paint_path(
                path,
                linear_gradient(
                    180.,
                    linear_color_stop(p.accent.alpha(0.19), 0.),
                    linear_color_stop(p.accent.alpha(0.02), 1.),
                ),
            );
        }
        if let Ok(path) = line.build() {
            window.paint_path(path, p.accent);
        }
    }
    let marker = point_at(&graph.points[selected]);
    if tip {
        let mut guide = PathBuilder::stroke(px(1.)).dash_array(&[px(3.), px(3.)]);
        guide.move_to(point(marker.x, bounds.top()));
        guide.line_to(point(marker.x, bounds.bottom()));
        if let Ok(path) = guide.build() {
            window.paint_path(path, p.accent);
        }
    }
    dot(window, marker, 7., p.accent.alpha(0.14));
    dot(window, marker, 5., p.canvas);
    dot(window, marker, 3., p.accent);
}
