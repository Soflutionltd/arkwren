//! The window: the sidebar on the left, the chosen screen on the right.

mod decision;
#[cfg(target_os = "macos")]
pub(crate) mod menu;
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

const SECTION_ICONS: [&str; 7] = [
    "icons/home.svg",
    "icons/clean.svg",
    "icons/apps.svg",
    "icons/files.svg",
    "icons/performance.svg",
    "icons/security.svg",
    "icons/history.svg",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Home,
    Cleaning,
    Applications,
    Security,
    Settings,
}

pub struct Shell {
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
    security: Entity<Security>,
    settings: Entity<Settings>,
}

impl Shell {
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
        let security = cx.new(|cx| Security::new(look, &session, cx));
        cx.observe(&security, |shell, _, cx| {
            if shell.screen == Screen::Security {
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
        let settings = cx.new(|_| Settings::new(look, &session));
        #[cfg(target_os = "macos")]
        let bar = menu::Bar::new(
            lang,
            session.as_ref().ok().map(|s| s.places.clone()),
            &settings,
            cx,
        );
        Self {
            question: None,
            waiting: false,
            multiple: false,
            focus_keep: false,
            keep: cx.focus_handle().tab_stop(true),
            #[cfg(target_os = "macos")]
            bar,
            look,
            screen: Screen::Home,
            home: cx.new(|cx| Home::new(look, &session, cx)),
            cleaning: cx.new(|_| Cleaning::new(look, &session)),
            applications,
            security,
            settings,
        }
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
            .h(px(30.))
            .rounded_md()
            .text_color(tint)
            .child(svg().path(icon).size(px(16.)).text_color(tint))
            .child(div().flex_1().child(say((name, 0usize), label)));
        if current {
            row.bg(colors.selected).font_weight(FontWeight::MEDIUM)
        } else {
            row.focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |style| style.bg(colors.selected))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.screen = screen;
                    if screen == Screen::Applications {
                        shell.applications.update(cx, |view, cx| view.open(cx));
                    }
                    cx.notify();
                }))
        }
    }

    fn sidebar(&self, colors: Palette, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let lang = self.look.lang;
        let mut list = div().flex().flex_col().gap_1();
        for (index, (label, icon)) in lang.sections().into_iter().zip(SECTION_ICONS).enumerate() {
            let open = match index {
                0 => Some((Screen::Home, "open-home")),
                1 => Some((Screen::Cleaning, "open-cleaning")),
                2 => Some((Screen::Applications, "open-applications")),
                5 => Some((Screen::Security, "open-security")),
                _ => None,
            };
            if let Some((screen, name)) = open {
                list = list.child(self.link(colors, screen, name, icon, label, cx));
                continue;
            }
            let tint = colors.faint;
            let row = div()
                .flex()
                .items_center()
                .gap_2()
                .px_2()
                .h(px(30.))
                .rounded_md()
                .text_color(tint)
                .child(svg().path(icon).size(px(16.)).text_color(tint))
                .child(div().flex_1().child(say(("section", index), label)));
            let row = row.child(
                div()
                    .text_size(px(10.))
                    .text_color(colors.faint)
                    .child(say(("later", index), lang.coming())),
            );
            list = list.child(row);
        }
        div()
            .w(px(200.))
            .flex_none()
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
            .child(div().flex_1())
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
        root.child(self.sidebar(colors, cx)).child(
            div()
                .id("screen")
                .flex_1()
                .min_w_0()
                .h_full()
                .overflow_y_scroll()
                .pt(px(44.))
                .px(px(32.))
                .pb(px(28.))
                .child(match self.screen {
                    Screen::Home => self.home.clone().into_any_element(),
                    Screen::Applications => self.applications.clone().into_any_element(),
                    Screen::Cleaning => self.cleaning.clone().into_any_element(),
                    Screen::Security => self.security.clone().into_any_element(),
                    Screen::Settings => self.settings.clone().into_any_element(),
                }),
        )
    }
}
