//! Privacy settings this tool may suggest changing. The list is closed: only
//! per-user settings that their owner documents, that need no
//! administrator rights and that can be set back. On Linux these are four
//! keys of the GNOME schema `org.gnome.desktop.privacy` (source: its
//! `gschema.xml` in gsettings-desktop-schemas). Apple and Microsoft document
//! their privacy switches for administrators only (MDM payloads, group
//! policies), so nothing is suggested on macOS or Windows.

use crate::act::SettingStore;
use crate::safety::OsKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PrivacyChoice {
    /// A short stable name, such as `recent-files`.
    pub id: &'static str,
    pub schema: &'static str,
    pub key: &'static str,
    /// The value suggested, in the form `gsettings` prints it.
    pub suggested: &'static str,
}

pub const PRIVACY_CHOICES: &[PrivacyChoice] = &[
    PrivacyChoice {
        id: "recent-files",
        schema: "org.gnome.desktop.privacy",
        key: "remember-recent-files",
        suggested: "false",
    },
    PrivacyChoice {
        id: "app-usage",
        schema: "org.gnome.desktop.privacy",
        key: "remember-app-usage",
        suggested: "false",
    },
    PrivacyChoice {
        id: "install-statistics",
        schema: "org.gnome.desktop.privacy",
        key: "send-software-usage-stats",
        suggested: "false",
    },
    PrivacyChoice {
        id: "problem-reports",
        schema: "org.gnome.desktop.privacy",
        key: "report-technical-problems",
        suggested: "false",
    },
];

/// The choice for a schema and key, when it is on the closed list.
pub fn privacy_choice(schema: &str, key: &str) -> Option<&'static PrivacyChoice> {
    PRIVACY_CHOICES
        .iter()
        .find(|choice| choice.schema == schema && choice.key == key)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PrivacySetting {
    pub choice: &'static PrivacyChoice,
    /// The value now, or why it could not be read.
    pub current: Result<String, String>,
}

impl PrivacySetting {
    /// Read, and not already the suggested value.
    pub fn worth_changing(&self) -> bool {
        self.current
            .as_ref()
            .is_ok_and(|value| value != self.choice.suggested)
    }
}

/// Each choice with its value now. `None` where no choice is offered.
pub fn privacy_settings(os: OsKind, store: &dyn SettingStore) -> Option<Vec<PrivacySetting>> {
    if os != OsKind::Linux {
        return None;
    }
    Some(
        PRIVACY_CHOICES
            .iter()
            .map(|choice| PrivacySetting {
                choice,
                current: store.read_value(choice.schema, choice.key),
            })
            .collect(),
    )
}
