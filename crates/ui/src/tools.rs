//! Shared presentation for the three tools. Each sidebar entry has its own
//! entity, worker and page state, even while another tool is visible.
mod files;
mod history;
mod performance;

use crate::applications::Applications;
use crate::{
    home::say,
    model,
    text::Lang,
    theme::{Look, Palette},
};
use base::{activity, files::Search};
use gpui::{
    Context, Div, FocusHandle, FontWeight, IntoElement, KeyDownEvent, Render, Role, Window, div,
    prelude::*, px, svg,
};
use service::upkeep;
use std::{
    collections::BTreeSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const PAGE: usize = 6;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Files,
    Performance,
    History,
}

enum Stage {
    Start,
    Busy,
    Error(String),
    Matches(Box<base::files::Results>),
    Move(Box<base::files::Preview>),
    Moved(base::Report),
    Task(Box<upkeep::Preview>),
    Diagnostics(Vec<upkeep::Diagnostic>),
    Output(&'static str, Vec<String>),
    Log(Vec<activity::Event>, Option<&'static str>),
    Restore(Box<activity::Restore>),
}

pub struct Tools {
    look: Look,
    kind: Kind,
    stage: Stage,
    page: usize,
    advanced: bool,
    summaries: Vec<(&'static str, Vec<String>, bool)>,
    query: String,
    mode: Search,
    folder: Option<PathBuf>,
    selected: BTreeSet<String>,
    selection_error: Option<base::files::Error>,
    pub stop: Option<Arc<AtomicBool>>,
    focus_cancel: bool,
    cancel: FocusHandle,
}

pub struct StopFiles;
impl gpui::EventEmitter<StopFiles> for Tools {}

fn row() -> Div {
    div().flex().items_center().gap_3()
}
fn stack() -> Div {
    div().flex().flex_col().gap_3().min_w_0()
}
fn card(c: Palette) -> Div {
    div()
        .p_3()
        .rounded_lg()
        .bg(c.card)
        .border_1()
        .border_color(c.line)
}
fn title(id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .role(Role::Heading)
        .aria_level(1)
        .aria_label(label)
        .text_size(px(22.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(say(("heading", 0usize), label))
}

impl Tools {
    pub fn new(look: Look, kind: Kind, cx: &mut Context<Self>) -> Self {
        Self {
            look,
            kind,
            stage: Stage::Start,
            page: 0,
            advanced: false,
            summaries: Vec::new(),
            query: String::new(),
            mode: Search::Largest,
            folder: None,
            selected: BTreeSet::new(),
            selection_error: None,
            stop: None,
            focus_cancel: false,
            cancel: cx.focus_handle().tab_stop(true),
        }
    }
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Busy)
    }
    pub fn confirming(&self) -> bool {
        matches!(
            self.stage,
            Stage::Move(_) | Stage::Task(_) | Stage::Restore(_)
        )
    }
    #[cfg(target_os = "macos")]
    pub fn pending(&self) -> bool {
        self.confirming() || !self.selected.is_empty()
    }

    fn work(
        &mut self,
        cx: &mut Context<Self>,
        job: impl FnOnce(model::Session, Lang) -> Result<Stage, String> + Send + 'static,
    ) {
        if self.busy() {
            return;
        }
        self.selection_error = None;
        self.stage = Stage::Busy;
        let l = self.look.lang;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let next = cx
                .background_executor()
                .spawn(async move {
                    model::session()
                        .map_err(|_| l.not_available().to_owned())
                        .and_then(|s| job(s, l))
                })
                .await;
            let _ = this.update(cx, |v, cx| {
                v.stop = None;
                v.stage = match next {
                    Ok(Stage::Diagnostics(items)) => {
                        v.summaries = items
                            .into_iter()
                            .map(|d| {
                                let (lines, failed) = match d.result {
                                    Ok(r) => (l.report_lines(&r), false),
                                    Err(e) => (vec![l.task_error(e)], true),
                                };
                                (d.id, lines, failed)
                            })
                            .collect();
                        Stage::Start
                    }
                    Ok(other) => other,
                    Err(message) => Stage::Error(message),
                };
                v.focus_cancel = v.confirming();
                if !v.confirming() {
                    v.selected.clear();
                    v.page = 0;
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn back(&mut self, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        match std::mem::replace(&mut self.stage, Stage::Start) {
            Stage::Move(p) => self.stage = Stage::Matches(Box::new(p.cancel())),
            _ if self.kind == Kind::History => self.refresh(cx),
            _ => {
                self.page = 0;
                self.selected.clear();
            }
        }
        cx.notify();
    }

    fn confirm(&mut self, cx: &mut Context<Self>) {
        if !self.confirming() {
            return;
        }
        match std::mem::replace(&mut self.stage, Stage::Start) {
            Stage::Move(p) => self.work(cx, move |_, l| {
                p.confirm()
                    .map(Stage::Moved)
                    .map_err(|e| l.file_error(e).into())
            }),
            Stage::Task(p) => self.work(cx, move |_, l| {
                let id = p.task();
                p.confirm()
                    .map(|r| Stage::Output(id, l.report_lines(&r)))
                    .map_err(|e| l.task_error(e))
            }),
            Stage::Restore(p) => self.restore(*p, cx),
            _ => {}
        }
    }

    fn actions(&self, c: Palette, label: &'static str, cx: &mut Context<Self>) -> Div {
        row()
            .justify_end()
            .child(
                Applications::button(c, "tool-cancel", self.look.lang.cancel_action(), false)
                    .track_focus(&self.cancel)
                    .on_click(cx.listener(|v, _, _, cx| v.back(cx))),
            )
            .child(
                Applications::button(c, "tool-confirm", label, true)
                    .on_click(cx.listener(|v, _, _, cx| v.confirm(cx))),
            )
    }

    fn pages(&self, total: usize, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut r = row().justify_end();
        if total <= PAGE {
            return r;
        }
        if self.page > 0 {
            r = r.child(
                Applications::button(c, "tool-first", l.previous_page(), false).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.page = v.page.saturating_sub(1);
                        cx.notify()
                    }),
                ),
            )
        }
        r = r.child(say(
            "tool-page",
            format!("{} / {}", self.page + 1, total.div_ceil(PAGE)),
        ));
        if (self.page + 1) * PAGE < total {
            r = r.child(
                Applications::button(c, "tool-next", l.next_page(), false).on_click(cx.listener(
                    move |v, _, _, cx| {
                        if (v.page + 1) * PAGE < total {
                            v.page += 1;
                            cx.notify()
                        }
                    },
                )),
            )
        }
        r
    }
}
impl Render for Tools {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = self.look.colors(window);
        let l = self.look.lang;
        let (index, icon) = match self.kind {
            Kind::Files => (3, "icons/files.svg"),
            Kind::Performance => (4, "icons/performance.svg"),
            Kind::History => (6, "icons/history.svg"),
        };
        let mut root = stack().gap_4().text_size(px(13.)).on_key_down(cx.listener(
            |v, e: &KeyDownEvent, w, cx| {
                match e.keystroke.key.as_str() {
                    "escape" if v.confirming() => v.back(cx),
                    "tab" if e.keystroke.modifiers.shift => w.focus_prev(cx),
                    "tab" => w.focus_next(cx),
                    _ => return,
                }
                cx.stop_propagation();
            },
        ));
        if self.focus_cancel {
            self.cancel.focus(window, cx);
            self.focus_cancel = false
        }
        root = root.child(
            row()
                .child(svg().path(icon).size(px(23.)).text_color(c.accent))
                .child(title("tool-title", l.sections()[index])),
        );
        let content = match &self.stage {
            Stage::Busy if self.kind == Kind::Performance && !self.advanced => {
                card(c).child(say("perf-busy", l.perf_pending()))
            }
            Stage::Busy => {
                let mut status = card(c).flex().gap_3().items_center();
                if let Some(flag) = &self.stop {
                    if flag.load(Ordering::Acquire) {
                        status = status.child(say("stopping", l.stopping()))
                    } else {
                        status = status
                            .child(div().flex_1().child(say("searching", l.analysing())))
                            .child(
                                Applications::button(c, "stop-files", l.stop_scan(), false)
                                    .on_click(cx.listener(|_, _, _, cx| cx.emit(StopFiles))),
                            )
                    }
                } else {
                    status = status.child(say("working", l.working()))
                }
                status
            }
            Stage::Error(msg) => stack()
                .child(
                    card(c)
                        .text_color(c.warn)
                        .child(say("tool-error", msg.clone())),
                )
                .child(
                    row().child(
                        Applications::button(c, "tool-back", l.go_back(), false)
                            .on_click(cx.listener(|v, _, _, cx| v.back(cx))),
                    ),
                ),
            _ => match self.kind {
                Kind::Files => self.files(c, cx),
                Kind::Performance => self.performance(c, cx),
                Kind::History => self.history(c, cx),
            },
        };
        root.child(content)
    }
}
