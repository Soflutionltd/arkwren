//! The line icons, drawn for this project and built into the program.

use std::borrow::Cow;

use gpui::{AssetSource, Result, SharedString};

pub struct Icons;

const ICONS: &[(&str, &[u8])] = &[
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
