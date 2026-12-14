//! The home screen: the state of the computer in one sentence, one main
//! action, and the last analysis.

use std::time::SystemTime;

use base::ScheduledReport;
use gpui::{
    Context, ElementId, FontWeight, IntoElement, Render, Role, SharedString, Text, Window, div,
    prelude::*, px, svg,
};

use crate::model::{self, Overview, Session};
use crate::text::Lang;
use crate::theme::{Palette, is_dark, palette};

const SECTION_ICONS: [&str; 7] = [
    "icons/home.svg",
    "icons/clean.svg",
    "icons/apps.svg",
    "icons/files.svg",
    "icons/performance.svg",
    "icons/security.svg",
    "icons/history.svg",
];

/// A text that screen readers can read: it needs a name of its own.
fn say(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Text {
    Text::new(id.into(), text.into())
}

enum Analysis {
    Idle,
    Running,
    Failed(String),
}

pub struct Home {
    lang: Lang,
    /// Forced by `--appearance`; otherwise the window's own appearance.
    dark: Option<bool>,
    session: Result<Session, String>,
    overview: Result<Overview, String>,
    last: Option<ScheduledReport>,
    analysis: Analysis,
}

impl Home {
    pub fn new(dark: Option<bool>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = model::session();
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .ok();
        let lang = Lang::choose(
            session
                .as_ref()
                .map_or(base::Language::Auto, |session| session.language),
            locale.as_deref(),
        );
        let (last, analysis) = match session
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|session| model::last_analysis(&session.places))
        {
            Ok(last) => (last, Analysis::Idle),
            Err(error) => (None, Analysis::Failed(error)),
        };
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        Self {
            lang,
            dark,
            session,
            overview: model::overview(),
            last,
            analysis,
        }
    }

    fn analyse(&mut self, cx: &mut Context<Self>) {
        let Ok(session) = &self.session else {
            return;
        };
        if matches!(self.analysis, Analysis::Running) {
            return;
        }
        self.analysis = Analysis::Running;
        cx.notify();
        let env = session.env.clone();
        let places = session.places.clone();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { model::analyse(&env, &places) })
                .await;
            // The window may be gone by the time the analysis ends.
            let _ = this.update(cx, |home, cx| {
                match outcome {
                    Ok(report) => {
                        home.last = Some(report);
                        home.analysis = Analysis::Idle;
                    }
                    Err(error) => home.analysis = Analysis::Failed(error),
                }
                home.overview = model::overview();
                cx.notify();
            });
        })
        .detach();
    }

    fn sidebar(&self, colors: Palette) -> impl IntoElement {
        let mut list = div().flex().flex_col().gap_1();
        for (index, (label, icon)) in self
            .lang
            .sections()
            .into_iter()
            .zip(SECTION_ICONS)
            .enumerate()
        {
            let current = index == 0;
            let tint = if current { colors.text } else { colors.faint };
            let mut row = div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(30.))
                .rounded_md()
                .text_color(tint)
                .child(svg().path(icon).size(px(16.)).text_color(tint))
                .child(div().flex_1().child(say(("section", index), label)));
            if current {
                row = row.bg(colors.selected).font_weight(FontWeight::MEDIUM);
            } else {
                row = row.child(
                    div()
                        .text_size(px(10.))
                        .text_color(colors.faint)
                        .child(say(("later", index), self.lang.coming())),
                );
            }
            list = list.child(row);
        }
        div()
            .w(px(208.))
            .h_full()
            .flex()
            .flex_col()
            .gap_4()
            .pt(px(52.))
            .px_3()
            .bg(colors.sidebar)
            .border_r_1()
            .border_color(colors.line)
            .text_size(px(13.))
            .child(
                div()
                    .px_2()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.quiet)
                    .child(say("product", base::PRODUCT.name)),
            )
            .child(list)
    }

    fn state(&self, colors: Palette) -> impl IntoElement {
        let lang = self.lang;
        let block = div().flex().flex_col().gap_2();
        let overview = match &self.overview {
            Ok(overview) => overview,
            Err(_) => {
                return block.child(
                    div()
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say("unknown-state", lang.unknown_state())),
                );
            }
        };
        let tone = match overview.score {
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
        if overview.reasons.is_empty() {
            reasons = reasons.child(say("all-clear", lang.all_clear()));
        }
        for (index, reason) in overview.reasons.iter().take(3).enumerate() {
            reasons = reasons.child(say(("reason", index), lang.reason(reason)));
        }
        let fact = |id: &'static str, title: &'static str, value: String, detail: String| {
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .p_4()
                .rounded_lg()
                .bg(colors.card)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.quiet)
                        .child(say((id, 0usize), title)),
                )
                .child(
                    div()
                        .text_size(px(20.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say((id, 1usize), value)),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.faint)
                        .child(say((id, 2usize), detail)),
                )
        };
        let mut facts = div().flex().gap_3();
        if let Some((free, total)) = overview.disk {
            facts = facts.child(fact(
                "disk",
                lang.free_disk(),
                lang.size(free),
                lang.of(&lang.size(total)),
            ));
        }
        let (available, total) = overview.memory;
        facts = facts.child(fact(
            "memory",
            lang.free_memory(),
            lang.size(available),
            lang.of(&lang.size(total)),
        ));
        block
            .gap_6()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_5()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .items_center()
                            .justify_center()
                            .size(px(84.))
                            .rounded_full()
                            .border_2()
                            .border_color(tone)
                            .child(
                                div()
                                    .text_size(px(28.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(tone)
                                    .child(say("score", overview.score.to_string())),
                            )
                            .child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(colors.quiet)
                                    .child(say("score-label", lang.score_label())),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(
                                div()
                                    .id("headline")
                                    .role(Role::Heading)
                                    .aria_level(1)
                                    .aria_label(lang.headline(overview.score))
                                    .text_size(px(24.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(say("headline-text", lang.headline(overview.score))),
                            )
                            .child(reasons),
                    ),
            )
            .child(facts)
    }

    fn action(&self, colors: Palette, cx: &mut Context<Self>) -> impl IntoElement {
        let lang = self.lang;
        let running = matches!(self.analysis, Analysis::Running);
        let ready = self.session.is_ok() && !running;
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
            .h(px(40.))
            .px(px(28.))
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
        div().flex().items_center().gap_4().child(button).child(
            div()
                .text_size(px(12.))
                .text_color(colors.quiet)
                .child(say("analyse-hint", lang.analyse_hint())),
        )
    }

    fn last(&self, colors: Palette) -> impl IntoElement {
        let lang = self.lang;
        let (line, when): (SharedString, Option<String>) = match (&self.analysis, &self.last) {
            (Analysis::Failed(reason), _) => (lang.failed(reason).into(), None),
            (_, None) => (lang.never().into(), None),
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
        let mut card = div()
            .flex()
            .flex_col()
            .gap_1()
            .p_4()
            .rounded_lg()
            .border_1()
            .border_color(colors.line)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.quiet)
                    .child(say("last-title", lang.last_title())),
            )
            .child(div().text_size(px(14.)).child(say("last-line", line)));
        if let Some(when) = when {
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.faint)
                    .child(say("last-when", when)),
            );
        }
        card
    }
}

impl Render for Home {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = palette(self.dark.unwrap_or_else(|| is_dark(window.appearance())));
        div()
            .id("window")
            .role(Role::Application)
            .aria_label(base::PRODUCT.name)
            .flex()
            .size_full()
            .bg(colors.window)
            .text_color(colors.text)
            .child(self.sidebar(colors))
            .child(
                div()
                    .flex_1()
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap_8()
                    .pt(px(64.))
                    .px(px(48.))
                    .pb(px(40.))
                    .child(self.state(colors))
                    .child(self.action(colors, cx))
                    .child(div().flex_1())
                    .child(self.last(colors)),
            )
    }
}
