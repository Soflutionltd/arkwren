//! Branded, in-window dialogs. Only the explicit preview can lead to a move.
use super::{Confirmation, Security};
use crate::home::say;
use crate::theme::{self, Palette};
use gpui::{Context, Div, FontWeight, Role, Window, div, img, prelude::*, px, rgb, svg};

struct Dialog {
    title: &'static str,
    hint: &'static str,
    symbol: &'static str,
    content: Div,
    buttons: Div,
}

impl Security {
    pub(crate) fn showing_dialog(&self) -> bool {
        self.confirmation.is_some()
    }

    fn header(&self, dark: bool, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let icon = |id: &'static str, path: &'static str, label: &'static str| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .size(px(36.))
                .bg(colors.window)
                .border_1()
                .border_color(colors.window)
                .focus_visible(move |style| style.border_color(colors.text))
                .hover(move |style| style.border_color(colors.accent))
                .child(svg().path(path).size(px(21.)).text_color(colors.text))
        };
        let toggle = if dark {
            icon("appearance", "icons/sun.svg", lang.use_light())
        } else {
            icon("appearance", "icons/moon.svg", lang.use_dark())
        };
        div()
            .relative()
            .flex()
            .items_center()
            .h(px(95.))
            .rounded_t(px(23.))
            .flex_none()
            .bg(rgb(if dark { 0x133835 } else { 0xe3f6f0 }))
            .px(px(30.))
            .gap_3()
            .child(
                div().absolute().top_0().right_0().opacity(0.23).child(
                    svg()
                        .path("icons/flight.svg")
                        .w(px(380.))
                        .h(px(95.))
                        .text_color(colors.accent),
                ),
            )
            .child(img("icons/wren.svg").w(px(58.)).h(px(62.)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .child(
                        div()
                            .text_size(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child(say("antivirus-name", base::PRODUCT.name)),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .text_color(rgb(if dark { 0xa5dcd2 } else { 0x37665f }))
                            .child(say("antivirus-label", lang.protection_label())),
                    ),
            )
            .child(toggle.on_click(cx.listener(move |view, _, _, cx| {
                view.dialog_dark = Some(!dark);
                cx.notify();
            })))
            .child(
                icon("close-alert", "icons/close.svg", lang.close_alert())
                    .on_click(cx.listener(|view, _, _, cx| view.cancel(cx))),
            )
    }

    fn dismiss(
        &self,
        label: &'static str,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        Self::button(colors, "dismiss", label, false)
            .h(px(44.))
            .rounded_xl()
            .track_focus(&self.cancel)
            .on_click(cx.listener(|view, _, _, cx| view.cancel(cx)))
    }

    fn detection(&self, colors: Palette, cx: &mut Context<Self>) -> Dialog {
        let lang = self.look.lang;
        let findings = self
            .scan
            .as_ref()
            .map_or(&[][..], |scan| scan.flagged.as_slice());
        let only = match findings {
            [file] => Some(file),
            _ => None,
        };
        let id = only.and_then(|file| file.id.clone());
        let action = if id.is_some() {
            lang.review_single()
        } else if only.is_some() {
            lang.see_scan()
        } else {
            lang.review_many()
        };
        let mut content = div().flex().flex_col().gap_2();
        for (index, file) in findings.iter().take(3).enumerate() {
            let rule = file.rules.first().map(|hit| {
                let mut name = format!("{}/{}", hit.namespace, hit.rule);
                if let Some(entry) = &hit.inner {
                    name.push_str(&format!(" ({entry})"));
                }
                name
            });
            let name = file
                .path
                .file_name()
                .unwrap_or(file.path.as_os_str())
                .to_string_lossy()
                .into_owned();
            let location = file
                .path
                .parent()
                .map_or_else(String::new, |dir| dir.display().to_string());
            let size = lang.size(file.bytes);
            let detail = rule.map_or_else(|| size.clone(), |rule| format!("{size} · {rule}"));
            content = content.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .bg(colors.card)
                    .rounded_xl()
                    .px_3()
                    .py_2()
                    .child(
                        svg()
                            .path("icons/document.svg")
                            .size(px(35.))
                            .text_color(colors.quiet),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(16.))
                                    .child(say(("detected-file", index), name)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.quiet)
                                    .child(say(("detected-location", index), location)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.quiet)
                                    .child(say(("detected-rule", index), detail)),
                            ),
                    ),
            );
        }
        if only.is_none() {
            content = content.child(say(
                "alert-count",
                format!("{} · {}", lang.flagged(), findings.len()),
            ));
        }
        let hint = match only {
            Some(file) if file.id.is_none() => lang.inaccessible(),
            Some(_) => lang.alert_hint(),
            None => lang.detection_hint(),
        };
        let primary = Self::button(colors, "review-alert", action, true)
            .flex_1()
            .h(px(44.))
            .rounded_xl()
            .on_click(cx.listener(move |view, _, _, cx| {
                view.cancel(cx);
                // Only a click on the single file preview chooses that file.
                if let Some(id) = &id {
                    view.selected.clear();
                    view.selected.insert(id.clone());
                    view.preview(cx);
                }
            }));
        Dialog {
            title: if only.is_some() {
                lang.alert_one()
            } else {
                lang.alert_many()
            },
            hint,
            symbol: "icons/alert.svg",
            content,
            buttons: div()
                .flex()
                .gap_3()
                .child(self.dismiss(lang.close_alert(), colors, cx).w(px(144.)))
                .child(primary),
        }
    }

    fn dialog_content(
        &self,
        action: &Confirmation,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Dialog {
        let lang = self.look.lang;
        let (title, hint, rows, accept) = match action {
            Confirmation::Flagged => return self.detection(colors, cx),
            Confirmation::Finished => {
                let done = !self.outcome.is_empty()
                    && self.outcome.iter().all(|row| row.result == "moved");
                return Dialog {
                    title: if !done {
                        lang.check_outcome()
                    } else if self.outcome.len() == 1 {
                        lang.sealed_one()
                    } else {
                        lang.sealed_many()
                    },
                    hint: if done && self.outcome.len() == 1 {
                        lang.sealed_single_hint()
                    } else if done {
                        lang.sealed_hint()
                    } else {
                        lang.partial_hint()
                    },
                    symbol: if done {
                        "icons/checked.svg"
                    } else {
                        "icons/alert.svg"
                    },
                    content: self.receipts(&self.outcome, false, colors, cx),
                    buttons: div()
                        .flex()
                        .child(self.dismiss(lang.finish_alert(), colors, cx).flex_1()),
                };
            }
            Confirmation::Seal(preview) => (
                lang.confirm_seal(),
                if preview.entries().len() == 1 {
                    lang.seal_single_hint()
                } else {
                    lang.seal_hint()
                },
                preview.entries(),
                lang.seal(),
            ),
            Confirmation::Restore(entry) => (
                lang.confirm_restore(),
                lang.restore_hint(),
                std::slice::from_ref(entry),
                lang.restore_file(),
            ),
        };
        let total = lang.size(rows.iter().map(|entry| entry.bytes).sum());
        Dialog {
            title,
            hint,
            symbol: "icons/sealed.svg",
            content: div()
                .flex()
                .flex_col()
                .gap_2()
                .child(say("review-size", lang.chosen(&total, rows.len())))
                .child(self.receipts(rows, false, colors, cx)),
            buttons: div()
                .flex()
                .gap_3()
                .child(self.dismiss(lang.cancel_action(), colors, cx).w(px(144.)))
                .child(
                    Self::button(colors, "confirm-security", accept, true)
                        .flex_1()
                        .h(px(44.))
                        .rounded_xl()
                        .on_click(cx.listener(|view, _, _, cx| view.confirm(cx))),
                ),
        }
    }

    pub(super) fn dialog(
        &self,
        action: &Confirmation,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let dark = self
            .dialog_dark
            .or(self.look.dark)
            .unwrap_or_else(|| theme::is_dark(window.appearance()));
        let colors = theme::palette(dark);
        let dialog = self.dialog_content(action, colors, cx);
        let warn = dialog.symbol == "icons/alert.svg";
        let icon_bg = rgb(match (dark, warn) {
            (false, true) => 0xfff1db,
            (true, true) => 0x493423,
            (false, false) => 0xe3f6f0,
            (true, false) => 0x133835,
        });
        let heading = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                div()
                    .rounded_full()
                    .size(px(32.))
                    .bg(icon_bg)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path(dialog.symbol).size(px(21.)).text_color(if warn {
                        colors.warn
                    } else {
                        colors.accent
                    })),
            )
            .child(
                div()
                    .text_size(px(22.))
                    .font_weight(FontWeight::BOLD)
                    .child(say("alert-title", dialog.title)),
            );
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .p(px(28.))
            .child(heading)
            .child(
                div()
                    .text_size(px(15.))
                    .text_color(colors.quiet)
                    .child(say("alert-info", dialog.hint)),
            )
            .child(
                div()
                    .id("dialog-files")
                    .max_h(px(190.))
                    .overflow_y_scroll()
                    .child(dialog.content),
            )
            .child(dialog.buttons);
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(rgb(if dark { 0x0f171a } else { 0xe8efee }))
            .text_color(colors.text)
            .child(
                div()
                    .id("antivirus-dialog")
                    .role(Role::AlertDialog)
                    .aria_label(dialog.title)
                    .flex()
                    .flex_col()
                    .w(px(530.))
                    .rounded(px(24.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(colors.line)
                    .bg(colors.window)
                    .shadow_xl()
                    .child(self.header(dark, colors, cx))
                    .child(body),
            )
    }
}
