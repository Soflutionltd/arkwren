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

pub(crate) enum AnalysisUpdate {
    Running,
    Finished(base::ScheduledReport),
    Cancelled,
    Failed,
}
impl gpui::EventEmitter<AnalysisUpdate> for Cleaning {}

enum Step {
    /// No analysis yet.
    Empty,
    Busy,
    Listed,
    StorageError,
    Failed(String),
}

pub struct Cleaning {
    pub(super) withheld: Vec<std::path::PathBuf>,
    pub(super) checking: bool,
    overrides: std::collections::BTreeSet<String>,
    pub(crate) embedded: bool,
    pub(crate) standalone: bool,
    page: usize,
    expanded: bool,
    filter: Option<usize>,
    look: Look,
    session: Option<CleanSession>,
    step: Step,
    pub(crate) stop: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
    /// Held between the analysis and the run; the run acts on it alone.
    plan: Option<base::Plan>,
    saved: Result<Option<base::SavedReview>, String>,
    labels: Result<std::collections::BTreeMap<String, base::RuleLabel>, String>,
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
            withheld: Vec::new(),
            checking: false,
            overrides: Default::default(),
            embedded: false,
            standalone: false,
            page: 0,
            expanded: false,
            filter: None,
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
            labels: base::rule_labels(look.lang.code()),
            saved: session
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|session| base::load_review(&session.places)),
            rows: Vec::new(),
            previewed: None,
            edited: false,
            outcome: None,
        }
    }

    pub(super) fn environment(&self) -> Option<CleanSession> {
        self.session.clone()
    }
    pub(super) fn reset_report(&mut self) {
        self.page = 0;
        self.expanded = false;
        self.filter = None;
        self.overrides.clear();
        self.edited = false;
        self.previewed = None;
        self.outcome = None;
        self.plan = None;
        self.rows.clear();
        self.step = Step::Empty;
    }
    pub(super) fn begin_report(&mut self, cx: &mut Context<Self>) {
        self.reset_report();
        self.step = Step::Busy;
        cx.emit(AnalysisUpdate::Running);
        cx.notify();
    }
    pub(super) fn abort_report(&mut self, cx: &mut Context<Self>) {
        self.reset_report();
        cx.emit(AnalysisUpdate::Cancelled);
        cx.notify();
    }
    pub(super) fn record_findings(
        &mut self,
        withheld: Vec<std::path::PathBuf>,
        cx: &mut Context<Self>,
    ) {
        self.withheld = withheld;
        if self
            .plan
            .as_ref()
            .is_some_and(|plan| plan.conflicts_with(&self.withheld))
        {
            self.reset_report();
            self.analyse(cx);
        }
        cx.notify();
    }

    pub(super) fn load_report(
        &mut self,
        report: Result<model::Review, String>,
        cx: &mut Context<Self>,
    ) {
        match report {
            Ok(model::Review { plan, rows, saved }) => {
                cx.emit(AnalysisUpdate::Finished(saved.report));
                self.saved = Ok(Some(saved));
                self.page = 0;
                self.filter = None;
                self.rows = rows;
                self.plan = Some(plan);
                self.step = Step::Listed;
            }
            Err(_) => {
                cx.emit(AnalysisUpdate::Failed);
                self.step = Step::StorageError;
            }
        }
        cx.notify();
    }
    pub(crate) fn busy(&self) -> bool {
        self.checking || matches!(self.step, Step::Busy)
    }
    pub(crate) fn pending(&self) -> bool {
        self.busy()
            || (!self.expired()
                && (self.previewed.is_some() || (self.edited && !self.selection().is_empty())))
    }
    fn selection(&self) -> Vec<String> {
        self.rows
            .iter()
            .filter(|row| !row.blocked)
            .flat_map(|row| {
                row.ids
                    .iter()
                    .filter(|id| row.selected != self.overrides.contains(*id))
                    .cloned()
            })
            .collect()
    }

    pub(crate) fn last_summary(&self) -> Result<Option<base::ScheduledReport>, String> {
        self.saved
            .as_ref()
            .map(|saved| saved.as_ref().map(|saved| saved.report))
            .map_err(Clone::clone)
    }

    /// The scheduler can publish another report while this window is open.
    /// Keep the current view visible and never replace a pending selection.
    pub(crate) fn read_scheduled(&self, cx: &mut Context<Self>) {
        if self.pending() || self.edited {
            return;
        }
        let Some(places) = self.session.as_ref().map(|session| session.places.clone()) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let update = cx
                .background_executor()
                .spawn(async move { base::load_review(&places) })
                .await;
            let _ = this.update(cx, |view, cx| {
                if view.pending() || view.edited {
                    return;
                }
                match update {
                    Ok(Some(next))
                        if view
                            .last_summary()
                            .ok()
                            .flatten()
                            .is_none_or(|last| last.at < next.report.at) =>
                    {
                        view.reset_report();
                        cx.emit(AnalysisUpdate::Finished(next.report));
                        view.saved = Ok(Some(next));
                        cx.notify();
                    }
                    Err(_) => {
                        cx.emit(AnalysisUpdate::Failed);
                        cx.notify();
                    }
                    _ => {}
                }
            });
        })
        .detach();
    }

    fn expired(&self) -> bool {
        self.plan
            .as_ref()
            .is_some_and(|plan| plan.expires_at <= std::time::SystemTime::now())
    }

    fn saved_card(&self, saved: &base::SavedReview, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let summary = saved.report;
        let age = summary
            .at
            .elapsed()
            .map(|elapsed| format!("{} · {}", l.scan_label(), l.ago(elapsed.as_secs())))
            .unwrap_or_else(|_| l.scan_label().to_owned());
        let card = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .rounded_xl()
            .bg(c.card)
            .text_size(px(13.))
            .child(
                div()
                    .text_color(c.accent)
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say("saved-time", age)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .text_size(px(25.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(say("saved-size", l.overview_size(summary.bytes))),
                    )
                    .child(say("saved-count", l.items(summary.items as usize))),
            )
            .child(div().text_color(c.quiet).child(say(
                "saved-note",
                if saved.groups.is_empty() && summary.items > 0 {
                    l.summary_only()
                } else {
                    l.saved_review()
                },
            )));
        if saved.groups.is_empty() {
            return card;
        }
        let labels = match &self.labels {
            Ok(labels) => labels,
            Err(_) => return card.child(say("saved-error", l.unreadable_review())),
        };
        let mut groups = div()
            .flex()
            .flex_col()
            .gap_1()
            .min_w_0()
            .w(gpui::relative(0.39));
        let index = self.filter.filter(|i| *i < saved.groups.len()).unwrap_or(0);
        for (i, group) in saved.groups.iter().enumerate() {
            let name = model::review_name(&group.rule, labels.get(&group.rule), l);
            groups = groups.child(
                div()
                    .id(("saved-group", i))
                    .role(Role::Button)
                    .aria_label(name.clone())
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_md()
                    .p_2()
                    .when(i == index, |row| row.bg(c.selected))
                    .hover(|style| style.bg(c.selected))
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(say(("saved-name", i), name)),
                    )
                    .child(say(("saved-bytes", i), l.overview_size(group.bytes)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.filter = Some(i);
                        v.page = 0;
                        cx.notify();
                    })),
            );
        }
        let files = &saved.groups[index].files;
        let pages = files.len().div_ceil(10).max(1);
        let page = self.page.min(pages - 1);
        let bar = div()
            .flex()
            .items_center()
            .gap_2()
            .child(say("saved-files", l.items(files.len())));
        let mut detail = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.pagination(bar, c, page, pages, cx));
        for (i, (path, bytes)) in files.iter().skip(page * 10).take(10).enumerate() {
            let name = std::path::Path::new(path)
                .file_name()
                .and_then(|part| part.to_str())
                .unwrap_or(path)
                .to_owned();
            detail = detail.child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_1()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(say(("saved-file", i), name)),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(c.quiet)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(say(("saved-path", i), path.clone())),
                            ),
                    )
                    .child(say(("saved-file-size", i), l.overview_size(*bytes))),
            );
        }
        card.child(div().flex().gap_4().child(groups).child(detail))
    }

    pub(super) fn analyse(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.busy() {
            return;
        }
        self.embedded = false;
        self.begin_report(cx);
        let withheld = self.withheld.clone();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.stop = Some(stop.clone());
        let language = self.look.lang.code();
        cx.spawn(async move |this, cx| {
            let found = cx
                .background_executor()
                .spawn(async move {
                    model::cleaning_scan(
                        &session.env,
                        &session.places,
                        language,
                        &withheld,
                        None,
                        &|| stop.load(std::sync::atomic::Ordering::Acquire),
                    )
                })
                .await;
            // The window may be gone by the time the analysis ends.
            let _ = this.update(cx, |cleaning, cx| {
                if cleaning
                    .stop
                    .take()
                    .is_some_and(|s| s.load(std::sync::atomic::Ordering::Acquire))
                {
                    cleaning.abort_report(cx);
                    return;
                }
                cleaning.expanded = true;
                cleaning.load_report(found, cx);
            });
        })
        .detach();
    }

    fn toggle(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(row) = self.rows.get_mut(index)
            && !row.blocked
        {
            toggle_group(row, &mut self.overrides);
            self.page = 0;
            self.edited = true;
            self.previewed = None;
            self.outcome = None;
            cx.notify();
        }
    }

    /// Previews the selection, or moves to the trash the selection the last
    /// preview showed.
    fn run(&mut self, simulate: bool, cx: &mut Context<Self>) {
        if self.expired() {
            self.reset_report();
            cx.notify();
            return;
        }
        if self.busy() {
            return;
        }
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
                        cleaning.expanded = true;
                        cleaning.filter = None;
                        cleaning.page = 0;
                        cleaning.previewed = (outcome.done == selection.len()
                            && outcome.kept.is_empty())
                        .then_some(selection);
                        cleaning.outcome = Some(outcome);
                    }
                    Ok(outcome) => {
                        // The plan is spent: what is left is found again.
                        cleaning.outcome = Some(outcome);
                        cleaning.previewed = None;
                        cleaning.rows.clear();
                    }
                    Err(error) => {
                        cleaning.reset_report();
                        cleaning.step = Step::Failed(error);
                    }
                }
                cx.notify();
                !simulate && matches!(cleaning.step, Step::Listed)
            });
            if matches!(done, Ok(true)) {
                let _ = this.update(cx, |cleaning, cx| {
                    let kept = cleaning.outcome.take();
                    let embedded = cleaning.embedded;
                    cleaning.analyse(cx);
                    cleaning.embedded = embedded;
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

    fn pagination(
        &self,
        mut bar: Div,
        c: Palette,
        page: usize,
        pages: usize,
        cx: &mut Context<Self>,
    ) -> Div {
        let l = self.look.lang;
        if pages > 1 {
            if page > 0 {
                bar = bar.child(
                    Self::button(c, "prev-clean", l.previous_page(), false, true).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.page = page - 1;
                            cx.notify()
                        }),
                    ),
                )
            }
            bar = bar.child(say("storage-page", format!("{} / {}", page + 1, pages)));
            if page + 1 < pages {
                bar = bar.child(
                    Self::button(c, "next-clean", l.next_page(), false, true).on_click(
                        cx.listener(move |v, _, _, cx| {
                            v.page = page + 1;
                            cx.notify()
                        }),
                    ),
                )
            }
        }
        bar
    }
    fn detail(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut out = div().flex().flex_col().gap_1().text_size(px(12.));
        let Some(plan) = &self.plan else { return out };
        let ids = self
            .selection()
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>();
        let preview = self.outcome.as_ref().is_some_and(|o| o.simulated);
        let offered = self
            .rows
            .iter()
            .enumerate()
            .filter(|(i, r)| !r.blocked && self.filter.is_none_or(|idx| idx == *i))
            .flat_map(|(_, r)| &r.ids)
            .collect::<std::collections::BTreeSet<_>>();
        let mut files = plan
            .candidates()
            .iter()
            .filter(|item| {
                item.path.is_some()
                    && if preview {
                        ids.contains(&item.id)
                    } else {
                        offered.contains(&item.id)
                    }
            })
            .collect::<Vec<_>>();
        let count = files.len();
        let mut bar = div().flex().gap_2().items_center();
        let pages = count.div_ceil(10).max(1);
        let page = self.page.min(pages - 1);
        if preview {
            bar = bar.child(
                Self::button(c, "change-preview", l.edit_selection(), false, true).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.previewed = None;
                        v.outcome = None;
                        v.filter = None;
                        v.page = 0;
                        v.expanded = true;
                        cx.notify();
                    }),
                ),
            );
        } else {
            if let Some(row) = self.filter.and_then(|index| self.rows.get(index)) {
                bar = bar
                    .child(
                        Self::button(c, "all-groups", l.all_groups(), false, true).on_click(
                            cx.listener(|v, _, _, cx| {
                                v.filter = None;
                                v.page = 0;
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(say("group-name", row.name.clone())),
                    );
            } else {
                bar = bar.child(
                    Self::button(
                        c,
                        "show-report",
                        if self.expanded {
                            l.collapse_files()
                        } else {
                            l.details_label()
                        },
                        false,
                        true,
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.expanded = !view.expanded;
                        cx.notify()
                    })),
                );
            }
        }
        if !self.expanded {
            return out.child(bar);
        }
        bar = self.pagination(bar, c, page, pages, cx);
        out = out.child(bar);
        files.sort_by_key(|file| std::cmp::Reverse(file.bytes));
        for (i, candidate) in files.into_iter().skip(page * 10).take(10).enumerate() {
            let id = candidate.id.clone();
            let active = ids.contains(&id);
            let Some(path) = candidate.path.clone() else {
                continue;
            };
            let name = std::path::Path::new(&path)
                .file_name()
                .map_or_else(|| path.clone(), |s| s.to_string_lossy().into_owned());
            out = out.child(
                div()
                    .id(("storage-entry", i))
                    .role(Role::CheckBox)
                    .aria_label(path.clone())
                    .aria_toggled(if active {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_2()
                    .p_2()
                    .rounded_md()
                    .bg(c.card)
                    .hover(move |style| style.bg(c.selected))
                    .child(
                        div()
                            .size(px(16.))
                            .flex_none()
                            .rounded_sm()
                            .border_1()
                            .border_color(c.quiet)
                            .bg(if active { c.accent } else { c.card })
                            .text_color(c.on_accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(if active { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(say(("storage-name", i), name)),
                            )
                            .child(
                                div()
                                    .text_color(c.quiet)
                                    .child(say(("storage-path", i), path)),
                            ),
                    )
                    .child(say(("storage-size", i), l.overview_size(candidate.bytes)))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if !v.overrides.remove(&id) {
                            v.overrides.insert(id.clone());
                        }
                        v.edited = true;
                        v.outcome = None;
                        v.previewed = None;
                        cx.notify();
                    })),
            );
        }
        out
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
                        .filter(|other| other.category == group && !other.blocked)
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
                            .child(say(("group-size", index), lang.overview_size(total))),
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
                let selected_count = row
                    .ids
                    .iter()
                    .filter(|id| row.selected != self.overrides.contains(*id))
                    .count();
                let partial = selected_count > 0 && selected_count < row.ids.len();
                let selected = selected_count == row.ids.len();
                let mark = div()
                    .flex_none()
                    .size(px(16.))
                    .rounded_sm()
                    .border_1()
                    .border_color(if selected {
                        colors.accent
                    } else {
                        colors.faint
                    });
                let line = div()
                    .id(("row", index))
                    .role(Role::CheckBox)
                    .aria_label(row.name.clone())
                    .aria_toggled(if selected {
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
                let item = line
                    .child(if partial {
                        mark.bg(colors.accent)
                            .text_color(colors.on_accent)
                            .flex()
                            .items_center()
                            .justify_center()
                            .child("−")
                    } else if selected {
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
                                    .when(row.category != "personal", |line| {
                                        line.overflow_hidden().whitespace_nowrap().text_ellipsis()
                                    })
                                    .child(say(("row-detail", index), detail)),
                            ),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(px(13.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("row-size", index), lang.overview_size(row.bytes))),
                    );
                let entry = div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(item.flex_1().min_w_0());
                list = list.child(if row.blocked {
                    entry
                } else {
                    entry.child(
                        div()
                            .id(("explore-group", index))
                            .role(Role::Button)
                            .aria_label(format!("{} · {}", lang.open_group(), row.name))
                            .cursor_pointer()
                            .focusable()
                            .tab_stop(true)
                            .text_size(px(12.))
                            .text_color(colors.accent)
                            .px_2()
                            .py_2()
                            .rounded_md()
                            .hover(move |s| s.bg(colors.selected))
                            .child(say(("explore", index), format!("{}  ›", lang.open_group())))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.filter = Some(index);
                                v.page = 0;
                                v.expanded = true;
                                v.outcome = None;
                                v.previewed = None;
                                cx.notify();
                            })),
                    )
                });
            }
        }
        list
    }
}

impl Render for Cleaning {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.expired() {
            self.reset_report();
        }
        let colors = self.look.colors(window);
        let lang = self.look.lang;
        let busy = self.busy();
        let ready = self.session.is_some() && !self.pending();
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
        let title = if self.embedded && !self.standalone {
            lang.storage_title()
        } else {
            lang.sections()[1]
        };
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
                        .child(div().text_size(px(13.)).text_color(colors.quiet).child(say(
                            "clean-about",
                            if self.embedded {
                                lang.storage_hint()
                            } else {
                                lang.cleaning_about()
                            },
                        ))),
                )
                .when(self.standalone || !self.embedded, |v| v.child(analyse)),
        );
        if !matches!(self.step, Step::Listed) {
            match &self.saved {
                Ok(Some(saved)) => screen = screen.child(self.saved_card(saved, colors, cx)),
                Err(_) if self.session.is_some() => {
                    screen = screen.child(
                        div()
                            .text_color(colors.bad)
                            .child(say("saved-failure", lang.unreadable_review())),
                    )
                }
                _ => {}
            }
        }
        if matches!(self.step, Step::Empty | Step::Busy)
            && matches!(self.saved, Ok(None))
            && self.outcome.is_none()
        {
            let mut cards = div().flex().gap_3();
            for (i, title, caption, icon) in [
                (
                    0usize,
                    lang.cache_intro(),
                    lang.cache_details(),
                    "icons/sweep.svg",
                ),
                (
                    1,
                    lang.personal_files(),
                    lang.large_details(),
                    "icons/files.svg",
                ),
            ] {
                cards = cards.child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .p_4()
                        .rounded_xl()
                        .bg(colors.card)
                        .border_1()
                        .border_color(colors.line)
                        .child(
                            gpui::svg()
                                .path(icon)
                                .size(px(24.))
                                .text_color(colors.accent),
                        )
                        .child(
                            div()
                                .text_size(px(16.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(say(("clean-intro", i), title)),
                        )
                        .child(
                            div()
                                .text_size(px(13.))
                                .text_color(colors.quiet)
                                .child(say(("clean-caption", i), caption)),
                        ),
                );
            }
            screen = screen.child(cards);
        }
        if self.embedded && busy {
            screen = screen.child(say("storage-busy", lang.working()));
        }
        if matches!(self.step, Step::StorageError) {
            screen = screen.child(
                div()
                    .text_size(px(13.))
                    .text_color(colors.bad)
                    .child(say("storage-failed", lang.storage_failure())),
            );
        }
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
                        &lang.overview_size(outcome.done_bytes),
                    ),
                ));
            if outcome.unconfirmed > 0 {
                card = card.child(div().text_color(colors.warn).child(say(
                    "unconfirmed",
                    format!(
                        "{} · {}",
                        lang.items(outcome.unconfirmed),
                        lang.unconfirmed_move()
                    ),
                )));
            }
            if outcome.remaining > 0 {
                card = card.child(div().text_color(colors.warn).child(say(
                    "remaining",
                    format!(
                        "{} · {}",
                        lang.not_processed(),
                        lang.items(outcome.remaining)
                    ),
                )));
            }
            for (index, (reason, count)) in outcome.kept.iter().enumerate() {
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
                let mut totals = div().flex().gap_3();
                for (i, label) in [lang.large_count(), lang.in_review()]
                    .into_iter()
                    .enumerate()
                {
                    let mut sum = 0u64;
                    let mut files = 0usize;
                    for row in &self.rows {
                        if (row.rule == "large-file") == (i == 0) && !row.blocked {
                            sum = sum.saturating_add(row.bytes);
                            files += row.ids.len()
                        }
                    }
                    totals = totals.child(
                        div()
                            .flex_1()
                            .rounded_xl()
                            .border_1()
                            .border_color(colors.line)
                            .p_3()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(say(
                                ("storage-label", i),
                                format!("{} · {}", label, lang.items(files)),
                            ))
                            .child(
                                div()
                                    .text_size(px(21.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(say(("storage-total", i), lang.overview_size(sum))),
                            ),
                    );
                }
                screen = screen.child(totals).child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.quiet)
                        .child(say("storage-hint", lang.trash_hint())),
                );
                let selection = self.selection();
                let ids = selection.iter().collect::<std::collections::BTreeSet<_>>();
                let chosen_bytes = self
                    .plan
                    .iter()
                    .flat_map(|p| p.candidates().iter())
                    .filter(|c| ids.contains(&c.id))
                    .fold(0u64, |sum, c| sum.saturating_add(c.bytes));
                let previewed = self.previewed.as_ref() == Some(&selection);
                let mut preview = Self::button(
                    colors,
                    "clean-preview",
                    lang.preview(),
                    !previewed,
                    !busy && !selection.is_empty(),
                );
                if !busy && !selection.is_empty() {
                    preview =
                        preview.on_click(cx.listener(|cleaning, _, _, cx| cleaning.run(true, cx)));
                }
                let can_clean = !busy && previewed && !selection.is_empty();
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
                                                    &lang.overview_size(chosen_bytes),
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
                    .child(if self.expanded {
                        let mut split = div().flex().gap_4();
                        if !self.outcome.as_ref().is_some_and(|o| o.simulated) {
                            split = split.child(
                                div()
                                    .w(gpui::relative(0.39))
                                    .min_w_0()
                                    .child(self.list(lang, colors, cx)),
                            );
                        }
                        split.child(div().flex_1().min_w_0().child(self.detail(colors, cx)))
                    } else {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(self.detail(colors, cx))
                            .child(self.list(lang, colors, cx))
                    });
            }
        }
        screen
    }
}

fn toggle_group(row: &mut CleanRow, overrides: &mut std::collections::BTreeSet<String>) {
    row.selected = !row
        .ids
        .iter()
        .all(|id| row.selected != overrides.contains(id));
    for id in &row.ids {
        overrides.remove(id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn individual_choices_determine_the_next_group_action() {
        let mut row = CleanRow {
            rule: "large-file".into(),
            category: "large-file".into(),
            name: String::new(),
            description: String::new(),
            ids: vec!["a".into(), "b".into()],
            bytes: 1,
            requires_closed: Vec::new(),
            blocked: false,
            selected: false,
        };
        let mut overrides = row.ids.iter().cloned().collect();
        toggle_group(&mut row, &mut overrides);
        assert!(!row.selected && overrides.is_empty());
        overrides.insert("b".into());
        toggle_group(&mut row, &mut overrides);
        assert!(row.selected && overrides.is_empty());
        overrides.insert("a".into());
        toggle_group(&mut row, &mut overrides);
        assert!(row.selected && overrides.is_empty());
    }
}
