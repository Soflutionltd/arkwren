//! The main window remains owned by GPUI while hidden. AppKit callbacks
//! only enqueue requests: no nested application or window borrows.
use super::{Lang, Screen, Settings, Shell};
use base::desktop::{self, Exit};
use gpui::{ActivationPolicy, AppContext, AsyncApp, Context, Entity, Window, WindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem},
};

gpui::actions!(desktop, [CloseToMenu, ShowPreferences]);
static GLOBAL: AtomicBool = AtomicBool::new(false);
static EXIT: AtomicBool = AtomicBool::new(false);
static STATS: AtomicBool = AtomicBool::new(false);
static PREFERENCES: AtomicBool = AtomicBool::new(false);
pub fn shortcuts(cx: &mut gpui::App) {
    cx.on_action(|_: &CloseToMenu, _| close());
    cx.on_action(|_: &ShowPreferences, _| PREFERENCES.store(true, Ordering::Release));
    cx.bind_keys([
        gpui::KeyBinding::new("cmd-w", CloseToMenu, None),
        gpui::KeyBinding::new("cmd-,", ShowPreferences, None),
    ]);
    cx.intercept_keystrokes(|event, _, cx| {
        let key = &event.keystroke;
        if key.modifiers.platform
            && !key.modifiers.shift
            && !key.modifiers.control
            && !key.modifiers.alt
            && matches!(key.key.as_str(), "q" | "w")
        {
            close();
            cx.stop_propagation();
        }
    })
    .detach();
}
static CLOSE: AtomicBool = AtomicBool::new(false);
static OPEN: AtomicBool = AtomicBool::new(false);
pub fn close() {
    CLOSE.store(true, Ordering::Release)
}
pub fn reopen() {
    OPEN.store(true, Ordering::Release)
}
pub fn install() -> bool {
    platform::termination::install()
}

struct Status {
    _icon: TrayIcon,
    previous: String,
}
pub(crate) struct Bar {
    places: Option<base::Places>,
    tray: Option<Status>,
    hidden: bool,
    refresh: Instant,
    installing: bool,
}

fn icon() -> Option<Icon> {
    let tree = resvg::usvg::Tree::from_data(
        include_bytes!("../../assets/icons/wren.svg"),
        &Default::default(),
    )
    .ok()?;
    let mut image = resvg::tiny_skia::Pixmap::new(36, 36)?;
    let scale = 36. / tree.size().height();
    resvg::render(
        &tree,
        resvg::tiny_skia::Transform::from_scale(scale, scale),
        &mut image.as_mut(),
    );
    let mut data = image.take();
    for px in data.as_chunks_mut::<4>().0 {
        // Template images only use alpha. Cut the light bird out of the shield.
        px[3] = px[3].saturating_sub(px[0].saturating_sub(10));
        px[..3].fill(0);
    }
    Icon::from_rgba(data, 36, 36).ok()
}
impl Status {
    fn new(l: Lang) -> Option<Self> {
        let item = |id: &str, title: &str| MenuItem::with_id(id, title, true, None);
        let quit = item("exit", &l.product_action(true));
        let menu = Menu::with_items(&[&quit]).ok()?;
        let icon = TrayIconBuilder::new()
            .with_tooltip(base::PRODUCT.name)
            .with_icon_templated(icon()?)
            .with_menu_on_left_click(false)
            .with_menu_on_right_click(true)
            .with_menu(Box::new(menu))
            .build()
            .ok()?;
        Some(Self {
            _icon: icon,
            previous: String::new(),
        })
    }
}
impl Bar {
    pub(super) fn new(
        l: Lang,
        places: Option<base::Places>,
        settings: &Entity<Settings>,
        cx: &mut Context<Shell>,
    ) -> Self {
        cx.set_menus([gpui::Menu::new(base::PRODUCT.name).items([
            gpui::MenuItem::action(l.settings(), ShowPreferences),
            gpui::MenuItem::separator(),
            gpui::MenuItem::action(l.close_window(), CloseToMenu),
        ])]);
        let tray = Status::new(l);
        if tray.is_none() {
            settings.update(cx, |v, _| v.notice = Some(l.menu_error()))
        }
        if let Some(p) = &places {
            let resume = || -> std::io::Result<()> {
                if desktop::paused(p)? {
                    let gate = desktop::acquire(p)?.ok_or(std::io::ErrorKind::WouldBlock)?;
                    gate.resume(p)?;
                }
                Ok(())
            };
            if resume().is_err() {
                settings.update(cx, |v, _| v.notice = Some(l.gate_error()))
            }
        }
        Self {
            places,
            tray,
            hidden: false,
            refresh: Instant::now(),
            installing: false,
        }
    }
}
impl Shell {
    fn reveal(&mut self, cx: &mut Context<Self>) {
        if self.bar.hidden {
            self.bar.hidden = false;
            cx.set_activation_policy(ActivationPolicy::Regular);
        }
        cx.activate(true);
        cx.notify();
    }
    fn close_to_menu(&mut self, cx: &mut Context<Self>) {
        let prefs = self.settings.read(cx).desktop;
        if !prefs.stay_in_menu || self.bar.tray.is_none() {
            self.quit(false, cx);
            return;
        }
        if self.question.is_some() {
            self.question = None;
        }
        self.bar.hidden = true;
        cx.hide();
        if prefs.hide_dock {
            cx.set_activation_policy(ActivationPolicy::Accessory)
        }
    }
    fn local_scan(&self, cx: &Context<Self>) -> bool {
        self.security.read(cx).scanning()
            || self.cleaning.read(cx).stop.is_some()
            || self.files.read(cx).stop.is_some()
            || self.home.read(cx).stop.is_some()
    }
    fn busy(&self, cx: &Context<Self>) -> bool {
        self.applications.read(cx).busy()
            || [&self.files, &self.performance, &self.history]
                .iter()
                .any(|e| e.read(cx).busy())
            || self.cleaning.read(cx).busy()
            || self.security.read(cx).busy()
            || self.security.read(cx).storage.read(cx).busy()
            || self.settings.read(cx).changing
    }
    fn gate_error(&mut self, cx: &mut Context<Self>) {
        self.waiting = false;
        self.screen = Screen::Settings;
        let l = self.look.lang;
        self.settings.update(cx, |settings, cx| {
            settings.notice = Some(l.gate_error());
            cx.notify()
        });
        self.reveal(cx);
    }
    pub(super) fn quit(&mut self, confirmed: bool, cx: &mut Context<Self>) {
        let mut scheduled = false;
        let mut held = None;
        if let Some(p) = &self.bar.places {
            match desktop::acquire(p) {
                Ok(Some(lock)) => held = Some(lock),
                Ok(None) => scheduled = true,
                Err(_) => return self.gate_error(cx),
            }
        }
        let scanning = self.local_scan(cx) || scheduled;
        let decision = desktop::exit(scanning, self.busy(cx), confirmed);
        if decision == Exit::Ask {
            self.reveal(cx);
            self.multiple = [
                scheduled,
                self.security.read(cx).scanning(),
                self.cleaning.read(cx).stop.is_some(),
                self.files.read(cx).stop.is_some(),
                self.home.read(cx).stop.is_some(),
            ]
            .into_iter()
            .filter(|x| *x)
            .count()
                > 1;
            self.ask(true, cx);
            return;
        }
        if !self.waiting {
            if let Some(p) = &self.bar.places
                && desktop::pause(p).is_err()
            {
                return self.gate_error(cx);
            }
            if confirmed {
                self.security.read(cx).stop();
                for flag in [
                    &self.files.read(cx).stop,
                    &self.home.read(cx).stop,
                    &self.cleaning.read(cx).stop,
                ]
                .into_iter()
                .flatten()
                {
                    flag.store(true, Ordering::Release);
                }
            }
        }
        drop(held);
        if decision == Exit::Wait {
            if !self.waiting {
                self.waiting = true;
                cx.notify();
            }
            return;
        }
        platform::termination::allow_exit();
        cx.quit();
    }

    fn tick(&mut self, window: &mut Window, hooks: bool, cx: &mut Context<Self>) {
        if self.bar.installing {
            return;
        }
        if self.waiting {
            self.quit(true, cx);
            return;
        }
        if CLOSE.swap(false, Ordering::AcqRel) | platform::termination::requested() {
            self.close_to_menu(cx);
            return;
        }
        if self.bar.hidden && window.is_window_active() {
            self.bar.hidden = false;
            cx.set_activation_policy(ActivationPolicy::Regular);
        }
        if OPEN.swap(false, Ordering::AcqRel) {
            self.reveal(cx);
            window.activate_window()
        }
        while let Ok(event) = tray_icon::TrayIconEvent::receiver().try_recv() {
            if let tray_icon::TrayIconEvent::Click {
                button: tray_icon::MouseButton::Left,
                button_state: tray_icon::MouseButtonState::Up,
                rect,
                ..
            } = event
            {
                self.show_summary(rect, window, cx);
            }
        }
        let event = if EXIT.swap(false, Ordering::AcqRel) {
            Some(tray_icon::menu::MenuId::new("exit"))
        } else if GLOBAL.swap(false, Ordering::AcqRel) {
            Some(tray_icon::menu::MenuId::new("global"))
        } else if STATS.swap(false, Ordering::AcqRel) {
            Some(tray_icon::menu::MenuId::new("stats"))
        } else if PREFERENCES.swap(false, Ordering::AcqRel) {
            Some(tray_icon::menu::MenuId::new("settings"))
        } else {
            MenuEvent::receiver().try_recv().ok().map(|event| event.id)
        };
        if let Some(id) = event {
            let action = id.as_ref();
            if action == "exit" {
                self.quit(false, cx);
                if self.question.is_some() {
                    window.activate_window();
                }
                return;
            }
            self.reveal(cx);
            window.activate_window();
            if self.question.is_none()
                && !self.reviewing(cx)
                && !self.applications.read(cx).confirming()
                && !self.security.read(cx).showing_dialog()
            {
                match action {
                    "stats" => {
                        self.screen = Screen::Stats;
                        self.home.update(cx, |v, cx| {
                            v.details = true;
                            cx.notify();
                        });
                    }
                    "settings" => self.screen = Screen::Settings,
                    "global" => {
                        self.screen = Screen::Security;
                        self.security.update(cx, |view, cx| view.global(cx));
                    }
                    _ => {}
                }
            }
        }
        if self.question == Some(false) && !self.file_question && !self.security.read(cx).scanning()
        {
            self.question = None;
            cx.notify()
        }
        if self.bar.refresh <= Instant::now() {
            self.update_if_idle(cx);
            self.bar.refresh = Instant::now() + Duration::from_secs(2);
            let lang = self.look.lang;
            let mut line = if self.local_scan(cx) {
                lang.analysing()
            } else {
                lang.menu_ready()
            }
            .to_string();
            if !hooks {
                line = lang.dock_error().into();
            }
            if self.settings.read(cx).desktop.show_stats
                && let Some(stats) = self.home.read(cx).stats()
            {
                line.push_str("   ·   ");
                line.push_str(&stats)
            }
            if let Some(tray) = &mut self.bar.tray
                && line != tray.previous
                && tray._icon.set_tooltip(Some(&line)).is_ok()
            {
                tray.previous = line
            }
        }
    }
}

pub async fn run(window: WindowHandle<Shell>, hooks: bool, background: bool, cx: &mut AsyncApp) {
    if background {
        let _ = window.update(cx, |s, w, cx| {
            s.bar.hidden = true;
            if s.bar.tray.is_none() {
                s.reveal(cx);
                w.activate_window()
            }
        });
    }
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(80))
            .await;
        if window.update(cx, |s, w, cx| s.tick(w, hooks, cx)).is_err() {
            platform::termination::allow_exit();
            cx.update(|cx| cx.quit());
            break;
        }
    }
}

impl Shell {
    fn update_if_idle(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.bar.places.as_ref() else {
            return;
        };
        if self.bar.tray.is_none() || self.question.is_some() {
            return;
        }
        self.settings.update(cx, |s, cx| s.check(p, cx));
        let settings = self.settings.read(cx);
        if !settings.desktop.auto_update || settings.updates.ready.is_none() || self.busy(cx) {
            return;
        }
        let requested = settings.updates.requested;
        if !(requested
            || settings.desktop.stay_in_menu && settings.desktop.silent_restart && self.bar.hidden)
        {
            return;
        }
        if self.local_scan(cx)
            || [&self.files, &self.performance, &self.history]
                .iter()
                .any(|e| e.read(cx).pending())
            || self.applications.read(cx).pending()
            || self.cleaning.read(cx).pending()
            || self.security.read(cx).pending()
            || self.security.read(cx).storage.read(cx).pending()
        {
            return;
        }
        let Ok(Some(_guard)) = desktop::acquire(p) else {
            return;
        };
        if !self.bar.hidden {
            self.bar.hidden = true;
            cx.hide();
            if settings.desktop.hide_dock {
                cx.set_activation_policy(ActivationPolicy::Accessory);
            }
        }
        let Some(ready) = self.settings.update(cx, |v, _| v.updates.ready.take()) else {
            return;
        };
        self.bar.installing = true;
        self.waiting = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = cx
                .background_executor()
                .spawn(async move {
                    let _lock = _guard;
                    ready.install()
                })
                .await;
            let _ = this.update(cx, |s, cx| {
                s.bar.installing = false;
                s.waiting = false;
                if let Err(e) = outcome {
                    s.settings.update(cx, |v, cx| v.update_error(e, cx));
                    if requested {
                        s.reveal(cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }
}

struct Summary {
    home: Entity<crate::home::Home>,
    lang: Lang,
    stats: bool,
}
static SUMMARY_OPEN: AtomicBool = AtomicBool::new(false);
impl Drop for Summary {
    fn drop(&mut self) {
        SUMMARY_OPEN.store(false, Ordering::Release)
    }
}
impl Shell {
    pub(super) fn quick_panel(&mut self, window: &Window, cx: &mut Context<Self>) {
        if let Some(rect) = self.bar.tray.as_ref().and_then(|tray| tray._icon.rect()) {
            self.show_summary(rect, window, cx);
        } else {
            STATS.store(true, Ordering::Release)
        }
    }
    fn show_summary(&self, rect: tray_icon::Rect, window: &Window, cx: &mut Context<Self>) {
        use gpui::{Bounds, WindowBounds, WindowKind, WindowOptions, point, px, size};
        if SUMMARY_OPEN.swap(true, Ordering::AcqRel) {
            return;
        }
        let scale = window.scale_factor();
        let width = 390.;
        let stats = self.settings.read(cx).desktop.show_stats;
        let height = if stats { 548. } else { 138. };
        let center = gpui::point(
            px((rect.position.x as f32 + rect.size.width as f32 / 2.) / scale),
            px((rect.position.y as f32 + rect.size.height as f32) / scale + 5.),
        );
        let mut origin = point(center.x - px(width / 2.), center.y);
        if let Some(display) = cx
            .displays()
            .into_iter()
            .find(|display| display.bounds().contains(&center))
        {
            let b = display.visible_bounds();
            origin.x = origin
                .x
                .min(b.origin.x + b.size.width - px(width + 8.))
                .max(b.origin.x + px(8.));
            origin.y = origin
                .y
                .min(b.origin.y + b.size.height - px(height + 8.))
                .max(b.origin.y);
        }
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin,
                size: size(px(width), px(height)),
            })),
            show: true,
            focus: true,
            titlebar: None,
            kind: WindowKind::PopUp,
            is_movable: false,
            ..Default::default()
        };
        let home = self.home.clone();
        let lang = self.look.lang;
        let opened = cx.open_window(options, move |w, cx| {
            cx.new(|cx| {
                cx.observe_window_activation(w, |_, w, _| {
                    if !w.is_window_active() {
                        w.remove_window()
                    }
                })
                .detach();
                cx.observe(&home, |_, _, cx| cx.notify()).detach();
                Summary { home, lang, stats }
            })
        });
        cx.spawn(async move |_, _| {
            if opened.await.is_err() {
                SUMMARY_OPEN.store(false, Ordering::Release);
                STATS.store(true, Ordering::Release);
            }
        })
        .detach();
    }
}
impl gpui::Render for Summary {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl gpui::IntoElement {
        use crate::home::say;
        use gpui::{FontWeight, div, prelude::*, px};
        let l = self.lang;
        let c = crate::theme::palette(false);
        let mut body = div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(c.window)
            .text_color(c.text)
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(gpui::img("icons/wren.svg").size(px(32.)))
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(px(19.))
                            .child(say("brand", base::PRODUCT.name)),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(c.accent)
                            .child(say("status", format!("●  {}", l.live_badge()))),
                    ),
            );
        if self.stats {
            body = body.child(self.home.read(cx).overview());
        }
        let mut footer = div()
            .flex()
            .gap_2()
            .items_center()
            .justify_between()
            .border_t_1()
            .border_color(c.line)
            .pt_2();
        for (id, icon, label, request) in [
            (
                "open",
                "icons/home.svg",
                l.product_action(false),
                Some(&OPEN),
            ),
            (
                "global",
                "icons/security.svg",
                l.check_mac().to_string(),
                Some(&GLOBAL),
            ),
            (
                "stats",
                "icons/activity.svg",
                l.stats_link().to_string(),
                Some(&STATS),
            ),
            (
                "preferences",
                "icons/settings.svg",
                l.settings().to_string(),
                Some(&PREFERENCES),
            ),
            (
                "exit",
                "icons/power.svg",
                l.product_action(true),
                Some(&EXIT),
            ),
            (
                "dismiss",
                "icons/close.svg",
                l.close_alert().to_string(),
                None,
            ),
        ] {
            let main = id == "global";
            let color = if main { c.window } else { c.text };
            footer = footer.child(
                div()
                    .id(id)
                    .role(gpui::Role::Button)
                    .aria_label(label.clone())
                    .flex()
                    .items_center()
                    .justify_center()
                    .w(px(46.))
                    .h(px(36.))
                    .rounded_lg()
                    .bg(if main { c.accent } else { c.card })
                    .cursor_pointer()
                    .focusable()
                    .tab_stop(true)
                    .hover(move |d| d.opacity(0.72))
                    .child(gpui::svg().path(icon).size(px(19.)).text_color(color))
                    .tooltip(move |_, cx| {
                        let text = label.clone();
                        cx.new(|_| PanelHint(text)).into()
                    })
                    .on_click(move |_, w, _| {
                        if let Some(flag) = request {
                            flag.store(true, Ordering::Release);
                        }
                        w.remove_window();
                    }),
            );
        }
        body.child(div().flex_1()).child(footer)
    }
}

struct PanelHint(String);
impl gpui::Render for PanelHint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        gpui::div()
            .py_1()
            .px_2()
            .rounded_md()
            .bg(gpui::rgb(0x16323c))
            .text_color(gpui::white())
            .text_size(gpui::px(12.))
            .child(self.0.clone())
    }
}
