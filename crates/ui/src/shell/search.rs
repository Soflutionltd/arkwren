//! A keyboard launcher. File filters apply only to an explicitly chosen folder.
use super::*;
use base::files::Search;
use gpui::{Div, KeyDownEvent};

#[derive(Clone, Copy)]
enum Target {
    Page(Screen),
    Files(Search),
    Apps(bool),
}

impl Shell {
    pub(super) fn open_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.reviewing(cx)
            || self.question.is_some()
            || self.waiting
            || self.applications.read(cx).confirming()
            || self.security.read(cx).showing_dialog()
        {
            return;
        }
        self.query = Some(String::new());
        self.search_focus.focus(window, cx);
        cx.notify();
    }

    fn targets(&self, cx: &Context<Self>) -> Vec<(&'static str, Target)> {
        let lang = self.look.lang;
        let mut choices = Vec::new();
        let query = self.query.as_deref().unwrap_or_default().trim();
        for (i, (screen, _, _)) in SECTIONS.iter().enumerate() {
            let name = if i == 0 {
                lang.overview()
            } else {
                lang.sections()[i]
            };
            if name.to_lowercase().contains(&query.to_lowercase()) {
                choices.push((name, Target::Page(*screen)));
            }
        }
        for (name, page) in [
            (lang.statistics(), Screen::Stats),
            (lang.settings(), Screen::Settings),
        ] {
            if name.to_lowercase().contains(&query.to_lowercase()) {
                choices.push((name, Target::Page(page)));
            }
        }
        if self.files.read(cx).can_search()
            && base::FileFilter::parse(query, std::time::SystemTime::now()).is_some()
        {
            choices.push((lang.find_large(), Target::Files(Search::Largest)));
            choices.push((lang.find_dups(), Target::Files(Search::Duplicates)));
        }
        if !query.contains(':') && !query.is_empty() && self.applications.read(cx).can_search() {
            choices.push((lang.find_apps(), Target::Apps(false)));
            if cfg!(target_os = "macos") {
                choices.push((lang.find_signed(), Target::Apps(true)));
            }
        }
        choices
    }

    fn launch(&mut self, target: Target, cx: &mut Context<Self>) {
        let Some(query) = self.query.take() else {
            return;
        };
        let query = query.trim().to_owned();
        match target {
            Target::Page(page) => self.navigate(page, cx),
            Target::Files(mode) => {
                self.navigate(Screen::Files, cx);
                self.files.update(cx, |v, cx| v.search(mode, query, cx));
            }
            Target::Apps(publisher) => {
                self.screen = Screen::Applications;
                self.applications
                    .update(cx, |v, cx| v.search(query, publisher, cx));
            }
        }
        cx.notify();
    }

    fn edit_query(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = &event.keystroke;
        let command = stroke.modifiers.platform || stroke.modifiers.control;
        let Some(query) = &mut self.query else {
            return;
        };
        match stroke.key.as_str() {
            "escape" => self.query = None,
            "enter" if self.search_focus.is_focused(window) => {
                if let Some((_, target)) = self.targets(cx).first() {
                    self.launch(*target, cx);
                }
            }
            "tab" if stroke.modifiers.shift => window.focus_prev(cx),
            "tab" => window.focus_next(cx),
            "backspace" if command => query.clear(),
            "backspace" => {
                query.pop();
            }
            "v" if command => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    query.extend(
                        text.chars()
                            .filter(|c| !c.is_control())
                            .take(256usize.saturating_sub(query.chars().count())),
                    );
                }
            }
            _ if !command && query.len() < 1024 => {
                if let Some(text) = &stroke.key_char {
                    query.extend(text.chars().filter(|c| !c.is_control()));
                } else if stroke.key == "space" {
                    query.push(' ');
                } else if stroke.key.chars().count() == 1 {
                    query.push_str(&stroke.key);
                } else {
                    return;
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(super) fn launcher(&self, colors: Palette, query: &str, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .w(px(670.))
            .p_6()
            .rounded_2xl()
            .bg(colors.card)
            .shadow_lg()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(say("search-title", lang.search_all()))
                    .child(
                        Applications::button(colors, "leave-search", lang.go_back(), false)
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.query = None;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("edit-search")
                    .track_focus(&self.search_focus)
                    .cursor_text()
                    .p_3()
                    .bg(colors.window)
                    .border_1()
                    .border_color(colors.accent)
                    .rounded_lg()
                    .text_size(px(19.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .on_click(cx.listener(|s, _, window, cx| s.search_focus.focus(window, cx)))
                    .child(say("current-query", format!("{query}│"))),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.quiet)
                    .child(say("query-tip", lang.search_tip())),
            );
        let mut filters = div().flex().gap_2().flex_wrap();
        for (i, (label, token)) in [
            (lang.filter_video(), "type:video"),
            (lang.filter_images(), "type:image"),
            (lang.filter_archives(), "type:archive"),
            (lang.filter_big(), "min:1gb"),
            (lang.filter_age(), "older:180d"),
        ]
        .into_iter()
        .enumerate()
        {
            let active = query.split_whitespace().any(|w| w == token);
            filters = filters.child(
                Applications::button(colors, ("filter-query", i), label, active).on_click(
                    cx.listener(move |s, _, window, cx| {
                        if let Some(value) = &mut s.query {
                            let mut parts: Vec<_> =
                                value.split_whitespace().filter(|w| *w != token).collect();
                            if !active {
                                parts.push(token);
                            }
                            *value = parts.join(" ");
                            if !value.is_empty() {
                                value.push(' ');
                            }
                        }
                        s.search_focus.focus(window, cx);
                        cx.notify();
                    }),
                ),
            );
        }
        panel = panel.child(filters);
        let choices = self.targets(cx);
        if choices.is_empty() {
            panel = panel.child(say(
                "bad-filter",
                if base::FileFilter::parse(query, std::time::SystemTime::now()).is_none() {
                    lang.filter_error()
                } else {
                    lang.search_busy()
                },
            ));
        }
        let mut grid = div().flex().flex_wrap().gap_2();
        for (i, (name, destination)) in choices.into_iter().enumerate() {
            grid = grid.child(
                Applications::button(colors, ("search-go", i), name, i == 0)
                    .on_click(cx.listener(move |s, _, _, cx| s.launch(destination, cx))),
            );
        }
        div()
            .size_full()
            .flex()
            .justify_center()
            .items_center()
            .on_key_down(cx.listener(Self::edit_query))
            .child(panel.child(grid))
    }
}
