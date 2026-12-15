//! Installed applications on macOS: the inventory, removing an app,
//! resetting it, and the files a removed app left behind. An app bundle is
//! proposed only directly in `/Applications` or `~/Applications`, never an
//! Apple app. Leftovers are proposed only once the app is proven gone: no
//! bundle with its identifier or its vendor in the app folders and none in
//! the Spotlight index. A match on the exact identifier is certain; a match
//! on the app's name is marked uncertain and never selected for the person.
//!
//! Other systems: the inventory is empty. Their uninstallers are the
//! system's own (package managers, Windows settings) and are left to them.

use std::collections::BTreeSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::command;
use crate::finders::Found;
use crate::plan::Disposal;
use crate::safety::{
    EnvMap, Grant, OsKind, Presence, Probe, host_os, may_treat_as_uninstalled, presence_from_probe,
    user_environment,
};

/// One installed app.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledApp {
    pub name: String,
    pub path: PathBuf,
    /// `CFBundleIdentifier`.
    pub bundle_id: Option<String>,
    /// `CFBundleExecutable`: the program name that must be closed.
    pub executable: Option<String>,
    pub version: Option<String>,
    /// In a system folder or named `com.apple.*`: never removed here.
    pub apple: bool,
    /// The folder it sits in.
    pub folder: PathBuf,
}

/// Where apps are looked for. Only the first two may hold an app this
/// program removes; the others only prove an app is there.
pub(crate) fn app_folders(home: &Path) -> [PathBuf; 4] {
    [
        PathBuf::from("/Applications"),
        home.join("Applications"),
        PathBuf::from("/Applications/Utilities"),
        PathBuf::from("/System/Applications"),
    ]
}

/// Every `.app` bundle directly in the app folders, sorted by name.
pub fn installed_apps(env: &EnvMap) -> Vec<InstalledApp> {
    if host_os() != OsKind::Macos {
        return Vec::new();
    }
    let Some(home) = home_of(env) else {
        return Vec::new();
    };
    let mut apps = Vec::new();
    for folder in app_folders(&home) {
        apps.extend(apps_in(&folder));
    }
    apps.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then(left.path.cmp(&right.path))
    });
    apps
}

/// The `.app` bundles directly in `folder`.
pub fn apps_in(folder: &Path) -> Vec<InstalledApp> {
    read_apps(folder).map(|(apps, _)| apps).unwrap_or_default()
}

/// Report incomplete enumeration separately. Missing information must never
/// count as evidence that another copy of an app is gone.
pub(crate) fn read_apps(folder: &Path) -> io::Result<(Vec<InstalledApp>, bool)> {
    let read = fs::read_dir(folder)?;
    let mut complete = true;
    let mut apps = Vec::new();
    for entry in read {
        let Ok(entry) = entry else {
            complete = false;
            continue;
        };
        let path = entry.path();
        let is_bundle = path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("app"));
        if !is_bundle {
            continue;
        }
        let Ok(meta) = fs::symlink_metadata(&path) else {
            complete = false;
            continue;
        };
        if !meta.is_dir() {
            complete &= !meta.is_symlink();
            continue;
        }
        let info = read_info(&path.join("Contents").join("Info.plist"));
        let name = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
            .unwrap_or_default();
        let bundle_id = info
            .as_ref()
            .and_then(|dict| text(dict, "CFBundleIdentifier"));
        complete &= bundle_id.is_some();
        let apple = folder.starts_with("/System")
            || bundle_id
                .as_deref()
                .is_some_and(|id| id.to_ascii_lowercase().starts_with("com.apple."));
        apps.push(InstalledApp {
            name,
            executable: info
                .as_ref()
                .and_then(|dict| text(dict, "CFBundleExecutable")),
            version: info
                .as_ref()
                .and_then(|dict| text(dict, "CFBundleShortVersionString")),
            bundle_id,
            apple,
            path,
            folder: folder.to_path_buf(),
        });
    }
    Ok((apps, complete))
}

fn read_info(path: &Path) -> Option<plist::Dictionary> {
    plist::Value::from_file(path).ok()?.into_dictionary()
}

fn text(dict: &plist::Dictionary, key: &str) -> Option<String> {
    dict.get(key)?
        .as_string()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
}

fn home_of(env: &EnvMap) -> Option<PathBuf> {
    user_environment(host_os(), env)
        .get("HOME")
        .map(PathBuf::from)
}

/// Why an app cannot be removed or reset here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppRefusal {
    /// An Apple app, part of the system.
    Apple,
    /// Not directly in `/Applications` or `~/Applications`.
    Place,
    /// No program name to check that it is closed.
    NoExecutable,
    /// No usable bundle identifier.
    NoIdentifier,
}

/// The app bundle as a found item, to the trash, with the app closed first.
pub fn app_removal(app: &InstalledApp, env: &EnvMap) -> Result<Found, AppRefusal> {
    if app.apple {
        return Err(AppRefusal::Apple);
    }
    let home = home_of(env).ok_or(AppRefusal::Place)?;
    let removable = [PathBuf::from("/Applications"), home.join("Applications")];
    if !removable.contains(&app.folder) || app.path.parent() != Some(app.folder.as_path()) {
        return Err(AppRefusal::Place);
    }
    let executable = app.executable.clone().ok_or(AppRefusal::NoExecutable)?;
    Ok(Found {
        rule: "app.remove".to_string(),
        path: app.path.clone(),
        scope: app.folder.clone(),
        disposal: Disposal::Trash,
        grant: Grant::App,
        requires_closed: vec![executable],
        suggested: false,
    })
}

/// Folders of the home where an app keeps its files, each with how the
/// identifier becomes a name there.
const BY_ID: &[(&str, &str)] = &[
    ("Library/Application Support", ""),
    ("Library/Caches", ""),
    ("Library/Preferences", ".plist"),
    ("Library/Containers", ""),
    ("Library/Saved Application State", ".savedState"),
    ("Library/Logs", ""),
    ("Library/HTTPStorages", ""),
    ("Library/WebKit", ""),
];

/// Folders where an app may use its plain name instead.
const BY_NAME: &[&str] = &[
    "Library/Application Support",
    "Library/Caches",
    "Library/Logs",
];

/// The files an app keeps in the home, by its exact identifier (certain)
/// and by its name (uncertain, only when `name` is given).
fn files_of(home: &Path, bundle_id: &str, name: Option<&str>) -> Vec<(PathBuf, bool)> {
    let mut found = Vec::new();
    for (folder, suffix) in BY_ID {
        let path = home.join(folder).join(format!("{bundle_id}{suffix}"));
        if fs::symlink_metadata(&path).is_ok() {
            found.push((path, true));
        }
    }
    if let Some(name) = name.filter(|name| plain_name(name)) {
        for folder in BY_NAME {
            let path = home.join(folder).join(name);
            if fs::symlink_metadata(&path).is_ok() {
                found.push((path, false));
            }
        }
    }
    found
}

/// A name that stays one path component and is not a vendor shared by
/// several apps.
fn plain_name(name: &str) -> bool {
    name.chars().count() >= 3
        && !name.starts_with('.')
        && !name.contains(['/', '\\', ':', '\0'])
        && ![
            "Apple",
            "Google",
            "Microsoft",
            "Adobe",
            "JetBrains",
            "Mozilla",
        ]
        .iter()
        .any(|vendor| name.eq_ignore_ascii_case(vendor))
}

/// A reverse-DNS identifier: at least three labels of letters, digits, `-`
/// or `_`. Only such names are looked up, so a query never carries anything
/// else.
pub fn looks_like_bundle_id(text: &str) -> bool {
    let labels: Vec<&str> = text.split('.').collect();
    labels.len() >= 3
        && text.len() <= 200
        && labels.iter().all(|label| {
            !label.is_empty()
                && label
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
}

/// Asks Spotlight for any bundle with this identifier: `Ok(true)` when one
/// is indexed, an error when Spotlight cannot answer.
pub fn spotlight_has(bundle_id: &str) -> io::Result<bool> {
    if !looks_like_bundle_id(bundle_id) {
        return Err(io::Error::other("not a bundle identifier"));
    }
    let query = format!("kMDItemCFBundleIdentifier == \"{bundle_id}\"");
    let ran = command::run(
        "/usr/bin/mdfind",
        &[&query],
        Duration::from_secs(20),
        64 * 1024,
    )?;
    if !ran.success {
        return Err(io::Error::other("mdfind failed"));
    }
    Ok(ran.stdout.iter().any(|byte| !byte.is_ascii_whitespace()))
}

fn vendor(id: &str) -> String {
    id.to_ascii_lowercase()
        .split('.')
        .take(2)
        .collect::<Vec<_>>()
        .join(".")
}

/// Whether `bundle_id` still belongs to an app here. Absent only when no
/// installed app has it nor shares its vendor (the first two labels, so a
/// helper of an installed suite stays), and `indexed` (Spotlight in the
/// program, a stand-in in tests) finds none.
pub fn presence(
    bundle_id: &str,
    installed: &[InstalledApp],
    indexed: &dyn Fn(&str) -> io::Result<bool>,
) -> Presence {
    let wanted = vendor(bundle_id);
    let held = installed.iter().any(|app| {
        app.bundle_id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(bundle_id) || vendor(id) == wanted)
    });
    if held {
        return Presence::Present;
    }
    presence_from_probe(match indexed(bundle_id) {
        Ok(found) => Probe::Value(found),
        Err(_) => Probe::Failed,
    })
}

/// What a removed app left, once it is proven gone. The exact identifier
/// gives certain items, suggested; the name gives uncertain ones, never
/// suggested. An error says why nothing is proposed.
pub fn leftovers(
    bundle_id: &str,
    name: Option<&str>,
    env: &EnvMap,
    installed: &[InstalledApp],
    indexed: &dyn Fn(&str) -> io::Result<bool>,
) -> Result<Vec<Found>, Presence> {
    if host_os() != OsKind::Macos || !looks_like_bundle_id(bundle_id) {
        return Err(Presence::Unknown);
    }
    let found = presence(bundle_id, installed, indexed);
    if !may_treat_as_uninstalled(found) {
        return Err(found);
    }
    let name_in_use = name.is_some_and(|name| {
        installed
            .iter()
            .any(|app| app.name.eq_ignore_ascii_case(name))
    });
    if name_in_use {
        return Err(Presence::Present);
    }
    let home = home_of(env).ok_or(Presence::Unknown)?;
    Ok(found_files(&home, bundle_id, name, "app.leftover", None))
}

/// The files of an installed app, to start it afresh: its identifier only,
/// none suggested, the app closed first.
pub fn reset_files(app: &InstalledApp, env: &EnvMap) -> Result<Vec<Found>, AppRefusal> {
    if app.apple {
        return Err(AppRefusal::Apple);
    }
    let executable = app.executable.clone().ok_or(AppRefusal::NoExecutable)?;
    let bundle_id = app
        .bundle_id
        .as_deref()
        .filter(|id| looks_like_bundle_id(id))
        .ok_or(AppRefusal::NoIdentifier)?;
    let home = home_of(env).ok_or(AppRefusal::Place)?;
    let mut found = found_files(&home, bundle_id, None, "app.reset", Some(executable));
    for item in &mut found {
        item.suggested = false;
    }
    Ok(found)
}

fn found_files(
    home: &Path,
    bundle_id: &str,
    name: Option<&str>,
    certain_rule: &str,
    closed: Option<String>,
) -> Vec<Found> {
    files_of(home, bundle_id, name)
        .into_iter()
        .filter_map(|(path, certain)| {
            let scope = path.parent()?.to_path_buf();
            Some(Found {
                rule: if certain {
                    certain_rule
                } else {
                    "app.uncertain"
                }
                .to_string(),
                path,
                scope,
                disposal: Disposal::Trash,
                grant: Grant::Chosen,
                requires_closed: closed.iter().cloned().collect(),
                suggested: certain,
            })
        })
        .collect()
}

/// Identifiers in the home's `Library` that no installed app has and
/// Spotlight does not know: what removed apps left. Apple's own are never
/// listed, and none is selected for the person: an app kept on another disk
/// can escape both tests.
pub fn orphans(
    env: &EnvMap,
    installed: &[InstalledApp],
    indexed: &dyn Fn(&str) -> io::Result<bool>,
) -> Vec<Found> {
    if host_os() != OsKind::Macos {
        return Vec::new();
    }
    let Some(home) = home_of(env) else {
        return Vec::new();
    };
    let mut ids = BTreeSet::new();
    for (folder, suffix) in BY_ID {
        let Ok(read) = fs::read_dir(home.join(folder)) else {
            continue;
        };
        for entry in read.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let id = name.strip_suffix(suffix).unwrap_or(&name);
            if looks_like_bundle_id(id) && !id.to_ascii_lowercase().starts_with("com.apple.") {
                ids.insert(id.to_string());
            }
        }
    }
    let mut found = Vec::new();
    for id in ids {
        if may_treat_as_uninstalled(presence(&id, installed, indexed)) {
            found.extend(found_files(&home, &id, None, "app.orphan", None));
        }
    }
    for item in &mut found {
        item.suggested = false;
    }
    found
}

/// When the app was last opened, as Spotlight records it.
pub fn last_used(app: &Path) -> Option<SystemTime> {
    let path = app.to_str()?;
    let ran = command::run(
        "/usr/bin/mdls",
        &["-raw", "-name", "kMDItemLastUsedDate", path],
        Duration::from_secs(10),
        256,
    )
    .ok()?;
    if !ran.success || ran.cut {
        return None;
    }
    parse_spotlight_date(std::str::from_utf8(&ran.stdout).ok()?)
}

/// `2026-11-02 10:11:12 +0000`, as `mdls` prints a date.
pub fn parse_spotlight_date(text: &str) -> Option<SystemTime> {
    let mut parts = text.trim().split(' ');
    let (date, time, zone) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() {
        return None;
    }
    let numbers = |text: &str, separator: char| -> Option<Vec<i64>> {
        text.split(separator)
            .map(|part| part.parse::<i64>().ok())
            .collect()
    };
    let [year, month, day] = numbers(date, '-')?[..] else {
        return None;
    };
    let [hour, minute, second] = numbers(time, ':')?[..] else {
        return None;
    };
    let sign = match zone.as_bytes().first()? {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    let offset: i64 = zone.get(1..)?.parse().ok()?;
    let offset = sign * ((offset / 100) * 3600 + (offset % 100) * 60);
    let valid = (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && (0..24).contains(&hour)
        && (0..60).contains(&minute)
        && (0..=60).contains(&second);
    if !valid {
        return None;
    }
    // Days since 1970-01-01, by Howard Hinnant's civil-days method.
    let shifted = if month <= 2 { year - 1 } else { year };
    let era = shifted.div_euclid(400);
    let year_of_era = shifted - era * 400;
    let month_index = (month + 9) % 12;
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let seconds = days * 86_400 + hour * 3600 + minute * 60 + second - offset;
    Some(UNIX_EPOCH + Duration::from_secs(u64::try_from(seconds).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spotlight_dates_are_read_in_universal_time() {
        let date = parse_spotlight_date("2026-11-02 10:11:12 +0000\n").expect("date");
        assert_eq!(
            date.duration_since(UNIX_EPOCH).expect("after").as_secs(),
            1_793_614_272
        );
        let east = parse_spotlight_date("2026-11-02 12:11:12 +0200").expect("date");
        assert_eq!(east, date);
        let leap = parse_spotlight_date("2024-02-29 00:00:00 +0000").expect("date");
        assert_eq!(
            leap.duration_since(UNIX_EPOCH).expect("after").as_secs(),
            1_709_164_800
        );
        assert!(parse_spotlight_date("(null)").is_none());
        assert!(parse_spotlight_date("2026-13-02 10:11:12 +0000").is_none());
    }

    #[test]
    fn only_reverse_dns_names_are_looked_up() {
        assert!(looks_like_bundle_id("com.example.Editor"));
        assert!(looks_like_bundle_id("org.example.tool-helper_2"));
        assert!(!looks_like_bundle_id("example.com"));
        assert!(!looks_like_bundle_id("com.example.\" || true"));
        assert!(!looks_like_bundle_id("com..example"));
    }

    #[test]
    fn a_vendor_still_installed_keeps_its_helpers() {
        let app = InstalledApp {
            name: "Editor".to_string(),
            path: PathBuf::from("/Applications/Editor.app"),
            bundle_id: Some("com.example.editor".to_string()),
            executable: Some("Editor".to_string()),
            version: None,
            apple: false,
            folder: PathBuf::from("/Applications"),
        };
        let nothing = |_: &str| Ok(false);
        let broken = |_: &str| Err(io::Error::other("off"));
        let found = |_: &str| Ok(true);
        let installed = std::slice::from_ref(&app);
        assert_eq!(
            presence("com.example.editor-helper", installed, &nothing),
            Presence::Present
        );
        assert_eq!(
            presence("org.other.tool", installed, &nothing),
            Presence::Absent
        );
        assert_eq!(
            presence("org.other.tool", installed, &broken),
            Presence::Unknown
        );
        assert_eq!(
            presence("org.other.tool", installed, &found),
            Presence::Present
        );
    }
}
