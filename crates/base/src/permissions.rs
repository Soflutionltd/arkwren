//! What macOS apps were allowed or refused: camera, microphone, full disk
//! access, screen recording and the rest. Read only, from the consent
//! databases (`TCC.db`) through `/usr/bin/sqlite3 -readonly`; reading them
//! needs full disk access, and a database that cannot be read is reported,
//! never guessed. The `access` table layout read here is the one of macOS 11
//! and later (`auth_value`).

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::command;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Decision {
    Denied,
    Unknown,
    Allowed,
    /// Partial access, such as a choice of photos.
    Limited,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct AppPermission {
    /// The service as macOS names it, such as `kTCCServiceCamera`.
    pub service: String,
    /// A short stable name for it, such as `camera`, or `other`.
    pub kind: &'static str,
    /// A bundle identifier, or a program path when `is_path`.
    pub client: String,
    pub is_path: bool,
    pub decision: Decision,
    /// Seconds since 1970 when the decision was last changed.
    pub changed: Option<i64>,
    /// A permission that lets a program watch or act widely.
    pub sensitive: bool,
    /// The database it was read from.
    pub source: PathBuf,
}

/// A database that exists but could not be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unreadable {
    pub source: PathBuf,
    pub reason: String,
}

const KINDS: &[(&str, &str, bool)] = &[
    ("kTCCServiceCamera", "camera", true),
    ("kTCCServiceMicrophone", "microphone", true),
    ("kTCCServiceSystemPolicyAllFiles", "full-disk-access", true),
    ("kTCCServiceAccessibility", "accessibility", true),
    ("kTCCServiceScreenCapture", "screen-recording", true),
    ("kTCCServiceListenEvent", "input-monitoring", true),
    ("kTCCServicePostEvent", "keyboard-control", true),
    ("kTCCServiceAppleEvents", "automation", false),
    ("kTCCServiceAddressBook", "contacts", false),
    ("kTCCServiceCalendar", "calendar", false),
    ("kTCCServiceReminders", "reminders", false),
    ("kTCCServicePhotos", "photos", false),
    (
        "kTCCServiceSystemPolicyDesktopFolder",
        "desktop-folder",
        false,
    ),
    (
        "kTCCServiceSystemPolicyDocumentsFolder",
        "documents-folder",
        false,
    ),
    (
        "kTCCServiceSystemPolicyDownloadsFolder",
        "downloads-folder",
        false,
    ),
    (
        "kTCCServiceSystemPolicyRemovableVolumes",
        "removable-volumes",
        false,
    ),
    (
        "kTCCServiceSystemPolicyNetworkVolumes",
        "network-volumes",
        false,
    ),
    ("kTCCServiceBluetoothAlways", "bluetooth", false),
    ("kTCCServiceDeveloperTool", "developer-tool", false),
];

#[derive(Deserialize)]
struct Row {
    service: String,
    client: String,
    client_type: i64,
    auth_value: i64,
    last_modified: Option<i64>,
}

const QUERY: &str = "SELECT service, client, client_type, auth_value, last_modified FROM access ORDER BY service, client";

fn read_one(source: &Path) -> Result<Vec<AppPermission>, String> {
    let Some(text) = source.to_str() else {
        return Err("the path is not valid text".to_string());
    };
    let ran = command::run(
        "/usr/bin/sqlite3",
        &["-readonly", "-json", text, QUERY],
        Duration::from_secs(20),
        16 * 1024 * 1024,
    )
    .map_err(|error| error.to_string())?;
    if !ran.success {
        return Err(String::from_utf8_lossy(&ran.stderr).trim().to_string());
    }
    if ran.cut {
        return Err("the list is larger than expected".to_string());
    }
    let output = String::from_utf8_lossy(&ran.stdout);
    if output.trim().is_empty() {
        return Ok(Vec::new());
    }
    let rows: Vec<Row> = serde_json::from_str(&output).map_err(|error| error.to_string())?;
    rows.into_iter()
        .map(|row| {
            let decision = match row.auth_value {
                0 => Decision::Denied,
                1 => Decision::Unknown,
                2 => Decision::Allowed,
                3 => Decision::Limited,
                other => return Err(format!("unknown decision {other} for {}", row.client)),
            };
            let (kind, sensitive) = KINDS
                .iter()
                .find(|(service, _, _)| *service == row.service)
                .map_or(("other", false), |(_, kind, sensitive)| (*kind, *sensitive));
            Ok(AppPermission {
                kind,
                sensitive,
                service: row.service,
                client: row.client,
                is_path: row.client_type == 1,
                decision,
                changed: row.last_modified,
                source: source.to_path_buf(),
            })
        })
        .collect()
}

/// The decisions of the person's database under `home` and of the
/// all-users database under `root`. A missing database is skipped; one that
/// cannot be read is returned apart, with the reason.
pub fn app_permissions(root: &Path, home: &Path) -> (Vec<AppPermission>, Vec<Unreadable>) {
    let tail = Path::new("Library")
        .join("Application Support")
        .join("com.apple.TCC")
        .join("TCC.db");
    let mut found = Vec::new();
    let mut unreadable = Vec::new();
    for source in [home.join(&tail), root.join(&tail)] {
        if !source.is_file() {
            continue;
        }
        match read_one(&source) {
            Ok(mut rows) => found.append(&mut rows),
            Err(reason) => unreadable.push(Unreadable { source, reason }),
        }
    }
    found.sort();
    (found, unreadable)
}
