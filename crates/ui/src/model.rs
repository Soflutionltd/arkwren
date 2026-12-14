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
    })
}

/// How many readings the small charts keep.
pub const HISTORY: usize = 48;

/// One reading of the machine, with what the engine says about it.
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
}

impl Monitor {
    pub fn start() -> Result<Self, String> {
        Ok(Self {
            sampler: Sampler::new()?,
        })
    }

    pub fn read(&mut self) -> Result<Reading, String> {
        // Listing the processes waits the short interval that processor
        // figures need, for the sampler as well.
        let processes = base::list_processes()?.into_iter().take(6).collect();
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

/// Asks the engine for an analysis: it counts, saves the result as the
/// last analysis, and removes nothing.
pub fn analyse(env: &EnvMap, places: &Places) -> Result<ScheduledReport, String> {
    base::analyse_and_report(env, places, SystemTime::now())
}
