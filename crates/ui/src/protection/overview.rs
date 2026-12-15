//! Inline, read-only details of the checks run from the home screen.
use super::*;
use crate::text::Lang;
use base::applications::{Error as AppError, Inventory};
use service::upkeep::Diagnostic;

pub(super) struct Report {
    apps: Result<Inventory, AppError>,
    binaries: usize,
    diagnostics: Vec<(String, String)>,
    failed: usize,
    detail: Option<usize>,
    page: usize,
}

impl Report {
    pub(super) fn new(
        apps: Result<Inventory, AppError>,
        binaries: usize,
        results: Vec<Diagnostic>,
        l: Lang,
    ) -> Self {
        let failed = results.iter().filter(|d| d.result.is_err()).count();
        let diagnostics = results
            .into_iter()
            .map(|d| {
                let text = match d.result {
                    Ok(r) => l.report_lines(&r).join("\n"),
                    Err(e) => l.task_error(e),
                };
                (l.task_name(d.id).to_owned(), text)
            })
            .collect();
        Self {
            apps,
            binaries,
            diagnostics,
            failed,
            detail: None,
            page: 0,
        }
    }

    pub(super) fn panel(&self, c: Palette, l: Lang, cx: &mut Context<Security>) -> Div {
        let mut row = div().flex().gap_3();
        let (count, summary) = match &self.apps {
            Ok(apps) => (
                apps.apps.len().to_string(),
                format!("{} · {}", l.programs_in_scope(), self.binaries),
            ),
            Err(e) => ("…".to_owned(), l.app_error(*e).to_owned()),
        };
        for (i, (icon, title, n, hint)) in [
            ("icons/apps.svg", l.sections()[2], count, summary),
            (
                "icons/performance.svg",
                l.sections()[4],
                self.diagnostics.len().to_string(),
                format!("{} · {}", l.unavailable_tests(), self.failed),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            let open = self.detail == Some(i);
            let mut card = div()
                .flex()
                .flex_1()
                .gap_3()
                .items_center()
                .p_3()
                .rounded_lg()
                .bg(if open { c.selected } else { c.card })
                .child(svg().path(icon).size(px(24.)).text_color(c.accent))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_1()
                        .gap_1()
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(say(("overview-title", i), format!("{title} · {n}"))),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(c.quiet)
                                .child(say(("overview-hint", i), hint)),
                        ),
                );
            if (i == 0 && self.apps.is_ok()) || (i == 1 && !self.diagnostics.is_empty()) {
                card = card.child(
                    Security::button(
                        c,
                        if i == 0 { "app-detail" } else { "check-detail" },
                        if open {
                            l.hide_report()
                        } else {
                            l.report_details()
                        },
                        false,
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if let Some(report) = &mut v.overall {
                            report.detail = (!open).then_some(i);
                            report.page = 0;
                            cx.notify();
                        }
                    })),
                );
            }
            row = row.child(card);
        }
        let mut panel = div().flex().flex_col().gap_2().child(row);
        let Some(kind) = self.detail else {
            return panel;
        };
        let count = if kind == 0 {
            let Ok(list) = &self.apps else {
                return panel;
            };
            if !list.complete {
                panel = panel.child(say("incomplete", l.app_partial()));
            }
            if list.apps.is_empty() {
                panel = panel.child(say("no-apps", l.app_empty()));
            }
            list.apps.len()
        } else {
            self.diagnostics.len()
        };
        for i in self.page * PAGE_SIZE..count.min((self.page + 1) * PAGE_SIZE) {
            let (name, text) = if kind == 0 {
                let Ok(list) = &self.apps else {
                    break;
                };
                let app = list.apps[i].info();
                let name = match &app.version {
                    Some(version) => format!("{} · {version}", app.name),
                    None => app.name.clone(),
                };
                (name, app.path.display().to_string())
            } else {
                self.diagnostics[i].clone()
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .py_2()
                    .border_b_1()
                    .border_color(c.line)
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("overview-item", i), name)),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.quiet)
                            .child(say(("overview-path", i), text)),
                    ),
            );
        }
        let pages = count.div_ceil(PAGE_SIZE);
        if pages > 1 {
            let mut nav = div()
                .flex()
                .gap_2()
                .items_center()
                .child(say("overall-page", format!("{} / {pages}", self.page + 1)));
            for (id, label, page) in [
                ("overview-prev", l.previous_page(), self.page.checked_sub(1)),
                ("overview-next", l.next_page(), Some(self.page + 1)),
            ] {
                if let Some(page) = page.filter(|p| *p < pages) {
                    nav = nav.child(Security::button(c, id, label, false).on_click(cx.listener(
                        move |v, _, _, cx| {
                            if let Some(report) = &mut v.overall {
                                report.page = page;
                                cx.notify();
                            }
                        },
                    )));
                }
            }
            panel = panel.child(nav);
        }
        panel
    }
}
