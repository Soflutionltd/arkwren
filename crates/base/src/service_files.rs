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

/// Historical display data only. No selection, token, identity or executable plan.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewGroup {
    pub rule: String,
    pub bytes: u64,
    pub files: Vec<(String, u64)>,
}

#[derive(Debug)]
pub struct SavedReview {
    pub report: ScheduledReport,
    pub groups: Vec<ReviewGroup>,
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
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    groups: Vec<ReviewGroup>,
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
    let plan = crate::inventory_plan(env, places, &[], now, cancelled)?;
    let report = ScheduledReport::from_plan(&plan);
    if cancelled() {
        return Err("analysis cancelled".into());
    }
    save_review(places, &report, &plan)?;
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
            if reviewable(item) {
                report.items += 1;
                report.bytes = report.bytes.saturating_add(item.bytes);
            }
        }
        report
    }
}

pub fn save_scheduled_report(places: &Places, report: &ScheduledReport) -> Result<(), String> {
    write_report(places, report, Vec::new()).map(drop)
}

pub fn save_review(
    places: &Places,
    report: &ScheduledReport,
    plan: &crate::Plan,
) -> Result<Vec<ReviewGroup>, String> {
    let mut groups = std::collections::BTreeMap::new();
    for item in plan.candidates().iter().filter(|item| reviewable(item)) {
        let path = item.path.as_ref().ok_or("missing review path")?;
        let group = groups.entry(&item.rule).or_insert_with(|| ReviewGroup {
            rule: item.rule.clone(),
            bytes: 0,
            files: Vec::new(),
        });
        group.bytes = group.bytes.saturating_add(item.bytes);
        group.files.push((path.clone(), item.bytes));
    }
    let mut groups = groups.into_values().collect::<Vec<_>>();
    groups.sort_by_key(|group| std::cmp::Reverse(group.bytes));
    for group in &mut groups {
        group.files.sort_by_key(|file| std::cmp::Reverse(file.1));
    }
    write_report(places, report, groups)
}

fn reviewable(item: &crate::Candidate) -> bool {
    item.disposal == crate::Disposal::Trash
        && !(crate::needs_closed_apps(&item.category) && item.requires_closed.is_empty())
}

fn write_report(
    places: &Places,
    report: &ScheduledReport,
    groups: Vec<ReviewGroup>,
) -> Result<Vec<ReviewGroup>, String> {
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
        groups,
    };
    stored.validate()?;
    let text = serde_json::to_string(&stored).map_err(|error| error.to_string())?;
    internal_files::rewrite_private(&report_file(places), text.as_bytes())
        .map_err(|error| error.to_string())?;
    Ok(stored.groups)
}

impl Stored {
    fn validate(&self) -> Result<(), String> {
        if self.groups.is_empty() {
            return Ok(());
        } // Legacy summary
        let mut bytes = 0u64;
        let mut count = 0u64;
        for group in &self.groups {
            if group.files.is_empty()
                || group
                    .files
                    .iter()
                    .fold(0u64, |sum, file| sum.saturating_add(file.1))
                    != group.bytes
            {
                return Err("invalid review group".into());
            }
            bytes = bytes.saturating_add(group.bytes);
            count += group.files.len() as u64;
        }
        if count != self.items || bytes != self.bytes {
            return Err("inconsistent review totals".into());
        }
        Ok(())
    }
}

/// The last report, `None` when no scheduled scan has run. A report that
/// cannot be read is an error, not an absent report.
pub fn load_scheduled_report(places: &Places) -> Result<Option<ScheduledReport>, String> {
    Ok(load_review(places)?.map(|review| review.report))
}

pub fn load_review(places: &Places) -> Result<Option<SavedReview>, String> {
    let Some(bytes) =
        internal_files::read_bytes(&report_file(places)).map_err(|error| error.to_string())?
    else {
        return Ok(None);
    };
    let stored: Stored = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
    stored.validate()?;
    Ok(Some(SavedReview {
        groups: stored.groups,
        report: ScheduledReport {
            at: UNIX_EPOCH
                .checked_add(Duration::from_secs(stored.at))
                .ok_or("invalid scan time")?,
            items: stored.items,
            bytes: stored.bytes,
            threats: stored.threats,
            scanned: stored.scanned,
        },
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
