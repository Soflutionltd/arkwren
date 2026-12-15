//! Security is a view over the same local engines as the command line.
mod dialog;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::Duration;

use base::ReceiptEntry;
use gpui::{
    Context, Div, FocusHandle, FontWeight, IntoElement, KeyDownEvent, PathPromptOptions, Render,
    Role, Stateful, Toggled, Window, div, prelude::*, px, svg,
};
use security::review::{Error, Preview, Progress, Scan, Session, Startup};

use crate::home::say;
use crate::model;
use crate::theme::{Look, Palette};

const PAGE_SIZE: usize = 6;

fn detection_label(hit: &security::Detection) -> String {
    let mut name = format!("{}/{}", hit.namespace, hit.rule);
    if let Some(entry) = &hit.inner {
        name.push_str(&format!(" ({entry})"));
    }
    if let Some(author) = &hit.author {
        name.push_str(&format!(" · {author}"));
    }
    name
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Scan,
    Quarantine,
    Startup,
}

enum Confirmation {
    Flagged,
    Finished,
    Seal(Preview),
    Restore(ReceiptEntry),
}

#[derive(Default)]
struct Running {
    stop: AtomicBool,
    progress: Mutex<Progress>,
}

pub struct Security {
    look: Look,
    session: Result<Session, String>,
    tab: Tab,
    busy: bool,
    running: Option<Arc<Running>>,
    ready: Option<usize>,
    scan: Option<Scan>,
    selected: BTreeSet<String>,
    outcome: Vec<ReceiptEntry>,
    held: Vec<ReceiptEntry>,
    startup: Vec<Startup>,
    page: usize,
    confirmation: Option<Confirmation>,
    cancel: FocusHandle,
    focus_cancel: bool,
    dialog_dark: Option<bool>,
    error: Option<Error>,
    notice: Option<&'static str>,
}

pub(crate) struct StopRequest;
impl gpui::EventEmitter<StopRequest> for Security {}
impl Security {
    pub(crate) fn scanning(&self) -> bool {
        self.running.is_some()
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn busy(&self) -> bool {
        self.busy
    }
    pub(crate) fn stop(&self) {
        if let Some(job) = &self.running {
            job.stop.store(true, Ordering::Release);
        }
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn pending(&self) -> bool {
        self.busy
            || self.confirmation.is_some()
            || !self.selected.is_empty()
            || self.scan.as_ref().is_some_and(|s| !s.flagged.is_empty())
    }
    #[cfg(target_os = "macos")]
    pub(crate) fn quick(&mut self, cx: &mut Context<Self>) {
        if self.pending() || self.session.is_err() {
            return;
        }
        self.tab = Tab::Scan;
        self.start(None, cx);
    }
    pub fn new(
        look: Look,
        session: &Result<model::Session, String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            look,
            session: session
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|s| Session::new(&s.env, &s.places, &s.settings)),
            tab: Tab::Scan,
            busy: false,
            running: None,
            ready: None,
            scan: None,
            selected: BTreeSet::new(),
            outcome: Vec::new(),
            held: Vec::new(),
            startup: Vec::new(),
            page: 0,
            confirmation: None,
            cancel: cx.focus_handle().tab_stop(true),
            focus_cancel: false,
            dialog_dark: None,
            error: None,
            notice: None,
        }
    }

    fn work<T: Send + 'static>(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce(Session) -> Result<T, Error> + Send + 'static,
        finish: impl FnOnce(&mut Self, T) + 'static,
    ) {
        let Ok(session) = self.session.clone() else {
            return;
        };
        if self.busy {
            return;
        }
        self.busy = true;
        self.error = None;
        self.notice = None;
        self.page = 0;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { job(session) })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                view.running = None;
                match result {
                    Ok(value) => finish(view, value),
                    Err(error) => {
                        if matches!(error, Error::NoPack | Error::BadPack(_)) {
                            view.ready = None;
                        }
                        if matches!(error, Error::Cancelled)
                            && view.tab == Tab::Scan
                            && view.ready.is_none()
                        {
                            view.prepare(cx);
                        } else {
                            view.error = Some(error);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn open(&mut self, tab: Tab, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.tab = tab;
        self.page = 0;
        self.confirmation = None;
        self.error = None;
        self.notice = None;
        match tab {
            Tab::Scan if self.scan.is_some() => cx.notify(),
            Tab::Scan => self.prepare(cx),
            Tab::Quarantine => {
                self.held.clear();
                self.work(cx, |s| s.quarantined(), |view, rows| view.held = rows);
            }
            Tab::Startup => {
                self.startup.clear();
                self.work(cx, |s| s.startup(), |view, rows| view.startup = rows);
            }
        }
    }

    pub fn prepare(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.tab != Tab::Scan || self.scan.is_some() || self.confirmation.is_some()
        {
            return;
        }
        self.ready = None;
        self.work(cx, |session| session.readiness(), |v, n| v.ready = Some(n));
    }

    fn choose(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: true,
            multiple: true,
            prompt: Some(self.look.lang.analyse().into()),
        });
        self.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let selection = paths.await;
            let _ = this.update(cx, |view, cx| {
                view.busy = false;
                match selection {
                    Ok(Ok(Some(paths))) if !paths.is_empty() => view.start(Some(paths), cx),
                    Ok(Ok(_)) => {}
                    _ => view.notice = Some(view.look.lang.invalid_picker()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start(&mut self, paths: Option<Vec<PathBuf>>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        self.scan = None;
        self.selected.clear();
        self.outcome.clear();
        let running = Arc::new(Running::default());
        self.running = Some(running.clone());
        let tick = running.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(180))
                    .await;
                let active = this.update(cx, |view, cx| {
                    let active = view
                        .running
                        .as_ref()
                        .is_some_and(|job| Arc::ptr_eq(&tick, job));
                    if active {
                        cx.notify();
                    }
                    active
                });
                if !matches!(active, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        self.work(
            cx,
            move |s| {
                let paths = paths.unwrap_or_else(|| s.quick_paths());
                s.scan(&paths, &running.stop, |progress| {
                    if let Ok(mut current) = running.progress.lock() {
                        *current = progress;
                    }
                })
            },
            |view, scan| {
                view.ready = Some(scan.rules);
                if !scan.flagged.is_empty() {
                    view.confirmation = Some(Confirmation::Flagged);
                    view.focus_cancel = true;
                }
                view.scan = Some(scan);
            },
        );
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.selected.is_empty() {
            return;
        }
        let Some(mut scan) = self.scan.take() else {
            return;
        };
        let selection = self.selected.iter().cloned().collect();
        self.work(
            cx,
            move |s| {
                let preview = s.preview(&mut scan, selection)?;
                Ok((scan, preview))
            },
            |view, (scan, preview)| {
                view.scan = Some(scan);
                view.confirmation = Some(Confirmation::Seal(preview));
                view.focus_cancel = true;
            },
        );
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        match self.confirmation.take() {
            Some(Confirmation::Seal(preview)) => {
                let Some(scan) = self.scan.take() else { return };
                self.selected.clear();
                self.work(
                    cx,
                    move |s| s.quarantine(scan, preview, &base::SystemKeychain),
                    |view, report| {
                        view.outcome = report.entries;
                        view.confirmation = Some(Confirmation::Finished);
                        view.focus_cancel = true;
                    },
                );
            }
            Some(Confirmation::Restore(shown)) => {
                self.work(
                    cx,
                    move |s| s.restore(&shown, &base::SystemKeychain),
                    |view, restored| {
                        view.held.retain(|entry| entry.id != restored.id);
                        view.notice = Some(if restored.reason.is_some() {
                            view.look.lang.history_missing()
                        } else {
                            view.look.lang.restored_file()
                        });
                        view.scan = None;
                        view.selected.clear();
                        view.outcome.clear();
                    },
                );
            }
            Some(Confirmation::Flagged | Confirmation::Finished) | None => {}
        }
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.confirmation = None;
        self.page = 0;
        cx.notify();
    }

    fn button(
        colors: Palette,
        id: &'static str,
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
            .px_4()
            .h(px(34.))
            .text_size(px(13.))
            .border_1()
            .border_color(if primary { colors.accent } else { colors.line })
            .bg(if primary { colors.accent } else { colors.card })
            .text_color(if primary {
                colors.on_accent
            } else {
                colors.text
            })
            .font_weight(FontWeight::MEDIUM)
            .focus_visible(move |style| style.border_color(colors.text))
            .hover(|style| style.opacity(0.82))
            .child(say((id, 0usize), label))
    }

    fn tabs(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut row = div().flex().items_center().gap_2();
        for (tab, id, label) in [
            (Tab::Scan, "security-scan", lang.scan_tab()),
            (Tab::Quarantine, "security-held", lang.held_tab()),
            (Tab::Startup, "security-startup", lang.startup_tab()),
        ] {
            let current = self.tab == tab;
            let button = Self::button(colors, id, label, false)
                .aria_toggled(if current {
                    Toggled::True
                } else {
                    Toggled::False
                })
                .on_click(cx.listener(move |view, _, _, cx| view.open(tab, cx)));
            row = row.child(if current {
                button.text_color(colors.accent).border_color(colors.accent)
            } else {
                button
            });
        }
        if self.tab != Tab::Scan {
            row = row.child(div().flex_1()).child(
                Self::button(colors, "security-reload", lang.refresh_list(), false)
                    .on_click(cx.listener(|view, _, _, cx| view.open(view.tab, cx))),
            );
        }
        row
    }

    fn scan_actions(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        div()
            .flex()
            .flex_col()
            .gap_3()
            .bg(colors.card)
            .rounded_xl()
            .p_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(
                        svg()
                            .path("icons/security.svg")
                            .size(px(26.))
                            .text_color(colors.accent),
                    )
                    .child(div().flex_1().child(say("scope", lang.scan_hint()))),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        Self::button(colors, "quick", lang.quick(), self.scan.is_none())
                            .on_click(cx.listener(|view, _, _, cx| view.start(None, cx))),
                    )
                    .child(
                        Self::button(colors, "choose", lang.pick_target(), false)
                            .on_click(cx.listener(|view, _, _, cx| view.choose(cx))),
                    ),
            )
            .child(
                div()
                    .text_color(colors.quiet)
                    .child(say("privacy", lang.scan_privacy())),
            )
    }

    fn progress(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(colors.card)
            .rounded_lg();
        let Some(job) = &self.running else {
            return panel.child(say("security-working", lang.working()));
        };
        if job.stop.load(Ordering::Relaxed) {
            return panel.child(say("stopping", lang.stopping()));
        }
        panel = panel.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(div().flex_1().child(say("scanning", lang.analysing())))
                .child(
                    Self::button(colors, "stop", lang.stop_scan(), false)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(StopRequest))),
                ),
        );
        if let Ok(progress) = job.progress.lock() {
            panel = panel
                .child(say(
                    "scanned-so-far",
                    format!("{} · {}", lang.scanned(), progress.examined),
                ))
                .child(
                    div()
                        .text_color(colors.quiet)
                        .child(say("scanning-path", progress.path.display().to_string())),
                );
        }
        panel
    }

    fn range(&self, count: usize) -> std::ops::Range<usize> {
        let start = self.page * PAGE_SIZE;
        start..(start + PAGE_SIZE).min(count)
    }

    fn pages(&self, count: usize, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut row = div().flex().gap_3().items_center();
        let pages = count.div_ceil(PAGE_SIZE);
        if pages > 1 {
            row = row.child(say("page-index", format!("{} / {pages}", self.page + 1)));
            if self.page > 0 {
                row = row.child(
                    Self::button(colors, "prev-page", lang.previous_page(), false).on_click(
                        cx.listener(|view, _, _, cx| {
                            view.page = view.page.saturating_sub(1);
                            cx.notify();
                        }),
                    ),
                );
            }
            if self.page + 1 < pages {
                row = row.child(
                    Self::button(colors, "next-page", lang.next_page(), false).on_click(
                        cx.listener(move |view, _, _, cx| {
                            view.page = (view.page + 1).min(pages - 1);
                            cx.notify();
                        }),
                    ),
                );
            }
        }
        row
    }

    fn findings(&self, scan: &Scan, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut counts = div().flex().gap_3();
        for (index, (label, number)) in [
            (lang.scanned(), scan.examined),
            (lang.flagged(), scan.flagged.len()),
            (lang.skipped(), scan.skipped.len()),
        ]
        .into_iter()
        .enumerate()
        {
            counts = counts.child(
                div()
                    .flex()
                    .flex_1()
                    .gap_2()
                    .items_center()
                    .p_3()
                    .rounded_lg()
                    .border_1()
                    .border_color(colors.line)
                    .child(
                        div()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(say(("total", index), number.to_string())),
                    )
                    .child(
                        div()
                            .text_color(colors.quiet)
                            .child(say(("total-label", index), label)),
                    ),
            );
        }
        let hint = if scan.examined == 0 {
            lang.no_files()
        } else if scan.flagged.is_empty() {
            lang.no_match()
        } else {
            lang.detection_hint()
        };
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(counts)
            .child(
                div()
                    .text_color(colors.quiet)
                    .child(say("pack", lang.pack_info(scan.version, scan.rules))),
            )
            .child(say("scan-result", hint));
        if !self.selected.is_empty() {
            let bytes = scan
                .flagged
                .iter()
                .filter(|row| row.id.as_ref().is_some_and(|id| self.selected.contains(id)))
                .map(|row| row.bytes)
                .sum();
            panel = panel.child(
                div()
                    .flex()
                    .gap_3()
                    .items_center()
                    .child(div().flex_1().child(say(
                        "chosen",
                        lang.chosen(&lang.size(bytes), self.selected.len()),
                    )))
                    .child(
                        Self::button(colors, "security-preview", lang.preview(), true)
                            .on_click(cx.listener(|view, _, _, cx| view.preview(cx))),
                    ),
            );
        }
        let count = scan.flagged.len() + scan.skipped.len();
        panel = panel.child(self.pages(count, colors, cx));
        for index in self.range(count) {
            if let Some(item) = scan.flagged.get(index) {
                let name = item.path.display().to_string();
                let rules = item
                    .rules
                    .iter()
                    .map(detection_label)
                    .collect::<Vec<_>>()
                    .join(", ");
                let detail = format!("{} · {rules}", lang.size(item.bytes));
                let mut row = card(colors, index, name.clone(), detail.clone());
                if let Some(id) = &item.id {
                    let id = id.clone();
                    let selected = self.selected.contains(&id);
                    let check = div()
                        .size(px(17.))
                        .flex_none()
                        .rounded_sm()
                        .border_1()
                        .border_color(if selected {
                            colors.accent
                        } else {
                            colors.quiet
                        })
                        .flex()
                        .justify_center()
                        .items_center();
                    panel = panel.child(
                        div()
                            .id(("flagged", index))
                            .role(Role::CheckBox)
                            .aria_label(format!("{name} · {detail}"))
                            .aria_toggled(if selected {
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
                            .pl_3()
                            .rounded_lg()
                            .bg(colors.card)
                            .border_1()
                            .border_color(if selected { colors.accent } else { colors.card })
                            .focus_visible(move |style| style.border_color(colors.text))
                            .hover(move |style| style.border_color(colors.accent))
                            .child(if selected {
                                check
                                    .bg(colors.accent)
                                    .text_color(colors.on_accent)
                                    .child("✓")
                            } else {
                                check
                            })
                            .child(row)
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if !view.selected.remove(&id) {
                                    view.selected.insert(id.clone());
                                }
                                cx.notify();
                            })),
                    );
                } else {
                    row = row.child(say(("blocked", index), lang.inaccessible()));
                    panel = panel.child(row);
                }
            } else {
                let (path, reason) = &scan.skipped[index - scan.flagged.len()];
                let detail = format!("{} · {}", lang.skipped(), lang.skipped_reason(reason));
                panel = panel.child(card(colors, index, path.display().to_string(), detail));
            }
        }
        panel
    }

    fn receipts(
        &self,
        rows: &[ReceiptEntry],
        restore: bool,
        colors: Palette,
        cx: &mut Context<Self>,
    ) -> Div {
        let lang = self.look.lang;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(self.pages(rows.len(), colors, cx));
        for index in self.range(rows.len()) {
            let entry = &rows[index];
            let mut detail = format!("{} · {}", lang.size(entry.bytes), entry.rule);
            if !restore && matches!(self.confirmation, None | Some(Confirmation::Finished)) {
                let result = match entry.result.as_str() {
                    "moved" => lang.moved_to_vault().to_owned(),
                    "aborted" => lang.check_move().to_owned(),
                    _ => lang
                        .quarantine_reason(entry.reason.as_deref().unwrap_or_default())
                        .to_string(),
                };
                detail = format!("{result} · {detail}");
            }
            let mut row = div().flex().gap_3().items_center().child(card(
                colors,
                index,
                entry.path.clone(),
                detail,
            ));
            if restore {
                let label = lang.restore_file();
                let id = entry.id.clone();
                row = row.child(
                    div()
                        .id(("restore", index))
                        .role(Role::Button)
                        .aria_label(format!("{label} {}", entry.path))
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .rounded_md()
                        .px_3()
                        .py_2()
                        .text_color(colors.accent)
                        .border_1()
                        .border_color(colors.line)
                        .focus_visible(move |style| style.border_color(colors.accent))
                        .hover(move |style| style.bg(colors.selected))
                        .child(say(("restore-label", index), label))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Some(entry) = view.held.iter().find(|row| row.id == id) {
                                view.confirmation = Some(Confirmation::Restore(entry.clone()));
                                view.focus_cancel = true;
                                view.error = None;
                                view.notice = None;
                                view.page = 0;
                                cx.notify();
                            }
                        })),
                );
            }
            panel = panel.child(row);
        }
        panel
    }

    fn startup(&self, colors: Palette, cx: &mut Context<Self>) -> Div {
        let lang = self.look.lang;
        let mut panel = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(say("startup-hint", lang.startup_hint()))
            .child(self.pages(self.startup.len(), colors, cx));
        if self.startup.is_empty() {
            return panel.child(say("startup-empty", lang.startup_empty()));
        }
        for index in self.range(self.startup.len()) {
            let row = &self.startup[index];
            let item = &row.item;
            let mut detail = lang.startup_reach(item.reach).to_string();
            if let Some(target) = &item.target {
                detail.push_str(&format!(" · {}", target.display()));
            }
            let mut line = card(colors, index, item.path.display().to_string(), detail);
            if !row.clues.is_empty() {
                let clues = row
                    .clues
                    .iter()
                    .map(|clue| lang.startup_clue(clue))
                    .collect::<Vec<_>>()
                    .join(" · ");
                line = line.child(
                    div()
                        .text_color(colors.warn)
                        .child(say(("clues", index), clues)),
                );
            }
            panel = panel.child(line);
        }
        panel
    }
}

fn card(colors: Palette, index: usize, path: String, detail: String) -> Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_w_0()
        .gap_1()
        .rounded_lg()
        .bg(colors.card)
        .px_3()
        .py_2()
        .child(
            div()
                .font_weight(FontWeight::MEDIUM)
                .child(say(("security-path", index), path)),
        )
        .child(
            div()
                .text_color(colors.quiet)
                .text_size(px(12.))
                .child(say(("security-detail", index), detail)),
        )
}

impl Drop for Security {
    fn drop(&mut self) {
        if let Some(job) = &self.running {
            job.stop.store(true, Ordering::Relaxed);
        }
    }
}

impl Render for Security {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        let lang = self.look.lang;
        let title = lang.sections()[5];
        let screen = div()
            .flex()
            .flex_col()
            .gap_4()
            .text_size(px(13.))
            .on_key_down(cx.listener(|view, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" if view.confirmation.is_some() => view.cancel(cx),
                    "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
                    "tab" => window.focus_next(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }));
        if let Some(action) = &self.confirmation {
            if self.focus_cancel {
                self.cancel.focus(window, cx);
                self.focus_cancel = false;
            }
            return screen.size_full().child(self.dialog(action, window, cx));
        }
        let mut screen = screen.child(
            div()
                .id("security-heading")
                .role(Role::Heading)
                .aria_level(1)
                .aria_label(title)
                .text_size(px(22.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say("security-title", title)),
        );
        if self.session.is_err() {
            return screen.child(say("security-settings", lang.settings_error()));
        }
        if self.busy {
            return screen.child(self.progress(colors, cx));
        }
        screen = screen.child(self.tabs(colors, cx));
        if let Some(message) = self.notice {
            screen = screen.child(say("security-notice", message));
        }
        if let Some(error) = &self.error {
            let line = div()
                .flex()
                .flex_col()
                .gap_2()
                .text_color(if matches!(error, Error::Cancelled) {
                    colors.quiet
                } else {
                    colors.warn
                })
                .child(say("security-error", lang.security_error(error)));
            screen = screen.child(line);
        }
        match self.tab {
            Tab::Scan => {
                if let Some(count) = self.ready {
                    screen = screen
                        .child(
                            div()
                                .text_color(colors.good)
                                .child(say("ready", lang.scan_ready(count))),
                        )
                        .child(self.scan_actions(colors, cx));
                } else {
                    return screen.child(
                        div()
                            .flex()
                            .gap_3()
                            .items_center()
                            .child(
                                svg()
                                    .path("icons/alert.svg")
                                    .size(px(24.))
                                    .text_color(colors.warn),
                            )
                            .child(div().flex_1().child(say(
                                "unavailable",
                                if matches!(self.error, Some(Error::NoPack | Error::BadPack(_))) {
                                    lang.scan_unavailable()
                                } else {
                                    lang.rules_unverified()
                                },
                            )))
                            .child(
                                Self::button(colors, "retry-rules", lang.retry_rules(), false)
                                    .on_click(cx.listener(|v, _, _, cx| v.prepare(cx))),
                            ),
                    );
                }
                if let Some(scan) = &self.scan {
                    screen = screen.child(self.findings(scan, colors, cx));
                } else if !self.outcome.is_empty() {
                    screen = screen.child(self.receipts(&self.outcome, false, colors, cx));
                }
            }
            Tab::Quarantine => {
                screen = screen.child(say("held-hint", lang.held_hint()));
                if self.held.is_empty() && self.error.is_none() {
                    screen = screen.child(say("no-files", lang.held_empty()));
                } else {
                    screen = screen.child(self.receipts(&self.held, true, colors, cx));
                }
            }
            Tab::Startup if self.error.is_none() => screen = screen.child(self.startup(colors, cx)),
            Tab::Startup => {}
        }
        screen
    }
}
