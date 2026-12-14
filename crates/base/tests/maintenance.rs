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
            run_quick_maintenance("quicklook-cache", true),
            Ok("/usr/bin/qlmanage -r cache".to_string())
        );
        assert_eq!(
            maintenance_command("dns-flush"),
            Err(MaintenanceError::NeedsAdmin)
        );
        assert_eq!(
            run_quick_maintenance("compact-mail", true),
            Err(MaintenanceError::NotOffered)
        );
    }
}
