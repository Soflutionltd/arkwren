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
    schedule: Schedule,
    pub(crate) changing: bool,
    #[cfg(target_os="macos")]
    pub(crate) desktop:base::desktop::Preferences,
    #[cfg(target_os="macos")]
    pub(crate) notice:Option<&'static str>,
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
            #[cfg(target_os="macos")]
            desktop:session.as_ref().map(|s|s.settings.desktop).unwrap_or_default(),
            #[cfg(target_os="macos")]
            notice:None,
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
        let column=div()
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
            ;
        #[cfg(target_os="macos")]
        let column=column.child(self.desktop_settings(colors,cx));
        column.child(card)
    }
}

#[cfg(target_os="macos")]
impl Settings {
    fn set_desktop(&mut self, next:base::desktop::Preferences, cx:&mut Context<Self>){
        let Some((file,_))=self.places.clone() else {return};
        if self.changing{return}
        self.changing=true;
        cx.notify();
        cx.spawn(async move|this,cx|{
            let result=cx.background_executor().spawn(async move{base::desktop::save(&file,next)}).await;
            let _=this.update(cx,|view,cx|{
                view.changing=false;
                if result.is_ok(){view.desktop=next;view.notice=None;}else{view.notice=Some(view.look.lang.desktop_error())}
                cx.notify();
            });
        }).detach();
    }

    fn toggle(&self,label:&'static str,on:bool,next:base::desktop::Preferences,colors:crate::theme::Palette,cx:&mut Context<Self>)->impl IntoElement{
        let button=div().id(label).role(Role::CheckBox).aria_label(label)
            .aria_toggled(if on {gpui::Toggled::True}else{gpui::Toggled::False})
            .flex().items_center().justify_between().text_size(px(13.)).gap_4().py_1()
            .child(say("preference",label))
            .child(div().w(px(38.)).h(px(22.)).flex().items_center().px(px(3.)).rounded_full()
                .when(on,|d|d.justify_end()).bg(if on{colors.accent}else{colors.faint})
                .child(div().size(px(16.)).rounded_full().bg(colors.window)));
        if self.changing||self.places.is_none(){button.opacity(0.65)}
        else{button.focusable().tab_stop(true).cursor_pointer().on_click(cx.listener(move|view,_,_,cx|view.set_desktop(next,cx)))}
    }
    fn desktop_settings(&self,colors:crate::theme::Palette,cx:&mut Context<Self>)->gpui::Div {
        use base::desktop::Preferences;
        let l=self.look.lang;
        let p=self.desktop;
        let mut card=div().flex().flex_col().gap_2().p_5().rounded_lg().bg(colors.card)
            .child(div().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).child(say("desktop-title",l.desktop_title())))
            .child(self.toggle(l.stay_menu(),p.stay_in_menu,Preferences{stay_in_menu:!p.stay_in_menu,..p},colors,cx));
        if p.stay_in_menu{
            card=card.child(div().text_size(px(12.)).text_color(colors.quiet).child(say("stay-hint",l.stay_hint())))
                .child(self.toggle(l.hide_dock(),p.hide_dock,Preferences{hide_dock:!p.hide_dock,..p},colors,cx));
        }
        card=card.child(self.toggle(l.menu_stats(),p.show_stats,Preferences{show_stats:!p.show_stats,..p},colors,cx));
        if let Some(error)=self.notice{card=card.child(div().text_size(px(13.)).text_color(colors.bad).child(say("menu-error",error)))}
        card
    }
}
