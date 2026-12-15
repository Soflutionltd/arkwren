//! Native paths for the dashboard and the live scan. The track describes
//! actual work. Only the two thin orbit segments depend on elapsed time.
use crate::theme::Palette;
use gpui::{IntoElement, PathBuilder, Rgba, Window, canvas, point, prelude::*, px};

pub fn ring(
    colors: Palette,
    fraction: Option<f32>,
    elapsed: f32,
    moving: bool,
) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            let center = bounds.center();
            let unit = f32::from(bounds.size.width) / 260.;
            let pos = |radius: f32, angle: f32| {
                let (s, c) = (angle * std::f32::consts::TAU).sin_cos();
                point(
                    center.x + px(unit * radius * s),
                    center.y - px(unit * radius * c),
                )
            };
            let arc = |window: &mut Window,
                       radius: f32,
                       start: f32,
                       len: f32,
                       width: f32,
                       color: Rgba| {
                if len <= 0. {
                    return;
                }
                let mut path = PathBuilder::stroke(px(width * unit));
                let segments = (len * 200.).ceil() as usize;
                path.move_to(pos(radius, start));
                for i in 1..=segments {
                    path.line_to(pos(radius, start + len * (i as f32) / (segments as f32)));
                }
                if let Ok(path) = path.build() {
                    window.paint_path(path, color)
                }
            };
            arc(window, 109., 0., 1., 8., colors.track);
            let mut ticks = PathBuilder::stroke(px(1.));
            for n in 0..100 {
                let angle = n as f32 / 100.;
                ticks.move_to(pos(if n % 5 == 0 { 115. } else { 118. }, angle));
                ticks.line_to(pos(121., angle));
            }
            if let Ok(path) = ticks.build() {
                window.paint_path(path, colors.faint)
            }
            let turn = elapsed * 0.39;
            if let Some(share) = fraction {
                arc(window, 109., 0., share, 8., colors.accent);
                arc(window, 109., share - 0.007, 0.014, 12., colors.accent);
            } else {
                arc(window, 109., turn, 0.24, 8., colors.accent);
            }
            if moving {
                arc(window, 127., turn, 0.17, 2., colors.accent);
                arc(window, 127., turn + 0.5, 0.08, 2., colors.good);
                arc(window, 95., -turn * 0.59, 0.23, 1.5, colors.good);
            }
        },
    )
    .absolute()
    .size_full()
}

pub fn trace(
    history: &[f32],
    top: f32,
    fill: Rgba,
    height: f32,
    bars: bool,
) -> impl IntoElement + use<> {
    let series = history.to_vec();
    canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            if series.is_empty() {
                return;
            }
            let width = f32::from(bounds.size.width);
            let step = width / series.len() as f32;
            let mut path = PathBuilder::stroke(px(if bars {
                (step * 0.56).clamp(1., 6.)
            } else if height < 32. {
                1.5
            } else {
                2.25
            }));
            let mut area = PathBuilder::fill();
            let base = bounds.origin.y + px(height);
            let mut previous = bounds.origin;
            for (index, v) in series.iter().enumerate() {
                let x = bounds.origin.x + px(step * (index as f32 + 0.5));
                let y = bounds.origin.y
                    + px(3. + (height - 6.) * (1. - (v / top.max(1.)).clamp(0., 1.)));
                let pt = point(x, y);
                if bars {
                    path.move_to(point(x, base));
                    path.line_to(pt);
                } else if index == 0 {
                    path.move_to(pt);
                    area.move_to(point(x, base));
                    area.line_to(pt);
                } else {
                    let mid = point((previous.x + x) * 0.5, (previous.y + y) * 0.5);
                    path.curve_to(mid, previous);
                    area.curve_to(mid, previous);
                }
                previous = pt;
            }
            if !bars {
                path.line_to(previous);
                area.line_to(previous);
                area.line_to(point(previous.x, base));
                area.close();
                if let Ok(shade) = area.build() {
                    let mut start = fill;
                    start.a = 0.28;
                    let mut end = fill;
                    end.a = 0.012;
                    window.paint_path(
                        shade,
                        gpui::linear_gradient(
                            180.,
                            gpui::linear_color_stop(start, 0.),
                            gpui::linear_color_stop(end, 1.),
                        ),
                    );
                }
                if height > 40. {
                    let mut dot = PathBuilder::stroke(px(6.));
                    dot.move_to(point(previous.x - px(1.), previous.y));
                    dot.line_to(point(previous.x + px(1.), previous.y));
                    if let Ok(mark) = dot.build() {
                        window.paint_path(mark, fill)
                    }
                }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, fill)
            }
        },
    )
    .w_full()
    .h(px(height))
}
