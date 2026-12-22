mod bugs;
mod check;
mod exclusions;
mod expand;
mod inspect;
pub(crate) mod logical;
mod policy;

pub use bugs::{
    BackupOutcome, Presence, Probe, SettingRefusal, action_allowed_after_backup,
    installer_name_matches, may_treat_as_uninstalled, mono_redist_hit, nested_mount_blocks,
    orphan_candidate, presence_from_probe, require_bool,
};
pub(crate) use check::protected_place;
pub use check::{
    FsFacts, Grant, PathReview, Refusal, Verdict, review_chosen_path, review_path, review_with,
};
pub use exclusions::{ExclusionError, read_exclusions};
pub use expand::{EnvMap, ExpandError, expand_scope, rule_root_template, user_environment};
pub(crate) use inspect::cloud_placeholder;
pub use inspect::{
    inspect_cloud_scan_path, inspect_path, macos_dataless, windows_cloud_attributes,
};
pub use logical::{OsKind, host_os, parse};
pub(crate) use policy::{
    CHROMIUM_TRACES, chromium_data_roots, chromium_profile_name, document_package,
    firefox_profiles_root,
};
