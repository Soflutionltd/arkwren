//! What the home screen shows, read from `base`. Nothing here decides
//! anything: it asks the engine and carries the answers.

use std::time::SystemTime;

use base::{
    EnvMap, HealthReason, MachineStatus, Places, ProcessInfo, Sampler, ScheduledReport, Temperature,
};

pub struct Session {
    pub env: EnvMap,
    pub places: Places,
    pub language: base::Language,
    pub home: std::path::PathBuf,
    pub schedule: base::Schedule,
    pub settings: base::Settings,
}

/// The person's environment and settings, as the command line reads them.
pub fn session() -> Result<Session, String> {
    let os = base::host_os();
    let variables = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)));
    let env = base::process_environment(os, variables);
    let places = base::places(os, &env).map_err(|error| error.to_string())?;
    let settings = base::load_settings(&places.settings_file).map_err(|error| error.to_string())?;
    let home = env.get("HOME").ok_or("HOME is missing")?.into();
    Ok(Session {
        env,
        places,
        language: settings.language,
        home,
        schedule: settings.scan_schedule,
        settings,
    })
}

/// How many readings the small charts keep.
pub const HISTORY: usize = 120;

/// One reading of the machine, with what the engine says about it.
#[derive(Clone)]
pub struct Reading {
    pub status: MachineStatus,
    pub score: u8,
    pub reasons: Vec<HealthReason>,
    /// The busiest processes first.
    pub processes: Vec<ProcessInfo>,
}

impl Reading {
    /// The startup disk: free and total bytes.
    pub fn disk(&self) -> Option<(u64, u64)> {
        let disks = &self.status.disks;
        disks
            .iter()
            .find(|disk| disk.mount == "/" || disk.mount.ends_with(":\\"))
            .or_else(|| disks.first())
            .map(|disk| (disk.available, disk.total))
    }

    /// The busiest network interface: name, bytes received and sent per
    /// second. Loopback is left out.
    pub fn network(&self) -> Option<(&str, u64, u64)> {
        self.status
            .networks
            .iter()
            .filter(|network| !network.name.starts_with("lo"))
            .max_by_key(|network| network.received_per_second + network.sent_per_second)
            .map(|network| {
                (
                    network.name.as_str(),
                    network.received_per_second,
                    network.sent_per_second,
                )
            })
    }

    pub fn hottest(&self) -> Option<&Temperature> {
        self.status
            .temperatures
            .iter()
            .max_by(|left, right| left.celsius.total_cmp(&right.celsius))
    }
}

/// Reads the machine again and again; `base` does the measuring.
pub struct Monitor {
    sampler: Sampler,
    processes: base::ProcessSampler,
}

impl Monitor {
    pub fn start() -> Result<Self, String> {
        Ok(Self {
            sampler: Sampler::new()?,
            processes: base::ProcessSampler::new()?,
        })
    }

    pub fn read(&mut self) -> Result<Reading, String> {
        let processes = self.processes.sample()?;
        let status = self.sampler.sample();
        let (score, reasons) = base::health_score(&status);
        Ok(Reading {
            status,
            score,
            reasons,
            processes,
        })
    }
}

pub fn last_analysis(places: &Places) -> Result<Option<ScheduledReport>, String> {
    base::load_scheduled_report(places)
}

/// One line of the cleaning screen: everything one rule found.
pub struct CleanRow {
    pub rule: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub ids: Vec<String>,
    pub bytes: u64,
    /// Apps that must be closed for these items to go.
    pub requires_closed: Vec<String>,
    /// The engine keeps these whatever is asked: nobody knows which app
    /// must be closed first. Shown, never offered.
    pub blocked: bool,
    pub selected: bool,
}

pub struct Review {
    pub plan: base::Plan,
    pub rows: Vec<CleanRow>,
    pub summary: ScheduledReport,
}

/// What the unified inventory finds, grouped by rule, largest first. A line
/// starts selected only when the engine suggests every item of it.
pub fn cleaning_scan(
    env: &EnvMap,
    places: &Places,
    language: &str,
    withheld: &[std::path::PathBuf],
    security: Option<&security::review::Scan>,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Review, String> {
    let paths = withheld
        .iter()
        .map(|path| path.as_path())
        .collect::<Vec<_>>();
    let plan = base::inventory_plan(env, places, &paths, SystemTime::now(), cancelled)?;
    let (plan, rows) = grouped(plan, language)?;
    if cancelled() {
        return Err("analysis cancelled".into());
    }
    let mut summary = ScheduledReport::from_plan(&plan);
    if let Some(scan) = security {
        summary.scanned = scan.examined as u64;
        summary.threats = (scan.examined > 0).then_some(scan.flagged.len() as u64);
    }
    base::save_scheduled_report(places, &summary)?;
    Ok(Review {
        plan,
        rows,
        summary,
    })
}

pub fn grouped(plan: base::Plan, language: &str) -> Result<(base::Plan, Vec<CleanRow>), String> {
    let labels = base::rule_labels(language)?;
    let lang = crate::text::Lang::choose(base::Language::Auto, Some(language));
    let mut rows: Vec<CleanRow> = Vec::new();
    for candidate in plan.candidates() {
        // Items a tool of the system removes by itself (a package manager's
        // own pruning) are not offered here: this screen only moves files to
        // the trash.
        if candidate.disposal == base::Disposal::Native {
            continue;
        }
        let at = match rows.iter().position(|row| row.rule == candidate.rule) {
            Some(at) => at,
            None => {
                let label = labels.get(&candidate.rule);
                rows.push(CleanRow {
                    rule: candidate.rule.clone(),
                    name: match candidate.rule.as_str() {
                        "large-file" => lang.large_count().to_owned(),
                        "duplicate" => lang.copies().to_owned(),
                        "installer" => lang.installers().to_owned(),
                        "old-download" => lang.old_downloads().to_owned(),
                        _ => {
                            label.map_or_else(|| candidate.rule.clone(), |label| label.name.clone())
                        }
                    },
                    description: match candidate.rule.as_str() {
                        "duplicate" => lang.copy_kept().to_owned(),
                        "old-download" => lang.download_age().to_owned(),
                        _ => label.map_or_else(String::new, |label| label.description.clone()),
                    },
                    category: match candidate.rule.as_str() {
                        "duplicate" | "old-download" | "installer" => "personal".to_string(),
                        _ => candidate.category.clone(),
                    },
                    ids: Vec::new(),
                    bytes: 0,
                    requires_closed: candidate.requires_closed.clone(),
                    blocked: base::needs_closed_apps(&candidate.category)
                        && candidate.requires_closed.is_empty(),
                    selected: true,
                });
                rows.len() - 1
            }
        };
        let row = &mut rows[at];
        row.ids.push(candidate.id.clone());
        row.bytes += candidate.bytes;
        row.selected &=
            candidate.grant != base::Grant::Chosen && candidate.suggested && !row.blocked;
    }
    rows.sort_by(|left, right| {
        right
            .bytes
            .cmp(&left.bytes)
            .then(left.name.cmp(&right.name))
    });
    Ok((plan, rows))
}

/// The outcome of a preview or of a real run, counted for the screen.
pub struct CleanOutcome {
    pub simulated: bool,
    pub done: usize,
    pub done_bytes: u64,
    pub unconfirmed: usize,
    pub remaining: usize,
    /// Kept items by reason, most frequent first.
    pub kept: Vec<(String, u64)>,
}

pub fn clean(
    plan: &mut base::Plan,
    selection: &[String],
    session: &CleanSession,
    simulate: bool,
) -> Result<CleanOutcome, String> {
    let report = base::clean_selection(
        plan,
        selection,
        &session.places,
        &session.settings,
        &session.home,
        simulate,
    )?;
    let mut outcome = CleanOutcome {
        simulated: simulate,
        done: 0,
        done_bytes: 0,
        unconfirmed: 0,
        remaining: selection.len().saturating_sub(report.entries.len()),
        kept: Vec::new(),
    };
    for entry in &report.entries {
        if entry.result == "kept" {
            let reason = entry.reason.clone().unwrap_or_default();
            match outcome.kept.iter_mut().find(|(known, _)| *known == reason) {
                Some((_, count)) => *count += 1,
                None => outcome.kept.push((reason, 1)),
            }
        } else if entry.result == if simulate { "simulated" } else { "moved" } {
            outcome.done += 1;
            outcome.done_bytes = outcome.done_bytes.saturating_add(entry.bytes);
        } else {
            outcome.unconfirmed += 1;
        }
    }
    outcome.kept.sort_by_key(|kept| std::cmp::Reverse(kept.1));
    Ok(outcome)
}

/// What a cleaning run needs from the session.
#[derive(Clone)]
pub struct CleanSession {
    pub env: EnvMap,
    pub places: Places,
    pub settings: base::Settings,
    pub home: String,
}
