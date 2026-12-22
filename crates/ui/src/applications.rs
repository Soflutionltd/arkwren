//! Application inventory and two independent, explicitly confirmed trash plans.
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use base::applications::{App, Error, Inventory, Outcome, Preview, Remnants, Session};
use gpui::{
    Context, Div, FocusHandle, FontWeight, IntoElement, KeyDownEvent, Render, Role, Stateful,
    Toggled, Window, div, prelude::*, px, svg,
};

use crate::home::say;
use crate::model;
use crate::theme::{Look, Palette};

const PAGE: usize = 5;
pub(crate) struct InventoryChanged;
impl gpui::EventEmitter<InventoryChanged> for Applications {}

enum Stage {
    Idle,
    Busy,
    Checklist(Inventory),
    Files(Box<Remnants>),
    Confirm(Box<Preview>),
    Done(Arc<Outcome>),
    Failed(Error),
}

pub struct Applications {
    look: Look,
    session: Result<Session, Error>,
    stage: Stage,
    query: String,
    publisher: bool,
    available_only: bool,
    page: usize,
    sizes: HashMap<PathBuf, Option<u64>>,
    measuring: Option<Arc<AtomicBool>>,
    selected: BTreeSet<String>,
    removed: Option<Arc<Outcome>>,
    cancel: FocusHandle,
    focus_cancel: bool,
}

impl Applications {
    pub fn new(
        look: Look,
        session: &Result<model::Session, String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            look,
            session: session
                .as_ref()
                .map_err(|_| Error::Settings)
                .and_then(|s| Session::new(&s.env, &s.places, &s.settings)),
            stage: Stage::Idle,
            query: String::new(),
            publisher: false,
            available_only: false,
            page: 0,
            sizes: HashMap::new(),
            measuring: None,
            selected: BTreeSet::new(),
            removed: None,
            cancel: cx.focus_handle().tab_stop(true),
            focus_cancel: false,
        }
    }

    pub fn open(&mut self, cx: &mut Context<Self>) {
        if matches!(self.stage, Stage::Idle | Stage::Checklist(_)) {
            self.refresh(cx);
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn busy(&self) -> bool {
        matches!(self.stage, Stage::Busy)
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn pending(&self) -> bool {
        self.busy() || self.confirming() || self.removed.is_some() || !self.selected.is_empty()
    }
    pub fn confirming(&self) -> bool {
        matches!(self.stage, Stage::Confirm(_))
    }

    fn work(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce() -> Result<Stage, Error> + Send + 'static,
    ) {
        if matches!(self.stage, Stage::Busy) {
            return;
        }
        self.stop_measurement();
        self.stage = Stage::Busy;
        self.selected.clear();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { job() }).await;
            let _ = this.update(cx, |view, cx| {
                view.stage = result.unwrap_or_else(Stage::Failed);
                view.focus_cancel = view.confirming();
                if let Stage::Done(outcome) = &view.stage {
                    view.removed = outcome.removed().then(|| outcome.clone());
                    if outcome.removed() {
                        cx.emit(InventoryChanged);
                    }
                }
                if matches!(view.stage, Stage::Checklist(_)) {
                    view.measure_page(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn can_search(&self) -> bool {
        matches!(
            self.stage,
            Stage::Idle | Stage::Checklist(_) | Stage::Failed(_)
        )
    }
    pub fn search(&mut self, query: String, publisher: bool, cx: &mut Context<Self>) {
        if !self.can_search() {
            return;
        }
        self.query = query;
        self.publisher = publisher;
        self.available_only = false;
        self.page = 0;
        self.refresh(cx);
    }
    fn refresh(&mut self, cx: &mut Context<Self>) {
        let session = self.session.clone();
        self.sizes.clear();
        self.removed = None;
        let query = self.query.clone();
        let publisher = self.publisher;
        self.work(cx, move || {
            let mut inventory = session?.inventory();
            if !query.is_empty() {
                inventory.apps.retain(|app| {
                    if publisher {
                        app.info().matches_publisher(&query)
                    } else {
                        app.info().matches_query(&query)
                    }
                });
            }
            Ok(Stage::Checklist(inventory))
        });
    }

    fn review_files(&mut self, cx: &mut Context<Self>) {
        if let Some(removed) = self.removed.clone() {
            self.work(cx, move || Ok(Stage::Files(Box::new(removed.remnants()?))));
        }
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.removed.is_some() && self.confirming() {
            self.review_files(cx);
        } else {
            self.refresh(cx);
        }
    }

    fn preview_files(&mut self, cx: &mut Context<Self>) {
        if self.selected.is_empty() || !matches!(self.stage, Stage::Files(_)) {
            return;
        }
        let Stage::Files(files) = std::mem::replace(&mut self.stage, Stage::Idle) else {
            return;
        };
        let ids = std::mem::take(&mut self.selected).into_iter().collect();
        self.work(cx, move || {
            Ok(Stage::Confirm(Box::new(files.preview(ids)?)))
        });
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if !self.confirming() {
            return;
        }
        let Stage::Confirm(preview) = std::mem::replace(&mut self.stage, Stage::Idle) else {
            return;
        };
        self.work(cx, move || Ok(Stage::Done(Arc::new(preview.confirm()?))));
    }

    fn stop_measurement(&mut self) {
        if let Some(task) = self.measuring.take() {
            task.store(true, Ordering::Relaxed);
        }
    }

    fn visible<'a>(&self, inventory: &'a Inventory) -> impl Iterator<Item = &'a App> + use<'a> {
        let available = self.available_only;
        inventory
            .apps
            .iter()
            .filter(move |app| !available || app.blocked().is_none())
    }

    /// Keep the list interactive while a large bundle is measured. A page
    /// change cancels the previous walk, including any late callback.
    fn measure_page(&mut self, cx: &mut Context<Self>) {
        self.stop_measurement();
        let Stage::Checklist(inventory) = &self.stage else {
            return;
        };
        self.page = self
            .page
            .min(self.visible(inventory).count().saturating_sub(1) / PAGE);
        let pending: Vec<_> = self
            .visible(inventory)
            .skip(self.page * PAGE)
            .take(PAGE)
            .filter(|app| !self.sizes.contains_key(&app.info().path))
            .cloned()
            .collect();
        let stop = Arc::new(AtomicBool::new(false));
        self.measuring = Some(stop.clone());
        cx.spawn(async move |this, cx| {
            for app in pending {
                if stop.load(Ordering::Relaxed) {
                    break;
                }
                let flag = stop.clone();
                let path = app.info().path.clone();
                let size = cx
                    .background_executor()
                    .spawn(async move { app.allocated(&flag) })
                    .await;
                if this
                    .update(cx, |view, cx| {
                        if !stop.load(Ordering::Relaxed) {
                            view.sizes.insert(path, size);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn button(
        colors: Palette,
        id: impl Into<gpui::ElementId>,
        label: &'static str,
        primary: bool,
    ) -> Stateful<Div> {
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .rounded_lg()
            .px_3()
            .h(px(34.))
            .text_size(px(13.))
            .border_1()
            .border_color(if primary { colors.accent } else { colors.line })
            .bg(if primary {
                colors.accent
            } else {
                colors.window
            })
            .text_color(if primary {
                colors.on_accent
            } else {
                colors.text
            })
            .font_weight(FontWeight::MEDIUM)
            .focus_visible(move |s| s.border_color(colors.text))
            .hover(|s| s.opacity(0.82))
            .child(label)
    }

    fn toolbar(&self, inventory: &Inventory, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut row = div().flex().items_center().gap_2();
        for (index, label) in [lang.app_all(), lang.app_available()]
            .into_iter()
            .enumerate()
        {
            let only = index == 1;
            let active = self.available_only == only;
            let count = if only {
                inventory
                    .apps
                    .iter()
                    .filter(|a| a.blocked().is_none())
                    .count()
            } else {
                inventory.apps.len()
            };
            let button = Self::button(colors, ("filter", index), label, active)
                .aria_label(format!("{label} · {count}"))
                .aria_toggled(if active {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .child(div().ml_2().child(count.to_string()))
                .on_click(cx.listener(move |view, _, _, cx| {
                    view.available_only = only;
                    view.page = 0;
                    view.measure_page(cx);
                    cx.notify();
                }));
            row = row.child(button);
        }
        let pages = self.visible(inventory).count().div_ceil(PAGE);
        row = row.child(div().flex_1());
        if pages > 1 {
            if self.page > 0 {
                row = row.child(
                    Self::button(colors, "prev-apps", lang.previous_page(), false).on_click(
                        cx.listener(|view, _, _, cx| {
                            view.page = view.page.saturating_sub(1);
                            view.measure_page(cx);
                            cx.notify();
                        }),
                    ),
                );
            }
            row = row.child(say("apps-page", format!("{} / {pages}", self.page + 1)));
            if self.page + 1 < pages {
                row = row.child(
                    Self::button(colors, "next-apps", lang.next_page(), false).on_click(
                        cx.listener(|view, _, _, cx| {
                            view.page += 1;
                            view.measure_page(cx);
                            cx.notify();
                        }),
                    ),
                );
            }
        }
        row.child(
            Self::button(colors, "refresh-apps", lang.refresh_list(), false)
                .on_click(cx.listener(|view, _, _, cx| view.refresh(cx))),
        )
    }

    fn list(&self, inventory: &Inventory, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut list = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.toolbar(inventory, colors, cx));
        if !self.query.is_empty() {
            let label = if self.publisher {
                lang.find_signed()
            } else {
                lang.find_apps()
            };
            list = list.child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(say("app-query", format!("{label} · {}", self.query))),
                    )
                    .child(
                        Self::button(colors, "reset-app-filter", lang.clear_filter(), false)
                            .on_click(
                                cx.listener(|v, _, _, cx| v.search(String::new(), false, cx)),
                            ),
                    ),
            );
        }
        if !inventory.complete {
            list = list.child(
                div()
                    .text_color(colors.warn)
                    .child(say("partial", lang.app_partial())),
            );
        }
        if self.visible(inventory).next().is_none() {
            return list.child(say(
                "no-apps",
                if !self.query.is_empty() {
                    lang.no_search_match()
                } else if self.available_only {
                    lang.app_none()
                } else {
                    lang.app_empty()
                },
            ));
        }
        for (idx, app) in self
            .visible(inventory)
            .skip(self.page * PAGE)
            .take(PAGE)
            .enumerate()
        {
            let index = self.page * PAGE + idx;
            let info = app.info();
            let size = match self.sizes.get(&info.path) {
                None => lang.measuring().to_string(),
                Some(None) => lang.app_unavailable().to_string(),
                Some(Some(bytes)) => lang.size(*bytes),
            };
            let mut heading = div().flex().gap_2().items_center().child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(px(15.))
                    .child(say(("app-name", index), info.name.clone())),
            );
            if let Some(version) = &info.version {
                heading = heading.child(
                    div()
                        .text_size(px(12.))
                        .text_color(colors.quiet)
                        .child(say(("version", index), version.clone())),
                );
            }
            let mut row = div()
                .flex()
                .items_center()
                .gap_3()
                .p_3()
                .bg(colors.card)
                .rounded_xl()
                .child(
                    div()
                        .rounded_lg()
                        .size(px(38.))
                        .bg(colors.window)
                        .flex()
                        .flex_none()
                        .items_center()
                        .justify_center()
                        .child(svg().path("icons/apps.svg").size(px(21.)).text_color(
                            if app.blocked().is_none() {
                                colors.accent
                            } else {
                                colors.quiet
                            },
                        )),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .min_w_0()
                        .child(heading)
                        .child(
                            div()
                                .text_color(colors.quiet)
                                .text_size(px(12.))
                                .child(say(("app-path", index), info.path.display().to_string())),
                        ),
                )
                .child(div().flex_none().child(say(("allocated", index), size)));
            if let Some(reason) = app.blocked() {
                row = row.child(
                    div()
                        .min_w(px(125.))
                        .flex()
                        .justify_center()
                        .text_color(colors.quiet)
                        .child(say(("blocked", index), lang.app_status(reason))),
                );
            } else {
                let app = app.clone();
                let session = self.session.clone();
                row = row.child(
                    Self::button(colors, ("review-app", index), lang.app_review(), false)
                        .min_w(px(125.))
                        .text_color(colors.accent)
                        .aria_label(format!("{} {}", lang.app_review(), info.name))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            let app = app.clone();
                            let session = session.clone();
                            view.work(cx, move || {
                                Ok(Stage::Confirm(Box::new(session?.preview(app)?)))
                            });
                        })),
                );
            }
            list = list.child(row);
        }
        list
    }

    fn files(&self, files: &Remnants, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut panel = div().flex().flex_col().gap_3().child(
            div()
                .text_size(px(17.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say(
                    "files",
                    format!("{} · {}", lang.app_files(), files.name()),
                )),
        );
        if files.skipped() > 0 {
            panel = panel.child(
                div()
                    .text_color(colors.warn)
                    .child(say("omitted", lang.files_skipped())),
            );
        }
        let mut actions = div()
            .flex()
            .items_center()
            .gap_3()
            .child(self.back_button(colors, cx));
        if files.items().is_empty() {
            return panel
                .child(say("no-files", lang.app_no_files()))
                .child(actions);
        }
        if !self.selected.is_empty() {
            let bytes = files
                .items()
                .iter()
                .filter(|item| self.selected.contains(&item.id))
                .map(|item| item.bytes)
                .sum();
            actions = actions
                .child(div().flex_1().child(say(
                    "chosen",
                    lang.chosen(&lang.size(bytes), self.selected.len()),
                )))
                .child(
                    Self::button(colors, "review-files", lang.preview(), true)
                        .on_click(cx.listener(|view, _, _, cx| view.preview_files(cx))),
                );
        }
        panel = panel
            .child(say("files-hint", lang.app_files_hint()))
            .child(actions);
        for (index, item) in files.items().iter().enumerate() {
            let Some(path) = item.path.as_ref() else {
                continue;
            };
            let id = item.id.clone();
            let checked = self.selected.contains(&id);
            let uncertain = item.rule == "app.uncertain";
            let detail = format!(
                "{} · {}",
                if uncertain {
                    lang.match_name()
                } else {
                    lang.match_id()
                },
                lang.size(item.bytes)
            );
            let mark = div()
                .size(px(18.))
                .flex_none()
                .rounded_sm()
                .border_1()
                .border_color(if checked { colors.accent } else { colors.quiet });
            let mark = if checked {
                mark.bg(colors.accent).child(
                    svg()
                        .path("icons/checked.svg")
                        .size(px(16.))
                        .text_color(colors.on_accent),
                )
            } else {
                mark
            };
            panel = panel.child(
                div()
                    .id(("residual", index))
                    .role(Role::CheckBox)
                    .aria_label(format!("{path} · {detail}"))
                    .aria_toggled(if checked {
                        Toggled::True
                    } else {
                        Toggled::False
                    })
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .rounded_lg()
                    .bg(colors.card)
                    .border_1()
                    .border_color(if checked { colors.accent } else { colors.card })
                    .hover(move |s| s.border_color(colors.accent))
                    .focus_visible(move |s| s.border_color(colors.text))
                    .child(mark)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .min_w_0()
                            .child(say(("file-path", index), path.clone()))
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(if uncertain { colors.warn } else { colors.quiet })
                                    .child(say(("source", index), detail)),
                            ),
                    )
                    .on_click(cx.listener(move |view, _, _, cx| {
                        if !view.selected.remove(&id) {
                            view.selected.insert(id.clone());
                        }
                        cx.notify();
                    })),
            );
        }
        panel
    }

    fn receipts(&self, entries: &[base::ReceiptEntry], colors: Palette) -> Div {
        let lang = self.look.lang;
        let mut rows = div().flex().flex_col().gap_2();
        for (index, entry) in entries.iter().enumerate() {
            let size = lang.size(entry.bytes);
            let message = match entry.result.as_str() {
                "simulated" if entry.rule == "app.uncertain" => {
                    format!("{} · {size}", lang.match_name())
                }
                "simulated" => size,
                "moved" => format!("{} · {size}", lang.app_moved()),
                "kept" => match entry.reason.as_deref() {
                    Some("excluded") => lang.app_excluded().to_owned(),
                    Some(
                        reason @ ("changed" | "source-busy" | "app-open" | "app-unknown"
                        | "unreadable" | "destination-exists"),
                    ) => lang.kept(1, reason),
                    _ => lang.app_kept().to_owned(),
                },
                _ => lang.app_unconfirmed().to_owned(),
            };
            rows = rows.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_lg()
                    .p_3()
                    .bg(colors.card)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("receipt", index), entry.path.clone())),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(if matches!(entry.result.as_str(), "simulated" | "moved") {
                                colors.quiet
                            } else {
                                colors.warn
                            })
                            .child(say(("receipt-state", index), message)),
                    ),
            );
        }
        rows
    }

    fn confirmation(&self, preview: &Preview, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let title = if preview.files() {
            lang.files_confirm()
        } else {
            lang.app_confirm()
        };
        let hint = if preview.files() {
            lang.files_only()
        } else {
            lang.app_only()
        };
        let destination = if preview.system_trash() {
            lang.system_bin()
        } else {
            lang.local_bin()
        };
        let total = lang.size(preview.entries().iter().map(|e| e.bytes).sum());
        let header = div()
            .flex()
            .items_center()
            .gap_3()
            .child(
                svg()
                    .path("icons/apps.svg")
                    .size(px(29.))
                    .text_color(colors.accent),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(say("title", title)),
                    )
                    .child(
                        div()
                            .text_color(colors.quiet)
                            .child(say("name", preview.name().to_owned())),
                    ),
            );
        div()
            .flex()
            .size_full()
            .items_center()
            .justify_center()
            .bg(colors.sidebar)
            .child(
                div()
                    .id("review-dialog")
                    .role(Role::Dialog)
                    .aria_label(title)
                    .flex()
                    .flex_col()
                    .w(px(582.))
                    .gap_4()
                    .rounded(px(20.))
                    .bg(colors.window)
                    .p(px(26.))
                    .shadow_xl()
                    .border_1()
                    .border_color(colors.line)
                    .child(header)
                    .child(say("explain", hint))
                    .child(
                        div()
                            .id("paths")
                            .max_h(px(216.))
                            .overflow_y_scroll()
                            .child(self.receipts(preview.entries(), colors)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(say("total", lang.chosen(&total, preview.entries().len())))
                            .child(
                                div()
                                    .text_color(colors.quiet)
                                    .child(say("dest", destination)),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                Self::button(colors, "cancel-removal", lang.cancel_action(), false)
                                    .track_focus(&self.cancel)
                                    .flex_1()
                                    .h(px(40.))
                                    .on_click(cx.listener(|view, _, _, cx| view.back(cx))),
                            )
                            .child(
                                Self::button(colors, "confirm-removal", lang.to_trash(), true)
                                    .flex_1()
                                    .h(px(40.))
                                    .on_click(cx.listener(|view, _, _, cx| view.confirm(cx))),
                            ),
                    ),
            )
    }

    fn back_button(&self, colors: Palette, cx: &mut Context<Self>) -> Stateful<Div> {
        Self::button(colors, "back-apps", self.look.lang.app_back(), false)
            .on_click(cx.listener(|view, _, _, cx| view.refresh(cx)))
    }

    fn result_actions(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let mut row = div().flex().gap_3().child(self.back_button(colors, cx));
        if self.removed.is_some() {
            row = row.child(
                Self::button(colors, "check-files", self.look.lang.find_files(), true)
                    .on_click(cx.listener(|view, _, _, cx| view.review_files(cx))),
            );
        }
        row
    }
}

impl Drop for Applications {
    fn drop(&mut self) {
        self.stop_measurement();
    }
}

impl Render for Applications {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        let lang = self.look.lang;
        let title = lang.sections()[2];
        let root = div()
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(13.))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" if view.confirming() => view.back(cx),
                    "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
                    "tab" => window.focus_next(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }));
        if self.confirming() && self.focus_cancel {
            self.cancel.focus(window, cx);
            self.focus_cancel = false;
        }
        let heading = div()
            .id("applications")
            .role(Role::Heading)
            .aria_level(1)
            .aria_label(title)
            .text_size(px(22.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(say("apps-title", title));
        let root = if self.confirming() {
            root
        } else {
            root.child(heading)
        };
        match &self.stage {
            Stage::Idle | Stage::Busy => root.child(say("working", lang.working())),
            Stage::Checklist(inventory) => root
                .child(
                    div()
                        .text_color(colors.quiet)
                        .child(say("intro", lang.app_intro())),
                )
                .child(self.list(inventory, colors, cx)),
            Stage::Files(items) => root.child(self.files(items, colors, cx)),
            Stage::Done(outcome) => {
                let title = if outcome.removed() {
                    lang.app_removed()
                } else {
                    lang.app_results()
                };
                let mut panel = root.child(
                    div()
                        .text_size(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say("result", format!("{title} · {}", outcome.name()))),
                );
                if outcome.removed() {
                    panel = panel.child(say("next", lang.app_removed_hint()));
                }
                panel
                    .child(self.receipts(outcome.entries(), colors))
                    .child(self.result_actions(colors, cx))
            }
            Stage::Failed(error) => {
                let panel = root.child(say("apps-error", lang.app_error(*error)));
                if self.session.is_err() {
                    panel
                } else {
                    panel.child(self.result_actions(colors, cx))
                }
            }
            Stage::Confirm(preview) => root
                .size_full()
                .child(self.confirmation(preview, colors, cx)),
        }
    }
}
