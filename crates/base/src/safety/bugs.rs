/// A probe that failed is not evidence that something is absent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe<T> {
    Value(T),
    Absent,
    Failed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Presence {
    Present,
    Absent,
    Unknown,
}

pub fn presence_from_probe(probe: Probe<bool>) -> Presence {
    match probe {
        Probe::Value(true) => Presence::Present,
        Probe::Value(false) | Probe::Absent => Presence::Absent,
        Probe::Failed => Presence::Unknown,
    }
}

pub fn may_treat_as_uninstalled(presence: Presence) -> bool {
    matches!(presence, Presence::Absent)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettingRefusal;

/// A missing or mistyped setting refuses. Only the exact words `true` and `false` are accepted.
pub fn require_bool(value: Option<&str>) -> Result<bool, SettingRefusal> {
    match value {
        Some("true") => Ok(true),
        Some("false") => Ok(false),
        Some(_) | None => Err(SettingRefusal),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackupOutcome {
    Saved,
    Failed,
}

pub fn action_allowed_after_backup(outcome: BackupOutcome) -> bool {
    matches!(outcome, BackupOutcome::Saved)
}

/// An unplugged volume does not make the files that lived on it orphans.
pub fn orphan_candidate(volume_present: bool, target_missing: bool) -> bool {
    volume_present && target_missing
}

/// One child on a different device is a nested mount: the directory stays.
pub fn nested_mount_blocks(device_ids: &[u64]) -> bool {
    let Some(first) = device_ids.first() else {
        return true;
    };
    device_ids.iter().any(|device| device != first)
}

/// Installer names match in full, and a token shorter than 5 characters matches nothing.
pub fn installer_name_matches(rule_name: &str, found_name: &str) -> bool {
    let rule_name = rule_name.trim();
    let found_name = found_name.trim();
    rule_name.len() >= 5 && rule_name.eq_ignore_ascii_case(found_name)
}

/// `Mono` matches a directory whose parent is exactly `Redist`.
/// A Unity player path such as `Game_Data/Mono` does not match.
pub fn mono_redist_hit(components: &[&str]) -> bool {
    if components.iter().any(|component| {
        component.ends_with("_Data") || component.eq_ignore_ascii_case("MonoBleedingEdge")
    }) {
        return false;
    }
    components
        .windows(2)
        .any(|pair| pair[1].eq_ignore_ascii_case("Mono") && pair[0].eq_ignore_ascii_case("Redist"))
}
