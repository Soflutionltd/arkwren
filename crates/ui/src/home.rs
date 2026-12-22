//! The home screen: a live dashboard of the computer (score, processor,
//! memory, disk, network, sensors, busiest programs), the analysis button
//! and the last analysis. Every figure comes from `base`.

mod overview;
#[cfg(target_os = "macos")]
mod panel;
pub(crate) mod statistics;
use std::time::{Duration, SystemTime};
pub(crate) struct Capacity(pub (u64, u64));
impl gpui::EventEmitter<Capacity> for Home {}
pub(crate) struct ShowStats;
impl gpui::EventEmitter<ShowStats> for Home {}
pub(crate) struct Quick(pub security::review::CloudOptions);
impl gpui::EventEmitter<Quick> for Home {}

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
const REFRESH: Duration = Duration::from_millis(500);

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
    started: std::time::Instant,
    frame_pending: bool,
    phase: f32,
    space: overview::Space,
    map_page: usize,
    apps: Option<usize>,
    #[cfg(target_os = "macos")]
    pub(crate) checks: Option<base::protection::Protection>,
    cloud: security::review::CloudOptions,
    pub(crate) details: bool,
    metric: usize,
    frozen: Option<statistics::Snapshot>,
    activity: std::collections::HashMap<(u32, u64), Vec<f32>>,
    by_memory: bool,
    memory_history: Vec<f32>,
    #[cfg(target_os = "macos")]
    release: statistics::Release,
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
        self.animate(window, cx);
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
            let mut monitor = cx
                .background_executor()
                .spawn(async { Monitor::start() })
                .await;
            cx.background_executor().timer(REFRESH).await;
            loop {
                let started = std::time::Instant::now();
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
                    let disk = reading.as_ref().ok().and_then(Reading::disk);
                    if let Some((free, total)) = disk
                        && total > 0
                    {
                        cx.emit(Capacity((free, total)));
                    }
                    home.take(reading);
                    cx.notify();
                });
                // The window is gone: nothing left to refresh.
                if shown.is_err() {
                    break;
                }
                cx.background_executor()
                    .timer(
                        REFRESH
                            .saturating_sub(started.elapsed())
                            .max(Duration::from_millis(20)),
                    )
                    .await;
            }
        })
        .detach();
        Self {
            started: std::time::Instant::now(),
            frame_pending: false,
            phase: 0.,
            space: Default::default(),
            map_page: 0,
            apps: None,
            #[cfg(target_os = "macos")]
            checks: None,
            look,
            places: session
                .as_ref()
                .ok()
                .map(|session| (session.env.clone(), session.places.clone())),
            reading: None,
            cloud: Default::default(),
            details: false,
            metric: 0,
            frozen: None,
            activity: Default::default(),
            by_memory: true,
            memory_history: Vec::new(),
            #[cfg(target_os = "macos")]
            release: statistics::Release::Idle,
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
            let s = &reading.status;
            let live: std::collections::HashSet<_> = reading
                .processes
                .iter()
                .map(|p| (p.pid, p.start_time))
                .collect();
            self.activity.retain(|id, _| live.contains(id));
            for p in &reading.processes {
                remember(
                    self.activity.entry((p.pid, p.start_time)).or_default(),
                    p.cpu,
                );
            }
            remember(
                &mut self.memory_history,
                share(
                    s.memory_total.saturating_sub(s.memory_available),
                    s.memory_total,
                ),
            );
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

    #[cfg(target_os = "macos")]
    pub(crate) fn count_apps(&self, cx: &mut Context<Self>) {
        if let Some((env, _)) = &self.places {
            let env = env.clone();
            cx.spawn(async move |this, cx| {
                let count = cx
                    .background_executor()
                    .spawn(async move { base::installed_apps(&env).len() })
                    .await;
                let _ = this.update(cx, |home, cx| {
                    home.apps = Some(count);
                    cx.notify();
                });
            })
            .detach();
        }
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
        if self.details {
            return self.statistics(lang, colors, reading, cx);
        }
        column
            .gap_6()
            .child(self.dashboard(colors, reading, cx))
            .child(self.hero(lang, colors, cx))
            .when(cfg!(target_os = "macos"), |v| {
                v.child(self.cloud_options(lang, colors, cx))
            })
            .child(self.activity_overview(lang, colors, reading, cx))
            .child(
                div()
                    .pt_4()
                    .border_t_1()
                    .border_color(colors.line)
                    .child(self.header(lang, colors, reading, cx)),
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
            .size(px(58.))
            .rounded_full()
            .border_2()
            .border_color(tone)
            .child(
                div()
                    .text_size(px(20.))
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
                            .text_size(px(17.))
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
            lang.storage_check()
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
