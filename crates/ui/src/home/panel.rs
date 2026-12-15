//! Live readings for the status item, independent of the dashboard pause.
use super::*;

fn row(
    id: &'static str,
    icon: &'static str,
    name: &'static str,
    value: String,
    detail: String,
    history: Option<&[f32]>,
) -> Div {
    let c = crate::theme::palette(false);
    let mut line = div()
        .flex()
        .items_center()
        .gap_2()
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(
            div()
                .min_w_0()
                .flex_1()
                .whitespace_nowrap()
                .overflow_hidden()
                .text_ellipsis()
                .child(say((id, 0usize), name)),
        );
    if let Some(history) = history {
        line = line.child(
            div()
                .w(px(76.))
                .child(crate::graphs::trace(history, 100., c.accent, 22., false)),
        );
    }
    line = line.child(div().text_size(px(16.)).child(say((id, 1usize), value)));
    div()
        .h(px(63.))
        .flex_none()
        .flex()
        .items_center()
        .gap_3()
        .border_t_1()
        .border_color(c.line)
        .child(
            div()
                .size(px(35.))
                .rounded_lg()
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .bg(c.selected)
                .child(gpui::svg().path(icon).size(px(22.)).text_color(c.accent)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap_1()
                .child(line)
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.quiet)
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(say((id, 2usize), detail)),
                ),
        )
}

impl Home {
    pub(crate) fn overview(&self) -> Div {
        let c = crate::theme::palette(false);
        let l = self.look.lang;
        let mut body = div().flex().flex_col().w_full();
        let r = match &self.reading {
            None => return body.child(say("waiting", l.measuring())),
            Some(Err(_)) => return body.child(say("unavailable", l.unknown_state())),
            Some(Ok(r)) => r,
        };
        let s = &r.status;
        let used = s.memory_total.saturating_sub(s.memory_available);
        body = body
            .child(row(
                "cpu",
                "icons/cpu.svg",
                l.panel_cpu(),
                l.percent(s.cpu),
                s.cpu_brand.clone(),
                Some(&self.processor_history),
            ))
            .child(row(
                "ram",
                "icons/ram.svg",
                l.memory(),
                l.percent(share(used, s.memory_total)),
                format!(
                    "{} / {}   ·   {}",
                    l.ram_size(used),
                    l.ram_size(s.memory_total),
                    l.swap(&l.ram_size(s.swap_used))
                ),
                Some(&self.memory_history),
            ));
        if let Some((free, total)) = r.disk() {
            let used = total.saturating_sub(free);
            body = body.child(row(
                "storage",
                "icons/drive.svg",
                l.panel_disk(),
                l.percent(share(used, total)),
                format!(
                    "{} / {}   ·   {}",
                    l.size(used),
                    l.size(total),
                    l.free(&l.size(free))
                ),
                None,
            ));
        }
        if let Some(b) = s.batteries.first() {
            let detail = l.battery_detail(b.health, b.cycles);
            let detail = match b.state {
                "charging" => format!("{}   ·   {detail}", l.charging()),
                "discharging" => format!("{}   ·   {detail}", l.unplugged()),
                _ => detail,
            };
            body = body.child(row(
                "power",
                "icons/battery.svg",
                l.battery(),
                l.percent(b.charge),
                detail,
                None,
            ));
        }
        let (interface, rates) = match r.network() {
            Some((name, down, up)) => (
                name.to_owned(),
                format!("↓  {}      ↑  {}", l.rate(down), l.rate(up)),
            ),
            None => (String::new(), l.no_network().into()),
        };
        body = body.child(row(
            "network",
            "icons/network.svg",
            l.network(),
            interface,
            rates,
            None,
        ));
        if let Some(t) = r.hottest() {
            body = body.child(
                div()
                    .h(px(29.))
                    .flex_none()
                    .flex()
                    .gap_2()
                    .items_center()
                    .text_size(px(12.))
                    .text_color(c.quiet)
                    .child(gpui::svg().path("icons/thermal.svg").size(px(17.)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .whitespace_nowrap()
                            .overflow_hidden()
                            .text_ellipsis()
                            .child(say("sensor", format!("{} · {}", l.temperature(), t.label))),
                    )
                    .child(say("degrees", l.celsius(t.celsius))),
            );
        }
        if !r.processes.is_empty() {
            body = body.child(
                div()
                    .border_t_1()
                    .border_color(c.line)
                    .pt_2()
                    .pb_1()
                    .child(title(c, "process-title", l.panel_processes())),
            );
            let mut apps = r.processes.iter().collect::<Vec<_>>();
            apps.sort_by_key(|p| std::cmp::Reverse(p.memory));
            for (i, p) in apps.into_iter().take(2).enumerate() {
                body = body.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .h(px(23.))
                        .text_size(px(12.))
                        .child(
                            div()
                                .min_w_0()
                                .flex_1()
                                .whitespace_nowrap()
                                .overflow_hidden()
                                .text_ellipsis()
                                .child(say(("process", i), p.name.clone())),
                        )
                        .child(say(
                            ("use", i),
                            format!("{}   ·   {}", l.percent(p.cpu), l.ram_size(p.memory)),
                        )),
                );
            }
        }
        body
    }
}
