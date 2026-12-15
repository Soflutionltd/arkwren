//! Where the program keeps its own files, and the person's settings.
//!
//! Every place is derived from the environment given by the caller. Tests
//! pass a simulated home, so they never reach the real profile.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::internal_files;
use crate::product::PRODUCT;
use crate::safety::{EnvMap, OsKind, parse};

/// The program's own files for one person.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Places {
    pub data_dir: PathBuf,
    pub settings_file: PathBuf,
    pub exclusions_file: PathBuf,
    pub journal: PathBuf,
    pub vault: PathBuf,
    /// Used when the system trash is turned off in the settings.
    pub folder_trash: PathBuf,
    /// The folder the system trash lives in: the FreeDesktop trash on Linux.
    /// macOS and Windows find their trash themselves.
    pub system_trash: PathBuf,
    /// Saved disk maps, to compare two measures of a folder.
    pub indexes: PathBuf,
    /// The signed rule packs in use and before.
    pub rule_packs: PathBuf,
    /// Sealed threats.
    pub quarantine: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PlacesError {
    /// The variable is missing, empty or not an absolute path.
    Unusable(&'static str),
}

impl fmt::Display for PlacesError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unusable(name) => {
                write!(formatter, "{name} is missing or is not an absolute path")
            }
        }
    }
}

impl std::error::Error for PlacesError {}

/// The process environment, reduced to the variables the cleaner reads.
/// Windows has no `HOME`: the profile folder (`USERPROFILE`) stands for it.
pub fn process_environment<I>(os: OsKind, variables: I) -> EnvMap
where
    I: IntoIterator<Item = (String, String)>,
{
    let mut raw = EnvMap::new();
    let mut profile = None;
    for (key, value) in variables {
        if key == "USERPROFILE" {
            profile = Some(value);
        } else if KNOWN_VARIABLES.contains(&key.as_str()) {
            raw.set(&key, value);
        }
    }
    if os == OsKind::Windows
        && raw.get("HOME").is_none()
        && let Some(profile) = profile
    {
        raw.set("HOME", profile);
    }
    crate::safety::user_environment(os, &raw)
}

const KNOWN_VARIABLES: &[&str] = &[
    "HOME",
    "XDG_CONFIG_HOME",
    "XDG_CACHE_HOME",
    "XDG_DATA_HOME",
    "LOCALAPPDATA",
    "APPDATA",
    "TEMP",
    "TMPDIR",
    "WINDIR",
    "PROGRAMDATA",
    "PROGRAMFILES",
    "PROGRAMFILES_X86",
];

pub fn places(os: OsKind, env: &EnvMap) -> Result<Places, PlacesError> {
    let name = PRODUCT.data_dir_name;
    let (data_base, settings_base, system_trash) = match os {
        OsKind::Macos => {
            let home = usable(os, env, "HOME")?;
            let support = home.join("Library").join("Application Support");
            (support.clone(), support, None)
        }
        OsKind::Linux => {
            let data = match usable(os, env, "XDG_DATA_HOME") {
                Ok(path) => path,
                Err(_) => usable(os, env, "HOME")?.join(".local").join("share"),
            };
            let config = match usable(os, env, "XDG_CONFIG_HOME") {
                Ok(path) => path,
                Err(_) => usable(os, env, "HOME")?.join(".config"),
            };
            let trash = data.join("Trash");
            (data, config, Some(trash))
        }
        OsKind::Windows => (
            usable(os, env, "LOCALAPPDATA")?,
            usable(os, env, "APPDATA")?,
            None,
        ),
    };
    let data_dir = data_base.join(name);
    let settings_dir = settings_base.join(name);
    let folder_trash = data_dir.join("trash");
    Ok(Places {
        settings_file: settings_dir.join("settings.json"),
        exclusions_file: settings_dir.join("exclusions.txt"),
        journal: data_dir.join("journal.jsonl"),
        vault: data_dir.join("vault"),
        indexes: data_dir.join("indexes"),
        rule_packs: data_dir.join("rules"),
        quarantine: data_dir.join("quarantine"),
        system_trash: system_trash.unwrap_or_else(|| folder_trash.clone()),
        folder_trash,
        data_dir,
    })
}

fn usable(os: OsKind, env: &EnvMap, name: &'static str) -> Result<PathBuf, PlacesError> {
    let value = env
        .get(name)
        .filter(|value| {
            let path = parse(os, value);
            path.absolute && !path.lexical_fault() && !path.components.is_empty()
        })
        .ok_or(PlacesError::Unusable(name))?;
    Ok(PathBuf::from(value))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    Auto,
    Fr,
    En,
}

/// Where a selected item goes by default. Permanent deletion is never a
/// default: it is chosen item by item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DefaultDisposal {
    Trash,
    Vault,
}

/// How often the scheduled scan runs. It reports and never acts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Schedule {
    #[default]
    Off,
    Daily,
    Weekly,
    Monthly,
}

impl Schedule {
    pub const ALL: [Self; 4] = [Self::Off, Self::Daily, Self::Weekly, Self::Monthly];

    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Daily => "daily",
            Self::Weekly => "weekly",
            Self::Monthly => "monthly",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Settings {
    pub version: u32,
    pub language: Language,
    pub disposal: DefaultDisposal,
    /// False keeps trashed items in the program's own trash folder.
    pub system_trash: bool,
    /// Days the history keeps a line after its item is gone.
    pub retention_days: u32,
    /// Absent from a settings file written before it existed: off.
    #[serde(default)]
    pub scan_schedule: Schedule,
    #[serde(default)]
    pub desktop: crate::desktop::Preferences,
}

pub const SETTINGS_VERSION: u32 = 1;
pub const RETENTION_DAYS: std::ops::RangeInclusive<u32> = 1..=3650;

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: SETTINGS_VERSION,
            language: Language::Auto,
            disposal: DefaultDisposal::Trash,
            system_trash: true,
            retention_days: 30,
            scan_schedule: Schedule::Off,
            desktop: crate::desktop::Preferences::default(),
        }
    }
}

/// The setting names, in the order they are shown.
pub const SETTING_KEYS: &[&str] = &[
    "language",
    "disposal",
    "trash",
    "retention-days",
    "scan-schedule",
];

#[derive(Debug)]
pub enum SettingsError {
    Unreadable(io::Error),
    Invalid(String),
    UnknownKey(String),
    BadValue { key: &'static str, value: String },
}

impl fmt::Display for SettingsError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreadable(error) => write!(formatter, "cannot read the settings: {error}"),
            Self::Invalid(detail) => write!(formatter, "the settings file is invalid: {detail}"),
            Self::UnknownKey(key) => write!(formatter, "unknown setting {key:?}"),
            Self::BadValue { key, value } => {
                write!(formatter, "{value:?} is not a valid value for {key}")
            }
        }
    }
}

impl std::error::Error for SettingsError {}

impl Settings {
    /// Change one setting from its name and text value, as typed.
    pub fn set(&mut self, key: &str, value: &str) -> Result<(), SettingsError> {
        let bad = |key: &'static str| SettingsError::BadValue {
            key,
            value: value.to_string(),
        };
        match key {
            "language" => {
                self.language = match value {
                    "auto" => Language::Auto,
                    "fr" => Language::Fr,
                    "en" => Language::En,
                    _ => return Err(bad("language")),
                };
            }
            "disposal" => {
                self.disposal = match value {
                    "trash" => DefaultDisposal::Trash,
                    "vault" => DefaultDisposal::Vault,
                    _ => return Err(bad("disposal")),
                };
            }
            "trash" => {
                self.system_trash = match value {
                    "system" => true,
                    "folder" => false,
                    _ => return Err(bad("trash")),
                };
            }
            "retention-days" => {
                let days: u32 = value.parse().map_err(|_| bad("retention-days"))?;
                if !RETENTION_DAYS.contains(&days) {
                    return Err(bad("retention-days"));
                }
                self.retention_days = days;
            }
            "scan-schedule" => {
                self.scan_schedule = Schedule::ALL
                    .into_iter()
                    .find(|schedule| schedule.name() == value)
                    .ok_or_else(|| bad("scan-schedule"))?;
            }
            other => return Err(SettingsError::UnknownKey(other.to_string())),
        }
        Ok(())
    }

    /// The text value of one setting, as `set` accepts it.
    pub fn value(&self, key: &str) -> Result<String, SettingsError> {
        Ok(match key {
            "language" => match self.language {
                Language::Auto => "auto",
                Language::Fr => "fr",
                Language::En => "en",
            }
            .to_string(),
            "disposal" => match self.disposal {
                DefaultDisposal::Trash => "trash",
                DefaultDisposal::Vault => "vault",
            }
            .to_string(),
            "trash" => if self.system_trash {
                "system"
            } else {
                "folder"
            }
            .to_string(),
            "retention-days" => self.retention_days.to_string(),
            "scan-schedule" => self.scan_schedule.name().to_string(),
            other => return Err(SettingsError::UnknownKey(other.to_string())),
        })
    }
}

/// A missing file gives the defaults. A file that cannot be read or does not
/// parse is an error: the defaults are not silently put in its place.
pub fn load_settings(path: &Path) -> Result<Settings, SettingsError> {
    let text = internal_files::read_text(path).map_err(SettingsError::Unreadable)?;
    if text.is_empty() {
        return match std::fs::symlink_metadata(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Settings::default()),
            Err(error) => Err(SettingsError::Unreadable(error)),
            Ok(_) => Err(SettingsError::Invalid("the file is empty".to_string())),
        };
    }
    let settings: Settings =
        serde_json::from_str(&text).map_err(|error| SettingsError::Invalid(error.to_string()))?;
    if settings.version != SETTINGS_VERSION {
        return Err(SettingsError::Invalid(format!(
            "version {} is not supported",
            settings.version
        )));
    }
    if !RETENTION_DAYS.contains(&settings.retention_days) {
        return Err(SettingsError::Invalid(format!(
            "retentionDays {} is out of range",
            settings.retention_days
        )));
    }
    Ok(settings)
}

pub fn save_settings(path: &Path, settings: &Settings) -> io::Result<()> {
    let mut text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    text.push('\n');
    internal_files::rewrite_atomically(path, &text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> EnvMap {
        EnvMap::from_pairs(pairs)
    }

    #[test]
    fn each_system_keeps_its_files_in_its_own_place() {
        let mac = places(OsKind::Macos, &env(&[("HOME", "/Users/person")])).expect("macos");
        assert_eq!(
            mac.journal,
            PathBuf::from("/Users/person/Library/Application Support/arkwren/journal.jsonl")
        );
        let linux = places(OsKind::Linux, &env(&[("HOME", "/home/person")])).expect("linux");
        assert_eq!(
            linux.settings_file,
            PathBuf::from("/home/person/.config/arkwren/settings.json")
        );
        assert_eq!(
            linux.system_trash,
            PathBuf::from("/home/person/.local/share").join("Trash")
        );
        let xdg = places(
            OsKind::Linux,
            &env(&[("HOME", "/home/person"), ("XDG_DATA_HOME", "/data")]),
        )
        .expect("xdg");
        assert_eq!(xdg.vault, PathBuf::from("/data/arkwren/vault"));
    }

    #[test]
    fn a_missing_or_relative_home_gives_no_place() {
        assert_eq!(
            places(OsKind::Macos, &env(&[])),
            Err(PlacesError::Unusable("HOME"))
        );
        assert_eq!(
            places(OsKind::Linux, &env(&[("HOME", "relative/home")])),
            Err(PlacesError::Unusable("HOME"))
        );
        assert_eq!(
            places(
                OsKind::Windows,
                &env(&[("APPDATA", r"C:\Users\p\AppData\Roaming")])
            ),
            Err(PlacesError::Unusable("LOCALAPPDATA"))
        );
    }

    #[test]
    fn windows_takes_the_profile_folder_as_home() {
        let variables = vec![
            ("USERPROFILE".to_string(), r"C:\Users\person".to_string()),
            ("PATH".to_string(), r"C:\Windows".to_string()),
        ];
        let env = process_environment(OsKind::Windows, variables.clone());
        assert_eq!(env.get("HOME"), Some(r"C:\Users\person"));
        assert_eq!(env.get("PATH"), None);
        assert_eq!(
            process_environment(OsKind::Linux, variables).get("HOME"),
            None
        );
    }

    #[test]
    fn settings_accept_only_known_values() {
        let mut settings = Settings::default();
        settings.set("disposal", "vault").expect("vault");
        settings.set("trash", "folder").expect("folder");
        settings.set("retention-days", "90").expect("days");
        settings.set("language", "fr").expect("fr");
        assert_eq!(settings.value("disposal").expect("value"), "vault");
        assert_eq!(settings.value("trash").expect("value"), "folder");
        assert!(matches!(
            settings.set("disposal", "permanent"),
            Err(SettingsError::BadValue { .. })
        ));
        assert!(matches!(
            settings.set("retention-days", "0"),
            Err(SettingsError::BadValue { .. })
        ));
        assert!(matches!(
            settings.set("colour", "blue"),
            Err(SettingsError::UnknownKey(_))
        ));
        for key in SETTING_KEYS {
            settings.value(key).expect("every listed key has a value");
        }
    }
}
