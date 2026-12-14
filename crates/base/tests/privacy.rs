//! Privacy settings changed and set back on a store in memory: the real
//! settings of the machine are never read or changed here.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use base::{
    OsKind, SettingError, SettingStore, change_setting, privacy_settings, setting_changes,
    undo_setting,
};

#[derive(Default)]
struct Memory(RefCell<BTreeMap<String, String>>);

impl Memory {
    fn with(values: &[(&str, &str)]) -> Self {
        let memory = Self::default();
        for (key, value) in values {
            memory.0.borrow_mut().insert(
                format!("org.gnome.desktop.privacy {key}"),
                (*value).to_string(),
            );
        }
        memory
    }

    fn get(&self, key: &str) -> String {
        self.read_value("org.gnome.desktop.privacy", key)
            .expect("value")
    }
}

impl SettingStore for Memory {
    fn read_value(&self, schema: &str, key: &str) -> Result<String, String> {
        self.0
            .borrow()
            .get(&format!("{schema} {key}"))
            .cloned()
            .ok_or_else(|| "no such key".to_string())
    }

    fn put_value(&self, schema: &str, key: &str, value: &str) -> Result<(), String> {
        self.0
            .borrow_mut()
            .insert(format!("{schema} {key}"), value.to_string());
        Ok(())
    }
}

fn log(name: &str) -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let folder = base.join(format!("arkwren-privacy-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    folder.join("privacy-changes.jsonl")
}

const SCHEMA: &str = "org.gnome.desktop.privacy";

#[test]
fn choices_are_offered_on_linux_only_with_their_value_now() {
    let memory = Memory::with(&[
        ("remember-recent-files", "true"),
        ("remember-app-usage", "false"),
    ]);
    assert!(privacy_settings(OsKind::Macos, &memory).is_none());
    assert!(privacy_settings(OsKind::Windows, &memory).is_none());
    let settings = privacy_settings(OsKind::Linux, &memory).expect("linux");
    assert_eq!(settings.len(), 4);
    let recent = settings
        .iter()
        .find(|setting| setting.choice.id == "recent-files")
        .expect("recent");
    assert!(recent.worth_changing());
    let usage = settings
        .iter()
        .find(|setting| setting.choice.id == "app-usage")
        .expect("usage");
    assert!(!usage.worth_changing());
    let unread = settings
        .iter()
        .find(|setting| setting.choice.id == "problem-reports")
        .expect("reports");
    assert!(unread.current.is_err() && !unread.worth_changing());
}

#[test]
fn a_change_is_logged_first_and_set_back_on_undo() {
    let log = log("undo");
    let memory = Memory::with(&[("remember-recent-files", "true")]);
    let record =
        change_setting(&log, &memory, SCHEMA, "remember-recent-files", "true").expect("change");
    assert_eq!(memory.get("remember-recent-files"), "false");
    assert_eq!(
        (record.before.as_str(), record.after.as_str()),
        ("true", "false")
    );
    let logged = setting_changes(&log).expect("log");
    assert_eq!(logged.len(), 1);
    assert!(!logged[0].undone);

    undo_setting(&log, &memory, &record.id).expect("undo");
    assert_eq!(memory.get("remember-recent-files"), "true");
    assert!(setting_changes(&log).expect("log")[0].undone);
    assert_eq!(
        undo_setting(&log, &memory, &record.id),
        Err(SettingError::AlreadyUndone)
    );
}

#[test]
fn nothing_changes_when_the_value_is_not_the_one_shown() {
    let log = log("shown");
    let memory = Memory::with(&[("remember-app-usage", "false")]);
    assert_eq!(
        change_setting(&log, &memory, SCHEMA, "remember-app-usage", "true"),
        Err(SettingError::Changed {
            now: "false".to_string()
        })
    );
    assert!(setting_changes(&log).expect("log").is_empty());
}

#[test]
fn a_setting_off_the_list_is_refused() {
    let log = log("off-list");
    let memory = Memory::with(&[("hide-identity", "false")]);
    assert_eq!(
        change_setting(&log, &memory, SCHEMA, "hide-identity", "false"),
        Err(SettingError::NotOffered)
    );
    assert_eq!(memory.get("hide-identity"), "false");
}

#[test]
fn undo_keeps_a_value_the_person_changed_since() {
    let log = log("since");
    let memory = Memory::with(&[("report-technical-problems", "true")]);
    let record =
        change_setting(&log, &memory, SCHEMA, "report-technical-problems", "true").expect("change");
    memory
        .put_value(SCHEMA, "report-technical-problems", "maybe")
        .expect("person");
    assert_eq!(
        undo_setting(&log, &memory, &record.id),
        Err(SettingError::Changed {
            now: "maybe".to_string()
        })
    );
    assert_eq!(memory.get("report-technical-problems"), "maybe");
    assert_eq!(
        undo_setting(&log, &memory, "nope"),
        Err(SettingError::UnknownChange)
    );
}
