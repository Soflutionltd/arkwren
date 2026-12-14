//! App permissions read from pretend consent databases in a test folder.
#![cfg(target_os = "macos")]

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use base::{Decision, app_permissions};

fn folder(name: &str) -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let path = base.join(format!("arkwren-permissions-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("folder");
    path
}

fn database(home: &Path) -> PathBuf {
    let folder = home.join("Library/Application Support/com.apple.TCC");
    fs::create_dir_all(&folder).expect("tcc folder");
    folder.join("TCC.db")
}

#[test]
fn decisions_are_read_with_their_kind_and_weight() {
    let home = folder("home");
    let root = folder("root");
    let path = database(&home);
    let made = Command::new("/usr/bin/sqlite3")
        .arg(&path)
        .arg(
            "CREATE TABLE access (service TEXT, client TEXT, client_type INTEGER, \
             auth_value INTEGER, auth_reason INTEGER, last_modified INTEGER); \
             INSERT INTO access VALUES ('kTCCServiceCamera', 'com.example.meet', 0, 2, 3, 1700000000); \
             INSERT INTO access VALUES ('kTCCServiceMicrophone', 'com.example.meet', 0, 0, 3, 1700000001); \
             INSERT INTO access VALUES ('kTCCServiceSystemPolicyAllFiles', '/usr/local/bin/tool', 1, 2, 3, NULL); \
             INSERT INTO access VALUES ('kTCCServiceSomethingNew', 'com.example.other', 0, 3, 3, 5);",
        )
        .status()
        .expect("sqlite3");
    assert!(made.success());

    let (found, unreadable) = app_permissions(&root, &home);
    assert!(unreadable.is_empty(), "{unreadable:?}");
    assert_eq!(found.len(), 4);
    let camera = found
        .iter()
        .find(|item| item.kind == "camera")
        .expect("camera");
    assert_eq!(camera.decision, Decision::Allowed);
    assert!(camera.sensitive);
    assert_eq!(camera.changed, Some(1_700_000_000));
    let microphone = found
        .iter()
        .find(|item| item.kind == "microphone")
        .expect("mic");
    assert_eq!(microphone.decision, Decision::Denied);
    let disk = found
        .iter()
        .find(|item| item.kind == "full-disk-access")
        .expect("disk");
    assert!(disk.is_path && disk.sensitive && disk.changed.is_none());
    let other = found
        .iter()
        .find(|item| item.kind == "other")
        .expect("other");
    assert_eq!(other.decision, Decision::Limited);
    assert!(!other.sensitive);
    assert_eq!(other.service, "kTCCServiceSomethingNew");
}

#[test]
fn a_database_that_cannot_be_read_is_reported_not_guessed() {
    let home = folder("broken");
    let root = folder("broken-root");
    fs::write(
        database(&home),
        b"this is not a database at all, just some text",
    )
    .expect("write");
    let (found, unreadable) = app_permissions(&root, &home);
    assert!(found.is_empty());
    assert_eq!(unreadable.len(), 1);
    assert!(!unreadable[0].reason.is_empty());
}
