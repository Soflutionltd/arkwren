//! The home screen: a live dashboard of the computer (score, processor,
//! memory, disk, network, sensors, busiest programs), the analysis button
//! and the last analysis. Every figure comes from `base`.

use std::time::{Duration, SystemTime};

use base::ScheduledReport;
use base::{EnvMap, Places};
use gpui::{
    Context, Div, ElementId, FontWeight, IntoElement, Render, Rgba, Role, SharedString, Text,
    Window, div, prelude::*, px, relative,
};

use crate::model::{self, HISTORY, Monitor, Reading, Session};
use crate::text::Lang;
use crate::theme::{Look, Palette};

/// Time between two readings of the machine.
const REFRESH: Duration = Duration::from_secs(2);

/// A text that screen readers can read: it needs a name of its own.
pub fn say(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Text {
    Text::new(id.into(), text.into())
}

enum Analysis {
    Idle,
    Running,
    Failed(String),
}

pub struct Home {
    look: Look,
    /// What an analysis needs; absent when the settings could not be read.
    places: Option<(EnvMap, Places)>,
    reading: Option<Result<Reading, String>>,
    processor_history: Vec<f32>,
    received_history: Vec<f32>,
    last: Option<ScheduledReport>,
    analysis: Analysis,
    pub(crate) stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
}

fn remember(history: &mut Vec<f32>, value: f32) {
    history.push(value);
    if history.len() > HISTORY {
        history.remove(0);
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        self.content(colors, cx)
    }
}

impl Home {
    pub fn new(look: Look, session: &Result<Session, String>, cx: &mut Context<Self>) -> Self {
        let (last, analysis) = match session
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|session| model::last_analysis(&session.places))
        {
            Ok(last) => (last, Analysis::Idle),
            Err(error) => (None, Analysis::Failed(error)),
        };
        cx.spawn(async move |this, cx| {
            let mut monitor = Monitor::start();
            loop {
                let (returned, reading) = cx
                    .background_executor()
                    .spawn(async move {
                        let reading = match monitor.as_mut() {
                            Ok(monitor) => monitor.read(),
                            Err(error) => Err(error.clone()),
                        };
                        (monitor, reading)
                    })
                    .await;
                monitor = returned;
                let shown = this.update(cx, |home, cx| {
                    home.take(reading);
                    cx.notify();
                });
                // The window is gone: nothing left to refresh.
                if shown.is_err() {
                    break;
                }
                cx.background_executor().timer(REFRESH).await;
            }
        })
        .detach();
        Self {
            look,
            places: session
                .as_ref()
                .ok()
                .map(|session| (session.env.clone(), session.places.clone())),
            reading: None,
            processor_history: Vec::new(),
            received_history: Vec::new(),
            last,
            analysis,
            stop: None,
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn stats(&self) -> Option<String> {
        let r = self.reading.as_ref()?.as_ref().ok()?;
        let lang = self.look.lang;
        let s = &r.status;
        let used = s.memory_total.saturating_sub(s.memory_available);
        let mut stats = format!(
            "{} {}   ·   {} {}",
            lang.processor(),
            lang.percent(s.cpu),
            lang.memory(),
            lang.percent(share(used, s.memory_total))
        );
        if let Some((free, _)) = r.disk() {
            stats.push_str(&format!("   ·   {}", lang.free(&lang.size(free))))
        }
        Some(stats)
    }
    fn take(&mut self, reading: Result<Reading, String>) {
        if let Ok(reading) = &reading {
            remember(&mut self.processor_history, reading.status.cpu);
            let received = reading.network().map_or(0, |(_, received, _)| received);
            // A chart needs no more than the precision of a float.
            remember(&mut self.received_history, received as f32);
        }
        self.reading = Some(reading);
    }

    fn analyse(&mut self, cx: &mut Context<Self>) {
        let Some((env, places)) = self.places.clone() else {
            return;
        };
        if matches!(self.analysis, Analysis::Running) {
            return;
        }
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop = Some(stop.clone());
        self.analysis = Analysis::Running;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { model::analyse(&env, &places, &stop) })
                .await;
            // The window may be gone by the time the analysis ends.
            let _ = this.update(cx, |home, cx| {
                if home
                    .stop
                    .take()
                    .is_some_and(|s| s.load(std::sync::atomic::Ordering::Acquire))
                {
                    home.analysis = Analysis::Idle;
                    cx.notify();
                    return;
                }
                match outcome {
                    Ok(report) => {
                        home.last = Some(report);
                        home.analysis = Analysis::Idle;
                    }
                    Err(error) => home.analysis = Analysis::Failed(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn content(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let column = div().flex().flex_col().gap_4();
        let reading = match &self.reading {
            None => {
                return column.child(
                    div()
                        .text_size(px(15.))
                        .text_color(colors.quiet)
                        .child(say("measuring", lang.measuring())),
                );
            }
            Some(Err(_)) => {
                return column.child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say("unknown-state", lang.unknown_state())),
                );
            }
            Some(Ok(reading)) => reading,
        };
        column
            .child(self.header(lang, colors, reading, cx))
            .child(self.tiles(lang, colors, reading))
            .child(
                div()
                    .flex()
                    .gap_4()
                    .child(Self::cores(lang, colors, reading))
                    .child(Self::busiest(lang, colors, reading)),
            )
    }

    fn header(
        &self,
        lang: Lang,
        colors: Palette,
        reading: &Reading,
        cx: &mut Context<Self>,
    ) -> Div {
        let tone = match reading.score {
            85..=u8::MAX => colors.good,
            60..=84 => colors.warn,
            _ => colors.bad,
        };
        let mut reasons = div()
            .flex()
            .flex_col()
            .gap_1()
            .text_size(px(13.))
            .text_color(colors.quiet);
        if reading.reasons.is_empty() {
            reasons = reasons.child(say("all-clear", lang.all_clear()));
        }
        for (index, reason) in reading.reasons.iter().take(2).enumerate() {
            reasons = reasons.child(say(("reason", index), lang.reason(reason)));
        }
        let ring = div()
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .size(px(76.))
            .rounded_full()
            .border_2()
            .border_color(tone)
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(tone)
                    .child(say("score", reading.score.to_string())),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(colors.quiet)
                    .child(say("score-label", lang.score_label())),
            );
        let headline = lang.headline(reading.score);
        div()
            .flex()
            .items_center()
            .gap_5()
            .child(ring)
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .id("headline")
                            .role(Role::Heading)
                            .aria_level(1)
                            .aria_label(headline)
                            .text_size(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(say("headline-text", headline)),
                    )
                    .child(reasons),
            )
            .child(self.action(lang, colors, cx))
    }

    fn action(&self, lang: Lang, colors: Palette, cx: &mut Context<Self>) -> Div {
        let running = matches!(self.analysis, Analysis::Running);
        let ready = self.places.is_some() && !running;
        let label = if running {
            lang.analysing()
        } else {
            lang.analyse()
        };
        let mut button = div()
            .id("analyse")
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .justify_center()
            .h(px(38.))
            .px(px(26.))
            .rounded_lg()
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(say("analyse-label", label));
        if ready {
            button = button
                .focusable()
                .tab_stop(true)
                .bg(colors.accent)
                .text_color(colors.on_accent)
                .cursor_pointer()
                .hover(|style| style.opacity(0.9))
                .on_click(cx.listener(|home, _, _, cx| home.analyse(cx)));
        } else {
            button = button.bg(colors.selected).text_color(colors.quiet);
        }
        let (line, when): (SharedString, Option<String>) = match (&self.analysis, &self.last) {
            (Analysis::Failed(reason), _) => (lang.failed(reason).into(), None),
            (_, None) => (lang.analyse_hint().into(), None),
            (_, Some(report)) => {
                let age = SystemTime::now()
                    .duration_since(report.at)
                    .map_or(0, |age| age.as_secs());
                (
                    lang.found(report.items, &lang.size(report.bytes)).into(),
                    Some(lang.ago(age)),
                )
            }
        };
        let mut side = div()
            .flex_none()
            .w(px(250.))
            .flex()
            .flex_col()
            .items_end()
            .gap_2()
            .child(button)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.quiet)
                    .child(say("last-line", line)),
            );
        if let Some(report) = &self.last {
            side = side.child(
                div()
                    .text_size(px(12.))
                    .text_color(if report.threats.is_some_and(|found| found > 0) {
                        colors.bad
                    } else {
                        colors.quiet
                    })
                    .child(say(
                        "last-threats",
                        lang.threats(report.threats, report.scanned),
                    )),
            );
        }
        if let Some(when) = when {
            side = side.child(
                div()
                    .text_size(px(11.))
                    .text_color(colors.faint)
                    .child(say("last-when", format!("{} · {when}", lang.last_title()))),
            );
        }
        side
    }

    fn tiles(&self, lang: Lang, colors: Palette, reading: &Reading) -> Div {
        let status = &reading.status;
        let mut row = div().flex().gap_4();

        let load = status
            .load
            .map_or_else(String::new, |(one, five, fifteen)| {
                lang.load(one, five, fifteen)
            });
        row = row.child(
            tile(
                colors,
                "cpu",
                lang.processor(),
                lang.percent(status.cpu),
                load,
            )
            .child(chart(
                colors,
                &self.processor_history,
                100.0,
                tone(colors, status.cpu),
            )),
        );

        let used = status.memory_total.saturating_sub(status.memory_available);
        let memory_share = share(used, status.memory_total);
        row = row.child(
            tile(
                colors,
                "memory",
                lang.memory(),
                lang.percent(memory_share),
                lang.used_of(&lang.size(used), &lang.size(status.memory_total)),
            )
            .child(bar(colors, memory_share, tone(colors, memory_share)))
            .child(small(
                colors,
                "swap",
                lang.swap(&lang.size(status.swap_used)),
            )),
        );

        if let Some((free, total)) = reading.disk() {
            let disk_share = share(total.saturating_sub(free), total);
            row = row.child(
                tile(
                    colors,
                    "disk",
                    lang.disk(),
                    lang.percent(disk_share),
                    lang.free(&lang.size(free)),
                )
                .child(bar(colors, disk_share, tone(colors, disk_share)))
                .child(small(colors, "disk-total", lang.of(&lang.size(total)))),
            );
        }

        row.child(match reading.network() {
            Some((name, received, sent)) => {
                let peak = self
                    .received_history
                    .iter()
                    .fold(1.0_f32, |peak, value| peak.max(*value));
                tile(
                    colors,
                    "network",
                    lang.network(),
                    lang.rate(received),
                    format!("{} · {name}", lang.down()),
                )
                .child(chart(colors, &self.received_history, peak, colors.accent))
                .child(small(
                    colors,
                    "sent",
                    format!("{} {}", lang.up(), lang.rate(sent)),
                ))
            }
            None => tile(
                colors,
                "network",
                lang.network(),
                "0".to_string(),
                lang.no_network().to_string(),
            ),
        })
    }

    fn cores(lang: Lang, colors: Palette, reading: &Reading) -> Div {
        let status = &reading.status;
        let mut bars = div().flex().items_end().gap_1().h(px(64.));
        for usage in &status.cores {
            bars = bars.child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_end()
                    .rounded_sm()
                    .bg(colors.track)
                    .child(
                        div()
                            .w_full()
                            .h(relative((usage / 100.0).clamp(0.03, 1.0)))
                            .rounded_sm()
                            .bg(tone(colors, *usage)),
                    ),
            );
        }
        let mut facts = div().flex().gap_6();
        facts = facts.child(match reading.hottest() {
            Some(sensor) => fact(
                colors,
                "temperature",
                lang.temperature(),
                lang.celsius(sensor.celsius),
                sensor.label.clone(),
            ),
            None => fact(
                colors,
                "temperature",
                lang.temperature(),
                "–".to_string(),
                lang.not_reported().to_string(),
            ),
        });
        if let Some(battery) = status.batteries.first() {
            facts = facts.child(fact(
                colors,
                "battery",
                lang.battery(),
                lang.percent(battery.charge),
                lang.battery_detail(battery.health, battery.cycles),
            ));
        }
        if let Some(gpu) = status.gpus.first() {
            facts = facts.child(fact(
                colors,
                "graphics",
                lang.graphics(),
                gpu.usage
                    .map_or_else(|| "–".to_string(), |usage| lang.percent(usage)),
                gpu.model.clone(),
            ));
        }
        panel(colors)
            .flex_1()
            .child(title(colors, "cores-title", lang.cores(status.cores.len())))
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(colors.faint)
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(say("cpu-brand", status.cpu_brand.clone())),
            )
            .child(bars)
            .child(facts)
    }

    fn busiest(lang: Lang, colors: Palette, reading: &Reading) -> Div {
        let mut list = div().flex().flex_col().gap_2().text_size(px(13.));
        for (index, process) in reading.processes.iter().enumerate() {
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(say(("process", index), process.name.clone())),
                    )
                    .child(
                        div()
                            .w(px(64.))
                            .flex()
                            .justify_end()
                            .text_color(tone_text(colors, process.cpu))
                            .child(say(("process-cpu", index), lang.percent(process.cpu))),
                    )
                    .child(
                        div()
                            .w(px(72.))
                            .flex()
                            .justify_end()
                            .text_color(colors.quiet)
                            .child(say(("process-memory", index), lang.size(process.memory))),
                    ),
            );
        }
        panel(colors)
            .w(px(330.))
            .flex_none()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .child(title(colors, "busiest", lang.busiest())),
                    )
                    .child(
                        div()
                            .w(px(64.))
                            .flex()
                            .justify_end()
                            .text_size(px(11.))
                            .text_color(colors.faint)
                            .child(say("column-cpu", lang.column_processor())),
                    )
                    .child(
                        div()
                            .w(px(72.))
                            .flex()
                            .justify_end()
                            .text_size(px(11.))
                            .text_color(colors.faint)
                            .child(say("column-memory", lang.memory())),
                    ),
            )
            .child(list)
    }
}

fn share(part: u64, whole: u64) -> f32 {
    if whole == 0 {
        return 0.0;
    }
    // Shown as a whole percent: a float is precise enough.
    (part as f64 / whole as f64 * 100.0) as f32
}

/// Calm, busy or nearly full.
fn tone(colors: Palette, percent: f32) -> Rgba {
    if percent >= 90.0 {
        colors.bad
    } else if percent >= 75.0 {
        colors.warn
    } else {
        colors.accent
    }
}

fn tone_text(colors: Palette, percent: f32) -> Rgba {
    if percent >= 75.0 {
        tone(colors, percent)
    } else {
        colors.text
    }
}

fn panel(colors: Palette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .bg(colors.card)
}

fn title(colors: Palette, id: impl Into<ElementId>, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(colors.quiet)
        .child(say(id, text))
}

fn small(colors: Palette, id: impl Into<ElementId>, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(11.))
        .text_color(colors.faint)
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .child(say(id, text))
}

/// A card with a title, one large figure and a line under it.
fn tile(
    colors: Palette,
    id: &'static str,
    name: &'static str,
    value: String,
    detail: String,
) -> Div {
    panel(colors)
        .flex_1()
        .min_w_0()
        .gap_2()
        .child(title(colors, (id, 0usize), name))
        .child(
            div()
                .text_size(px(24.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say((id, 1usize), value)),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(colors.quiet)
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(say((id, 2usize), detail)),
        )
}

fn fact(
    colors: Palette,
    id: &'static str,
    name: &'static str,
    value: String,
    detail: String,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .min_w_0()
        .child(title(colors, (id, 0usize), name))
        .child(
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say((id, 1usize), value)),
        )
        .child(small(colors, (id, 2usize), detail))
}

/// A filled bar: how much of something is used.
fn bar(colors: Palette, percent: f32, fill: Rgba) -> Div {
    div()
        .h(px(6.))
        .w_full()
        .rounded_full()
        .bg(colors.track)
        .child(
            div()
                .h_full()
                .w(relative((percent / 100.0).clamp(0.0, 1.0)))
                .rounded_full()
                .bg(fill),
        )
}

/// The last readings as thin columns, oldest on the left.
fn chart(colors: Palette, history: &[f32], top: f32, fill: Rgba) -> Div {
    let mut columns = div().flex().items_end().gap(px(2.)).h(px(34.));
    for _ in history.len()..HISTORY {
        columns = columns.child(div().flex_1().h(px(1.)).bg(colors.track));
    }
    for value in history {
        columns = columns.child(
            div()
                .flex_1()
                .h(relative((value / top).clamp(0.04, 1.0)))
                .rounded_sm()
                .bg(fill),
        );
    }
    columns
}
