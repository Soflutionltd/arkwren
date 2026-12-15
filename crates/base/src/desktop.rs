//! Desktop preferences and coordination with the separately scheduled service.
use crate::{Places, internal_files, load_settings, save_settings};
use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase", deny_unknown_fields)]
pub struct Preferences {
    pub stay_in_menu: bool,
    pub hide_dock: bool,
    pub show_stats: bool,
    pub auto_update: bool,
    pub auto_rules: bool,
    pub silent_restart: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            stay_in_menu: true,
            hide_dock: true,
            show_stats: true,
            auto_update: false,
            auto_rules: false,
            silent_restart: true,
        }
    }
}

pub fn save(path: &Path, preferences: Preferences) -> io::Result<()> {
    let mut settings = load_settings(path).map_err(io::Error::other)?;
    settings.desktop = preferences;
    save_settings(path, &settings)
}

/// The lock is held for the lifetime of a scan, not inferred from a PID.
/// A paused launch agent exits before collecting data, even after a reboot.
pub struct ScheduleGate(File);

pub fn acquire(places: &Places) -> io::Result<Option<ScheduleGate>> {
    Ok(internal_files::try_lock_schedule(places)?.map(ScheduleGate))
}
impl ScheduleGate {
    pub fn resume(self, places: &Places) -> io::Result<()> {
        let marker = places.data_dir.join("scans-paused");
        if marker.try_exists()? {
            internal_files::erase_one(&marker)?;
        }
        self.0.unlock()
    }
}
pub fn paused(places: &Places) -> io::Result<bool> {
    places.data_dir.join("scans-paused").try_exists()
}

pub fn pause(places: &Places) -> io::Result<()> {
    internal_files::rewrite_atomically(&places.data_dir.join("scans-paused"), "paused\n")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Ask,
    Wait,
    Finish,
}

/// A normal close is handled separately by the window. An explicit quit
/// never interrupts a move, a restore or a settings write.
pub fn exit(scanning: bool, writing: bool, confirmed: bool) -> Exit {
    if scanning && !confirmed {
        Exit::Ask
    } else if scanning || writing {
        Exit::Wait
    } else {
        Exit::Finish
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_confirmed_exit_can_stop_a_scan() {
        assert_eq!(exit(true, false, false), Exit::Ask);
        assert_eq!(exit(true, true, false), Exit::Ask);
        assert_eq!(exit(true, false, true), Exit::Wait);
        assert_eq!(exit(false, true, true), Exit::Wait);
        assert_eq!(exit(false, false, false), Exit::Finish);
    }
    #[test]
    fn quit_and_reopen_do_not_reset_the_schedule() {
        let path = std::env::temp_dir().join(format!("desktop-gate-{}", std::process::id()));
        internal_files::create_test_dir(&path).expect("isolated");
        let path = path.canonicalize().expect("home");
        let text = path.to_str().expect("utf8");
        #[cfg(windows)]
        let text = text.strip_prefix(r"\\?\").unwrap_or(text);
        let env = crate::EnvMap::from_pairs(&[
            ("HOME", text),
            ("USERPROFILE", text),
            ("LOCALAPPDATA", text),
            ("APPDATA", text),
        ]);
        let places = crate::places(crate::host_os(), &env).expect("locations");
        let file = &places.settings_file;
        internal_files::rewrite_atomically(file,r#"{"version":1,"language":"auto","disposal":"trash","systemTrash":true,"retentionDays":30,"scanSchedule":"weekly"}"#).expect("old");
        let mut prefs = load_settings(file).expect("old settings").desktop;
        assert!(prefs.stay_in_menu && !prefs.auto_update && !prefs.auto_rules);
        prefs.auto_rules = true;
        prefs.hide_dock = false;
        save(file, prefs).expect("save");
        let guard = acquire(&places).expect("gate").expect("free");
        assert!(acquire(&places).expect("another scan").is_none());
        pause(&places).expect("pause");
        assert!(paused(&places).expect("marker"));
        drop(guard);
        acquire(&places)
            .expect("gate")
            .expect("released")
            .resume(&places)
            .expect("resume");
        assert!(!paused(&places).expect("marker"));
        let saved = load_settings(file).expect("read");
        assert_eq!(saved.scan_schedule, crate::Schedule::Weekly);
        assert_eq!(saved.desktop, prefs);
        assert!(matches!(
            crate::scan_rules_until(
                &[],
                &env,
                &places.exclusions_file,
                std::time::SystemTime::now(),
                &|| true
            ),
            Err(crate::ScanError::Cancelled)
        ));
    }
}
