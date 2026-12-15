//! The main window remains owned by GPUI while hidden. AppKit callbacks
//! only enqueue requests: no nested application or window borrows.
use super::{Lang, Screen, Settings, Shell};
use base::desktop::{self, Exit};
use gpui::{ActivationPolicy, AsyncApp, Context, Entity, Window, WindowHandle};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tray_icon::{
    Icon, TrayIcon, TrayIconBuilder,
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};

gpui::actions!(desktop, [CloseToMenu, ShowPreferences]);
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
    status: MenuItem,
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
        let status = MenuItem::new(l.menu_ready(), false, None);
        let open = item("open", &l.product_action(false));
        let analyse = item("quick", l.scan_link());
        let settings = item("settings", l.settings());
        let quit = item("exit", &l.product_action(true));
        let menu = Menu::with_items(&[
            &open,
            &status,
            &PredefinedMenuItem::separator(),
            &analyse,
            &settings,
            &PredefinedMenuItem::separator(),
            &quit,
        ])
        .ok()?;
        let icon = TrayIconBuilder::new()
            .with_tooltip(base::PRODUCT.name)
            .with_icon_templated(icon()?)
            .with_menu_on_left_click(true)
            .with_menu_on_right_click(true)
            .with_menu(Box::new(menu))
            .build()
            .ok()?;
        Some(Self {
            _icon: icon,
            status,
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
        let event = if PREFERENCES.swap(false, Ordering::AcqRel) {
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
                    "settings" => self.screen = Screen::Settings,
                    "quick" => {
                        self.screen = Screen::Security;
                        self.security.update(cx, |view, cx| view.quick(cx));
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
            {
                tray.status.set_text(&line);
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
            .timer(Duration::from_millis(200))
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
