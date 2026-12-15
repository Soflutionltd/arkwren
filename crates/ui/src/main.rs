//! The window of the application. It shows what `base` reports and asks
//! `base` to act; it holds no cleaning logic of its own.

mod applications;
mod cleaning;
mod home;
mod icons;
mod model;
mod protection;
mod settings;
mod shell;
mod text;
mod theme;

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
    gpui_platform::application()
        .with_quit_mode(QuitMode::LastWindowClosed)
        .with_assets(icons::Icons)
        .run(move |cx: &mut App| {
            let bounds = Bounds::centered(None, size(px(1120.), px(700.)), cx);
            let options = WindowOptions {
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
                cx.new(|cx| shell::Shell::new(dark, window, cx))
            });
            // The window opens a moment later; without it there is nothing
            // to show, so the program ends.
            cx.spawn(async move |cx| {
                if opened.await.is_err() {
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
            cx.activate(true);
        });
}
