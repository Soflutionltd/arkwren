//! The settings screen: how often the scan runs on its own.

use std::path::PathBuf;

use base::Schedule;
use gpui::{Context, FontWeight, IntoElement, Render, Role, Window, div, prelude::*, px};

use crate::home::say;
use crate::model::Session;
use crate::theme::Look;

pub struct Settings {
    look: Look,
    /// The settings file and the home folder; absent when the settings
    /// could not be read.
    places: Option<(PathBuf, PathBuf)>,
    schedule: Schedule,
    changing: bool,
    failure: Option<String>,
}

impl Settings {
    pub fn new(look: Look, session: &Result<Session, String>) -> Self {
        Self {
            look,
            places: session
                .as_ref()
                .ok()
                .map(|session| (session.places.settings_file.clone(), session.home.clone())),
            schedule: session
                .as_ref()
                .map_or(Schedule::Off, |session| session.schedule),
            changing: false,
            failure: session.as_ref().err().cloned(),
        }
    }

    fn choose(&mut self, schedule: Schedule, cx: &mut Context<Self>) {
        let Some((settings_file, home)) = self.places.clone() else {
            return;
        };
        if self.changing || schedule == self.schedule {
            return;
        }
        self.changing = true;
        self.failure = None;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move { base::set_scan_schedule(&settings_file, &home, schedule) })
                .await;
            // The window may be gone by the time the system answers.
            let _ = this.update(cx, |settings, cx| {
                settings.changing = false;
                match outcome {
                    Ok(_) => settings.schedule = schedule,
                    Err(error) => settings.failure = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Settings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        let lang = self.look.lang;
        let mut choices = div().flex().gap_2();
        for (index, schedule) in Schedule::ALL.into_iter().enumerate() {
            let label = lang.schedule_name(schedule);
            let current = schedule == self.schedule;
            let mut choice = div()
                .id(("schedule", index))
                .role(Role::RadioButton)
                .aria_label(label)
                .flex()
                .items_center()
                .h(px(34.))
                .px_4()
                .rounded_lg()
                .text_size(px(13.))
                .child(say(("schedule-label", index), label));
            choice = if current {
                choice
                    .bg(colors.accent)
                    .text_color(colors.on_accent)
                    .font_weight(FontWeight::SEMIBOLD)
            } else if self.places.is_some() && !self.changing {
                choice
                    .focusable()
                    .tab_stop(true)
                    .bg(colors.selected)
                    .cursor_pointer()
                    .hover(|style| style.opacity(0.8))
                    .on_click(cx.listener(move |settings, _, _, cx| settings.choose(schedule, cx)))
            } else {
                choice.bg(colors.selected).text_color(colors.faint)
            };
            choices = choices.child(choice);
        }
        let mut card = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_5()
            .rounded_lg()
            .bg(colors.card)
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("schedule-title", lang.schedule_title())),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.quiet)
                    .child(say("schedule-about", lang.schedule_about())),
            )
            .child(choices)
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.quiet)
                    .child(say("schedule-when", lang.schedule_when(self.schedule))),
            );
        if let Some(failure) = &self.failure {
            card = card.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.bad)
                    .child(say("schedule-failure", lang.schedule_failed(failure))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_5()
            .child(
                div()
                    .id("settings-heading")
                    .role(Role::Heading)
                    .aria_level(1)
                    .aria_label(lang.settings())
                    .text_size(px(22.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("settings-title", lang.settings())),
            )
            .child(card)
    }
}
