//! One set of samples for both the dashboard and the menu.
use super::*;

#[cfg(target_os = "macos")]
pub(super) enum Release {
    Idle,
    Choose(Vec<base::ProcessInfo>),
    Review(base::ProcessInfo),
    Sent(bool),
}

pub(crate) fn action(
    c: Palette,
    id: &'static str,
    label: &'static str,
    primary: bool,
) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(label)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .flex()
        .items_center()
        .justify_center()
        .rounded_lg()
        .h(px(36.))
        .px_4()
        .bg(if primary { c.accent } else { c.selected })
        .text_color(if primary { c.on_accent } else { c.text })
        .text_size(px(13.))
        .font_weight(FontWeight::SEMIBOLD)
        .hover(|s| s.opacity(0.82))
        .child(say((id, 0usize), label))
}

pub(super) struct Snapshot {
    reading: Reading,
    ram: Vec<f32>,
    cpu: Vec<f32>,
    net: Vec<f32>,
    processes: std::collections::HashMap<(u32, u64), Vec<f32>>,
}
fn surface(c: Palette) -> gpui::Rgba {
    if c.window.r > 0.5 {
        gpui::rgb(0xffffff)
    } else {
        c.card
    }
}
pub(crate) fn illustration(name: &'static str) -> Div {
    use gpui::StyledImage;
    div()
        .relative()
        .flex_none()
        .w_full()
        .h(px(284.))
        .rounded_2xl()
        .overflow_hidden()
        .flex()
        .flex_col()
        .justify_center()
        .gap_3()
        .px_8()
        .text_color(gpui::rgb(0x102f3c))
        .child(
            gpui::img(name)
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .object_fit(gpui::ObjectFit::Fill),
        )
}
impl Home {
    pub(super) fn heading(&self, name: &'static str, c: Palette, r: &Reading, live: bool) -> Div {
        let l = self.look.lang;
        let mut header = div().flex().items_center().gap_4().child(
            div()
                .text_size(px(28.))
                .font_weight(FontWeight::BOLD)
                .child(say("heading", name)),
        );
        if live {
            header = header.child(div().text_color(c.accent).text_size(px(13.)).child(say(
                "live",
                format!(
                    "●  {}",
                    if self.frozen.is_some() {
                        l.on_hold()
                    } else {
                        l.live_badge()
                    }
                ),
            )));
        }
        header
            .child(div().flex_1())
            .child(div().text_size(px(13.)).text_color(c.quiet).child(say(
                "machine",
                format!(
                    "{}   /   {}",
                    r.status.cpu_brand,
                    l.ram_size(r.status.memory_total)
                ),
            )))
    }

    pub(super) fn hero(&self, l: Lang, _c: Palette, cx: &mut Context<Self>) -> Div {
        let c = crate::theme::palette(false);
        let (name, button) = if cfg!(target_os = "macos") {
            (l.mac_title(), l.check_mac())
        } else {
            (l.system_report(), l.analyse())
        };
        illustration("icons/valley.svg")
            .child(
                div()
                    .text_color(c.accent)
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .child(say("global", l.system_label())),
            )
            .child(
                div()
                    .text_size(px(36.))
                    .font_weight(FontWeight::BOLD)
                    .child(say("system-check", name)),
            )
            .child(
                div()
                    .w(relative(0.48))
                    .text_size(px(16.))
                    .text_color(c.quiet)
                    .child(say(
                        "scope",
                        if cfg!(target_os = "macos") {
                            l.inspect_system()
                        } else {
                            l.inspect_home()
                        },
                    )),
            )
            .child(
                div().flex().pt_2().child(
                    action(c, "global-scan", button, true)
                        .rounded_xl()
                        .h(px(48.))
                        .px_6()
                        .text_size(px(15.))
                        .gap_3()
                        .child(
                            gpui::svg()
                                .path("icons/security.svg")
                                .size(px(20.))
                                .text_color(c.on_accent),
                        )
                        .on_click(cx.listener(|v, _, _, cx| {
                            let cloud = std::mem::take(&mut v.cloud);
                            cx.emit(Quick(cloud));
                            cx.notify();
                        })),
                ),
            )
    }
    pub(super) fn cloud_options(&self, l: Lang, c: Palette, cx: &mut Context<Self>) -> Div {
        use gpui::Toggled;
        let mut row = div().flex().flex_wrap().gap_3().items_center().child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(say("cloud-label", l.providers())),
        );
        for (i, title, enabled) in [
            (0usize, l.icloud_drive(), self.cloud.icloud),
            (1, l.cloud_drives(), self.cloud.drives),
        ] {
            row = row.child(
                div()
                    .id(("cloud", i))
                    .role(Role::CheckBox)
                    .aria_label(title)
                    .aria_toggled(if enabled {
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
                    .text_size(px(13.))
                    .px_3()
                    .py_2()
                    .rounded_lg()
                    .bg(if enabled { c.selected } else { c.card })
                    .child(
                        div()
                            .size(px(16.))
                            .rounded_sm()
                            .border_1()
                            .border_color(if enabled { c.accent } else { c.quiet })
                            .when(enabled, |v| {
                                v.bg(c.accent).child(
                                    gpui::svg()
                                        .path("icons/checked.svg")
                                        .size(px(14.))
                                        .text_color(c.on_accent),
                                )
                            }),
                    )
                    .child(say(("cloud-title", i), title))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        if i == 0 {
                            v.cloud.icloud = !v.cloud.icloud;
                        } else {
                            v.cloud.drives = !v.cloud.drives;
                        }
                        cx.notify();
                    })),
            );
        }
        let enabled = self.cloud.icloud || self.cloud.drives;
        div().flex().flex_col().gap_2().child(row).child(
            div()
                .text_size(px(12.))
                .text_color(if enabled { c.warn } else { c.quiet })
                .child(say(
                    "cloud-note",
                    if enabled {
                        l.online_note()
                    } else {
                        l.disk_note()
                    },
                )),
        )
    }
    pub(super) fn activity_overview(
        &self,
        l: Lang,
        c: Palette,
        r: &Reading,
        cx: &mut Context<Self>,
    ) -> Div {
        let s = &r.status;
        let mut columns = div().flex().gap_8();
        for (i, (name, value, series, color, top)) in [
            (
                l.memory(),
                l.ram_size(s.memory_total.saturating_sub(s.memory_available)),
                &self.memory_history,
                c.accent,
                100.,
            ),
            (
                l.processor(),
                l.percent(s.cpu),
                &self.processor_history,
                gpui::rgb(0x8266f1),
                100.,
            ),
            (
                l.network(),
                r.network()
                    .map_or_else(|| l.no_network().into(), |(_, d, _)| l.rate(d)),
                &self.received_history,
                gpui::rgb(0x318bd9),
                self.received_history.iter().copied().fold(1., f32::max),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            columns = columns.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title(c, ("label", i), name))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(26.))
                            .child(say(("load", i), value)),
                    )
                    .child(crate::graphs::trace(series, top, color, 74., false)),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(19.))
                            .child(say("activity", l.live_metrics())),
                    )
                    .child(
                        action(c, "see-stats", l.stats_link(), false)
                            .bg(c.window)
                            .text_color(c.accent)
                            .gap_2()
                            .child("›")
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(ShowStats))),
                    ),
            )
            .child(columns)
    }
    pub(super) fn statistics(
        &self,
        l: Lang,
        c: Palette,
        current: &Reading,
        cx: &mut Context<Self>,
    ) -> Div {
        let r = self.frozen.as_ref().map_or(current, |f| &f.reading);
        let s = &r.status;
        let mut tabs = div()
            .flex()
            .items_center()
            .gap_5()
            .pt_2()
            .border_t_1()
            .border_color(c.line);
        for (i, label) in [l.memory(), l.processor(), l.network()]
            .into_iter()
            .enumerate()
        {
            let active = self.metric == i;
            tabs = tabs.child(
                div()
                    .id(("metric", i))
                    .role(Role::Button)
                    .aria_label(label)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .py_2()
                    .border_b_2()
                    .border_color(if active { c.accent } else { c.window })
                    .text_color(if active { c.accent } else { c.quiet })
                    .font_weight(FontWeight::MEDIUM)
                    .child(say(("tab", i), label))
                    .on_click(cx.listener(move |v, _, _, cx| {
                        v.metric = i;
                        if i < 2 {
                            v.by_memory = i == 0;
                        }
                        cx.notify()
                    })),
            );
        }
        tabs = tabs.child(div().flex_1()).child(
            action(
                c,
                "pause-graph",
                if self.frozen.is_some() {
                    l.continue_work()
                } else {
                    l.pause_work()
                },
                false,
            )
            .h(px(30.))
            .on_click(cx.listener(|v, _, _, cx| {
                if v.frozen.is_some() {
                    v.frozen = None
                } else if let Some(Ok(r)) = &v.reading {
                    v.frozen = Some(Snapshot {
                        reading: r.clone(),
                        ram: v.memory_history.clone(),
                        cpu: v.processor_history.clone(),
                        net: v.received_history.clone(),
                        processes: v.activity.clone(),
                    });
                }
                cx.notify()
            })),
        );
        let (heading, value, detail, series, color) = match self.metric {
            1 => (
                l.processor(),
                l.percent(s.cpu),
                s.load.map_or_else(String::new, |(a, b, d)| l.load(a, b, d)),
                self.frozen
                    .as_ref()
                    .map_or(&self.processor_history, |f| &f.cpu),
                gpui::rgb(0x8266f1),
            ),
            2 => (
                l.network(),
                r.network()
                    .map_or_else(|| l.no_network().into(), |(_, d, _)| l.rate(d)),
                r.network().map_or_else(String::new, |(name, _, u)| {
                    format!("{name} · {} {}", l.up(), l.rate(u))
                }),
                self.frozen
                    .as_ref()
                    .map_or(&self.received_history, |f| &f.net),
                gpui::rgb(0x318bd9),
            ),
            _ => (
                l.used_ram(),
                l.ram_size(s.memory_total.saturating_sub(s.memory_available)),
                l.of(&l.ram_size(s.memory_total)),
                self.frozen
                    .as_ref()
                    .map_or(&self.memory_history, |f| &f.ram),
                c.accent,
            ),
        };
        let top = if self.metric == 2 {
            series.iter().copied().fold(1., f32::max)
        } else {
            100.
        };
        let head = div().flex().gap_3().items_center().child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(title(c, "metric-title", heading))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .text_size(px(36.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(say("metric-value", value)),
                        )
                        .child(title(c, "metric-detail", detail)),
                ),
        );
        #[cfg(target_os = "macos")]
        let head = if self.metric != 0 || self.frozen.is_some() {
            head
        } else {
            head.child(
                action(c, "release", l.release_memory(), true).on_click(cx.listener(
                    |v, _, _, cx| {
                        let mut apps = v
                            .reading
                            .as_ref()
                            .and_then(|r| r.as_ref().ok())
                            .map(|r| {
                                r.processes
                                    .iter()
                                    .filter(|p| base::can_quit_app(p))
                                    .cloned()
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_default();
                        apps.sort_by_key(|p| std::cmp::Reverse(p.memory));
                        v.release = Release::Choose(apps);
                        cx.notify();
                    },
                )),
            )
        };
        let mut plot = div().relative().h(px(132.)).w_full();
        for i in 0..=2 {
            plot = plot.child(
                div()
                    .absolute()
                    .left_0()
                    .top(relative(i as f32 / 2.))
                    .h(px(1.))
                    .w_full()
                    .bg(c.line),
            );
        }
        plot = plot.child(crate::graphs::trace(series, top, color, 132., false));
        let labels = div()
            .flex()
            .justify_between()
            .child(small(
                c,
                "start",
                format!("−{} s", series.len().saturating_sub(1) / 2),
            ))
            .child(small(
                c,
                "end",
                if self.frozen.is_none() {
                    l.at_present()
                } else {
                    l.on_hold()
                },
            ));
        let chart = div()
            .rounded_2xl()
            .flex()
            .flex_col()
            .gap_3()
            .px_6()
            .py_4()
            .bg(surface(c))
            .border_1()
            .border_color(c.line)
            .child(head)
            .child(plot)
            .child(labels);
        let mut details = div().flex().gap_4().items_center();
        for (i, (key, val)) in [
            (l.memory_free(), l.ram_size(s.memory_available)),
            (
                l.memory(),
                l.percent(share(
                    s.memory_total.saturating_sub(s.memory_available),
                    s.memory_total,
                )),
            ),
            (
                l.disk(),
                r.disk().map_or_else(
                    || l.not_reported().into(),
                    |(free, total)| l.used_of(&l.size(total.saturating_sub(free)), &l.size(total)),
                ),
            ),
            (
                l.down(),
                r.network()
                    .map_or_else(|| l.no_network().into(), |(_, d, _)| l.rate(d)),
            ),
        ]
        .into_iter()
        .enumerate()
        {
            details = details.child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(title(c, ("fact", i), key))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(20.))
                            .text_color(if i == 0 { c.accent } else { c.text })
                            .child(say(("value", i), val)),
                    ),
            );
        }
        let body = div()
            .flex()
            .flex_col()
            .gap_4()
            .child(self.heading(l.statistics(), c, r, true))
            .child(tabs)
            .child(chart);
        #[cfg(target_os = "macos")]
        let body = if matches!(self.release, Release::Idle) {
            body
        } else {
            body.child(self.release_panel(l, c, cx))
        };
        body.child(details)
            .child(self.table(l, c, r, cx))
            .child(say("swap", l.swap(&l.ram_size(s.swap_used))))
            .child(Self::cores(l, c, r))
    }

    fn table(&self, l: Lang, c: Palette, r: &Reading, cx: &mut Context<Self>) -> Div {
        let mut sorted = r.processes.iter().collect::<Vec<_>>();
        if self.by_memory {
            sorted.sort_by_key(|p| std::cmp::Reverse(p.memory));
        }
        let sort = if self.by_memory {
            l.by_cpu()
        } else {
            l.by_memory()
        };
        let mut list = div()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(c.line)
            .pt_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(19.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(say(
                                "top",
                                if self.by_memory {
                                    l.active_apps()
                                } else {
                                    l.busiest()
                                },
                            )),
                    )
                    .child(
                        action(c, "sort", sort, false)
                            .bg(c.window)
                            .text_color(c.accent)
                            .on_click(cx.listener(|v, _, _, cx| {
                                v.by_memory = !v.by_memory;
                                cx.notify()
                            })),
                    ),
            );
        let cols = div()
            .flex()
            .gap_4()
            .items_center()
            .py_2()
            .child(div().flex_1().child(title(c, "name", l.process_name())))
            .child(
                div()
                    .w(px(170.))
                    .child(title(c, "history", l.activity_chart())),
            )
            .child(div().w(px(120.)).flex().justify_end().child(title(
                c,
                "processor",
                l.column_processor(),
            )))
            .child(
                div()
                    .w(px(112.))
                    .flex()
                    .justify_end()
                    .child(title(c, "ram", l.memory())),
            );
        list = list.child(cols);
        let traces = self
            .frozen
            .as_ref()
            .map_or(&self.activity, |f| &f.processes);
        for (i, p) in sorted.into_iter().take(30).enumerate() {
            let color = [c.accent, gpui::rgb(0x8266f1), gpui::rgb(0x318bd9)][i % 3];
            let series = traces
                .get(&(p.pid, p.start_time))
                .map_or(&[][..], Vec::as_slice);
            let initial = p
                .name
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .py_2()
                    .border_t_1()
                    .border_color(c.line)
                    .text_size(px(14.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .size(px(27.))
                                    .rounded_lg()
                                    .flex_none()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_color(gpui::rgb(0xffffff))
                                    .bg(color)
                                    .child(say(("initial", i), initial)),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .child(say(("app", i), p.name.clone())),
                            )
                            .child(small(c, ("pid", i), p.pid.to_string())),
                    )
                    .child(div().w(px(170.)).child(crate::graphs::trace(
                        series,
                        series.iter().copied().fold(1., f32::max),
                        color,
                        24.,
                        false,
                    )))
                    .child(
                        div()
                            .w(px(120.))
                            .flex()
                            .justify_end()
                            .text_color(tone_text(c, p.cpu))
                            .child(say(("cpu", i), l.percent(p.cpu))),
                    )
                    .child(
                        div()
                            .w(px(112.))
                            .flex()
                            .justify_end()
                            .child(say(("ram", i), l.ram_size(p.memory))),
                    ),
            );
        }
        list
    }
    #[cfg(target_os = "macos")]
    fn release_panel(&self, l: Lang, c: Palette, cx: &mut Context<Self>) -> Div {
        let mut body = panel(c).gap_2();
        match &self.release {
            Release::Idle => return body,
            Release::Choose(apps) => {
                body = body.child(title(
                    c,
                    "pick-app",
                    if apps.is_empty() {
                        l.no_app()
                    } else {
                        l.pick_app()
                    },
                ));
                for (i, p) in apps.iter().take(8).enumerate() {
                    let app = p.clone();
                    let label = format!("{} · PID {} · {}", p.name, p.pid, l.ram_size(p.memory));
                    body = body.child(
                        div()
                            .id(("app", i))
                            .focusable()
                            .tab_stop(true)
                            .role(Role::Button)
                            .aria_label(label.clone())
                            .cursor_pointer()
                            .px_3()
                            .py_2()
                            .rounded_md()
                            .hover(move |s| s.bg(c.selected))
                            .child(say(("app-name", i), label))
                            .on_click(cx.listener(move |v, _, _, cx| {
                                v.release = Release::Review(app.clone());
                                cx.notify()
                            })),
                    );
                }
            }
            Release::Review(p) => {
                let app = p.clone();
                body = body
                    .child(title(
                        c,
                        "chosen-app",
                        format!("{} · PID {} · {}", p.name, p.pid, l.ram_size(p.memory)),
                    ))
                    .child(say("save", l.quit_safe()))
                    .child(
                        action(c, "quit-app", l.quit_now(), true).on_click(cx.listener(
                            move |v, _, _, cx| {
                                v.release = Release::Sent(base::request_app_quit(&app).is_ok());
                                cx.notify()
                            },
                        )),
                    );
            }
            Release::Sent(ok) => {
                body = body.child(say(
                    "result",
                    if *ok { l.sent_quit() } else { l.refused_quit() },
                ))
            }
        }
        body.child(
            action(
                c,
                "cancel-release",
                if matches!(self.release, Release::Sent(_)) {
                    l.close_alert()
                } else {
                    l.cancel_action()
                },
                false,
            )
            .on_click(cx.listener(|v, _, _, cx| {
                v.release = Release::Idle;
                cx.notify()
            })),
        )
    }
}

#[cfg(target_os = "macos")]
impl Home {
    pub(crate) fn overview(&self) -> Div {
        let c = crate::theme::palette(false);
        let l = self.look.lang;
        let mut body = div().flex().flex_col().gap_3();
        let Some(Ok(r)) = &self.reading else {
            return body.child(say(
                "waiting",
                if self.reading.is_none() {
                    l.measuring()
                } else {
                    l.unknown_state()
                },
            ));
        };
        let s = &r.status;
        let available: Vec<_> = self.memory_history.iter().map(|v| 100. - v).collect();
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .py_2()
                .border_t_1()
                .border_b_1()
                .border_color(c.line)
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(title(c, "ram-title", l.memory_free()))
                        .child(
                            div()
                                .text_size(px(32.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(say("ram-value", l.ram_size(s.memory_available))),
                        )
                        .child(title(c, "swap", l.swap(&l.ram_size(s.swap_used)))),
                )
                .child(
                    div()
                        .w(px(144.))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(chart(c, &available, 100., gpui::rgb(0x687381)))
                        .child(title(c, "ram-total", l.of(&l.ram_size(s.memory_total)))),
                ),
        );
        body = body.child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .text_size(px(13.))
                .child(div().flex_1().child(say("cpu", l.processor())))
                .child(div().w(px(100.)).child(crate::graphs::trace(
                    &self.processor_history,
                    100.,
                    gpui::rgb(0x687381),
                    24.,
                    false,
                )))
                .child(say("cpu-stat", l.percent(s.cpu))),
        );
        let line = |i: usize, name: String, value: String| {
            div()
                .flex()
                .items_center()
                .gap_2()
                .text_size(px(13.))
                .child(
                    div()
                        .min_w_0()
                        .flex_1()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis()
                        .child(say(("name", i), name)),
                )
                .child(div().text_color(c.quiet).child(say(("value", i), value)))
        };
        if let Some((free, total)) = r.disk() {
            let used = total.saturating_sub(free);
            body = body.child(line(
                0,
                format!("{} · {}", l.disk(), l.percent(share(used, total))),
                format!("{} / {}", l.size(used), l.size(total)),
            ));
        }
        if let Some((name, down, up)) = r.network() {
            body = body.child(line(
                2,
                format!("{} · {name}", l.network()),
                format!("↓ {}   ↑ {}", l.rate(down), l.rate(up)),
            ));
        }
        if let Some(b) = s.batteries.first() {
            let state = match b.state {
                "charging" => l.charging(),
                "discharging" => l.unplugged(),
                _ => l.battery(),
            };
            body = body.child(line(
                3,
                format!("{} · {}", state, l.percent(b.charge)),
                l.battery_detail(b.health, b.cycles),
            ));
        }
        if let Some(t) = r.hottest() {
            body = body.child(line(
                6,
                format!("{} · {}", l.temperature(), t.label),
                l.celsius(t.celsius),
            ))
        }
        body = body.child(div().border_t_1().border_color(c.line).pt_2().child(title(
            c,
            "process-title",
            l.busiest(),
        )));
        let mut apps = r.processes.iter().collect::<Vec<_>>();
        apps.sort_by_key(|p| std::cmp::Reverse(p.memory));
        for (i, p) in apps.into_iter().take(2).enumerate() {
            body = body.child(line(
                4 + i,
                p.name.clone(),
                format!("{} · {}", l.percent(p.cpu), l.ram_size(p.memory)),
            ));
        }
        body
    }
}
