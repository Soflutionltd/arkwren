mod product;
mod safety;

pub use product::PRODUCT;
pub use product::ProductIdentity;
pub use safety::{
    BackupOutcome, EnvMap, ExclusionError, ExpandError, FsFacts, OsKind, PathReview, Presence,
    Probe, Refusal, SettingRefusal, Verdict, action_allowed_after_backup, expand_scope, host_os,
    inspect_path, installer_name_matches, macos_dataless, may_treat_as_uninstalled,
    mono_redist_hit, nested_mount_blocks, orphan_candidate, parse, presence_from_probe,
    read_exclusions, require_bool, review_path, user_environment, windows_cloud_attributes,
};
