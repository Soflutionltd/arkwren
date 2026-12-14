//! Browser extensions and what they may do. Read only: the manifests of
//! Chromium-based browsers and the add-on list of Firefox, under a given
//! home folder so tests never read the real one. Each extension lists the
//! permissions it holds and, apart, the ones that reach far: every site,
//! cookies, history, the debugger, other programs.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::safety::OsKind;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct BrowserExtension {
    /// `chrome`, `brave`, `edge`, `chromium`, `vivaldi`, `opera` or `firefox`.
    pub browser: &'static str,
    /// The profile folder name, such as `Default` or `Profile 1`.
    pub profile: String,
    pub id: String,
    pub name: String,
    pub version: String,
    /// Permissions and site patterns it holds, as the manifest states them.
    pub permissions: Vec<String>,
    /// The subset that reaches far.
    pub far_reaching: Vec<String>,
    /// False when Firefox lists it as turned off.
    pub enabled: bool,
    /// The manifest or list it was read from.
    pub source: PathBuf,
}

const MANIFEST_LIMIT: u64 = 4 * 1024 * 1024;
const FIREFOX_LIST_LIMIT: u64 = 64 * 1024 * 1024;

/// Permissions that give an extension a wide reach.
const FAR_REACHING: &[&str] = &[
    "<all_urls>",
    "debugger",
    "nativeMessaging",
    "proxy",
    "management",
    "cookies",
    "history",
    "clipboardRead",
    "desktopCapture",
    "webRequestBlocking",
    "privacy",
    "browsingData",
    "declarativeNetRequestWithHostAccess",
];

fn reaches_every_site(pattern: &str) -> bool {
    matches!(
        pattern,
        "<all_urls>" | "*://*/*" | "http://*/*" | "https://*/*" | "*://*/" | "file:///*"
    )
}

fn read_json(path: &Path, limit: u64) -> Option<Value> {
    let file = fs::File::open(path).ok()?;
    let mut text = String::new();
    file.take(limit).read_to_string(&mut text).ok()?;
    serde_json::from_str(&text).ok()
}

fn strings(value: Option<&Value>) -> Vec<String> {
    value
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn far_reaching(permissions: &[String]) -> Vec<String> {
    let mut found: Vec<String> = permissions
        .iter()
        .filter(|permission| {
            FAR_REACHING.contains(&permission.as_str()) || reaches_every_site(permission)
        })
        .cloned()
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Each Chromium-based browser and its folder of profiles.
fn chromium_roots(os: OsKind, home: &Path) -> Vec<(&'static str, PathBuf)> {
    let names: &[(&str, &str, &str, &str)] = &[
        // (browser, macOS, Linux, Windows)
        (
            "chrome",
            "Library/Application Support/Google/Chrome",
            ".config/google-chrome",
            "AppData/Local/Google/Chrome/User Data",
        ),
        (
            "brave",
            "Library/Application Support/BraveSoftware/Brave-Browser",
            ".config/BraveSoftware/Brave-Browser",
            "AppData/Local/BraveSoftware/Brave-Browser/User Data",
        ),
        (
            "edge",
            "Library/Application Support/Microsoft Edge",
            ".config/microsoft-edge",
            "AppData/Local/Microsoft/Edge/User Data",
        ),
        (
            "chromium",
            "Library/Application Support/Chromium",
            ".config/chromium",
            "AppData/Local/Chromium/User Data",
        ),
        (
            "vivaldi",
            "Library/Application Support/Vivaldi",
            ".config/vivaldi",
            "AppData/Local/Vivaldi/User Data",
        ),
        (
            "opera",
            "Library/Application Support/com.operasoftware.Opera",
            ".config/opera",
            "AppData/Roaming/Opera Software/Opera Stable",
        ),
    ];
    names
        .iter()
        .map(|(browser, macos, linux, windows)| {
            let relative = match os {
                OsKind::Macos => macos,
                OsKind::Linux => linux,
                OsKind::Windows => windows,
            };
            let path = relative
                .split('/')
                .fold(home.to_path_buf(), |path, part| path.join(part));
            (*browser, path)
        })
        .collect()
}

fn firefox_root(os: OsKind, home: &Path) -> PathBuf {
    let relative = match os {
        OsKind::Macos => "Library/Application Support/Firefox/Profiles",
        OsKind::Linux => ".mozilla/firefox",
        OsKind::Windows => "AppData/Roaming/Mozilla/Firefox/Profiles",
    };
    relative
        .split('/')
        .fold(home.to_path_buf(), |path, part| path.join(part))
}

fn sorted_entries(folder: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
        .map(|entry| entry.path())
        .collect();
    paths.sort();
    paths
}

/// A name such as `__MSG_appName__` is looked up in the default locale.
fn shown_name(manifest: &Value, folder: &Path) -> String {
    let raw = manifest
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();
    let Some(key) = raw
        .strip_prefix("__MSG_")
        .and_then(|rest| rest.strip_suffix("__"))
    else {
        return raw;
    };
    let locale = manifest
        .get("default_locale")
        .and_then(Value::as_str)
        .unwrap_or("en");
    let messages = folder.join("_locales").join(locale).join("messages.json");
    let Some(Value::Object(entries)) = read_json(&messages, MANIFEST_LIMIT) else {
        return raw;
    };
    entries
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))
        .and_then(|(_, entry)| entry.get("message"))
        .and_then(Value::as_str)
        .map_or(raw, str::to_string)
}

/// `1.10.2_0` sorts above `1.9.0_0`: each number counts as a number.
fn version_key(folder: &Path) -> Vec<u64> {
    folder
        .file_name()
        .map(|name| name.to_string_lossy().to_string())
        .unwrap_or_default()
        .split(['.', '_'])
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

fn chromium_extensions(browser: &'static str, root: &Path) -> Vec<BrowserExtension> {
    let mut found = Vec::new();
    // Opera keeps its profile at the top; the others in Default, Profile 1...
    let mut profiles = vec![root.to_path_buf()];
    profiles.extend(sorted_entries(root));
    for profile in profiles {
        let extensions = profile.join("Extensions");
        if !extensions.is_dir() {
            continue;
        }
        let profile_name = profile
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        for extension in sorted_entries(&extensions) {
            let id = extension
                .file_name()
                .map(|name| name.to_string_lossy().to_string())
                .unwrap_or_default();
            // One folder per installed version: the highest one is current.
            let Some(version_folder) = sorted_entries(&extension)
                .into_iter()
                .max_by_key(|folder| version_key(folder))
            else {
                continue;
            };
            let source = version_folder.join("manifest.json");
            let Some(manifest) = read_json(&source, MANIFEST_LIMIT) else {
                continue;
            };
            let mut permissions = strings(manifest.get("permissions"));
            permissions.extend(strings(manifest.get("host_permissions")));
            if let Some(scripts) = manifest.get("content_scripts").and_then(Value::as_array) {
                for script in scripts {
                    permissions.extend(strings(script.get("matches")));
                }
            }
            permissions.sort();
            permissions.dedup();
            found.push(BrowserExtension {
                browser,
                profile: profile_name.clone(),
                id,
                name: shown_name(&manifest, &version_folder),
                version: manifest
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                far_reaching: far_reaching(&permissions),
                permissions,
                enabled: true,
                source,
            });
        }
    }
    found
}

fn firefox_extensions(root: &Path) -> Vec<BrowserExtension> {
    let mut found = Vec::new();
    for profile in sorted_entries(root) {
        let source = profile.join("extensions.json");
        let Some(list) = read_json(&source, FIREFOX_LIST_LIMIT) else {
            continue;
        };
        let profile_name = profile
            .file_name()
            .map(|name| name.to_string_lossy().to_string())
            .unwrap_or_default();
        for addon in list
            .get("addons")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if addon.get("type").and_then(Value::as_str) != Some("extension") {
                continue;
            }
            // Parts of Firefox itself are not the person's extensions.
            let location = addon
                .get("location")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if matches!(
                location,
                "app-builtin" | "app-system-defaults" | "app-system-addons"
            ) {
                continue;
            }
            let granted = addon.get("userPermissions");
            let mut permissions = strings(granted.and_then(|value| value.get("permissions")));
            permissions.extend(strings(granted.and_then(|value| value.get("origins"))));
            permissions.sort();
            permissions.dedup();
            found.push(BrowserExtension {
                browser: "firefox",
                profile: profile_name.clone(),
                id: addon
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                name: addon
                    .get("defaultLocale")
                    .and_then(|locale| locale.get("name"))
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                version: addon
                    .get("version")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string(),
                far_reaching: far_reaching(&permissions),
                permissions,
                enabled: addon.get("active").and_then(Value::as_bool) != Some(false),
                source: source.clone(),
            });
        }
    }
    found
}

/// Every extension found for the person whose folder is `home`.
pub fn browser_extensions(os: OsKind, home: &Path) -> Vec<BrowserExtension> {
    let mut found = Vec::new();
    for (browser, root) in chromium_roots(os, home) {
        found.extend(chromium_extensions(browser, &root));
    }
    found.extend(firefox_extensions(&firefox_root(os, home)));
    found
}
