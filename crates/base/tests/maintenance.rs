//! Maintenance tasks in a pretend home inside a test folder. No task here
//! resets a real cache or rewrites a real database.

use std::fs;
use std::path::{Path, PathBuf};

use base::{OsKind, TaskKind, maintenance_task, maintenance_tasks, unreadable_preferences};

fn folder(name: &str) -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let path = base.join(format!("arkwren-maintenance-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("folder");
    path
}

fn put(root: &Path, relative: &str, bytes: &[u8]) -> PathBuf {
    let path = relative
        .split('/')
        .fold(root.to_path_buf(), |path, part| path.join(part));
    fs::create_dir_all(path.parent().expect("parent")).expect("parents");
    fs::write(&path, bytes).expect("write");
    path
}

#[test]
fn each_system_offers_only_its_own_tasks() {
    let mac: Vec<&str> = maintenance_tasks(OsKind::Macos)
        .iter()
        .map(|task| task.id)
        .collect();
    assert!(mac.contains(&"compact-mail") && mac.contains(&"quicklook-cache"));
    let dns = maintenance_task(OsKind::Macos, "dns-flush").expect("dns");
    assert!(dns.needs_admin);
    assert!(
        !maintenance_task(OsKind::Windows, "dns-flush")
            .expect("dns")
            .needs_admin
    );
    assert!(maintenance_task(OsKind::Linux, "compact-mail").is_none());
    assert!(maintenance_task(OsKind::Windows, "quicklook-cache").is_none());
    let mail = maintenance_task(OsKind::Macos, "compact-mail").expect("mail");
    assert_eq!(
        (mail.kind, mail.requires_closed),
        (TaskKind::Change, Some("Mail"))
    );
}

#[test]
fn an_unreadable_preference_is_reported_and_kept() {
    let home = folder("prefs");
    put(
        &home,
        "Library/Preferences/com.example.good.plist",
        br#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict><key>a</key><true/></dict></plist>"#,
    );
    let bad = put(
        &home,
        "Library/Preferences/com.example.bad.plist",
        b"\x00\x01 not a list",
    );
    let found = unreadable_preferences(&home);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].0, bad);
    assert!(bad.is_file(), "a report never removes the file");
}

#[cfg(unix)]
#[test]
fn a_startup_item_whose_program_is_gone_is_reported() {
    use base::broken_login_items;
    let home = folder("login-home");
    let root = folder("login-root");
    put(
        &home,
        "Library/LaunchAgents/com.example.gone.plist",
        br#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>com.example.gone</string>
<key>Program</key><string>/nonexistent/arkwren-test/tool</string></dict></plist>"#,
    );
    let broken = broken_login_items(OsKind::Macos, &root, &home);
    assert_eq!(broken.len(), 1);
    assert_eq!(
        broken[0].target.as_deref(),
        Some(Path::new("/nonexistent/arkwren-test/tool"))
    );
}

#[cfg(target_os = "macos")]
mod compaction {
    use super::*;
    use base::{
        MaintenanceError, RunningApps, compact_database, compactable_database, maintenance_command,
        run_quick_maintenance,
    };
    use std::process::Command;

    fn sqlite(database: &Path, sql: &str) {
        let status = Command::new("/usr/bin/sqlite3")
            .arg(database)
            .arg(sql)
            .status()
            .expect("sqlite3");
        assert!(status.success());
    }

    fn apps(names: &[&str]) -> RunningApps {
        RunningApps::from_names(names.iter().map(|name| (*name).to_string())).expect("apps")
    }

    #[test]
    fn desktop_compaction_refuses_a_new_mail_version_or_linked_journal() {
        let home = folder("mail-preview");
        let backups = folder("mail-backups");
        let db = put(&home, "Library/Mail/V1/MailData/Envelope Index", b"old");
        let target = base::CompactTarget::capture(&db).expect("snapshot");
        let newer = put(&home, "Library/Mail/V2/MailData/Envelope Index", b"new");
        assert!(matches!(
            target.confirm("compact-mail", &home, &apps(&["finder"]), &backups),
            Err(base::MaintenanceError::Failed(s)) if s == "database changed since preview"
        ));
        assert_eq!(fs::read(&newer).expect("untouched"), b"new");
        assert_eq!(fs::read_dir(backups).expect("backups").count(), 0);
        std::os::unix::fs::symlink(&newer, db.with_file_name("Envelope Index-wal")).expect("link");
        assert!(base::CompactTarget::capture(&db).is_err());
    }

    #[test]
    fn a_database_with_free_pages_is_compacted_after_a_copy() {
        let home = folder("compact");
        let backups = folder("compact-backups");
        let database = home.join("Library/Safari/History.db");
        fs::create_dir_all(database.parent().expect("parent")).expect("folder");
        sqlite(
            &database,
            "CREATE TABLE visits (body TEXT); \
             WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000) \
             INSERT INTO visits SELECT hex(randomblob(200)) FROM n; \
             DELETE FROM visits WHERE rowid > 100;",
        );
        let simulated =
            compact_database("compact-safari", &home, &apps(&["finder"]), &backups, true)
                .expect("simulation");
        assert_eq!(simulated.after, simulated.before);
        assert!(simulated.backup.is_none());

        let report = compact_database("compact-safari", &home, &apps(&["finder"]), &backups, false)
            .expect("compact");
        assert!(report.after < report.before, "{report:?}");
        let copy = report.backup.expect("backup").join("History.db");
        assert_eq!(fs::metadata(&copy).expect("copy").len(), report.before);
        let rows = Command::new("/usr/bin/sqlite3")
            .arg(&database)
            .arg("SELECT count(*) FROM visits;")
            .output()
            .expect("count");
        assert_eq!(String::from_utf8_lossy(&rows.stdout).trim(), "100");
    }

    #[test]
    fn an_open_app_or_a_damaged_database_stops_the_compaction() {
        let home = folder("compact-refused");
        let backups = folder("compact-refused-backups");
        let database = put(
            &home,
            "Library/Messages/chat.db",
            b"this is not a database, only text bytes",
        );
        assert_eq!(
            compact_database(
                "compact-messages",
                &home,
                &apps(&["messages"]),
                &backups,
                false
            ),
            Err(MaintenanceError::AppOpen("Messages".to_string()))
        );
        assert!(matches!(
            compact_database(
                "compact-messages",
                &home,
                &apps(&["finder"]),
                &backups,
                false
            ),
            Err(MaintenanceError::Damaged(_) | MaintenanceError::Failed(_))
        ));
        assert_eq!(
            fs::read(&database).expect("kept"),
            b"this is not a database, only text bytes"
        );
        assert_eq!(fs::read_dir(&backups).expect("backups").count(), 0);
        assert_eq!(
            compact_database("compact-safari", &home, &apps(&["finder"]), &backups, false),
            Err(MaintenanceError::NotFound)
        );
    }

    #[test]
    fn mail_uses_its_highest_format_folder() {
        let home = folder("mail");
        fs::create_dir_all(home.join("Library/Mail/V9/MailData")).expect("v9");
        fs::create_dir_all(home.join("Library/Mail/V10/MailData")).expect("v10");
        let (database, app) = compactable_database("compact-mail", &home).expect("mail");
        assert_eq!(app, "Mail");
        assert!(database.ends_with("V10/MailData/Envelope Index"));
    }

    #[test]
    fn quick_tasks_are_only_described_in_a_simulation() {
        assert_eq!(
            run_quick_maintenance("quicklook-cache", &apps(&["finder"]), true),
            Ok("/usr/bin/qlmanage -r cache".to_string())
        );
        assert_eq!(
            run_quick_maintenance("simulators-unavailable", &apps(&["simulator"]), true),
            Err(MaintenanceError::AppOpen("Simulator".to_string()))
        );
        assert_eq!(
            maintenance_command("simulators-unavailable"),
            Ok("/usr/bin/xcrun simctl delete unavailable".to_string())
        );
        assert_eq!(
            maintenance_command("dns-flush"),
            Err(MaintenanceError::NeedsAdmin)
        );
        assert_eq!(
            run_quick_maintenance("compact-mail", &apps(&["finder"]), true),
            Err(MaintenanceError::NotOffered)
        );
    }
}

#[test]
fn simulator_listings_and_backup_states_are_read() {
    use base::{backup_running, unavailable_simulators};
    let listing = "== Devices ==\n-- iOS 17.0 --\n    iPhone 15 (0A1B) (Shutdown) (unavailable, runtime profile not found)\n-- tvOS 17.0 --\n";
    assert_eq!(
        unavailable_simulators(listing),
        vec!["iPhone 15 (0A1B) (Shutdown) (unavailable, runtime profile not found)".to_string()]
    );
    assert!(unavailable_simulators("== Devices ==\n").is_empty());
    let idle =
        "Backup session status:\n{\n    ClientID = \"com.apple.backupd\";\n    Running = 0;\n}";
    assert_eq!(backup_running(idle), Some(false));
    assert_eq!(backup_running("{\n    Running = 1;\n}"), Some(true));
    assert_eq!(backup_running("nothing here"), None);
}

#[test]
fn finder_metadata_keeps_apple_double_files_whose_companion_is_there() {
    use base::{MetadataRefusal, find_finder_metadata, finder_metadata_files};
    use std::sync::atomic::AtomicBool;
    let root = folder("finder-metadata");
    put(&root, ".DS_Store", b"x");
    put(&root, "Photos/.DS_Store", b"x");
    put(&root, "Photos/kept.jpg", b"x");
    put(&root, "Photos/._kept.jpg", b"tags of kept.jpg");
    put(&root, "Photos/._gone.jpg", b"tags of a removed file");
    put(&root, ".Trashes/501/.DS_Store", b"x");
    put(&root, "Photos/notes.DS_Store.txt", b"x");
    let found = finder_metadata_files(&root, &AtomicBool::new(false));
    let names: Vec<PathBuf> = found
        .iter()
        .map(|path| path.strip_prefix(&root).expect("inside").to_path_buf())
        .collect();
    assert_eq!(
        names,
        vec![
            PathBuf::from(".DS_Store"),
            Path::new("Photos").join(".DS_Store"),
            Path::new("Photos").join("._gone.jpg"),
        ]
    );
    let refused = find_finder_metadata(&root, &AtomicBool::new(false));
    if cfg!(target_os = "macos") {
        assert_eq!(refused, Err(MetadataRefusal::NotExternalVolume));
        assert_eq!(
            find_finder_metadata(
                Path::new("/Volumes/Arkwren Test No Such Disk"),
                &AtomicBool::new(false)
            ),
            Err(MetadataRefusal::NotExternalVolume)
        );
    } else {
        assert_eq!(refused, Err(MetadataRefusal::NotMacos));
    }
}

#[cfg(target_os = "macos")]
mod scan_schedule {
    use std::path::Path;

    use base::{Schedule, apply_scan_schedule, scan_agent_file, scan_agent_text};

    #[test]
    fn the_agent_runs_the_scan_at_the_chosen_rhythm() {
        let program = Path::new("/Applications/A & B.app/Contents/MacOS/arkwren-service");
        assert_eq!(scan_agent_text(program, Schedule::Off), Ok(None));
        let daily = scan_agent_text(program, Schedule::Daily)
            .expect("text")
            .expect("on");
        assert!(daily.contains("<string>com.soflution.arkwren.scan</string>"));
        assert!(daily.contains("A &amp; B.app/Contents/MacOS/arkwren-service</string>"));
        assert!(daily.contains("<string>scan</string>"));
        assert!(!daily.contains("Weekday") && !daily.contains("<key>Day</key>"));
        let weekly = scan_agent_text(program, Schedule::Weekly)
            .expect("text")
            .expect("on");
        assert!(weekly.contains("<key>Weekday</key>"));
        let monthly = scan_agent_text(program, Schedule::Monthly)
            .expect("text")
            .expect("on");
        assert!(monthly.contains("<key>Day</key>"));
        assert!(scan_agent_text(Path::new("relative/program"), Schedule::Daily).is_err());
    }

    #[test]
    fn simulated_it_says_what_it_would_do_and_writes_nothing() {
        let home = Path::new(env!("CARGO_TARGET_TMPDIR")).join("schedule-home");
        std::fs::create_dir_all(&home).expect("home");
        let program = home.join("arkwren-service");
        std::fs::write(&program, b"").expect("program");
        let change =
            apply_scan_schedule(&home, &program, Schedule::Weekly, 501, true).expect("simulated");
        assert!(change.simulated);
        assert_eq!(change.file, scan_agent_file(&home));
        assert!(!change.file.exists(), "a simulation writes nothing");
        assert_eq!(
            change.commands,
            [
                "/bin/launchctl bootout gui/501/com.soflution.arkwren.scan".to_string(),
                format!("/bin/launchctl bootstrap gui/501 {}", change.file.display()),
            ]
        );
        let off = apply_scan_schedule(&home, &program, Schedule::Off, 501, true).expect("off");
        assert_eq!(off.text, None);
        assert_eq!(off.commands.len(), 1);
        let missing = home.join("absent");
        assert!(apply_scan_schedule(&home, &missing, Schedule::Daily, 501, true).is_err());
    }
}

#[test]
fn the_scan_schedule_is_a_setting_and_old_files_still_load() {
    let mut settings = base::Settings::default();
    assert_eq!(settings.value("scan-schedule").expect("value"), "off");
    settings.set("scan-schedule", "weekly").expect("set");
    assert_eq!(settings.scan_schedule, base::Schedule::Weekly);
    assert!(settings.set("scan-schedule", "hourly").is_err());
    let old = r#"{"version":1,"language":"auto","disposal":"trash","systemTrash":true,"retentionDays":30}"#;
    let folder = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("old-settings");
    std::fs::create_dir_all(&folder).expect("folder");
    let file = folder.join("settings.json");
    std::fs::write(&file, old).expect("file");
    let loaded = base::load_settings(&file).expect("an older file loads");
    assert_eq!(loaded.scan_schedule, base::Schedule::Off);
}
