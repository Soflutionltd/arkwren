use super::*;
use std::time::{SystemTime, UNIX_EPOCH};

impl Tools {
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.work(cx, |s, l| {
            activity::timeline(&s.places)
                .map(|r| Stage::Log(r, None))
                .map_err(|_| l.no_receipts().into())
        })
    }
    pub(super) fn restore(&mut self, p: activity::Restore, cx: &mut Context<Self>) {
        self.work(cx, move |s, l| {
            let home = s
                .home
                .to_str()
                .ok_or_else(|| l.restore_failed().to_owned())?;
            let receipt = p.confirm(home).map_err(|e| {
                match e {
                    base::RestoreError::WouldOverwrite => l.no_overwrite(),
                    _ => l.restore_failed(),
                }
                .to_owned()
            })?;
            let log = activity::timeline(&s.places).map_err(|_| l.item_log_failed().to_owned())?;
            Ok(Stage::Log(
                log,
                Some(if receipt.reason.is_some() {
                    l.item_log_failed()
                } else {
                    l.item_back()
                }),
            ))
        })
    }
    pub(super) fn history(&self, c: Palette, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut panel = stack();
        if let Stage::Restore(p) = &self.stage {
            let item = p.item();
            panel = panel
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say("restore-title", l.restore_item())),
                )
                .child(say("restore-hint", l.item_hint()));
            if let Some(from) = item.destination.as_ref() {
                panel = panel
                    .child(say("from", l.stored_at()))
                    .child(card(c).child(say("source", from.clone())));
            }
            return panel
                .child(say("to", l.origin_path()))
                .child(card(c).child(say("original", item.path.clone())))
                .child(say("bytes", l.size(item.bytes)))
                .child(self.actions(c, l.restore_file(), cx));
        }
        panel = panel.child(
            row()
                .child(
                    div()
                        .flex_1()
                        .text_color(c.quiet)
                        .child(say("history-hint", l.past_intro())),
                )
                .child(
                    Applications::button(c, "refresh-history", l.refresh_list(), false)
                        .on_click(cx.listener(|v, _, _, cx| v.refresh(cx))),
                ),
        );
        let Stage::Log(events, msg) = &self.stage else {
            return panel;
        };
        if let Some(msg) = msg {
            panel = panel.child(div().text_color(c.accent).child(say("restored", *msg)))
        }
        if events.is_empty() {
            return panel.child(
                card(c)
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_3()
                    .py_6()
                    .child(
                        svg()
                            .path("icons/history.svg")
                            .size(px(40.))
                            .text_color(c.accent),
                    )
                    .child(say("no-actions", l.no_history())),
            );
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).ok();
        for (i, event) in events.iter().enumerate().skip(self.page * PAGE).take(PAGE) {
            let item = &event.record.entry;
            let mut summary = format!("{} · {}", l.event_label(item), l.size(item.bytes));
            if let Some(age) = now.and_then(|t| t.as_secs().checked_sub(event.record.at)) {
                summary.push_str(&format!(" · {}", l.ago(age)))
            }
            let mut info = stack()
                .gap_1()
                .flex_1()
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .child(say(("summary", i), summary)),
                )
                .child(
                    div()
                        .text_color(c.quiet)
                        .child(say(("event-path", i), item.path.clone())),
                );
            if let Some(reason) = &item.reason {
                info = info.child(
                    div()
                        .text_color(c.warn)
                        .child(say(("reason", i), l.receipt_reason(reason))),
                );
            }
            let mut line = card(c).flex().items_center().gap_3().child(info);
            if let Some(p) = event.restore.clone() {
                line = line.child(
                    Applications::button(c, ("review-restore", i), l.restore_file(), false)
                        .on_click(cx.listener(move |v, _, _, cx| {
                            v.stage = Stage::Restore(Box::new(p.clone()));
                            v.focus_cancel = true;
                            cx.notify()
                        })),
                );
            }
            panel = panel.child(line)
        }
        panel.child(self.pages(events.len(), c, cx))
    }
}
