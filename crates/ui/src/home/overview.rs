//! Native overview. The timed repaint is limited to the visible, active window.
use super::*;
use crate::shell::Screen;
use gpui::{ObjectFit, PathPromptOptions, StyledImage, img, rgb, rgba, svg};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Default)]
pub(super) struct Space {
    path: Vec<base::FolderTotal>,
    snapshot: Option<Arc<base::DiskUsage>>,
    entries: Vec<(String, u64, Option<base::FolderTotal>)>,
    partial: bool,
    failed: bool,
    picking: bool,
    stop: Option<Arc<AtomicBool>>,
}

impl Drop for Space {
    fn drop(&mut self) {
        if let Some(flag) = &self.stop {
            flag.store(true, Ordering::Release);
        }
    }
}

fn art(asset: &'static str, left: f32, top: f32, width: f32, height: f32) -> gpui::Img {
    img(asset)
        .absolute()
        .left(relative(left))
        .top(relative(top))
        .w(relative(width))
        .h(relative(height))
        .object_fit(ObjectFit::Fill)
}

impl Home {
    pub(super) fn animate(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.details || cx.reduce_motion() || !window.is_visible() || !window.is_window_active()
        {
            self.phase = 0.;
            return;
        }
        self.phase = self.started.elapsed().as_secs_f32();
        if self.frame_pending {
            return;
        }
        self.frame_pending = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(40))
                .await;
            let _ = this.update(cx, |home, cx| {
                home.frame_pending = false;
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn pick_map(&mut self, cx: &mut Context<Self>) {
        if self.space.stop.is_some() || self.space.picking {
            return;
        }
        self.space.picking = true;
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(self.look.lang.open_folder_map().into()),
        });
        cx.spawn(async move |this, cx| {
            let picked = picker.await;
            let _ = this.update(cx, |home, cx| {
                home.space.picking = false;
                match picked {
                    Ok(Ok(Some(mut paths))) if paths.len() == 1 => {
                        if let Some(root) = paths.pop() {
                            home.map_folder(Some(root), Vec::new(), cx);
                        }
                    }
                    Ok(Ok(_)) => {}
                    _ => home.space.failed = true,
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn map_folder(
        &mut self,
        root: Option<std::path::PathBuf>,
        mut trail: Vec<base::FolderTotal>,
        cx: &mut Context<Self>,
    ) {
        if self.space.stop.is_some() {
            return;
        }
        if root.is_none() && trail.is_empty() {
            self.space = Space::default();
            cx.notify();
            return;
        };
        let snapshot = self.space.snapshot.clone();
        let flag = Arc::new(AtomicBool::new(false));
        self.space.stop = Some(flag.clone());
        self.space.failed = false;
        let label = self.look.lang.loose_space();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let worker_flag = flag.clone();
            let measured = cx
                .background_executor()
                .spawn(async move {
                    let usage = if let Some(root) = root {
                        let usage = Arc::new(base::measure(&root, &worker_flag, |_| {}).ok()?);
                        trail.push(usage.root_folder()?);
                        usage
                    } else {
                        snapshot?
                    };
                    let selected = trail.last()?;
                    let mut entries: Vec<_> = usage
                        .children(selected.id)
                        .into_iter()
                        .map(|dir| {
                            (
                                dir.path
                                    .file_name()
                                    .unwrap_or_default()
                                    .to_string_lossy()
                                    .into_owned(),
                                dir.allocated,
                                Some(dir),
                            )
                        })
                        .collect();
                    if selected.loose_files > 0 || (entries.is_empty() && selected.files > 0) {
                        entries.push((label.to_owned(), selected.loose_files, None));
                    }
                    entries.sort_by_key(|row| std::cmp::Reverse(row.1));
                    Some((
                        entries,
                        usage.unreadable > 0 || !usage.other_devices.is_empty(),
                        usage,
                        trail,
                    ))
                })
                .await;
            let _ = this.update(cx, |home, cx| {
                home.space.stop = None;
                if !flag.load(Ordering::Acquire) {
                    match measured {
                        Some((entries, partial, snapshot, trail)) => {
                            home.space.snapshot = Some(snapshot);
                            home.space.path = trail;
                            home.space.entries = entries;
                            home.space.partial = partial;
                            home.map_page = 0;
                        }
                        None => home.space.failed = true,
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn map(&self, c: Palette, r: &Reading, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let mut header = div().flex().items_center().justify_between().gap_1().child(
            div()
                .min_w_0()
                .flex_1()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .font_weight(FontWeight::BOLD)
                .text_size(px(17.))
                .child(say("map-title", l.space_map())),
        );
        if self.space.stop.is_some() {
            header = header.child(
                statistics::action(c, "stop-map", l.map_cancel(), false).on_click(cx.listener(
                    |h, _, _, _| {
                        if let Some(stop) = &h.space.stop {
                            stop.store(true, Ordering::Release);
                        }
                    },
                )),
            );
        } else {
            if !self.space.path.is_empty() {
                header = header.child(
                    statistics::action(c, "map-back", l.go_back(), false)
                        .px_2()
                        .on_click(cx.listener(|h, _, _, cx| {
                            let mut trail = h.space.path.clone();
                            trail.pop();
                            h.map_page = 0;
                            h.map_folder(None, trail, cx);
                        })),
                );
            }
            header = header.child(
                statistics::action(c, "map-pick", l.open_folder_map(), false)
                    .px_2()
                    .on_click(cx.listener(|h, _, _, cx| h.pick_map(cx))),
            );
        }
        let mut area = div()
            .flex_1()
            .w_full()
            .max_w(px(358.))
            .relative()
            .min_w_0()
            .overflow_hidden();
        let mut fallback = r
            .disk()
            .map(|(free, total)| {
                vec![
                    (l.used_space().to_owned(), total.saturating_sub(free), None),
                    (l.free_space().to_owned(), free, None),
                ]
            })
            .unwrap_or_default();
        fallback.sort_by_key(|row| std::cmp::Reverse(row.1));
        let entries = if self.space.path.is_empty() {
            &fallback
        } else {
            &self.space.entries
        };
        let max = entries.first().map_or(1, |item| item.1.max(1));
        let positions = [
            (0.35, 0.31, 0.44),
            (0.80, 0.38, 0.33),
            (0.17, 0.76, 0.29),
            (0.53, 0.77, 0.28),
            (0.84, 0.80, 0.26),
        ];
        let mut page = div().flex().items_center().gap_2();
        if self.map_page > 0 {
            page = page.child(
                statistics::action(c, "map-prev", l.previous_page(), false).on_click(cx.listener(
                    |h, _, _, cx| {
                        h.map_page = h.map_page.saturating_sub(1);
                        cx.notify();
                    },
                )),
            );
        }
        if entries.len() > (self.map_page + 1) * positions.len() {
            page = page.child(
                statistics::action(c, "map-next", l.next_page(), false).on_click(cx.listener(
                    |h, _, _, cx| {
                        h.map_page += 1;
                        cx.notify();
                    },
                )),
            );
        }
        for (i, (name, bytes, path)) in entries
            .iter()
            .skip(self.map_page * positions.len())
            .take(positions.len())
            .enumerate()
        {
            let (x, y, limit) = match entries.len() {
                1 => (0.50, 0.48, 0.52),
                2 if i == 0 => (0.31, 0.41, 0.52),
                2 => (0.75, 0.60, 0.40),
                _ => positions[i],
            };
            let diameter = (0.24 + 0.20 * (*bytes as f32 / max as f32).sqrt()).min(limit);
            let bob = 0.012 * (self.phase * 0.79 + 3.1 * i as f32).sin();
            let tint = rgb([0x795bdb, 0x358be1, 0xc459c1, 0xf06e63, 0x6265ac][i]);
            let folder = path.clone();
            let light = crate::theme::palette(false);
            let mut bubble = div()
                .id(("space", i))
                .absolute()
                .left(relative(x - diameter / 2.))
                .top(relative(y - diameter / 2. + bob))
                .w(relative(diameter))
                .aspect_ratio(1.)
                .rounded_full()
                .bg(light.card)
                .shadow_md()
                .flex()
                .flex_col()
                .justify_center()
                .items_center()
                .text_color(light.text)
                .child(art("icons/pearl.svg", 0., 0., 1., 1.))
                .child(
                    div()
                        .size(px(if i == 0 { 36. } else { 23. }))
                        .rounded_full()
                        .bg(tint)
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            svg()
                                .path(if path.is_some() {
                                    "icons/files.svg"
                                } else {
                                    "icons/drive.svg"
                                })
                                .size(px(15.))
                                .text_color(rgb(0xffffff)),
                        ),
                )
                .child(
                    div()
                        .w(relative(0.86))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_center()
                        .text_size(px(12.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(say(("space-name", i), name.clone())),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(light.quiet)
                        .child(say(("space-size", i), l.size(*bytes))),
                );
            if folder.is_some() || self.space.path.is_empty() {
                bubble = bubble
                    .role(Role::Button)
                    .aria_label(format!("{name} · {}", l.size(*bytes)))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .hover(|v| v.opacity(0.78))
                    .on_click(cx.listener(move |home, _, _, cx| {
                        if let Some(folder) = folder.clone() {
                            let mut trail = home.space.path.clone();
                            trail.push(folder);
                            home.map_folder(None, trail, cx);
                        } else {
                            home.pick_map(cx);
                        }
                    }));
            }
            area = area.child(bubble);
        }
        let hint = if self.space.failed {
            l.search_failed()
        } else if self.space.stop.is_some() {
            l.measuring()
        } else if self.space.partial {
            l.map_partial()
        } else if self.space.path.is_empty() {
            l.map_hint()
        } else if entries.is_empty() {
            l.map_empty()
        } else {
            ""
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .rounded(px(26.))
            .bg(c.card)
            .border_1()
            .border_color(c.line)
            .p_4()
            .child(header)
            .when_some(self.space.path.last(), |v, path| {
                v.child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(12.))
                        .child(say("map-path", path.path.display().to_string())),
                )
            })
            .child(div().flex_1().flex().justify_center().child(area))
            .child(page)
            .child(
                div()
                    .text_color(if self.space.failed { c.warn } else { c.quiet })
                    .text_size(px(12.))
                    .child(say("map-hint", hint)),
            )
    }

    pub(super) fn dashboard(&self, c: Palette, r: &Reading, cx: &mut Context<Self>) -> Div {
        let l = self.look.lang;
        let t = self.phase;
        let last = self.last.as_ref();
        let working = matches!(self.analysis, Analysis::Running);
        let amount = last.map_or_else(
            || {
                r.disk()
                    .map_or_else(|| l.app_unknown().to_owned(), |(free, _)| l.size(free))
            },
            |report| l.overview_size(report.bytes),
        );
        let age = last
            .and_then(|report| report.at.elapsed().ok())
            .map(|age| format!("{}  ·  {}", l.scan_label(), l.ago(age.as_secs())))
            .unwrap_or_else(|| l.disk_overview().to_uppercase());
        let mut actions = div().flex().gap_3().flex_wrap().items_center();
        if last.is_some() {
            actions = actions.child(
                statistics::action(c, "open-review", l.preview(), true)
                    .rounded_full()
                    .h(px(48.))
                    .shadow_md()
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Screen::Cleaning))),
            );
        }
        if !working && self.places.is_some() {
            actions = actions.child(
                statistics::action(c, "analyse-storage", l.scan_now(), last.is_none())
                    .rounded_full()
                    .h(px(46.))
                    .on_click(cx.listener(|h, _, _, cx| h.analyse(cx))),
            );
        }
        let amount_view = if let Some((number, unit)) = amount.split_once(' ')
            && number.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            div()
                .flex()
                .items_center()
                .gap_3()
                .font_weight(FontWeight::BOLD)
                .child(
                    div()
                        .text_size(px(if number.len() > 5 { 44. } else { 72. }))
                        .text_color(if c.text.r > 0.5 {
                            c.text
                        } else {
                            rgb(0x202c8a)
                        })
                        .child(say("storage-amount", number.to_owned())),
                )
                .child(
                    div()
                        .text_size(px(34.))
                        .text_color(c.accent)
                        .child(say("storage-unit", unit.to_owned())),
                )
        } else {
            div().text_size(px(25.)).child(say("no-storage", amount))
        };
        let overview = div()
            .flex()
            .flex_col()
            .relative()
            .w(relative(0.54))
            .flex_none()
            .overflow_hidden()
            .rounded(px(26.))
            .bg(c.card)
            .border_1()
            .border_color(c.line)
            .p_7()
            .gap_3()
            .child(
                art("icons/bloom.svg", 0.0, 0.27, 1.0, 0.73)
                    .opacity((if c.text.r > 0.5 { 0.28 } else { 0.84 }) + 0.12 * (t * 0.74).sin()),
            )
            .child(
                art(
                    "icons/ambient.svg",
                    -0.12 + 0.07 * (t * 0.67).cos(),
                    0.24 + 0.04 * (t * 0.73).sin(),
                    1.24,
                    0.70,
                )
                .opacity(if c.text.r > 0.5 { 0.25 } else { 0.53 }),
            )
            .child(art(
                "icons/tide.svg",
                -0.09 + 0.05 * (t * 0.46).cos(),
                0.25 + 0.04 * (t * 0.86).sin(),
                1.22,
                0.81,
            ))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c.accent)
                    .child(say(
                        "storage-status",
                        if working {
                            l.analysing().to_string()
                        } else {
                            age
                        },
                    )),
            )
            .child(
                div()
                    .pt_2()
                    .text_size(px(24.))
                    .text_color(c.quiet)
                    .child(say(
                        "storage-title",
                        if last.is_some() {
                            l.storage_review()
                        } else {
                            l.free_space()
                        },
                    )),
            )
            .child(amount_view)
            .child(div().text_size(px(15.)).child(say(
                "storage-note",
                if let Analysis::Failed(reason) = &self.analysis {
                    reason.clone()
                } else if last.is_some() {
                    l.scan_safe().to_owned()
                } else {
                    l.scan_idle().to_owned()
                },
            )))
            .when_some(last, |v, report| {
                v.child(
                    div()
                        .text_size(px(13.))
                        .text_color(c.quiet)
                        .child(say("storage-count", l.items(report.items as usize))),
                )
            })
            .child(div().flex_1())
            .child(actions);
        let mut tiles = div().flex().gap_3().h(px(241.)).flex_none();
        let protected = l.view_check().to_string();
        #[cfg(target_os = "macos")]
        let protected = if let Some(checks) = &self.checks {
            let states = [checks.gatekeeper, checks.firewall, checks.sip];
            if !states.contains(&base::protection::State::Unknown) {
                format!(
                    "{} / 3",
                    states
                        .iter()
                        .filter(|s| **s == base::protection::State::Enabled)
                        .count()
                )
            } else {
                protected
            }
        } else {
            protected
        };
        let values = [
            last.map_or_else(
                || l.scan_now().to_string(),
                |report| l.overview_size(report.bytes),
            ),
            l.percent(r.status.cpu),
            protected,
            self.apps.map_or_else(
                || l.open_folder_map().to_string(),
                |count| count.to_string(),
            ),
        ];
        let screens = [
            Screen::Cleaning,
            Screen::Performance,
            Screen::Security,
            Screen::Applications,
        ];
        let captions = [
            l.tile_storage_hint(),
            l.active_cpu(),
            l.check_hint(),
            l.apps_hint(),
        ];
        for (i, (start, end, icon, idx)) in [
            (0xd4435a, 0x8c1031, "icons/sweep.svg", 1),
            (0x647f32, 0x2a4009, "icons/performance.svg", 4),
            (0x7176eb, 0x373fbb, "icons/security.svg", 5),
            (0x288ec4, 0x074875, "icons/apps.svg", 2),
        ]
        .into_iter()
        .enumerate()
        {
            let name = l.sections()[idx];
            let screen = screens[i];
            let shift = (t * 0.8 + i as f32 * 1.52).sin();
            let mut tile =
                div()
                    .id(("overview-card", i))
                    .role(Role::Button)
                    .aria_label(format!("{name} · {}", values[i]))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex_1()
                    .min_w_0()
                    .relative()
                    .overflow_hidden()
                    .rounded(px(24.))
                    .border_1()
                    .border_color(rgba(0xffffffbb))
                    .shadow_md()
                    .flex()
                    .flex_col()
                    .p_4()
                    .gap_3()
                    .text_color(rgb(0xffffff))
                    .bg(gpui::linear_gradient(
                        170.,
                        gpui::linear_color_stop(rgb(start), 0.),
                        gpui::linear_color_stop(rgb(end), 1.),
                    ))
                    .child(art(
                        "icons/aura.svg",
                        -0.20 + shift * 0.15,
                        -0.13 + shift * 0.10,
                        1.41,
                        1.26,
                    ))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .items_center()
                            .child(
                                div().rounded_lg().bg(rgba(0xffffff39)).p_2().child(
                                    svg().path(icon).size(px(16.)).text_color(rgb(0xffffff)),
                                ),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(say(("tile-title", i), name)),
                            ),
                    )
                    .child(
                        div()
                            .text_size(px(if values[i].chars().count() > 8 {
                                20.
                            } else {
                                33.
                            }))
                            .child(say(("tile-value", i), values[i].clone())),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .child(say(("tile-note", i), captions[i])),
                    )
                    .child(div().flex_1());
            if i == 1 {
                tile = tile
                    .child(art(
                        "icons/flare.svg",
                        0.02,
                        0.65 + 0.02 * shift,
                        0.96,
                        0.32,
                    ))
                    .child(
                        div()
                            .mb_3()
                            .p_1()
                            .bg(rgba(0xffffff46))
                            .rounded_full()
                            .child(
                                div()
                                    .h(px(14.))
                                    .w(relative((r.status.cpu / 100.).clamp(0., 1.)))
                                    .rounded_full()
                                    .bg(rgb(0xf4ffbc)),
                            ),
                    );
            } else if i == 2 {
                tile = tile.child(art("icons/dust.svg", 0.02, 0.68 + 0.04 * shift, 0.96, 0.32));
            } else {
                tile = tile.child(
                    div().flex().child(
                        div()
                            .bg(rgba(0xffffff36))
                            .border_1()
                            .border_color(rgba(0xffffffaa))
                            .rounded_full()
                            .px_3()
                            .py_1()
                            .text_size(px(13.))
                            .child(say(("tile-open", i), format!("{}  →", l.open_folder_map()))),
                    ),
                );
            }
            tiles = tiles.child(
                tile.hover(|v| v.opacity(0.91))
                    .on_click(cx.listener(move |_, _, _, cx| cx.emit(screen))),
            );
        }
        div()
            .flex()
            .flex_col()
            .gap_4()
            .relative()
            .child(
                art(
                    "icons/ambient.svg",
                    -0.12 + 0.07 * (t * 0.52).cos(),
                    0.12 + 0.1 * (t * 0.8).sin(),
                    1.18,
                    0.93,
                )
                .opacity(0.52),
            )
            .child(
                div()
                    .flex()
                    .gap_4()
                    .h(px(444.))
                    .flex_none()
                    .child(overview)
                    .child(self.map(c, r, cx)),
            )
            .child(tiles)
    }
}
