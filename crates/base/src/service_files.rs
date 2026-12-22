//! The few files the background service keeps: the result of the last
//! scheduled scan, and the place of its local socket.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::EnvMap;
use crate::internal_files;
use crate::settings::Places;

/// What a scheduled scan found. It never acts on it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScheduledReport {
    pub at: SystemTime,
    pub items: u64,
    pub bytes: u64,
    /// Files in which the malware rules found something; `None` when the
    /// scan did not look for malware (no rule pack installed).
    pub threats: Option<u64>,
    /// Files the malware rules looked at.
    pub scanned: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    at: u64,
    items: u64,
    bytes: u64,
    #[serde(default)]
    threats: Option<u64>,
    #[serde(default)]
    scanned: u64,
}

fn report_file(places: &Places) -> PathBuf {
    places.data_dir.join("scheduled-report.json")
}

/// Counts the unified inventory, saves that as the last analysis and
/// removes nothing. The scheduled scan and the home screen both use it.
pub fn analyse_and_report(
    env: &EnvMap,
    places: &Places,
    now: SystemTime,
) -> Result<ScheduledReport, String> {
    analyse_until(env, places, now, &|| false)
}

pub fn analyse_until(
    env: &EnvMap,
    places: &Places,
    now: SystemTime,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<ScheduledReport, String> {
    let report = build_report(env, places, now, cancelled)?;
    save_scheduled_report(places, &report)?;
    Ok(report)
}

pub fn build_report(
    env: &EnvMap,
    places: &Places,
    now: SystemTime,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<ScheduledReport, String> {
    let plan = crate::inventory_plan(env, places, &[], now, cancelled)?;
    Ok(ScheduledReport::from_plan(&plan))
}

impl ScheduledReport {
    /// Count only items the review can actually offer.
    pub fn from_plan(plan: &crate::Plan) -> Self {
        let mut report = Self {
            at: plan.created_at,
            items: 0,
            bytes: 0,
            threats: None,
            scanned: 0,
        };
        for item in plan.candidates() {
            if item.disposal == crate::Disposal::Trash
                && !(crate::needs_closed_apps(&item.category) && item.requires_closed.is_empty())
            {
                report.items += 1;
                report.bytes = report.bytes.saturating_add(item.bytes);
            }
        }
        report
    }
}

pub fn save_scheduled_report(places: &Places, report: &ScheduledReport) -> Result<(), String> {
    let stored = Stored {
        at: report
            .at
            .duration_since(UNIX_EPOCH)
            .map_err(|error| error.to_string())?
            .as_secs(),
        items: report.items,
        bytes: report.bytes,
        threats: report.threats,
        scanned: report.scanned,
    };
    let text = serde_json::to_string(&stored).map_err(|error| error.to_string())?;
    internal_files::rewrite_atomically(&report_file(places), &text)
        .map_err(|error| error.to_string())
}

/// The last report, `None` when no scheduled scan has run. A report that
/// cannot be read is an error, not an absent report.
pub fn load_scheduled_report(places: &Places) -> Result<Option<ScheduledReport>, String> {
    let Some(bytes) =
        internal_files::read_bytes(&report_file(places)).map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let stored: Stored = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    Ok(Some(ScheduledReport {
        at: UNIX_EPOCH + Duration::from_secs(stored.at),
        items: stored.items,
        bytes: stored.bytes,
        threats: stored.threats,
        scanned: stored.scanned,
    }))
}

/// Readies the place of the service's socket: its folder exists and a
/// socket left by a previous run is gone.
#[cfg(unix)]
pub fn prepare_socket_place(path: &Path) -> Result<(), String> {
    internal_files::prepare_socket_place(path).map_err(|error| error.to_string())
}

#[cfg(unix)]
pub fn set_socket_access(path: &Path, everyone: bool) -> Result<(), String> {
    internal_files::set_socket_access(path, everyone).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
pub fn prepare_socket_place(_path: &Path) -> Result<(), String> {
    Err("local sockets are only prepared on Unix".to_string())
}

#[cfg(not(unix))]
pub fn set_socket_access(_path: &Path, _everyone: bool) -> Result<(), String> {
    Err("local sockets are only prepared on Unix".to_string())
}
