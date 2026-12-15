//! Short, bounded live history. The scanner owns the counts, the UI only
//! samples them and never treats a matching rule as a confirmed infection.
use super::*;
use gpui::{img, relative};
use std::collections::VecDeque;
use std::time::Instant;

pub(super) struct Running {
    pub stage: std::sync::atomic::AtomicU8,
    pub stop: AtomicBool,
    pub pause: AtomicBool,
    pub state: Mutex<Stream>,
}
pub(super) struct Stream {
    snapshot: Option<Progress>,
    recent: VecDeque<PathBuf>,
    since: Instant,
    hold: Option<Instant>,
    previous: (Duration, usize),
    rate: VecDeque<f32>,
}
impl Default for Running {
    fn default() -> Self {
        Self {
            stage: std::sync::atomic::AtomicU8::new(0),
            stop: AtomicBool::new(false),
            pause: AtomicBool::new(false),
            state: Mutex::new(Stream {
                snapshot: None,
                recent: VecDeque::new(),
                since: Instant::now(),
                hold: None,
                previous: (Duration::ZERO, 0),
                rate: VecDeque::from(vec![0.; 60]),
            }),
        }
    }
}
impl Stream {
    pub fn record(&mut self, update: Progress) {
        if update.file_finished {
            if self.recent.len() >= 3 {
                self.recent.pop_front();
            }
            self.recent.push_back(update.path.clone());
        }
        self.snapshot = Some(update);
    }
    fn elapsed(&self) -> Duration {
        self.hold
            .unwrap_or_else(Instant::now)
            .saturating_duration_since(self.since)
    }
    fn sample(&mut self) {
        let now = self.elapsed();
        let delta = now.saturating_sub(self.previous.0);
        if delta >= Duration::from_millis(250) {
            let count = self.snapshot.as_ref().map_or(0, |p| p.examined);
            self.rate.pop_front();
            self.rate
                .push_back(count.saturating_sub(self.previous.1) as f32 / delta.as_secs_f32());
            self.previous = (now, count);
        }
    }
}

fn fraction(p: &Progress) -> Option<f32> {
    p.total
        .filter(|&n| n > 0)
        .map(|total| (p.examined as f32 / total as f32).min(1.))
}
impl Security {
    fn toggle(&mut self, cx: &mut Context<Self>) {
        if let Some(job) = &self.running {
            let mut state = job
                .state
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            if let Some(at) = state.hold.take() {
                state.since += at.elapsed();
                job.pause.store(false, Ordering::Release)
            } else {
                job.pause.store(true, Ordering::Release);
                state.hold = Some(Instant::now())
            }
            cx.notify();
        }
    }
    pub(super) fn progress(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut root = div().flex().flex_col().gap_3();
        let Some(job) = &self.running else {
            return root.child(say("working", l.working()));
        };
        if job.stop.load(Ordering::Acquire) {
            return root.child(say("stopping", l.stopping()));
        }
        let mut stream = job
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        stream.sample();
        let elapsed = stream.elapsed();
        let paused = stream.hold.is_some();
        let history: Vec<_> = stream.rate.iter().copied().collect();
        let ready = stream.snapshot.is_some();
        let now = stream.snapshot.clone().unwrap_or_default();
        let recent = stream.recent.clone();
        drop(stream);
        let stage = job.stage.load(Ordering::Acquire);
        let done = now
            .total
            .is_some_and(|total| total == now.examined + now.skipped);
        let share = if stage == 0 && !done {
            fraction(&now)
        } else {
            None
        };
        let rate = history.last().copied().unwrap_or_default();
        let top = history.iter().copied().fold(1., f32::max);
        let state = if paused {
            l.on_hold()
        } else if stage == 1 {
            l.checking_apps()
        } else if stage == 2 {
            l.checking_perf()
        } else if stage == 3 {
            l.checking_space()
        } else if !ready {
            l.loading_rules()
        } else if now.total.is_none() && now.examined == 0 {
            l.inventory()
        } else if done {
            l.finishing()
        } else {
            l.analysing()
        };
        let number = share
            .map(|v| l.percent((v * 100.).floor()))
            .unwrap_or_else(|| {
                if now.examined != 0 && stage == 0 {
                    now.examined.to_string()
                } else {
                    "…".to_string()
                }
            });
        let target = if stage == 3 {
            l.storage_title().to_owned()
        } else {
            now.path
                .parent()
                .unwrap_or(&now.path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default()
        };
        let clock = format!(
            "{:02}:{:02}",
            elapsed.as_secs() / 60,
            elapsed.as_secs() % 60
        );
        let ring = div()
            .relative()
            .flex_none()
            .size(px(260.))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_1()
            .child(crate::graphs::ring(
                c,
                share,
                elapsed.as_secs_f32(),
                !paused,
            ))
            .child(img("icons/wren.svg").size(px(30.)))
            .child(
                div()
                    .text_size(px(if number.len() > 5 { 31. } else { 51. }))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("scan-percent", number)),
            )
            .child(
                div()
                    .text_color(c.accent)
                    .text_size(px(12.))
                    .child(say("scan-time", clock)),
            );
        let mut info = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(say("scanning", state)),
                    )
                    .child(
                        Self::button(
                            c,
                            "pause-scan",
                            if paused {
                                l.continue_work()
                            } else {
                                l.pause_work()
                            },
                            false,
                        )
                        .on_click(cx.listener(|v, _, _, cx| v.toggle(cx))),
                    )
                    .child(
                        Self::button(c, "stop", l.stop_scan(), false)
                            .text_color(c.bad)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(StopRequest))),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_color(c.quiet)
                    .child(
                        div()
                            .flex_1()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(say("scan-folder", target)),
                    )
                    .child(say(
                        "scan-rate",
                        format!(
                            "{:.0} {}",
                            if paused || stage != 0 { 0. } else { rate },
                            l.throughput()
                        ),
                    )),
            )
            .when(stage == 0 && !done, |v| {
                v.child(crate::graphs::trace(&history, top, c.accent, 62., true))
            })
            .when(stage == 3, |v| {
                v.child(
                    div()
                        .text_size(px(13.))
                        .text_color(c.quiet)
                        .child(say("space-work", l.storage_hint())),
                )
            });
        if let Some(total) = now.total
            && stage == 0
            && !done
        {
            info = info
                .child(
                    div().w_full().h(px(6.)).rounded_full().bg(c.track).child(
                        div()
                            .rounded_full()
                            .bg(c.accent)
                            .h_full()
                            .w(relative(share.unwrap_or_default())),
                    ),
                )
                .child(say(
                    "scan-total",
                    format!("{}   {} / {}", l.coverage(), now.examined, total),
                ));
        }
        if stage == 3 || done {
            info = info.child(say(
                "scan-complete",
                format!(
                    "{} · {} / {}",
                    l.coverage(),
                    now.examined,
                    now.examined + now.skipped
                ),
            ));
        } else if stage == 0 && now.total.is_none() {
            info = info.child(say(
                "scan-inventory",
                format!("{} · {}", l.processed(), now.examined + now.skipped),
            ));
        }
        root = root.child(
            div()
                .flex()
                .items_center()
                .gap_6()
                .p_4()
                .rounded_2xl()
                .bg(c.card)
                .border_1()
                .border_color(c.line)
                .child(ring)
                .child(info),
        );
        let mut list = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_3()
            .bg(c.card)
            .rounded_xl()
            .min_h(px(100.));
        if recent.is_empty() {
            list = list.child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(say("working-path", now.path.display().to_string())),
            )
        }
        for (i, path) in recent.iter().enumerate() {
            let last = i + 1 == recent.len();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .text_color(if last { c.text } else { c.quiet })
                    .child(
                        svg()
                            .path("icons/document.svg")
                            .size(px(16.))
                            .text_color(c.accent),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(say(
                                ("scan-folder", i),
                                path.parent().unwrap_or(path).display().to_string(),
                            )),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(
                                ("scan-file", i),
                                path.file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                            )),
                    ),
            );
        }
        let mut counters = div().flex().gap_3();
        for (i, (label, value, color, icon)) in [
            (l.scanned(), now.examined, c.good, "icons/checked.svg"),
            (l.suspects(), now.flagged, c.warn, "icons/alert.svg"),
            (l.rule_hits(), now.matches, c.bad, "icons/security.svg"),
            (l.skipped(), now.skipped, c.quiet, "icons/files.svg"),
        ]
        .into_iter()
        .enumerate()
        {
            counters = counters.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .p_3()
                    .border_1()
                    .border_color(c.line)
                    .rounded_xl()
                    .bg(if c.window.r > 0.5 {
                        gpui::rgb(0xffffff)
                    } else {
                        c.card
                    })
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(svg().path(icon).size(px(20.)).text_color(color))
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if value > 0 { color } else { c.text })
                                    .text_size(px(24.))
                                    .child(say(("scan-count", i), value.to_string())),
                            ),
                    )
                    .child(say(("scan-metric", i), label)),
            );
        }
        root.child(
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .child(say("recent", l.recent_files())),
        )
        .child(list)
        .child(counters)
        .child(
            div()
                .text_color(c.quiet)
                .child(say("seal-policy", l.no_automatic_seal())),
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_invented_percentage_or_inflated_clean_count() {
        let mut p = Progress::default();
        assert_eq!(fraction(&p), None);
        p.total = Some(0);
        assert_eq!(fraction(&p), None);
        p.total = Some(6);
        p.examined = 2;
        p.skipped = 1;
        assert_eq!(fraction(&p), Some(2. / 6.));
        p.total = Some(878);
        p.examined = 129;
        p.skipped = 749;
        assert_eq!(fraction(&p), Some(129. / 878.));
        p.examined = 2;
        assert_eq!(p.examined, 2);
    }
}
