use super::*;
use gpui::{PathPromptOptions, Toggled};

impl Tools {
    pub fn mode(&self) -> Search {
        self.mode
    }
    pub fn switch_mode(&mut self, mode: Search, cx: &mut Context<Self>) {
        if self.can_search() && self.mode != mode {
            self.mode = mode;
            self.back(cx);
        }
    }

    pub fn can_search(&self) -> bool {
        !self.busy() && !self.confirming() && self.selected.is_empty()
    }
    pub fn search(&mut self, mode: Search, query: String, cx: &mut Context<Self>) {
        if !self.can_search() {
            return;
        }
        self.back(cx);
        self.mode = mode;
        self.query = query;
        self.choose(cx);
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        if self.busy() || self.confirming() {
            return;
        }
        let Some(filter) = base::FileFilter::parse(&self.query, std::time::SystemTime::now())
        else {
            self.stage = Stage::Error(self.look.lang.filter_error().into());
            cx.notify();
            return;
        };
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.look.lang.analyse().into()),
        });
        let previous = std::mem::replace(&mut self.stage, Stage::Busy);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let picked = paths.await;
            let _ = this.update(cx, |v, cx| {
                v.stage = previous;
                match picked {
                    Ok(Ok(Some(mut p))) if p.len() == 1 => {
                        if let Some(root) = p.pop() {
                            let mode = v.mode;
                            let stop = Arc::new(AtomicBool::new(false));
                            v.stop = Some(stop.clone());
                            v.folder = Some(root.clone());
                            v.work(cx, move |s, l| {
                                base::files::search_filtered(
                                    &root, mode, &s.env, &s.places, &stop, &filter,
                                )
                                .map(|r| Stage::Matches(Box::new(r)))
                                .map_err(|e| l.file_error(e).into())
                            });
                        }
                    }
                    Ok(Ok(_)) => {}
                    _ => v.stage = Stage::Error(v.look.lang.invalid_picker().into()),
                }
                cx.notify()
            });
        })
        .detach()
    }

    fn preview(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.stage, Stage::Matches(_)) || self.selected.is_empty() {
            return;
        }
        let selection: Vec<_> = self.selected.iter().cloned().collect();
        if let Stage::Matches(r) = &self.stage
            && let Err(error) = r.validate(&selection)
        {
            self.selection_error = Some(error);
            cx.notify();
            return;
        }
        if let Stage::Matches(results) = std::mem::replace(&mut self.stage, Stage::Start) {
            self.work(cx, move |_, l| {
                results
                    .preview(selection)
                    .map(|p| Stage::Move(Box::new(p)))
                    .map_err(|e| l.file_error(e).into())
            })
        }
    }

    pub(super) fn files(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut panel = stack();
        if let Stage::Move(preview) = &self.stage {
            panel = panel
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say("confirm-title", l.files_confirm())),
                )
                .child(say(
                    "trash-target",
                    if preview.system_trash() {
                        l.system_bin()
                    } else {
                        l.local_bin()
                    },
                ));
            for (i, e) in preview.entries().iter().enumerate() {
                panel = panel.child(card(c).child(say(
                    ("selected-path", i),
                    format!("{} · {}", e.path, l.size(e.bytes)),
                )));
            }
            return panel.child(self.actions(c, l.to_trash(), cx));
        }
        if let Stage::Moved(report) = &self.stage {
            panel = panel.child(
                row()
                    .child(div().flex_1().child(say("results", l.app_results())))
                    .child(
                        Applications::button(c, "back-files", l.go_back(), false)
                            .on_click(cx.listener(|v, _, _, cx| v.back(cx))),
                    ),
            );
            if report.stopped || report.interrupted {
                panel = panel.child(say("partial", l.journal_failed()));
            }
            for (i, e) in report
                .entries
                .iter()
                .enumerate()
                .skip(self.page * PAGE)
                .take(PAGE)
            {
                panel = panel.child(card(c).child(say(
                    ("result", i),
                    format!("{} · {}", l.event_label(e), e.path),
                )));
            }
            return panel.child(self.pages(report.entries.len(), c, cx));
        }
        let mut modes = row();
        for (id, mode, label) in [
            ("largest", Search::Largest, l.largest()),
            ("duplicates", Search::Duplicates, l.copies()),
        ] {
            modes = modes.child(
                Applications::button(c, id, label, self.mode == mode).on_click(cx.listener(
                    move |v, _, _, cx| {
                        v.switch_mode(mode, cx);
                    },
                )),
            );
        }
        panel = panel
            .child(
                modes.child(div().flex_1()).child(
                    Applications::button(c, "choose-folder", l.folder(), false)
                        .on_click(cx.listener(|v, _, _, cx| v.choose(cx))),
                ),
            )
            .child(div().text_color(c.quiet).child(say(
                "mode-hint",
                if self.mode == Search::Largest {
                    l.largest_hint()
                } else {
                    l.copies_hint()
                },
            )));
        if !self.query.is_empty() {
            panel = panel.child(
                row()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(say("file-query", self.query.clone())),
                    )
                    .when(self.can_search(), |bar| {
                        bar.child(
                            Applications::button(c, "reset-file-filter", l.clear_filter(), false)
                                .on_click(cx.listener(|v, _, _, cx| {
                                    v.query.clear();
                                    v.back(cx)
                                })),
                        )
                    }),
            );
            if self.mode == Search::Duplicates {
                panel = panel.child(say("all-copies", l.group_note()));
            }
        }
        let Stage::Matches(r) = &self.stage else {
            return panel.child(
                card(c)
                    .py_6()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .child(
                        svg()
                            .path("icons/files.svg")
                            .size(px(44.))
                            .text_color(c.accent),
                    )
                    .child(say("files-empty", l.analyse_hint())),
            );
        };
        if let Some(path) = &self.folder {
            panel = panel.child(say("root", path.display().to_string()));
        }
        let mut actions = row().child(div().text_color(c.quiet).child(say(
            "totals",
            format!(
                "{} · {}     {} · {}",
                l.scanned(),
                r.examined,
                l.ignored_files(),
                r.skipped
            ),
        )));
        if !self.selected.is_empty() {
            let bytes = r
                .items()
                .iter()
                .filter(|x| self.selected.contains(&x.id))
                .map(|x| x.bytes)
                .sum();
            actions = actions
                .child(div().flex_1())
                .child(say("chosen", l.chosen(&l.size(bytes), self.selected.len())))
                .child(
                    Applications::button(c, "preview-selection", l.preview(), true)
                        .on_click(cx.listener(|v, _, _, cx| v.preview(cx))),
                );
        }
        panel = panel.child(actions);
        if let Some(e) = &self.selection_error {
            panel = panel.child(
                div()
                    .text_color(c.warn)
                    .child(say("selection-error", l.file_error(*e))),
            );
        }
        if r.items().is_empty() {
            return panel.child(card(c).child(say("no-files", l.app_no_files())));
        }
        let mut last = 0;
        for (i, (item, group)) in r.rows().enumerate().skip(self.page * PAGE).take(PAGE) {
            if group != last {
                last = group;
                panel = panel.child(
                    div()
                        .text_color(c.accent)
                        .font_weight(FontWeight::MEDIUM)
                        .child(say(("group", i), format!("{} · {group}", l.same_group()))),
                );
            }
            let Some(path) = item.path.as_ref() else {
                continue;
            };
            let id = item.id.clone();
            let keep = id.clone();
            let checked = self.selected.contains(&id);
            let mut mark = div()
                .flex_none()
                .size(px(18.))
                .border_1()
                .border_color(if checked { c.accent } else { c.quiet })
                .rounded_sm();
            if checked {
                mark = mark.bg(c.accent).child(
                    svg()
                        .path("icons/checked.svg")
                        .size(px(16.))
                        .text_color(c.on_accent),
                )
            }
            let candidate = row().child(
                card(c)
                    .flex_1()
                    .min_w_0()
                    .id(("candidate", i))
                    .role(Role::CheckBox)
                    .aria_label(format!("{path} · {}", l.size(item.bytes)))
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
                    .border_color(if checked { c.accent } else { c.line })
                    .hover(move |s| s.border_color(c.accent))
                    .focus_visible(move |s| s.border_color(c.text))
                    .child(mark)
                    .child(
                        div()
                            .min_w_0()
                            .flex_1()
                            .child(say(("path", i), path.clone())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .child(say(("size", i), l.size(item.bytes))),
                    )
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.selection_error = None;
                        if !v.selected.remove(&id) {
                            v.selected.insert(id.clone());
                        }
                        cx.notify()
                    })),
            );
            panel = panel.child(candidate.when(group != 0, |row| {
                row.child(
                    Applications::button(c, ("keep-copy", i), l.keep_one(), false)
                        .aria_label(format!("{} · {path}", l.keep_one()))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            if let Stage::Matches(results) = &view.stage {
                                results.keep_copy(&keep, &mut view.selected);
                                view.selection_error = None;
                                cx.notify();
                            }
                        })),
                )
            }));
        }
        panel.child(self.pages(r.items().len(), c, cx))
    }
}
