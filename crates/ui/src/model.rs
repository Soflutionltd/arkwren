//! What the home screen shows, read from `base`. Nothing here decides
//! anything: it asks the engine and carries the answers.

use std::time::SystemTime;

use base::{EnvMap, HealthReason, Places, ScheduledReport};

pub struct Session {
    pub env: EnvMap,
    pub places: Places,
    pub language: base::Language,
}

/// The person's environment and settings, as the command line reads them.
pub fn session() -> Result<Session, String> {
    let os = base::host_os();
    let variables = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)));
    let env = base::process_environment(os, variables);
    let places = base::places(os, &env).map_err(|error| error.to_string())?;
    let settings = base::load_settings(&places.settings_file).map_err(|error| error.to_string())?;
    Ok(Session {
        env,
        places,
        language: settings.language,
    })
}

pub struct Overview {
    pub score: u8,
    pub reasons: Vec<HealthReason>,
    /// Free and total bytes of the startup disk.
    pub disk: Option<(u64, u64)>,
    /// Available and total bytes of memory.
    pub memory: (u64, u64),
}

/// One reading of the machine and its health score.
pub fn overview() -> Result<Overview, String> {
    let status = base::Sampler::new()?.sample();
    let (score, reasons) = base::health_score(&status);
    let disk = status
        .disks
        .iter()
        .find(|disk| disk.mount == "/" || disk.mount.ends_with(":\\"))
        .or_else(|| status.disks.first())
        .map(|disk| (disk.available, disk.total));
    Ok(Overview {
        score,
        reasons,
        disk,
        memory: (status.memory_available, status.memory_total),
    })
}

pub fn last_analysis(places: &Places) -> Result<Option<ScheduledReport>, String> {
    base::load_scheduled_report(places)
}

/// Asks the engine for an analysis: it counts, saves the result as the
/// last analysis, and removes nothing.
pub fn analyse(env: &EnvMap, places: &Places) -> Result<ScheduledReport, String> {
    base::analyse_and_report(env, places, SystemTime::now())
}
