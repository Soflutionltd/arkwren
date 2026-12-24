mod act;
pub mod activity;
pub mod applications;
mod apps;
mod command;
mod defender;
pub mod desktop;
mod disk;
mod disk_index;
mod duplicates;
mod extensions;
pub mod files;
mod filter;
mod finders;
pub use filter::FileFilter;
mod git_index;
mod health;
mod installed;
mod internal_files;
mod maintenance;
mod pack_store;
mod permissions;
mod persistence;
mod plan;
mod privacy;
mod processes;
mod product;
#[cfg(target_os = "macos")]
pub mod protection;
mod quarantine;
mod rules;
mod safety;
mod service_files;
mod settings;
mod startup;
mod uninstall;
mod universal;
#[cfg(target_os = "macos")]
pub mod updates;
mod verdict_cache;

pub use act::{
    AppState, CompactReport, CompactTarget, ExecuteError, ExecuteOptions, GSettings, HistoryEntry,
    MaintenanceError, Quarantine, ReceiptEntry, Report, RestoreError, ScheduleChange, SettingError,
    SettingRecord, SettingStore, ThinError, ThinReport, admin_maintenance_command,
    apply_scan_schedule, change_setting, clean_selection, compact_database, compactable_database,
    erase_journal, execute, execute_until, history, maintenance_command, quarantine_sample,
    reconcile_journal, reseal_journal, restore, restore_acknowledged, restore_quarantined,
    run_admin_maintenance, run_quick_maintenance, scan_agent_file, scan_agent_label,
    scan_agent_text, scan_program, set_scan_schedule, setting_changes, thin_app, undo_setting,
};
pub use apps::{RunningApps, running_apps};
pub use disk::{
    DiskError, DiskProgress, DiskUsage, FileFound, FolderId, FolderTotal, MeasureOptions, measure,
    measure_filtered, measure_with,
};
pub use disk_index::{
    DiskIndex, FolderChange, INDEX_FORMAT, IndexedFolder, compare, index_paths, load_index,
    save_index,
};

pub use defender::{DefenderOpinion, defender_opinion};
pub use duplicates::{
    DUPLICATE_RULE, DuplicateFile, DuplicateGroup, DuplicateOptions, DuplicateProgress,
    DuplicateReport, DuplicateStage, PARTIAL_BYTES, duplicate_plan, find_duplicates,
};
pub use extensions::{BrowserExtension, browser_extensions};
pub use finders::{
    Found, LARGE_BYTES, LargeItem, MetadataRefusal, chosen_plan, cleaning_plan, find_artifacts,
    find_finder_metadata, find_installers, find_traces, find_trash, finder_metadata_files,
    inventory_plan, storage_plan,
};
pub use health::{
    BatteryStatus, DiskStatus, GpuStatus, HealthReason, MachineStatus, NetworkStatus, Sampler,
    Temperature, health_score,
};
pub use installed::{
    AppRefusal, InstalledApp, app_removal, apps_in, installed_apps, last_used, leftovers,
    looks_like_bundle_id, orphans, parse_spotlight_date, presence, reset_files, spotlight_has,
};
pub use maintenance::{
    MaintenanceTask, TaskKind, TimeMachineStatus, backup_running, broken_login_items, homebrew,
    homebrew_preview, maintenance_task, maintenance_tasks, simulators_preview, spotlight_status,
    time_machine_status, unavailable_simulators, unreadable_preferences, verify_disk,
};
pub use pack_store::{
    StoredPacks, lock_packs, read_rule_slot, record_rule_floor, rule_floor, store_pack,
    stored_packs, swap_packs, write_rule_slot,
};
pub use permissions::{AppPermission, Decision, Unreadable, app_permissions};
pub use persistence::{
    PersistenceItem, Reach, Signing, load_seen, persistence_items, save_seen, signing_of,
};
pub use plan::{
    Candidate, Disposal, DisposalError, DuplicateGuard, FileIdentity, PLAN_TTL, Plan, ScanError,
    TokenError, file_identity, scan_rules, scan_rules_until,
};
pub use privacy::{
    PRIVACY_CHOICES, PrivacyChoice, PrivacySetting, privacy_choice, privacy_settings,
};
pub use processes::{EndRefusal, ProcessInfo, ProcessSampler, end_process, list_processes};
#[cfg(target_os = "macos")]
pub use processes::{can_quit_app, request_app_quit};
pub use product::ProductIdentity;
pub use product::{PRODUCT, RELEASE_REPOSITORY};
pub use quarantine::{KeyStore, QUARANTINE_LIMIT, SystemKeychain, quarantine_key};
pub use rules::{
    Action, Evidence, Match, Rule, RuleFailure, RuleLabel, bundled_rules, load_rules,
    needs_closed_apps, rule_labels, validate_rules,
};
pub use safety::{
    BackupOutcome, EnvMap, ExclusionError, ExpandError, FsFacts, Grant, OsKind, PathReview,
    Presence, Probe, Refusal, SettingRefusal, Verdict, action_allowed_after_backup, expand_scope,
    host_os, inspect_cloud_scan_path, inspect_path, installer_name_matches, macos_dataless,
    may_treat_as_uninstalled, mono_redist_hit, nested_mount_blocks, orphan_candidate, parse,
    presence_from_probe, read_exclusions, require_bool, review_chosen_path, review_path,
    review_with, rule_root_template, user_environment, windows_cloud_attributes,
};
pub use service_files::{
    ReviewGroup, SavedReview, ScheduledReport, analyse_and_report, analyse_until, build_report,
    load_review, load_scheduled_report, prepare_socket_place, save_review, save_scheduled_report,
    set_socket_access,
};
pub use settings::{
    DefaultDisposal, Language, Places, PlacesError, RETENTION_DAYS, SETTING_KEYS, SETTINGS_VERSION,
    Schedule, Settings, SettingsError, load_settings, places, process_environment, save_settings,
};
pub use startup::{StartupItem, startup_disable, startup_items};
pub use uninstall::{Kept, UninstallPlan, uninstall, uninstall_plan};
pub use universal::{IntelPart, Slice, fat_slices, intel_parts};
pub use verdict_cache::{
    CachedVerdict, VERDICT_FORMAT, VerdictCache, load_verdicts, save_verdicts,
};
