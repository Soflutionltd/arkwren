//! The cleaning screen: analyse, choose, preview, confirm. Nothing leaves
//! without a preview of the very same selection, and everything goes to
//! the trash.

use gpui::{
    Context, Div, FontWeight, IntoElement, Render, Role, Stateful, Toggled, Window, div,
    prelude::*, px,
};

use crate::home::say;
use crate::model::{self, CleanOutcome, CleanRow, CleanSession, Session};
use crate::text::Lang;
use crate::theme::{Look, Palette};

enum Step {
    /// No analysis yet.
    Empty,
    Busy,
    Listed,
    Failed(String),
}

pub struct Cleaning {
    look: Look,
    session: Option<CleanSession>,
    step: Step,
    pub(crate) stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Held between the analysis and the run; the run acts on it alone.
    plan: Option<base::Plan>,
    rows: Vec<CleanRow>,
    /// The selection the last preview showed. The real run is offered only
    /// while the selection on screen is still this one.
    previewed: Option<Vec<String>>,
    edited: bool,
    outcome: Option<CleanOutcome>,
}

impl Cleaning {
    pub fn new(look: Look, session: &Result<Session, String>) -> Self {
        Self {
            look,
            session: session.as_ref().ok().and_then(|session| {
                Some(CleanSession {
                    env: session.env.clone(),
                    places: session.places.clone(),
                    settings: session.settings.clone(),
                    home: session.home.to_str()?.to_string(),
                })
            }),
            stop: None,
            step: match session {
                Ok(_) => Step::Empty,
                Err(error) => Step::Failed(error.clone()),
            },
            plan: None,
            rows: Vec::new(),
            previewed: None,
            edited: false,
            outcome: None,
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn busy(&self) -> bool {
        matches!(self.step, Step::Busy)
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn pending(&self) -> bool {
        self.busy()
            || self.previewed.is_some()
            || (self.edited && self.rows.iter().any(|r| r.selected))
    }
    fn selection(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|row| row.selected)
            .flat_map(|row| row.ids.iter().cloned())
            .collect()
    }

    fn analyse(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if matches!(self.step, Step::Busy) {
            return;
        }
        self.step = Step::Busy;
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop = Some(stop.clone());
        self.plan = None;
        self.rows.clear();
        self.edited = false;
        self.previewed = None;
        cx.notify();
        let language = self.look.lang.code();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    model::cleaning_scan(&session.env, &session.places, language, &stop)
                })
                .await;
            // The window may be gone by the time the analysis ends.
            let _ = this.update(cx, |cleaning, cx| {
                if cleaning
                    .stop
                    .take()
                    .is_some_and(|s| s.load(std::sync::atomic::Ordering::Acquire))
                {
                    cleaning.step = Step::Empty;
                    cx.notify();
                    return;
                }
                match found {
                    Ok((plan, rows)) => {
                        cleaning.plan = Some(plan);
                        cleaning.rows = rows;
                        cleaning.step = Step::Listed;
                    }
                    Err(error) => cleaning.step = Step::Failed(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(index)
            && !row.blocked
        {
            row.selected = !row.selected;
            self.edited = true;
            self.previewed = None;
            self.outcome = None;
            cx.notify();
        }
    }

    /// Previews the selection, or moves to the trash the selection the last
    /// preview showed.
    fn run(&mut self, simulate: bool, cx: &mut Context<Self>) {
        let (Some(session), Some(mut plan)) = (self.session.clone(), self.plan.take()) else {
            return;
        };
        let selection = self.selection();
        if selection.is_empty() || (!simulate && self.previewed.as_ref() != Some(&selection)) {
            self.plan = Some(plan);
            return;
        }
        self.step = Step::Busy;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let (plan, selection, outcome) = cx
                .background_executor()
                .spawn(async move {
                    let outcome = model::clean(&mut plan, &selection, &session, simulate);
                    (plan, selection, outcome)
                })
                .await;
            let done = this.update(cx, |cleaning, cx| {
                cleaning.step = Step::Listed;
                match outcome {
                    Ok(outcome) if simulate => {
                        cleaning.plan = Some(plan);
                        cleaning.previewed = Some(selection);
                        cleaning.outcome = Some(outcome);
                    }
                    Ok(outcome) => {
                        // The plan is spent: what is left is found again.
                        cleaning.outcome = Some(outcome);
                        cleaning.previewed = None;
                        cleaning.rows.clear();
                    }
                    Err(error) => cleaning.step = Step::Failed(error),
                }
                cx.notify();
                !simulate
            });
            if matches!(done, Ok(true)) {
                let _ = this.update(cx, |cleaning, cx| {
                    let kept = cleaning.outcome.take();
                    cleaning.analyse(cx);
                    cleaning.outcome = kept;
                });
            }
        })
        .detach();
    }

    fn button(
        colors: Palette,
        id: &'static str,
        label: &'static str,
        strong: bool,
        enabled: bool,
    ) -> Stateful<Div> {
        let button = div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(px(36.))
            .px(px(22.))
            .rounded_lg()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(say((id, 0usize), label));
        if !enabled {
            button.bg(colors.selected).text_color(colors.faint)
        } else if strong {
            button
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .bg(colors.accent)
                .text_color(colors.on_accent)
                .hover(|style| style.opacity(0.9))
        } else {
            button
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .bg(colors.selected)
                .hover(|style| style.opacity(0.8))
        }
    }

    fn list(&self, lang: Lang, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut list = div().flex().flex_col().gap_1();
        let mut category = "";
        // Rows are sorted by size; the categories keep the order in which
        // their largest row appears.
        let mut order: Vec<&str> = Vec::new();
        for row in &self.rows {
            if !order.contains(&row.category.as_str()) {
                order.push(&row.category);
            }
        }
        for group in order {
            for (index, row) in self.rows.iter().enumerate() {
                if row.category != group {
                    continue;
                }
                if category != group {
                    category = group;
                    let total: u64 = self
                        .rows
                        .iter()
                        .filter(|other| other.category == group)
                        .map(|other| other.bytes)
                        .sum();
                    list = list.child(
                        div()
                            .flex()
                            .items_center()
                            .pt_3()
                            .pb_1()
                            .text_size(px(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(colors.quiet)
                            .child(
                                div()
                                    .flex_1()
                                    .child(say(("group", index), lang.category(group))),
                            )
                            .child(say(("group-size", index), lang.size(total))),
                    );
                }
                let mut detail = lang.items(row.ids.len());
                if row.blocked {
                    detail = format!("{detail} · {}", lang.blocked());
                } else if !row.requires_closed.is_empty() {
                    detail = format!(
                        "{detail} · {}",
                        lang.close_first(&row.requires_closed.join(", "))
                    );
                } else if !row.description.is_empty() {
                    detail = format!("{detail} · {}", row.description);
                }
                let mark = div()
                    .flex_none()
                    .size(px(16.))
                    .rounded_sm()
                    .border_1()
                    .border_color(if row.selected {
                        colors.accent
                    } else {
                        colors.faint
                    });
                let line = div()
                    .id(("row", index))
                    .role(Role::CheckBox)
                    .aria_label(row.name.clone())
                    .aria_toggled(if row.selected {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .bg(colors.card);
                let line = if row.blocked {
                    line.text_color(colors.faint)
                } else {
                    line.focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .hover(move |style| style.bg(colors.selected))
                        .on_click(cx.listener(move |cleaning, _, _, cx| cleaning.toggle(index, cx)))
                };
                list = list.child(
                    line.child(if row.selected {
                        mark.bg(colors.accent)
                    } else {
                        mark
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(say(("row-name", index), row.name.clone())),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(colors.quiet)
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .text_ellipsis()
                                    .child(say(("row-detail", index), detail)),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("row-size", index), lang.size(row.bytes))),
                    ),
                );
            }
        }
        list
    }
}

impl Render for Cleaning {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        let lang = self.look.lang;
        let busy = matches!(self.step, Step::Busy);
        let ready = self.session.is_some() && !busy;
        let mut analyse = Self::button(
            colors,
            "clean-analyse",
            if busy { lang.working() } else { lang.analyse() },
            self.rows.is_empty(),
            ready,
        );
        if ready {
            analyse = analyse.on_click(cx.listener(|cleaning, _, _, cx| cleaning.analyse(cx)));
        }
        let title = lang.sections()[1];
        let mut screen = div().flex().flex_col().gap_4().child(
            div()
                .flex()
                .items_center()
                .gap_4()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .id("clean-heading")
                                .role(Role::Heading)
                                .aria_level(1)
                                .aria_label(title)
                                .text_size(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(say("clean-title", title)),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(colors.quiet)
                                .child(say("clean-about", lang.cleaning_about())),
                        ),
                )
                .child(analyse),
        );
        if let Step::Failed(error) = &self.step {
            screen = screen.child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.bad)
                    .child(say("clean-failed", lang.failed(error))),
            );
        }
        if let Some(outcome) = &self.outcome {
            let mut card = div()
                .flex()
                .flex_col()
                .gap_1()
                .p_4()
                .rounded_lg()
                .border_1()
                .border_color(colors.line)
                .text_size(px(13.))
                .child(say(
                    "outcome",
                    lang.outcome(
                        outcome.simulated,
                        outcome.done,
                        &lang.size(outcome.done_bytes),
                    ),
                ));
            for (index, (reason, count)) in outcome.kept.iter().take(4).enumerate() {
                card = card.child(
                    div()
                        .text_color(colors.quiet)
                        .child(say(("kept", index), lang.kept(*count, reason))),
                );
            }
            screen = screen.child(card);
        }
        if matches!(self.step, Step::Listed) {
            if self.rows.is_empty() {
                if self.outcome.is_none() {
                    screen = screen.child(
                        div()
                            .text_size(px(14.))
                            .text_color(colors.quiet)
                            .child(say("clean-nothing", lang.nothing_found())),
                    );
                }
            } else {
                let selection = self.selection();
                let chosen_bytes: u64 = self
                    .rows
                    .iter()
                    .filter(|row| row.selected)
                    .map(|row| row.bytes)
                    .sum();
                let previewed = self.previewed.as_ref() == Some(&selection);
                let mut preview = Self::button(
                    colors,
                    "clean-preview",
                    lang.preview(),
                    !previewed,
                    !selection.is_empty(),
                );
                if !selection.is_empty() {
                    preview =
                        preview.on_click(cx.listener(|cleaning, _, _, cx| cleaning.run(true, cx)));
                }
                let can_clean = previewed && !selection.is_empty();
                let mut clean = Self::button(colors, "clean-run", lang.to_trash(), true, can_clean);
                if can_clean {
                    clean =
                        clean.on_click(cx.listener(|cleaning, _, _, cx| cleaning.run(false, cx)));
                }
                screen = screen
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .font_weight(FontWeight::MEDIUM)
                                            .child(say(
                                                "clean-chosen",
                                                lang.chosen(
                                                    &lang.size(chosen_bytes),
                                                    selection.len(),
                                                ),
                                            )),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.))
                                            .text_color(colors.quiet)
                                            .child(say("clean-rule", lang.preview_first())),
                                    ),
                            )
                            .child(preview)
                            .child(clean),
                    )
                    .child(self.list(lang, colors, cx));
            }
        }
        screen
    }
}
