//! The window: the sidebar on the left, the chosen screen on the right.

mod decision;
#[cfg(target_os = "macos")]
pub(crate) mod menu;
mod search;
use gpui::{
    Context, Entity, FontWeight, IntoElement, Render, Role, Window, div, prelude::*, px, svg,
};

use crate::applications::Applications;
use crate::cleaning::Cleaning;
use crate::home::{Home, say};
use crate::model;
use crate::protection::Security;
use crate::settings::Settings;
use crate::text::Lang;
use crate::theme::{Look, Palette};
use crate::tools::{Kind, StopFiles, Tools};

const SECTIONS: [(Screen, &str, &str); 7] = [
    (Screen::Home, "open-home", "icons/dashboard.svg"),
    (Screen::Cleaning, "open-cleaning", "icons/sweep.svg"),
    (Screen::Applications, "open-applications", "icons/apps.svg"),
    (Screen::Files, "open-files", "icons/files.svg"),
    (
        Screen::Performance,
        "open-performance",
        "icons/performance.svg",
    ),
    (Screen::Security, "open-security", "icons/security.svg"),
    (Screen::History, "open-history", "icons/history.svg"),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Screen {
    Stats,
    Home,
    Cleaning,
    Applications,
    Files,
    Performance,
    History,
    Security,
    Settings,
}

impl gpui::EventEmitter<Screen> for Home {}
pub struct Shell {
    search_focus: gpui::FocusHandle,
    query: Option<String>,
    capacity: Option<(u64, u64)>,
    look: Look,
    question: Option<bool>,
    waiting: bool,
    multiple: bool,
    focus_keep: bool,
    keep: gpui::FocusHandle,
    #[cfg(target_os = "macos")]
    pub(crate) bar: menu::Bar,
    screen: Screen,
    home: Entity<Home>,
    cleaning: Entity<Cleaning>,
    applications: Entity<Applications>,
    files: Entity<Tools>,
    performance: Entity<Tools>,
    history: Entity<Tools>,
    file_question: bool,
    security: Entity<Security>,
    settings: Entity<Settings>,
}

impl Shell {
    pub fn new(dark: Option<bool>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let session = model::session();
        let locale = std::env::var("LC_ALL")
            .or_else(|_| std::env::var("LANG"))
            .ok();
        #[cfg(target_os = "macos")]
        let locale = platform::preferred_language().or(locale);
        let lang = Lang::choose(
            session
                .as_ref()
                .map_or(base::Language::Auto, |session| session.language),
            locale.as_deref(),
        );
        let look = Look { lang, dark };
        cx.observe_window_appearance(window, |_, _, cx| cx.notify())
            .detach();
        let applications = cx.new(|cx| Applications::new(look, &session, cx));
        cx.observe(&applications, |shell, _, cx| {
            if shell.screen == Screen::Applications {
                cx.notify();
            }
        })
        .detach();
        let files = cx.new(|cx| Tools::new(look, Kind::Files, cx));
        let performance = cx.new(|cx| Tools::new(look, Kind::Performance, cx));
        let history = cx.new(|cx| Tools::new(look, Kind::History, cx));
        for entity in [&files, &performance, &history] {
            cx.observe(entity, |shell, _, cx| {
                if shell.file_question
                    && shell.question == Some(false)
                    && shell.files.read(cx).stop.is_none()
                {
                    shell.question = None;
                }
                cx.notify()
            })
            .detach();
        }
        cx.subscribe(&files, |shell, _, _: &StopFiles, cx| {
            if shell.files.read(cx).stop.is_some() {
                shell.ask(false, cx);
                shell.file_question = true;
            }
        })
        .detach();
        let security = cx.new(|cx| Security::new(look, &session, cx));
        let cleaning = security.read(cx).storage.clone();
        cx.observe(&security, |shell, _, cx| {
            if matches!(shell.screen, Screen::Security | Screen::Cleaning) {
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(
            &security,
            |shell, _, _: &crate::protection::StopRequest, cx| {
                if shell.security.read(cx).scanning() {
                    shell.ask(false, cx)
                }
            },
        )
        .detach();
        let home = cx.new(|cx| Home::new(look, &session, cx));
        #[cfg(target_os = "macos")]
        {
            home.update(cx, |view, cx| view.count_apps(cx));
            cx.subscribe(
                &applications,
                |shell, _, _: &crate::applications::InventoryChanged, cx| {
                    shell.home.update(cx, |view, cx| view.count_apps(cx));
                },
            )
            .detach();
        }
        #[cfg(target_os = "macos")]
        {
            cx.subscribe(
                &security,
                |shell, _, checks: &crate::protection::SystemChecked, cx| {
                    shell.home.update(cx, |h, cx| {
                        h.checks = Some(checks.0.clone());
                        cx.notify();
                    });
                },
            )
            .detach();
            security.update(cx, |view, cx| view.check_system(cx));
        }
        cx.subscribe(&home, |shell, _, _: &crate::home::Analyse, cx| {
            if shell.cleaning.read(cx).pending() {
                shell.navigate(Screen::Cleaning, cx);
            } else {
                shell
                    .cleaning
                    .update(cx, |cleaning, cx| cleaning.analyse(cx));
            }
        })
        .detach();
        cx.subscribe(
            &cleaning,
            |shell, _, status: &crate::cleaning::AnalysisUpdate, cx| {
                shell
                    .home
                    .update(cx, |home, cx| home.update_analysis(status, cx));
            },
        )
        .detach();
        cx.subscribe(&home, |shell, _, disk: &crate::home::Capacity, cx| {
            let (free, total) = disk.0;
            if shell.capacity.is_none_or(|(previous, volume)| {
                previous / 10_000_000 != free / 10_000_000 || volume != total
            }) {
                shell.capacity = Some(disk.0);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe(&home, |shell, _, _: &crate::home::ShowStats, cx| {
            shell.screen = Screen::Stats;
            shell.home.update(cx, |v, cx| {
                v.details = true;
                cx.notify();
            });
            cx.notify();
        })
        .detach();
        cx.subscribe(&home, |shell, _, request: &crate::home::Quick, cx| {
            shell.screen = Screen::Security;
            shell.security.update(cx, |v, cx| v.global(request.0, cx));
            cx.notify();
        })
        .detach();
        cx.subscribe(&home, |shell, _, screen: &Screen, cx| {
            shell.navigate(*screen, cx);
            if *screen == Screen::Cleaning && !shell.security.read(cx).scanning() {
                shell.cleaning.update(cx, |v, cx| v.start_review(cx));
            }
        })
        .detach();
        cx.observe_keystrokes(|shell, event, window, cx| {
            let key = &event.keystroke;
            if (key.modifiers.platform || key.modifiers.control)
                && key.key == "k"
                && shell.query.is_none()
            {
                shell.open_search(window, cx);
            }
        })
        .detach();
        let settings = cx.new(|_| Settings::new(look, &session));
        cx.observe(&settings, |shell, settings, cx| {
            let status = settings.read(cx).rules;
            if shell.security.read(cx).rule_status != status {
                shell.security.update(cx, |view, cx| {
                    view.rule_status = status;
                    if matches!(status, security::updates::Status::Installed(_)) {
                        view.prepare(cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
        settings.update(cx, |view, cx| view.watch_rules(cx));
        #[cfg(target_os = "macos")]
        let bar = menu::Bar::new(
            lang,
            session.as_ref().ok().map(|s| s.places.clone()),
            &settings,
            cx,
        );
        Self {
            query: None,
            capacity: None,
            search_focus: cx.focus_handle().tab_stop(true),
            question: None,
            waiting: false,
            multiple: false,
            focus_keep: false,
            keep: cx.focus_handle().tab_stop(true),
            #[cfg(target_os = "macos")]
            bar,
            look,
            screen: Screen::Home,
            home,
            cleaning,
            applications,
            files,
            performance,
            history,
            file_question: false,
            security,
            settings,
        }
    }

    fn navigate(&mut self, screen: Screen, cx: &mut Context<Self>) {
        self.screen = screen;
        self.home.update(cx, |view, cx| {
            view.details = screen == Screen::Stats;
            cx.notify();
        });
        if screen == Screen::Security {
            self.security.update(cx, |v, cx| v.prepare(cx));
        }
        if screen == Screen::History {
            self.history.update(cx, |v, cx| v.refresh(cx));
        }
        if screen == Screen::Applications {
            self.applications.update(cx, |view, cx| view.open(cx));
        }
        cx.notify();
    }

    /// One line of the sidebar that opens a screen.
    fn link(
        &self,
        colors: Palette,
        screen: Screen,
        name: &'static str,
        icon: &'static str,
        label: &'static str,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let current = self.screen == screen;
        let tint = if current { colors.text } else { colors.quiet };
        let row = div()
            .id(name)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .items_center()
            .gap_2()
            .px_2()
            .h(px(37.))
            .rounded_md()
            .text_color(tint)
            .child(svg().path(icon).size(px(18.)).text_color(tint))
            .child(div().flex_1().child(say((name, 0usize), label)));
        if current {
            row.bg(colors.card)
                .shadow_sm()
                .font_weight(FontWeight::SEMIBOLD)
        } else {
            row.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |style| style.bg(colors.selected))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.navigate(screen, cx);
                }))
        }
    }

    fn reviewing(&self, cx: &Context<Self>) -> bool {
        // An async preview can finish after a switch to another screen.
        match self.screen {
            Screen::Files => self.files.read(cx).confirming(),
            Screen::Performance => self.performance.read(cx).confirming(),
            Screen::History => self.history.read(cx).confirming(),
            _ => false,
        }
    }

    fn sidebar(
        &self,
        colors: Palette,
        tall: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement + use<> {
        let lang = self.look.lang;
        let mut list = div().flex().flex_col().gap_1();
        for i in [0, 1, 5, 4, 2, 3, 6] {
            let (screen, name, icon) = SECTIONS[i];
            if i == 3 {
                list = list.child(
                    div()
                        .px_2()
                        .pt_2()
                        .text_size(px(11.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(colors.quiet)
                        .child(say("files-label", lang.sections()[3].to_uppercase())),
                );
                for (idx, (mode, title, glyph)) in [
                    (None, lang.space_map(), "icons/drive.svg"),
                    (
                        Some(base::files::Search::Largest),
                        lang.largest(),
                        "icons/document.svg",
                    ),
                    (
                        Some(base::files::Search::Duplicates),
                        lang.copies(),
                        "icons/files.svg",
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    let active =
                        self.screen == Screen::Files && mode == Some(self.files.read(cx).mode());
                    list = list.child(
                        div()
                            .id(("file-link", idx))
                            .role(Role::Button)
                            .aria_label(title)
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .flex()
                            .gap_2()
                            .items_center()
                            .px_2()
                            .h(px(37.))
                            .rounded_md()
                            .text_color(colors.quiet)
                            .when(active, |row| {
                                row.bg(colors.card)
                                    .text_color(colors.text)
                                    .shadow_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                            })
                            .child(svg().path(glyph).size(px(18.)).text_color(colors.quiet))
                            .child(say(("file-destination", idx), title))
                            .hover(move |style| style.bg(colors.selected))
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                if let Some(mode) = mode {
                                    shell.navigate(Screen::Files, cx);
                                    shell.files.update(cx, |v, cx| v.switch_mode(mode, cx));
                                } else {
                                    shell.navigate(Screen::Home, cx);
                                    shell.home.update(cx, |home, cx| home.pick_map(cx));
                                }
                            })),
                    );
                }
                continue;
            }
            let label = if i == 0 {
                lang.overview()
            } else {
                lang.sections()[i]
            };
            list = list.child(self.link(colors, screen, name, icon, label, cx));
            if i == 0 {
                list = list
                    .child(self.link(
                        colors,
                        Screen::Stats,
                        "open-stats",
                        "icons/activity.svg",
                        lang.statistics(),
                        cx,
                    ))
                    .child(
                        div()
                            .pt_1()
                            .pb_1()
                            .px_2()
                            .text_size(px(11.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.quiet)
                            .child(say("tools-label", lang.toolbox())),
                    );
            }
        }
        div()
            .w(px(222.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .gap_2()
            .pt(px(48.))
            .px_3()
            .bg(colors.sidebar)
            .text_size(px(13.))
            .child(
                div()
                    .px_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_size(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(colors.text)
                    .child(gpui::img("icons/brand.svg").size(px(36.)))
                    .child(say("product", base::PRODUCT.name)),
            )
            .child(list)
            .child(div().flex_1())
            .when_some(self.capacity.filter(|_| tall), |view, (free, total)| {
                let used = total.saturating_sub(free);
                view.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .bg(colors.card)
                        .rounded_xl()
                        .border_1()
                        .border_color(colors.line)
                        .p_3()
                        .text_size(px(12.))
                        .child(say(
                            "disk-usage",
                            format!(
                                "{}  ·  {} / {}",
                                lang.disk(),
                                lang.size(used),
                                lang.size(total)
                            ),
                        ))
                        .child(
                            div().h(px(6.)).rounded_full().bg(colors.track).child(
                                div()
                                    .h_full()
                                    .rounded_full()
                                    .w(gpui::relative(used as f32 / total as f32))
                                    .bg(gpui::linear_gradient(
                                        90.,
                                        gpui::linear_color_stop(gpui::rgb(0x3954ff), 0.),
                                        gpui::linear_color_stop(gpui::rgb(0xb766f3), 1.),
                                    )),
                            ),
                        )
                        .child(
                            div()
                                .text_color(colors.quiet)
                                .child(say("disk-free", lang.free(&lang.size(free)))),
                        ),
                )
            })
            .child(div().pb_3().child(self.link(
                colors,
                Screen::Settings,
                "open-settings",
                "icons/settings.svg",
                lang.settings(),
                cx,
            )))
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        let root = div()
            .id("window")
            .role(Role::Application)
            .aria_label(base::PRODUCT.name)
            .flex()
            .size_full()
            .bg(colors.window)
            .text_color(colors.text);
        if self.question.is_some() || self.waiting {
            return root.child(self.decision(window, colors, cx));
        }
        // Keep sidebar buttons out of the keyboard and accessibility trees during a decision.
        if self.screen == Screen::Applications && self.applications.read(cx).confirming() {
            return root.child(self.applications.clone());
        }
        if self.screen == Screen::Security && self.security.read(cx).showing_dialog() {
            return root.child(self.security.clone());
        }
        let standalone = self.screen == Screen::Cleaning;
        if self.cleaning.read(cx).standalone != standalone {
            self.cleaning
                .update(cx, |cleaning, _| cleaning.standalone = standalone);
        }
        if let Some(query) = &self.query
            && !self.reviewing(cx)
        {
            return root.child(self.launcher(colors, query, cx));
        }
        let root = if self.reviewing(cx) {
            root
        } else {
            root.child(self.sidebar(colors, window.viewport_size().height >= px(730.), cx))
        };
        root.child(
            div()
                .id(("screen", self.screen as usize))
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .pt(px(8.))
                .px(px(if self.screen == Screen::Home {
                    12.
                } else {
                    32.
                }))
                .pb(px(28.))
                .when(!self.reviewing(cx), |v| {
                    v.child(
                        div().flex().justify_end().h(px(38.)).child(
                            div()
                                .id("search-all")
                                .role(Role::Button)
                                .aria_label(self.look.lang.search_all())
                                .focusable()
                                .tab_stop(true)
                                .cursor_pointer()
                                .text_color(colors.quiet)
                                .text_size(px(13.))
                                .px_3()
                                .py_1()
                                .child(say(
                                    "search-shortcut",
                                    format!(
                                        "{}   {}",
                                        if cfg!(target_os = "macos") {
                                            "⌘ K"
                                        } else {
                                            "Ctrl K"
                                        },
                                        self.look.lang.search_all()
                                    ),
                                ))
                                .on_click(cx.listener(|s, _, w, cx| s.open_search(w, cx))),
                        ),
                    )
                })
                .child(match self.screen {
                    Screen::Home | Screen::Stats => self.home.clone().into_any_element(),
                    Screen::Applications => self.applications.clone().into_any_element(),
                    Screen::Cleaning if self.security.read(cx).scanning() => {
                        self.security.clone().into_any_element()
                    }
                    Screen::Cleaning => self.cleaning.clone().into_any_element(),
                    Screen::Files => self.files.clone().into_any_element(),
                    Screen::Performance => self.performance.clone().into_any_element(),
                    Screen::History => self.history.clone().into_any_element(),
                    Screen::Security => self.security.clone().into_any_element(),
                    Screen::Settings => self.settings.clone().into_any_element(),
                }),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_sidebar_label_has_a_unique_destination_in_both_languages() {
        for lang in [Lang::En, Lang::Fr] {
            let labels = lang.sections();
            assert_eq!(SECTIONS.len(), labels.len());
            for (i, (screen, name, icon)) in SECTIONS.iter().enumerate() {
                assert!(!labels[i].is_empty() && !name.is_empty() && !icon.is_empty());
                assert!(
                    !SECTIONS[..i]
                        .iter()
                        .any(|(s, n, _)| s == screen || n == name)
                );
            }
        }
        assert!(
            SECTIONS[3].0 == Screen::Files
                && SECTIONS[4].0 == Screen::Performance
                && SECTIONS[6].0 == Screen::History
        );
    }
}
