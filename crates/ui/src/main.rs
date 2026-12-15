//! The window of the application. It shows what `base` reports and asks
//! `base` to act; it holds no cleaning logic of its own.

mod applications;
mod cleaning;
mod graphs;
mod home;
mod icons;
mod model;
mod protection;
mod settings;
mod shell;
mod text;
mod theme;
mod tools;

use gpui::{
    App, Bounds, QuitMode, TitlebarOptions, WindowBounds, WindowOptions, point, prelude::*, px,
    size,
};

/// `--appearance light` or `--appearance dark` shows the window in that
/// appearance whatever the system's; without it the window follows the
/// system.
fn asked_appearance() -> Option<bool> {
    let arguments: Vec<String> = std::env::args().collect();
    let at = arguments
        .iter()
        .position(|argument| argument == "--appearance")?;
    match arguments.get(at + 1).map(String::as_str) {
        Some("dark") => Some(true),
        Some("light") => Some(false),
        _ => None,
    }
}

fn main() {
    let dark = asked_appearance();
    let background =
        cfg!(target_os = "macos") && std::env::args().any(|a| a == "--background-update");
    #[cfg(target_os = "macos")]
    let hooks = shell::menu::install();
    let app = gpui_platform::application()
        .with_quit_mode(if cfg!(target_os = "macos") {
            QuitMode::Explicit
        } else {
            QuitMode::LastWindowClosed
        })
        .with_assets(icons::Icons);
    #[cfg(target_os = "macos")]
    app.on_reopen(|_| shell::menu::reopen());
    app.run(move |cx: &mut App| {
        if background && model::session().is_ok_and(|session| session.settings.desktop.hide_dock) {
            cx.set_activation_policy(gpui::ActivationPolicy::Accessory);
        }
        #[cfg(target_os = "macos")]
        shell::menu::shortcuts(cx);
        let bounds = Bounds::centered(None, size(px(1192.), px(788.)), cx);
        let options = WindowOptions {
            show: !background,
            focus: !background,
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(980.), px(620.))),
            titlebar: Some(TitlebarOptions {
                title: Some(base::PRODUCT.name.into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(16.), px(18.))),
            }),
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            #[cfg(target_os = "macos")]
            window.on_window_should_close(cx, |_, _| {
                shell::menu::close();
                false
            });
            cx.new(|cx| shell::Shell::new(dark, window, cx))
        });
        // The window opens a moment later; without it there is nothing
        // to show, so the program ends.
        cx.spawn(async move |cx| match opened.await {
            Ok(handle) => {
                #[cfg(target_os = "macos")]
                shell::menu::run(handle, hooks, background, cx).await;
                #[cfg(not(target_os = "macos"))]
                let _ = handle;
            }
            Err(_) => {
                #[cfg(target_os = "macos")]
                platform::termination::allow_exit();
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        if !background {
            cx.activate(true);
        }
    });
}
