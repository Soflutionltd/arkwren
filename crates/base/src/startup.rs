//! What starts with the session. macOS: launch agents (the person's own
//! in `~/Library/LaunchAgents`, and the computer's in `/Library`, listed
//! only). Linux: `~/.config/autostart` entries. Windows: the person's
//! Startup folder. An item is broken when the program it starts is an
//! absolute path that no longer exists.
//!
//! Disabling an item moves its file to the vault through the one door that
//! moves files: it no longer starts at the next session, and restoring it
//! from the history brings it back. An agent already running keeps running
//! until the session ends. Registry Run keys and system-wide items are
//! listed nowhere here yet; they need the privileged service.

use std::fs;
use std::path::{Path, PathBuf};

use crate::finders::Found;
use crate::plan::Disposal;
use crate::safety::{EnvMap, Grant, OsKind, host_os, user_environment};

/// One item that starts with the session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupItem {
    /// The launch agent label, or the file name.
    pub name: String,
    pub path: PathBuf,
    /// The program it starts, when the file names one.
    pub program: Option<String>,
    /// The program is an absolute path that does not exist.
    pub broken: bool,
    /// In the person's own folder: it can be disabled here.
    pub own: bool,
    /// The file says it is already disabled.
    pub disabled: bool,
}

fn home_of(env: &EnvMap) -> Option<PathBuf> {
    user_environment(host_os(), env)
        .get("HOME")
        .map(PathBuf::from)
}

/// The folders read, each with whether it is the person's own.
fn folders(env: &EnvMap) -> Vec<(PathBuf, bool)> {
    let os = host_os();
    let resolved = user_environment(os, env);
    let Some(home) = home_of(env) else {
        return Vec::new();
    };
    match os {
        OsKind::Macos => vec![
            (home.join("Library").join("LaunchAgents"), true),
            (PathBuf::from("/Library/LaunchAgents"), false),
            (PathBuf::from("/Library/LaunchDaemons"), false),
        ],
        OsKind::Linux => {
            let config = resolved
                .get("XDG_CONFIG_HOME")
                .map_or_else(|| home.join(".config"), PathBuf::from);
            vec![(config.join("autostart"), true)]
        }
        OsKind::Windows => resolved
            .get("APPDATA")
            .map(|appdata| {
                vec![(
                    ["Microsoft", "Windows", "Start Menu", "Programs", "Startup"]
                        .iter()
                        .fold(PathBuf::from(appdata), |path, part| path.join(part)),
                    true,
                )]
            })
            .unwrap_or_default(),
    }
}

/// Every startup item, sorted by name.
pub fn startup_items(env: &EnvMap) -> Vec<StartupItem> {
    let os = host_os();
    let mut items = Vec::new();
    for (folder, own) in folders(env) {
        let Ok(read) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            if !fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
                continue;
            }
            let item = match os {
                OsKind::Macos => launch_agent(&path, own),
                OsKind::Linux => desktop_entry(&path, own),
                OsKind::Windows => Some(plain_item(&path, own)),
            };
            items.extend(item);
        }
    }
    items.sort_by(|left, right| {
        left.name
            .to_lowercase()
            .cmp(&right.name.to_lowercase())
            .then(left.path.cmp(&right.path))
    });
    items
}

fn missing(program: Option<&str>) -> bool {
    program.is_some_and(|program| {
        Path::new(program).is_absolute() && fs::symlink_metadata(program).is_err()
    })
}

fn launch_agent(path: &Path, own: bool) -> Option<StartupItem> {
    if path
        .extension()
        .is_none_or(|extension| extension != "plist")
    {
        return None;
    }
    let dict = plist::Value::from_file(path).ok()?.into_dictionary()?;
    let name = dict
        .get("Label")
        .and_then(plist::Value::as_string)
        .map_or_else(|| file_stem(path), str::to_string);
    let program = dict
        .get("Program")
        .and_then(plist::Value::as_string)
        .or_else(|| {
            dict.get("ProgramArguments")?
                .as_array()?
                .first()?
                .as_string()
        })
        .map(str::to_string);
    let disabled = dict
        .get("Disabled")
        .and_then(plist::Value::as_boolean)
        .unwrap_or(false);
    Some(StartupItem {
        broken: missing(program.as_deref()),
        name,
        path: path.to_path_buf(),
        program,
        own,
        disabled,
    })
}

/// A freedesktop.org autostart entry: `Exec=` names the program, and
/// `Hidden=true` disables it.
fn desktop_entry(path: &Path, own: bool) -> Option<StartupItem> {
    if path
        .extension()
        .is_none_or(|extension| extension != "desktop")
    {
        return None;
    }
    let text = fs::read_to_string(path).ok()?;
    let mut name = None;
    let mut program = None;
    let mut disabled = false;
    let mut in_entry = false;
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            in_entry = line == "[Desktop Entry]";
            continue;
        }
        if !in_entry {
            continue;
        }
        if let Some(value) = line.strip_prefix("Name=") {
            name.get_or_insert_with(|| value.to_string());
        } else if let Some(value) = line.strip_prefix("Exec=") {
            program = value.split_whitespace().next().map(str::to_string);
        } else if line == "Hidden=true" {
            disabled = true;
        }
    }
    Some(StartupItem {
        broken: missing(program.as_deref()),
        name: name.unwrap_or_else(|| file_stem(path)),
        path: path.to_path_buf(),
        program,
        own,
        disabled,
    })
}

fn plain_item(path: &Path, own: bool) -> StartupItem {
    StartupItem {
        name: file_stem(path),
        path: path.to_path_buf(),
        program: None,
        broken: false,
        own,
        disabled: false,
    }
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// The items to disable, as found items going to the vault. Only the
/// person's own items; broken ones are suggested.
pub fn startup_disable(items: &[StartupItem]) -> Vec<Found> {
    items
        .iter()
        .filter(|item| item.own)
        .filter_map(|item| {
            Some(Found {
                rule: "startup.disable".to_string(),
                path: item.path.clone(),
                scope: item.path.parent()?.to_path_buf(),
                disposal: Disposal::Vault,
                grant: Grant::Chosen,
                requires_closed: Vec::new(),
                suggested: item.broken,
            })
        })
        .collect()
}
