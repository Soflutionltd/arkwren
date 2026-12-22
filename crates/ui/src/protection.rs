//! Security is a view over the same local engines as the command line.
mod dialog;
mod live;
mod overview;
use live::Running;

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

pub struct Security {
    #[cfg(target_os = "macos")]
    pub(crate) system: Option<base::protection::Protection>,
    #[cfg(target_os = "macos")]
    checking: bool,
    pub(crate) storage: gpui::Entity<crate::cleaning::Cleaning>,
    has_storage: bool,
    collecting_storage: bool,
    scope_label: &'static str,
    reasons: std::collections::BTreeMap<String, usize>,
    overall: Option<overview::Report>,
    look: Look,
    session: Result<Session, String>,
    tab: Tab,
    busy: bool,
    running: Option<Arc<Running>>,
    pub(crate) rule_status: security::updates::Status,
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
    pub(crate) fn pending(&self) -> bool {
        self.busy
            || self.confirmation.is_some()
            || !self.selected.is_empty()
            || self.scan.as_ref().is_some_and(|s| !s.flagged.is_empty())
    }
    pub(crate) fn global(&mut self, cloud: security::review::CloudOptions, cx: &mut Context<Self>) {
        if self.busy
            || self.confirmation.is_some()
            || !self.selected.is_empty()
            || self.session.is_err()
        {
            return;
        }
        self.tab = Tab::Scan;
        self.start(None, Some(cloud), cx);
    }
    pub fn new(
        look: Look,
        session: &Result<model::Session, String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            look,
            #[cfg(target_os = "macos")]
            system: None,
            #[cfg(target_os = "macos")]
            checking: false,
            storage: cx.new(|_| crate::cleaning::Cleaning::new(look, session)),
            has_storage: false,
            collecting_storage: false,
            scope_label: look.lang.quick_report(),
            reasons: Default::default(),
            overall: None,
            session: session
                .as_ref()
                .map_err(Clone::clone)
                .and_then(|s| Session::new(&s.env, &s.places, &s.settings)),
            tab: Tab::Scan,
            busy: false,
            running: None,
            rule_status: security::updates::Status::Disabled,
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
        finish: impl FnOnce(&mut Self, T, &mut Context<Self>) + 'static,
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
                if view.running.take().is_some() {
                    let collecting = std::mem::take(&mut view.collecting_storage);
                    view.storage.update(cx, |v, cx| {
                        v.checking = false;
                        if collecting && result.is_err() {
                            v.abort_report(cx);
                        }
                        cx.notify();
                    });
                }
                match result {
                    Ok(value) => finish(view, value, cx),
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
                self.work(cx, |s| s.quarantined(), |view, rows, _| view.held = rows);
            }
            Tab::Startup => {
                self.startup.clear();
                self.work(cx, |s| s.startup(), |view, rows, _| view.startup = rows);
            }
        }
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn check_system(&mut self, cx: &mut Context<Self>) {
        if self.checking || self.session.is_err() {
            return;
        }
        self.checking = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let info = cx
                .background_executor()
                .spawn(async { base::protection::inspect() })
                .await;
            let _ = this.update(cx, |view, cx| {
                view.checking = false;
                view.system = Some(info.clone());
                cx.emit(SystemChecked(info));
                cx.notify();
            });
        })
        .detach();
    }

    pub fn prepare(&mut self, cx: &mut Context<Self>) {
        if self.busy || self.tab != Tab::Scan || self.scan.is_some() || self.confirmation.is_some()
        {
            return;
        }
        self.ready = None;
        self.work(
            cx,
            |session| session.readiness(),
            |v, n, _| v.ready = Some(n),
        );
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
                    Ok(Ok(Some(paths))) if !paths.is_empty() => view.start(Some(paths), None, cx),
                    Ok(Ok(_)) => {}
                    _ => view.notice = Some(view.look.lang.invalid_picker()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn start(
        &mut self,
        paths: Option<Vec<PathBuf>>,
        options: Option<security::review::CloudOptions>,
        cx: &mut Context<Self>,
    ) {
        if self.busy || self.session.is_err() {
            return;
        }
        if self.storage.read(cx).busy() || (self.storage.read(cx).pending() && paths.is_none()) {
            self.notice = Some(self.look.lang.pending_cleanup());
            cx.notify();
            return;
        }
        let cleanup = if paths.is_none() {
            self.storage.read(cx).environment()
        } else {
            None
        };
        let lang = self.look.lang;
        let language = lang.code();
        let global = options.is_some();
        self.scope_label = if global {
            if cfg!(target_os = "macos") {
                lang.disk_scan()
            } else {
                lang.home_scan()
            }
        } else if paths.is_none() {
            lang.quick_report()
        } else {
            lang.custom_report()
        };
        self.reasons.clear();
        let mut withheld = self.storage.read(cx).withheld.clone();
        self.collecting_storage = cleanup.is_some();
        self.storage.update(cx, |v, cx| {
            if cleanup.is_some() {
                v.embedded = true;
                v.begin_report(cx);
            } else {
                v.checking = true;
                cx.notify();
            }
        });
        self.has_storage = false;
        self.overall = None;
        self.scan = None;
        self.selected.clear();
        self.outcome.clear();
        let running = Arc::new(Running::default());
        self.running = Some(running.clone());
        let tick = running.clone();
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(33))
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
            move |mut s| {
                let interrupted = || {
                    while running.pause.load(Ordering::Acquire)
                        && !running.stop.load(Ordering::Acquire)
                    {
                        std::thread::sleep(Duration::from_millis(32));
                    }
                    running.stop.load(Ordering::Acquire)
                };
                let mut paths = paths.unwrap_or_else(|| s.quick_paths());
                let overall = if let Some(cloud) = options {
                    let ctx = cleanup.as_ref().ok_or(Error::NoPack)?;
                    running.stage.store(1, Ordering::Release);
                    let inventory =
                        base::applications::Session::new(&ctx.env, &ctx.places, &ctx.settings)
                            .map(|a| a.inventory());
                    if interrupted() {
                        return Err(Error::Cancelled);
                    }
                    let mut binaries = 0;
                    if let Ok(apps) = &inventory {
                        let programs = apps.executables();
                        binaries = programs.len();
                    }
                    paths = s.disk_paths(cloud);
                    running.stage.store(2, Ordering::Release);
                    let diagnostics = service::upkeep::diagnose_until(
                        std::path::Path::new(&ctx.home),
                        &ctx.places,
                        &interrupted,
                    );
                    if interrupted() {
                        return Err(Error::Cancelled);
                    }
                    Some(overview::Report::new(
                        inventory,
                        binaries,
                        diagnostics,
                        lang,
                    ))
                } else {
                    None
                };
                running.stage.store(0, Ordering::Release);
                let result = s.scan_live(&paths, &running.stop, &running.pause, |progress| {
                    if let Ok(mut current) = running.state.lock() {
                        current.record(progress);
                    }
                });
                if interrupted() {
                    return Err(Error::Cancelled);
                }
                let (scan, failure) = match result {
                    Ok(scan) => (Some(scan), None),
                    Err(e @ (Error::NoPack | Error::BadPack(_))) if global => (None, Some(e)),
                    Err(e) => return Err(e),
                };
                if let Some(scan) = &scan {
                    withheld.extend(scan.withheld_from_cleanup());
                    withheld.sort();
                    withheld.dedup();
                }
                let report = cleanup.map(|session| {
                    running.stage.store(3, Ordering::Release);
                    model::cleaning_scan(
                        &session.env,
                        &session.places,
                        language,
                        &withheld,
                        scan.as_ref(),
                        &interrupted,
                    )
                });
                if interrupted() {
                    return Err(Error::Cancelled);
                }
                let mut reasons = std::collections::BTreeMap::new();
                if let Some(result) = &scan {
                    for (_, why) in &result.skipped {
                        let label = if matches!(why, security::NotScanned::Archive(..)) {
                            lang.archive_partial().to_owned()
                        } else {
                            lang.skipped_reason(why)
                        };
                        *reasons.entry(label).or_insert(0) += 1;
                    }
                }
                Ok((scan, report, overall, failure, reasons, withheld))
            },
            |view, (scan, report, overall, failure, reasons, withheld), cx| {
                view.reasons = reasons;
                view.ready = scan.as_ref().map(|s| s.rules);
                view.scan = scan;
                view.overall = overall;
                view.error = failure;
                view.has_storage = report.is_some();
                view.storage.update(cx, |v, cx| {
                    v.record_findings(withheld, cx);
                    if let Some(report) = report {
                        v.load_report(report, cx);
                    }
                });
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
                let preview = s.preview(&mut scan, selection);
                Ok((scan, preview))
            },
            |view, (scan, preview), _| {
                view.scan = Some(scan);
                match preview {
                    Ok(preview) => {
                        view.confirmation = Some(Confirmation::Seal(preview));
                        view.focus_cancel = true;
                    }
                    Err(error) => {
                        view.selected.clear();
                        view.error = Some(error);
                    }
                }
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
                    |view, report, _| {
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
                    |view, restored, _| {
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
        let mut links = div().flex().gap_3();
        for (tab, id, title, desc, icon) in [
            (
                Tab::Quarantine,
                "open-held",
                lang.held_tab(),
                lang.quarantine_link(),
                "icons/security.svg",
            ),
            (
                Tab::Startup,
                "open-startup",
                lang.startup_tab(),
                lang.startup_link(),
                "icons/apps.svg",
            ),
        ] {
            links = links.child(
                div()
                    .id(id)
                    .role(Role::Button)
                    .aria_label(title)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_1()
                    .p_4()
                    .rounded_xl()
                    .border_1()
                    .border_color(colors.line)
                    .hover(move |style| style.bg(colors.selected))
                    .child(svg().path(icon).size(px(22.)).text_color(colors.accent))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .flex_1()
                            .child(
                                div()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(say((id, 0usize), title)),
                            )
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(colors.quiet)
                                    .child(say((id, 1usize), desc)),
                            ),
                    )
                    .child("›")
                    .on_click(cx.listener(move |v, _, _, cx| v.open(tab, cx))),
            );
        }
        let actions = div()
            .flex()
            .gap_2()
            .child(
                Self::button(colors, "quick", lang.quick(), true)
                    .on_click(cx.listener(|view, _, _, cx| view.start(None, None, cx))),
            )
            .child(
                Self::button(colors, "choose", lang.pick_target(), false)
                    .on_click(cx.listener(|view, _, _, cx| view.choose(cx))),
            );
        let mut root = div().flex().flex_col().gap_4();
        if self.scan.is_some() || !self.outcome.is_empty() {
            return root.child(actions).child(links);
        }
        let c = crate::theme::palette(false);
        root = root
            .child(
                crate::home::statistics::illustration("icons/haven.svg")
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.accent)
                            .font_weight(FontWeight::BOLD)
                            .child(say("scope-title", lang.scan_local())),
                    )
                    .child(
                        div()
                            .text_size(px(34.))
                            .font_weight(FontWeight::BOLD)
                            .child(say("scan-heading", lang.quick())),
                    )
                    .child(
                        div()
                            .w(gpui::relative(0.55))
                            .text_size(px(15.))
                            .text_color(c.quiet)
                            .child(say("scope", lang.scan_hint())),
                    )
                    .child(actions),
            )
            .child(
                div()
                    .text_color(colors.quiet)
                    .text_size(px(13.))
                    .child(say("privacy", lang.scan_privacy())),
            );
        root.child(links)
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
        if !self.reasons.is_empty() {
            let mut breakdown = div().flex().flex_wrap().gap_2().text_size(px(12.));
            for (i, (reason, count)) in self.reasons.iter().enumerate() {
                breakdown = breakdown.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(colors.card)
                        .child(say(("skip-group", i), format!("{reason} · {count}"))),
                );
            }
            panel = panel
                .child(
                    div()
                        .text_color(colors.warn)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say(
                            "partial",
                            format!(
                                "{} · {}   {} / {}",
                                lang.partial_scan(),
                                lang.coverage(),
                                scan.examined,
                                scan.examined + scan.skipped.len()
                            ),
                        )),
                )
                .child(breakdown);
        }
        if !scan.groups.is_empty() {
            use security::review::FileGroup;
            let mut mix = div()
                .flex()
                .flex_wrap()
                .gap_2()
                .items_center()
                .text_size(px(12.))
                .text_color(colors.quiet)
                .child(say("mix", lang.file_mix()));
            for (index, (group, count)) in scan.groups.iter().enumerate() {
                let name = match group {
                    FileGroup::Programs => lang.programs(),
                    FileGroup::Scripts => lang.scripts(),
                    FileGroup::Documents => lang.office(),
                    FileGroup::Archives => lang.archives(),
                    FileGroup::Other => lang.other_files(),
                };
                mix = mix.child(
                    div()
                        .px_2()
                        .py_1()
                        .rounded_md()
                        .bg(colors.card)
                        .child(say(("kind", index), format!("{name} · {count}"))),
                );
            }
            panel = panel.child(mix);
        }
        if !scan.flagged.is_empty() {
            panel = panel.child(div().flex().child(
                Self::button(colors, "review-alert", lang.detection_details(), false).on_click(
                    cx.listener(|v, _, _, cx| {
                        v.confirmation = Some(Confirmation::Flagged);
                        v.focus_cancel = true;
                        cx.notify();
                    }),
                ),
            ));
        }
        if !self.selected.is_empty() {
            panel = panel.child(say("treat-hint", lang.treat_hint()));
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
                        Self::button(colors, "security-preview", lang.treat(), true)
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

#[cfg(target_os = "macos")]
pub(crate) struct SystemChecked(pub base::protection::Protection);
#[cfg(target_os = "macos")]
impl gpui::EventEmitter<SystemChecked> for Security {}

impl Render for Security {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = self.look.colors(window);
        let lang = self.look.lang;
        let title = if self.scanning() {
            self.scope_label
        } else if self.tab == Tab::Scan && (self.scan.is_some() || self.overall.is_some()) {
            lang.scan_report()
        } else {
            lang.sections()[5]
        };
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
                .text_size(px(27.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say("security-title", title)),
        );
        if self.session.is_err() {
            return screen.child(say("security-settings", lang.settings_error()));
        }
        if self.busy {
            return screen.child(self.progress(colors, cx));
        }
        #[cfg(target_os = "macos")]
        if self.tab == Tab::Scan && self.scan.is_none() && self.overall.is_none() {
            use base::protection::State;
            let mut row = div().flex().flex_wrap().gap_3().items_center();
            if let Some(system) = &self.system {
                for (i, (name, state)) in [
                    ("Gatekeeper", system.gatekeeper),
                    (lang.firewall_name(), system.firewall),
                    ("SIP", system.sip),
                ]
                .into_iter()
                .enumerate()
                {
                    let (status, color) = match state {
                        State::Enabled => (lang.status_on(), colors.good),
                        State::Disabled => (lang.status_off(), colors.warn),
                        State::Unknown => (lang.app_unknown(), colors.quiet),
                    };
                    row = row.child(
                        div()
                            .text_color(color)
                            .child(say(("system-state", i), format!("{name} · {status}"))),
                    );
                }
                row = row.child(say(
                    "xprotect",
                    format!(
                        "XProtect · {}",
                        system
                            .xprotect_version
                            .as_deref()
                            .unwrap_or(lang.app_unknown())
                    ),
                ));
            }
            if self.checking {
                row = row.child(say("checking-system", lang.measuring()));
            } else {
                row = row.child(
                    crate::home::statistics::action(
                        colors,
                        "system-refresh",
                        lang.refresh_checks(),
                        false,
                    )
                    .on_click(cx.listener(|v, _, _, cx| v.check_system(cx))),
                );
            }
            screen = screen.child(
                div()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_1()
                    .bg(colors.card)
                    .rounded_xl()
                    .child(row)
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(colors.quiet)
                            .child(say("protection-info", lang.protection_note())),
                    ),
            );
        }
        if self.tab == Tab::Scan && self.scan.is_none() {
            screen = screen.child(
                div()
                    .text_size(px(12.))
                    .text_color(colors.quiet)
                    .child(say("rule-channel", lang.rule_status(self.rule_status))),
            );
        }
        if self.tab != Tab::Scan || self.ready.is_none() {
            screen = screen.child(self.tabs(colors, cx));
        }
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
                if let Some(overall) = &self.overall {
                    screen = screen.child(overall.panel(colors, self.look.lang, cx));
                    if self.ready.is_none() && self.has_storage && self.storage.read(cx).embedded {
                        screen = screen.child(self.storage.clone());
                    }
                }
                if let Some(count) = self.ready {
                    if self.scan.is_none() {
                        screen = screen.child(
                            div()
                                .text_color(colors.good)
                                .child(say("ready", lang.scan_ready(count))),
                        );
                    }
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
                    screen = screen
                        .child(say("report-scope", self.scope_label))
                        .child(self.findings(scan, colors, cx));
                } else if !self.outcome.is_empty() {
                    screen = screen.child(self.receipts(&self.outcome, false, colors, cx));
                }
                if self.has_storage && self.storage.read(cx).embedded {
                    screen = screen.child(self.storage.clone());
                }
                screen = screen.child(self.scan_actions(colors, cx));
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
