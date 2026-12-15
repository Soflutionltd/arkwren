//! Colours, light and dark, following the system. One accent colour.

use gpui::{Rgba, WindowAppearance, rgb};

#[derive(Clone, Copy)]
pub struct Palette {
    pub window: Rgba,
    pub sidebar: Rgba,
    pub card: Rgba,
    pub line: Rgba,
    /// The empty part of a bar or a chart.
    pub track: Rgba,
    pub text: Rgba,
    pub quiet: Rgba,
    pub faint: Rgba,
    pub accent: Rgba,
    pub on_accent: Rgba,
    pub selected: Rgba,
    pub good: Rgba,
    pub warn: Rgba,
    pub bad: Rgba,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            window: rgb(0x101e27),
            sidebar: rgb(0x0e232e),
            card: rgb(0x192e38),
            line: rgb(0x344953),
            track: rgb(0x304751),
            text: rgb(0xf2f2f4),
            quiet: rgb(0xa5a5ad),
            faint: rgb(0x6c6c74),
            accent: rgb(0x2dd4bf),
            on_accent: rgb(0x06221e),
            selected: rgb(0x24404a),
            good: rgb(0x34d399),
            warn: rgb(0xfbbf24),
            bad: rgb(0xf87171),
        }
    } else {
        Palette {
            window: rgb(0xfbfcfc),
            sidebar: rgb(0x102c38),
            card: rgb(0xf5f9fa),
            line: rgb(0xdfe9ec),
            track: rgb(0xe0ebee),
            text: rgb(0x102f3c),
            quiet: rgb(0x516774),
            faint: rgb(0x637b84),
            accent: rgb(0x007e72),
            on_accent: rgb(0xffffff),
            selected: rgb(0xe1f4ef),
            good: rgb(0x007e72),
            warn: rgb(0xb45309),
            bad: rgb(0xb91c1c),
        }
    }
}

pub fn is_dark(appearance: WindowAppearance) -> bool {
    matches!(
        appearance,
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    )
}

/// What every screen needs to draw itself.
#[derive(Clone, Copy)]
pub struct Look {
    pub lang: crate::text::Lang,
    /// Forced by `--appearance`; otherwise the window's own appearance.
    pub dark: Option<bool>,
}

impl Look {
    pub fn colors(self, window: &gpui::Window) -> Palette {
        palette(self.dark.unwrap_or_else(|| is_dark(window.appearance())))
    }
}
