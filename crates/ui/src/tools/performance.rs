use super::*;
impl Tools {
    fn inspect(&mut self, id: &'static str, cx: &mut Context<Self>) {
        self.work(cx, move |s, l| {
            upkeep::inspect(id, &s.home, &s.places)
                .map(|view| match view {
                    upkeep::Inspection::Report(r) => Stage::Output(id, l.report_lines(&r)),
                    upkeep::Inspection::Review(p) => Stage::Task(p),
                })
                .map_err(|e| l.task_error(e))
        })
    }

    pub(super) fn performance(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut panel = stack();
        if let Stage::Output(id, lines) = &self.stage {
            panel = panel.child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(16.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(say("result-title", l.task_name(id))),
                    )
                    .child(
                        Applications::button(c, "back-task", l.back_tasks(), false)
                            .on_click(cx.listener(|v, _, _, cx| v.back(cx))),
                    ),
            );
            for (i, line) in lines.iter().enumerate().skip(self.page * PAGE).take(PAGE) {
                if !line.is_empty() {
                    panel = panel.child(card(c).child(say(("report", i), line.clone())))
                }
            }
            return panel.child(self.pages(lines.len(), c, cx));
        }
        if let Stage::Task(p) = &self.stage {
            panel = panel
                .child(say("review-task", l.review_task()))
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say("task", l.task_name(p.task()))),
                )
                .child(say("notice", l.task_note(p.task())))
                .child(card(c).child(say("command", p.detail())));
            if let Some(path) = p.backups() {
                panel = panel.child(say(
                    "backup",
                    format!("{} · {}", l.backup_path(), path.display()),
                ))
            }
            return panel.child(self.actions(c, l.apply_task(), cx));
        }
        let done = !self.summaries.is_empty();
        let launch = Applications::button(
            c,
            "diagnose",
            if done {
                l.perf_repeat()
            } else {
                l.perf_start()
            },
            true,
        )
        .on_click(cx.listener(|v, _, _, cx| {
            v.work(cx, |s, _| {
                Ok(Stage::Diagnostics(upkeep::diagnose(&s.home, &s.places)))
            })
        }));
        let header = stack()
            .gap_1()
            .flex_1()
            .child(
                div()
                    .text_size(px(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(say(
                        "routine-heading",
                        if done {
                            l.perf_summary()
                        } else {
                            l.diagnostics()
                        },
                    )),
            )
            .child(
                div()
                    .text_color(c.quiet)
                    .child(say("perf-intro", l.perf_intro())),
            );
        panel = panel.child(
            card(c)
                .p_4()
                .flex()
                .gap_4()
                .items_center()
                .child(
                    svg()
                        .path("icons/performance.svg")
                        .size(px(36.))
                        .text_color(c.accent),
                )
                .child(header)
                .child(launch),
        );
        let tasks = base::maintenance_tasks(base::host_os());
        let mut group = stack().gap_1();
        if done {
            for (i, (id, lines, failed)) in self.summaries.iter().enumerate() {
                let Some(summary) = lines.first() else {
                    continue;
                };
                let name = l.task_name(id);
                let line = row()
                    .py_3()
                    .px_2()
                    .border_b_1()
                    .border_color(c.line)
                    .child(
                        div()
                            .w(px(224.))
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("diag-name", i), name)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(if *failed { c.warn } else { c.quiet })
                            .child(say(("diag-status", i), summary.clone())),
                    );
                if lines.len() > 1 {
                    let id = *id;
                    group = group.child(
                        line.id(("diag-detail", i))
                            .role(Role::Button)
                            .aria_label(name)
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .rounded_md()
                            .hover(move |s| s.bg(c.card))
                            .focus_visible(move |s| s.bg(c.selected))
                            .child(div().text_size(px(20.)).text_color(c.accent).child("›"))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                if let Some((_, details, _)) = v.summaries.get(i) {
                                    v.stage = Stage::Output(id, details.clone());
                                    v.page = 0;
                                    cx.notify()
                                }
                            })),
                    );
                } else {
                    group = group.child(line)
                }
            }
        } else {
            for (index, task) in tasks.iter().filter(|t| upkeep::routine(t)).enumerate() {
                group = group.child(
                    row()
                        .px_2()
                        .py_3()
                        .border_b_1()
                        .border_color(c.line)
                        .child(div().size(px(7.)).rounded_full().bg(c.accent))
                        .child(say(("routine", index), l.task_name(task.id))),
                );
            }
        }
        panel = panel.child(group);
        let toggle = if self.advanced {
            l.perf_hide()
        } else {
            l.perf_more()
        };
        panel = panel.child(row().child(
            Applications::button(c, "advanced", toggle, false).on_click(cx.listener(
                |v, _, _, cx| {
                    v.advanced = !v.advanced;
                    cx.notify()
                },
            )),
        ));
        if self.advanced {
            panel = panel.child(
                div()
                    .text_color(c.quiet)
                    .child(say("optional", l.perf_optional())),
            );
            for (index, task) in tasks.iter().filter(|t| !upkeep::routine(t)).enumerate() {
                let id = task.id;
                let label = l.task_name(id);
                let detail = stack()
                    .gap_1()
                    .flex_1()
                    .child(
                        div()
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("task", index), label)),
                    )
                    .child(
                        div()
                            .text_color(c.quiet)
                            .text_size(px(12.))
                            .child(say(("task-note", index), l.task_note(id))),
                    );
                panel = panel.child(
                    card(c)
                        .id(("inspect", index))
                        .role(Role::Button)
                        .aria_label(label)
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .flex()
                        .gap_3()
                        .items_center()
                        .hover(move |s| s.border_color(c.accent))
                        .focus_visible(move |s| s.border_color(c.text))
                        .child(detail)
                        .child(div().text_size(px(20.)).text_color(c.accent).child("›"))
                        .on_click(cx.listener(move |v, _, _, cx| v.inspect(id, cx))),
                );
            }
        }
        panel
    }
}
