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
        panel = panel.child(
            div()
                .text_color(c.quiet)
                .child(say("perf-intro", l.perf_intro())),
        );
        for (i, (kind, section)) in [
            (base::TaskKind::Report, l.diagnostics()),
            (base::TaskKind::Change, l.maintenance()),
        ]
        .into_iter()
        .enumerate()
        {
            let mut group = card(c).flex().flex_col().gap_2().child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.accent)
                    .child(say(("tasks", i), section)),
            );
            for (index, task) in base::maintenance_tasks(base::host_os())
                .iter()
                .enumerate()
                .filter(|(_, t)| t.kind == kind)
            {
                let id = task.id;
                let mut detail = stack()
                    .gap_1()
                    .flex_1()
                    .child(say(("task", index), l.task_name(id)));
                if kind == base::TaskKind::Change {
                    detail = detail.child(
                        div()
                            .text_color(c.quiet)
                            .text_size(px(12.))
                            .child(say(("task-note", index), l.task_note(id))),
                    );
                }
                group = group.child(
                    row()
                        .pt_2()
                        .border_t_1()
                        .border_color(c.line)
                        .child(detail)
                        .child(
                            Applications::button(
                                c,
                                ("inspect", index),
                                if kind == base::TaskKind::Report {
                                    l.check_now()
                                } else {
                                    l.preview()
                                },
                                false,
                            )
                            .on_click(cx.listener(move |v, _, _, cx| v.inspect(id, cx))),
                        ),
                );
            }
            panel = panel.child(group)
        }
        panel
    }
}
