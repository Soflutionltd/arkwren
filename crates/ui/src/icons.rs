//! The line icons, drawn for this project and built into the program.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct Icons;

const ICONS: &[(&str, &[u8])] = &[
    ("icons/aura.svg", include_bytes!("../assets/icons/aura.svg")),
    (
        "icons/bloom.svg",
        include_bytes!("../assets/icons/bloom.svg"),
    ),
    ("icons/tide.svg", include_bytes!("../assets/icons/tide.svg")),
    (
        "icons/pearl.svg",
        include_bytes!("../assets/icons/pearl.svg"),
    ),
    (
        "icons/flare.svg",
        include_bytes!("../assets/icons/flare.svg"),
    ),
    ("icons/dust.svg", include_bytes!("../assets/icons/dust.svg")),
    (
        "icons/ambient.svg",
        include_bytes!("../assets/icons/ambient.svg"),
    ),
    ("icons/cpu.svg", include_bytes!("../assets/icons/cpu.svg")),
    ("icons/ram.svg", include_bytes!("../assets/icons/ram.svg")),
    (
        "icons/drive.svg",
        include_bytes!("../assets/icons/drive.svg"),
    ),
    (
        "icons/battery.svg",
        include_bytes!("../assets/icons/battery.svg"),
    ),
    (
        "icons/network.svg",
        include_bytes!("../assets/icons/network.svg"),
    ),
    (
        "icons/thermal.svg",
        include_bytes!("../assets/icons/thermal.svg"),
    ),
    (
        "icons/power.svg",
        include_bytes!("../assets/icons/power.svg"),
    ),
    (
        "icons/valley.svg",
        include_bytes!("../assets/icons/valley.svg"),
    ),
    (
        "icons/brand.svg",
        include_bytes!("../assets/icons/brand.svg"),
    ),
    (
        "icons/haven.svg",
        include_bytes!("../assets/icons/haven.svg"),
    ),
    (
        "icons/activity.svg",
        include_bytes!("../assets/icons/activity.svg"),
    ),
    (
        "icons/sweep.svg",
        include_bytes!("../assets/icons/sweep.svg"),
    ),
    (
        "icons/dashboard.svg",
        include_bytes!("../assets/icons/dashboard.svg"),
    ),
    ("icons/wren.svg", include_bytes!("../assets/icons/wren.svg")),
    (
        "icons/flight.svg",
        include_bytes!("../assets/icons/flight.svg"),
    ),
    (
        "icons/close.svg",
        include_bytes!("../assets/icons/close.svg"),
    ),
    ("icons/moon.svg", include_bytes!("../assets/icons/moon.svg")),
    ("icons/sun.svg", include_bytes!("../assets/icons/sun.svg")),
    (
        "icons/alert.svg",
        include_bytes!("../assets/icons/alert.svg"),
    ),
    (
        "icons/sealed.svg",
        include_bytes!("../assets/icons/sealed.svg"),
    ),
    (
        "icons/checked.svg",
        include_bytes!("../assets/icons/checked.svg"),
    ),
    (
        "icons/document.svg",
        include_bytes!("../assets/icons/document.svg"),
    ),
    ("icons/home.svg", include_bytes!("../assets/icons/home.svg")),
    (
        "icons/clean.svg",
        include_bytes!("../assets/icons/clean.svg"),
    ),
    ("icons/apps.svg", include_bytes!("../assets/icons/apps.svg")),
    (
        "icons/files.svg",
        include_bytes!("../assets/icons/files.svg"),
    ),
    (
        "icons/performance.svg",
        include_bytes!("../assets/icons/performance.svg"),
    ),
    (
        "icons/security.svg",
        include_bytes!("../assets/icons/security.svg"),
    ),
    (
        "icons/settings.svg",
        include_bytes!("../assets/icons/settings.svg"),
    ),
    (
        "icons/history.svg",
        include_bytes!("../assets/icons/history.svg"),
    ),
];

impl AssetSource for Icons {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        Ok(ICONS
            .iter()
            .find(|(name, _)| *name == path)
            .map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(ICONS
            .iter()
            .filter(|(name, _)| name.starts_with(path))
            .map(|(name, _)| SharedString::from(*name))
            .collect())
    }
}
