//! AppKit uses global points measured from the bottom. GPUI wants points
//! measured from the top of the selected display, independent of Retina scale.
use gpui::{Bounds, DisplayId, Pixels, Point, point, px};
use objc2_app_kit::{NSApplication, NSEvent, NSScreen};
use objc2_foundation::{MainThreadMarker, NSNumber, ns_string};

pub(super) fn hide_main_window() -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(window) = NSApplication::sharedApplication(mtm).mainWindow() else {
        return false;
    };
    if window.title().to_string() != base::PRODUCT.name {
        return false;
    }
    window.orderOut(None);
    true
}

#[derive(Clone, Copy, Default)]
pub(super) struct Anchor {
    pub display: Option<DisplayId>,
    pub center: Option<f32>,
}

thread_local! {
    static CLICK: std::cell::Cell<Option<Anchor>> = const { std::cell::Cell::new(None) };
}

// tray-icon dispatches synchronously from AppKit's mouseUp handler. Capture
// the display here, before the next GPUI tick or any further pointer motion.
pub(super) fn receive(event: tray_icon::TrayIconEvent) {
    if let tray_icon::TrayIconEvent::Click {
        button: tray_icon::MouseButton::Left,
        button_state: tray_icon::MouseButtonState::Up,
        rect,
        ..
    } = event
    {
        CLICK.set(Some(locate(rect).unwrap_or_default()));
    }
}

pub(super) fn take() -> Option<Anchor> {
    CLICK.take()
}

fn locate(rect: tray_icon::Rect) -> Option<Anchor> {
    let mtm = MainThreadMarker::new()?;
    let mouse = NSEvent::mouseLocation();
    let screen = NSScreen::screens(mtm).iter().find(|s| {
        let r = s.frame();
        (r.origin.x..r.origin.x + r.size.width).contains(&mouse.x)
            && (r.origin.y..=r.origin.y + r.size.height).contains(&mouse.y)
    })?;
    let number = screen
        .deviceDescription()
        .objectForKey(ns_string!("NSScreenNumber"))?;
    let id = number.downcast_ref::<NSNumber>()?.unsignedIntValue();
    let scale = screen.backingScaleFactor();
    let left = rect.position.x / scale;
    let width = f64::from(rect.size.width) / scale;
    // Mirrored status items can still report the primary button's frame.
    let center = if (left..=left + width).contains(&mouse.x) {
        left + width * 0.5
    } else {
        mouse.x
    };
    Some(Anchor {
        display: Some(DisplayId::new(id.into())),
        center: Some((center - screen.frame().origin.x) as f32),
    })
}

pub(super) fn placement(
    visible: Bounds<Pixels>,
    center: f32,
    stats: bool,
) -> (Point<Pixels>, f32, f32) {
    let inset = 8.;
    let left = f32::from(visible.origin.x) + inset;
    let room = (f32::from(visible.size.width) - 2. * inset).max(1.);
    let width = room.min(390.);
    let height =
        (f32::from(visible.size.height) - 2. * inset).clamp(1., if stats { 556. } else { 132. });
    let x = (center - width / 2.).clamp(left, left + (room - width));
    (point(px(x), visible.origin.y + px(5.)), width, height)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_left_release_requests_one_panel() {
        use tray_icon::{MouseButton, MouseButtonState, TrayIconEvent};

        let click = |button, button_state| {
            receive(TrayIconEvent::Click {
                id: Default::default(),
                position: Default::default(),
                rect: Default::default(),
                button,
                button_state,
            });
        };
        click(MouseButton::Right, MouseButtonState::Up);
        click(MouseButton::Left, MouseButtonState::Down);
        assert!(take().is_none());
        click(MouseButton::Left, MouseButtonState::Up);
        assert!(take().is_some());
        assert!(take().is_none());
    }

    #[test]
    fn panel_uses_screen_local_points_and_stays_visible() {
        let screen = Bounds::new(point(px(40.), px(32.)), gpui::size(px(960.), px(520.)));
        for (center, expected) in [(0., 48.), (500., 305.), (995., 602.)] {
            let (origin, width, height) = placement(screen, center, true);
            assert_eq!(origin, point(px(expected), px(37.)));
            assert_eq!((width, height), (390., 504.));
        }
        assert_eq!(placement(screen, 510., false).2, 132.);
    }
}
