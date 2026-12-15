//! A stop request never sets a cancellation flag before explicit consent.
use super::{Palette, Shell};
use crate::home::say;
use gpui::{Context, Div, FontWeight, KeyDownEvent, Role, Window, div, img, prelude::*, px, svg};

impl Shell {
    pub(super) fn ask(&mut self, quit: bool, cx: &mut Context<Self>) {
        self.file_question = false;
        self.question = Some(quit);
        self.focus_keep = true;
        cx.notify();
    }
    fn keep_running(&mut self, cx: &mut Context<Self>) {
        self.question = None;
        cx.notify();
    }
    fn approve_stop(&mut self, cx: &mut Context<Self>) {
        let Some(quit) = self.question.take() else {
            return;
        };
        if quit {
            #[cfg(target_os = "macos")]
            self.quit(true, cx);
        } else if self.file_question {
            if let Some(flag) = &self.files.read(cx).stop {
                flag.store(true, std::sync::atomic::Ordering::Release)
            }
        } else {
            self.security.read(cx).stop();
        }
        cx.notify();
    }
    pub(super) fn decision(
        &mut self,
        window: &mut Window,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = self.look.lang;
        let quit = self.question == Some(true);
        if self.focus_keep {
            self.keep.focus(window, cx);
            self.focus_keep = false;
        }
        let title = if self.waiting {
            l.safe_wait()
        } else if quit && self.multiple {
            l.stop_many()
        } else {
            l.stop_question()
        };
        let action = if quit { l.stop_exit() } else { l.stop_now() };
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .flex()
                .flex_1()
                .items_center()
                .justify_center()
                .h(px(42.))
                .rounded_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(14.))
                .hover(|style| style.opacity(0.82))
                .child(say("label", label))
        };
        let header = div()
            .flex()
            .relative()
            .items_center()
            .h(px(86.))
            .rounded_t(px(22.))
            .bg(colors.selected)
            .gap_4()
            .px_6()
            .child(
                div().absolute().right_0().opacity(0.25).child(
                    svg()
                        .path("icons/flight.svg")
                        .w(px(332.))
                        .h(px(83.))
                        .text_color(colors.accent),
                ),
            )
            .child(img("icons/wren.svg").w(px(50.)).h(px(54.)))
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .child(say("product", base::PRODUCT.name)),
            );
        let mut content = div().flex().flex_col().p_6().gap_4().child(
            div()
                .font_weight(FontWeight::BOLD)
                .text_size(px(20.))
                .child(say("title", title)),
        );
        if !self.waiting {
            content = content
                .child(div().text_size(px(14.)).text_color(colors.quiet).child(say(
                    "hint",
                    if quit {
                        if self.multiple {
                            l.quit_many()
                        } else {
                            l.quit_effect()
                        }
                    } else {
                        l.stop_effect()
                    },
                )))
                .child(
                    div()
                        .flex()
                        .gap_3()
                        .child(
                            button(
                                "continue",
                                if quit && self.multiple {
                                    l.keep_many()
                                } else {
                                    l.keep_scan()
                                },
                            )
                            .track_focus(&self.keep)
                            .bg(colors.accent)
                            .text_color(colors.on_accent)
                            .on_click(cx.listener(|s, _, _, cx| s.keep_running(cx))),
                        )
                        .child(
                            button("confirm-stop", action)
                                .border_1()
                                .border_color(colors.line)
                                .text_color(colors.bad)
                                .on_click(cx.listener(|s, _, _, cx| s.approve_stop(cx))),
                        ),
                );
        }
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(colors.sidebar)
            .on_key_down(cx.listener(|s, event: &KeyDownEvent, w, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => s.keep_running(cx),
                    "tab" if event.keystroke.modifiers.shift => w.focus_prev(cx),
                    "tab" => w.focus_next(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .id("stop-scan")
                    .role(Role::Dialog)
                    .aria_label(title)
                    .flex()
                    .flex_col()
                    .w(px(535.))
                    .rounded(px(22.))
                    .overflow_hidden()
                    .bg(colors.window)
                    .border_1()
                    .border_color(colors.line)
                    .shadow_xl()
                    .child(header)
                    .child(content),
            )
    }
}
