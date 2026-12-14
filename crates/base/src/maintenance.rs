//! Maintenance tasks: which ones this system has, and the ones that only
//! report. A task that changes something runs in the door (`act.rs`); the
//! reports here only read: unreadable preferences (the file is kept),
//! startup items whose program is gone, Spotlight's indexing state and a
//! disk check that repairs nothing.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::command;
use crate::persistence::{PersistenceItem, persistence_items};
use crate::safety::OsKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskKind {
    /// Changes something, after a preview and a confirmation.
    Change,
    /// Only reads and reports.
    Report,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MaintenanceTask {
    /// `quicklook-cache`, `dns-flush`, `compact-mail`, `compact-safari`,
    /// `compact-messages`, `preferences-check`, `login-items-check`,
    /// `spotlight-status` or `verify-disk`.
    pub id: &'static str,
    pub kind: TaskKind,
    /// Needs administrator rights: refused until the service exists.
    pub needs_admin: bool,
    /// The app that must be closed first, as the system names its process.
    pub requires_closed: Option<&'static str>,
}

const fn task(
    id: &'static str,
    kind: TaskKind,
    needs_admin: bool,
    requires_closed: Option<&'static str>,
) -> MaintenanceTask {
    MaintenanceTask {
        id,
        kind,
        needs_admin,
        requires_closed,
    }
}

const MACOS: &[MaintenanceTask] = &[
    task("quicklook-cache", TaskKind::Change, false, None),
    task("dns-flush", TaskKind::Change, true, None),
    task("compact-mail", TaskKind::Change, false, Some("Mail")),
    task("compact-safari", TaskKind::Change, false, Some("Safari")),
    task(
        "compact-messages",
        TaskKind::Change,
        false,
        Some("Messages"),
    ),
    task("preferences-check", TaskKind::Report, false, None),
    task("login-items-check", TaskKind::Report, false, None),
    task("spotlight-status", TaskKind::Report, false, None),
    task("verify-disk", TaskKind::Report, false, None),
    task("homebrew-cleanup", TaskKind::Change, false, None),
    task(
        "simulators-unavailable",
        TaskKind::Change,
        false,
        Some("Simulator"),
    ),
    task("time-machine-status", TaskKind::Report, false, None),
];
const WINDOWS: &[MaintenanceTask] = &[
    task("dns-flush", TaskKind::Change, false, None),
    task("login-items-check", TaskKind::Report, false, None),
];
const LINUX: &[MaintenanceTask] = &[
    task("dns-flush", TaskKind::Change, false, None),
    task("login-items-check", TaskKind::Report, false, None),
];

/// The tasks this system has. A task missing here is not offered.
pub fn maintenance_tasks(os: OsKind) -> &'static [MaintenanceTask] {
    match os {
        OsKind::Macos => MACOS,
        OsKind::Windows => WINDOWS,
        OsKind::Linux => LINUX,
    }
}

pub fn maintenance_task(os: OsKind, id: &str) -> Option<&'static MaintenanceTask> {
    maintenance_tasks(os).iter().find(|task| task.id == id)
}

/// Preference files under `home/Library/Preferences` that cannot be read as
/// a property list, with the reason. They are reported and kept.
pub fn unreadable_preferences(home: &Path) -> Vec<(PathBuf, String)> {
    let folder = home.join("Library").join("Preferences");
    let Ok(entries) = fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut found: Vec<(PathBuf, String)> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "plist")
                && fs::symlink_metadata(path).is_ok_and(|meta| meta.is_file())
        })
        .filter_map(|path| match plist::Value::from_file(&path) {
            Ok(_) => None,
            Err(error) => Some((path, error.to_string())),
        })
        .collect();
    found.sort();
    found
}

/// Startup items that name a program which is no longer there.
pub fn broken_login_items(os: OsKind, root: &Path, home: &Path) -> Vec<PersistenceItem> {
    persistence_items(os, root, home)
        .into_iter()
        .filter(|item| {
            item.target
                .as_ref()
                .is_some_and(|target| target.is_absolute() && fs::symlink_metadata(target).is_err())
        })
        .collect()
}

/// Where Homebrew is: Apple Silicon first, then Intel.
pub fn homebrew() -> Option<&'static str> {
    ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"]
        .into_iter()
        .find(|path| fs::symlink_metadata(path).is_ok())
}

fn read_lines(program: &str, args: &[&str], limit: u64) -> Result<String, String> {
    let ran = command::run(program, args, Duration::from_secs(limit), 256 * 1024)
        .map_err(|error| error.to_string())?;
    if ran.success {
        Ok(String::from_utf8_lossy(&ran.stdout).trim().to_string())
    } else {
        Err(String::from_utf8_lossy(&ran.stderr).trim().to_string())
    }
}

/// What `brew cleanup --dry-run` says it would remove, one line each.
pub fn homebrew_preview() -> Result<Vec<String>, String> {
    let Some(brew) = homebrew() else {
        return Err("Homebrew is not installed".to_string());
    };
    Ok(read_lines(brew, &["cleanup", "--dry-run"], 300)?
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

/// The devices in a `simctl list devices unavailable` listing: indented
/// lines, without the `==` and `--` headings.
pub fn unavailable_simulators(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter(|line| line.starts_with(' ') || line.starts_with('\t'))
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("--") && !line.starts_with("=="))
        .map(str::to_string)
        .collect()
}

/// The simulator devices Xcode no longer supports.
pub fn simulators_preview() -> Result<Vec<String>, String> {
    read_lines(
        "/usr/bin/xcrun",
        &["simctl", "list", "devices", "unavailable"],
        60,
    )
    .map(|listing| unavailable_simulators(&listing))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeMachineStatus {
    /// A backup is running now.
    pub running: bool,
    /// Local snapshots of the startup disk, shown for information only.
    pub snapshots: Vec<String>,
}

/// `Running = 1;` in the output of `tmutil status`.
pub fn backup_running(status: &str) -> Option<bool> {
    status.lines().find_map(|line| {
        let value = line.trim().strip_prefix("Running =")?;
        Some(value.trim().trim_end_matches(';').trim() != "0")
    })
}

/// Whether Time Machine is backing up, and the local snapshots of `/`.
/// Nothing is deleted: snapshots are Time Machine's own to remove.
pub fn time_machine_status() -> Result<TimeMachineStatus, String> {
    let status = read_lines("/usr/bin/tmutil", &["status"], 30)?;
    let running = backup_running(&status)
        .ok_or_else(|| "tmutil status did not say whether a backup runs".to_string())?;
    let snapshots = read_lines("/usr/bin/tmutil", &["listlocalsnapshots", "/"], 30)?
        .lines()
        .map(str::trim)
        .filter(|line| line.starts_with("com.apple."))
        .map(str::to_string)
        .collect();
    Ok(TimeMachineStatus { running, snapshots })
}

/// What `mdutil -s /` says of Spotlight's index for the startup disk.
pub fn spotlight_status() -> Result<String, String> {
    let ran = command::run(
        "/usr/bin/mdutil",
        &["-s", "/"],
        Duration::from_secs(30),
        64 * 1024,
    )
    .map_err(|error| error.to_string())?;
    let text = String::from_utf8_lossy(&ran.stdout).trim().to_string();
    if ran.success {
        Ok(text)
    } else {
        Err(String::from_utf8_lossy(&ran.stderr).trim().to_string())
    }
}

/// `diskutil verifyVolume /`: a check of the startup disk that repairs
/// nothing. True when the check passed; the output is kept either way.
pub fn verify_disk() -> Result<(bool, String), String> {
    let ran = command::run(
        "/usr/sbin/diskutil",
        &["verifyVolume", "/"],
        Duration::from_secs(1800),
        256 * 1024,
    )
    .map_err(|error| error.to_string())?;
    let mut text = String::from_utf8_lossy(&ran.stdout).trim().to_string();
    let errors = String::from_utf8_lossy(&ran.stderr).trim().to_string();
    if !errors.is_empty() {
        text = format!("{text}\n{errors}");
    }
    Ok((ran.success, text))
}
