//! Persistent desktop and scheduled scan settings.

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
    pub(crate) schedule: Schedule,
    pub(crate) changing: bool,
    pub(crate) desktop: base::desktop::Preferences,
    pub(crate) notice: Option<&'static str>,
    #[cfg(target_os = "macos")]
    pub(crate) updates: UpdateState,
    pub(crate) rules: security::updates::Status,
    rule_locations: Option<base::Places>,
    rule_task: Option<gpui::Task<()>>,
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
            desktop: session
                .as_ref()
                .map(|s| s.settings.desktop)
                .unwrap_or_default(),
            notice: None,
            #[cfg(target_os = "macos")]
            updates: UpdateState::default(),
            rules: security::updates::Status::Disabled,
            rule_locations: session.as_ref().ok().map(|session| session.places.clone()),
            rule_task: None,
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
        let column = div().flex().flex_col().gap_5().child(
            div()
                .id("settings-heading")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(lang.settings())
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say("settings-title", lang.settings())),
        );
        #[cfg(target_os = "macos")]
        let column = column
            .child(self.desktop_settings(colors, cx))
            .child(self.update_settings(colors, cx));
        let mut rules = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_5()
            .rounded_lg()
            .bg(colors.card)
            .text_size(px(13.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("rules-title", lang.rule_title())),
            );
        if security::updates::configured() || self.desktop.auto_rules {
            rules = rules.child(self.toggle(
                lang.rule_toggle(),
                self.desktop.auto_rules,
                base::desktop::Preferences {
                    auto_rules: !self.desktop.auto_rules,
                    ..self.desktop
                },
                colors,
                cx,
            ));
        }
        rules = rules
            .child(
                div()
                    .text_color(colors.quiet)
                    .child(say("rules-privacy", lang.rule_privacy())),
            )
            .child(say("rules-status", lang.rule_status(self.rules)));
        if let Some(error) = self.notice {
            rules = rules.child(div().text_color(colors.bad).child(say("save-error", error)));
        }
        column.child(rules).child(card)
    }
}

impl Settings {
    pub(crate) fn watch_rules(&mut self, cx: &mut Context<Self>) {
        use security::updates::{self, Status};
        self.rule_task = None;
        self.rules = if updates::configured() {
            Status::Disabled
        } else {
            Status::Unconfigured
        };
        cx.notify();
        if !self.desktop.auto_rules || !updates::configured() {
            return;
        }
        let Some(places) = self.rule_locations.clone() else {
            return;
        };
        self.rule_task = Some(cx.spawn(async move |this, cx| {
            loop {
                if this
                    .update(cx, |v, cx| {
                        v.rules = Status::Checking;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                let p = places.clone();
                let status = cx
                    .background_executor()
                    .spawn(async move { updates::check(&p) })
                    .await;
                if this
                    .update(cx, |v, cx| {
                        v.rules = status;
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6 * 3600))
                    .await;
            }
        }));
    }

    fn set_desktop(&mut self, next: base::desktop::Preferences, cx: &mut Context<Self>) {
        let Some((file, _)) = self.places.clone() else {
            return;
        };
        if self.changing {
            return;
        }
        self.changing = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { base::desktop::save(&file, next) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.changing = false;
                if result.is_ok() {
                    #[cfg(target_os = "macos")]
                    if next.auto_update != view.desktop.auto_update {
                        view.updates = UpdateState::default();
                    }
                    let restart = next.auto_rules != view.desktop.auto_rules;
                    view.desktop = next;
                    if restart {
                        view.watch_rules(cx);
                    }
                    view.notice = None;
                } else {
                    view.notice = Some(view.look.lang.desktop_error())
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle(
        &self,
        label: &'static str,
        on: bool,
        next: base::desktop::Preferences,
        colors: crate::theme::Palette,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let button = div()
            .id(label)
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(if on {
                gpui::Toggled::True
            } else {
                gpui::Toggled::False
            })
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(13.))
            .gap_4()
            .py_1()
            .child(say("preference", label))
            .child(
                div()
                    .w(px(38.))
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .px(px(3.))
                    .rounded_full()
                    .when(on, |d| d.justify_end())
                    .bg(if on { colors.accent } else { colors.faint })
                    .child(div().size(px(16.)).rounded_full().bg(colors.window)),
            );
        if self.changing || self.places.is_none() {
            button.opacity(0.65)
        } else {
            button
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .on_click(cx.listener(move |view, _, _, cx| view.set_desktop(next, cx)))
        }
    }
    #[cfg(target_os = "macos")]
    fn desktop_settings(&self, colors: crate::theme::Palette, cx: &mut Context<Self>) -> gpui::Div {
        use base::desktop::Preferences;
        let l = self.look.lang;
        let p = self.desktop;
        let mut card = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_5()
            .rounded_lg()
            .bg(colors.card)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(say("desktop-title", l.desktop_title())),
            )
            .child(self.toggle(
                l.stay_menu(),
                p.stay_in_menu,
                Preferences {
                    stay_in_menu: !p.stay_in_menu,
                    ..p
                },
                colors,
                cx,
            ));
        if p.stay_in_menu {
            card = card
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.quiet)
                        .child(say("stay-hint", l.stay_hint())),
                )
                .child(self.toggle(
                    l.hide_dock(),
                    p.hide_dock,
                    Preferences {
                        hide_dock: !p.hide_dock,
                        ..p
                    },
                    colors,
                    cx,
                ));
        }
        card = card.child(self.toggle(
            l.menu_stats(),
            p.show_stats,
            Preferences {
                show_stats: !p.show_stats,
                ..p
            },
            colors,
            cx,
        ));
        card
    }
}

#[cfg(target_os = "macos")]
#[derive(Default)]
pub(crate) struct UpdateState {
    next: Option<std::time::Instant>,
    checking: bool,
    message: Option<&'static str>,
    pub(crate) ready: Option<base::updates::Ready>,
    pub(crate) requested: bool,
}

#[cfg(target_os = "macos")]
impl Settings {
    pub(crate) fn update_error(&mut self, error: base::updates::Error, cx: &mut Context<Self>) {
        use base::updates::Error;
        let l = self.look.lang;
        self.updates.message = Some(match error {
            Error::Configuration => l.no_channel(),
            Error::Network => l.update_network(),
            Error::Invalid => l.update_invalid(),
            Error::Installation | Error::Restart => l.update_failed(),
            Error::Recovery => l.recovery_failed(),
        });
        self.updates.requested = false;
        cx.notify();
    }
    pub(crate) fn check(&mut self, places: &base::Places, cx: &mut Context<Self>) {
        use std::time::{Duration, Instant};
        if !self.desktop.auto_update
            || self.changing
            || !base::updates::configured()
            || self.updates.checking
            || self.updates.ready.is_some()
            || self.updates.next.is_some_and(|t| t > Instant::now())
        {
            return;
        }
        let places = places.clone();
        let next = Instant::now() + Duration::from_secs(6 * 3600);
        self.updates.next = Some(next);
        self.updates.checking = true;
        self.updates.message = Some(self.look.lang.update_checking());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { base::updates::check(&places) })
                .await;
            let _ = this.update(cx, |v, cx| {
                if !v.desktop.auto_update || v.updates.next != Some(next) {
                    return;
                }
                v.updates.checking = false;
                match result {
                    Ok(ready) => {
                        v.updates.message = Some(v.look.lang.update_current());
                        v.updates.ready = ready;
                    }
                    Err(e) => v.update_error(e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn update_settings(&self, colors: crate::theme::Palette, cx: &mut Context<Self>) -> gpui::Div {
        use base::desktop::Preferences;
        let l = self.look.lang;
        let p = self.desktop;
        let hint = if base::updates::configured() {
            l.update_hint()
        } else {
            l.no_channel()
        };
        let mut card = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_5()
            .rounded_lg()
            .bg(colors.card)
            .text_size(px(13.))
            .child(
                div()
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say(
                        "updates-title",
                        format!("{}  ·  {}", l.updates(), env!("CARGO_PKG_VERSION")),
                    )),
            )
            .child(self.toggle(
                l.update_toggle(),
                p.auto_update,
                Preferences {
                    auto_update: !p.auto_update,
                    ..p
                },
                colors,
                cx,
            ))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.quiet)
                    .child(say("channel", hint)),
            );
        if p.auto_update {
            if p.stay_in_menu {
                card = card.child(self.toggle(
                    l.restart_toggle(),
                    p.silent_restart,
                    Preferences {
                        silent_restart: !p.silent_restart,
                        ..p
                    },
                    colors,
                    cx,
                ));
            }
            if let Some(ready) = &self.updates.ready {
                card = card.child(say(
                    "ready",
                    format!("{} · {}", l.update_ready(), ready.version()),
                ));
                if self.updates.requested {
                    card = card.child(say("pending", l.update_pending()))
                } else {
                    card = card.child(
                        div()
                            .id("restart-app")
                            .role(Role::Button)
                            .aria_label(l.update_install())
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .p_3()
                            .rounded_lg()
                            .bg(colors.accent)
                            .text_color(colors.on_accent)
                            .child(say("install", l.update_install()))
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.updates.requested = true;
                                cx.notify()
                            })),
                    );
                }
            } else if let Some(message) = self.updates.message {
                card = card.child(say("update-state", message))
            }
        }
        card
    }
}
