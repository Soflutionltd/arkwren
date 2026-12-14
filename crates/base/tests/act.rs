use std::fs::{self, File, FileTimes};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::{
    Action, AppState, Disposal, EnvMap, Evidence, ExecuteError, ExecuteOptions, Match, OsKind,
    RestoreError, Rule, TokenError, execute, execute_until, history, host_os, reseal_journal,
    restore, restore_quarantined, scan_rules, user_environment,
};

struct Jail {
    root: PathBuf,
    armed: bool,
}

impl Jail {
    fn create() -> io::Result<Self> {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let tick = TICK.fetch_add(1, Ordering::Relaxed);
        // The Windows CI temp folder sits under a profile junction. The move
        // refuses that, correctly. Cargo's test directory is outside it.
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        fs::create_dir_all(&base)?;
        let root = base.join(format!(
            "arkwren-act-{}-{}-{}",
            std::process::id(),
            nanos,
            tick
        ));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(&root)?;
        Ok(Self { root, armed: true })
    }

    fn place(&self, relative: &str) -> io::Result<PathBuf> {
        if relative.is_empty() || relative.starts_with('/') || relative.starts_with('\\') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "escape"));
        }
        let mut path = self.root.clone();
        for segment in relative.split(['/', '\\']) {
            if segment.is_empty() || segment == "." || segment == ".." {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "escape"));
            }
            path.push(segment);
        }
        if !path.starts_with(&self.root) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "escape"));
        }
        Ok(path)
    }

    fn write(&self, relative: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.place(relative)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(&path)?;
        file.write_all(bytes)?;
        Ok(())
    }
}

impl Drop for Jail {
    fn drop(&mut self) {
        if self.armed
            && let Err(error) = fs::remove_dir_all(&self.root)
        {
            eprintln!(
                "test jail cleanup failed for {}: {error}",
                self.root.display()
            );
        }
    }
}

fn home_text(jail: &Jail) -> String {
    let text = jail.root.to_str().expect("utf-8 temp path");
    text.strip_prefix(r"\\?\").unwrap_or(text).to_string()
}

fn cache_layout(home: &str) -> (EnvMap, &'static str, &'static str) {
    let mut raw = EnvMap::new();
    raw.set("HOME", home);
    match host_os() {
        OsKind::Macos => {}
        OsKind::Linux => {
            raw.set("XDG_CACHE_HOME", format!("{home}/.cache"));
        }
        OsKind::Windows => {
            raw.set("LOCALAPPDATA", format!(r"{home}\AppData\Local"));
        }
    }
    let (template, relative) = match host_os() {
        OsKind::Macos => (
            "${HOME}/Library/Caches/com.example.act",
            "Library/Caches/com.example.act",
        ),
        OsKind::Linux => (
            "${XDG_CACHE_HOME}/com.example.act",
            ".cache/com.example.act",
        ),
        OsKind::Windows => (
            "${LOCALAPPDATA}/com.example.act",
            r"AppData\Local\com.example.act",
        ),
    };
    (user_environment(host_os(), &raw), template, relative)
}

fn platform() -> &'static str {
    match host_os() {
        OsKind::Macos => "darwin",
        OsKind::Linux => "linux",
        OsKind::Windows => "win32",
    }
}

fn rule(id: &str, root: &str, action: Action) -> Rule {
    let native = matches!(action, Action::Native { .. });
    Rule {
        schema: None,
        schema_version: 1,
        id: id.to_string(),
        revision: 1,
        platform: platform().to_string(),
        category: "system".to_string(),
        risk: if native {
            "recoverable".to_string()
        } else {
            "regenerable".to_string()
        },
        preselected: false,
        restorable: !native,
        roots: if native {
            Vec::new()
        } else {
            vec![root.to_string()]
        },
        match_kind: Match::Children { min_age_days: 1 },
        action,
        evidence: Evidence {
            status: "candidate".to_string(),
            rationale: "Test rule, not verified.".to_string(),
            references: Vec::new(),
        },
        origin: "test".to_string(),
        origin_commit: None,
        requires_closed: Vec::new(),
    }
}

fn make_old(path: &Path) {
    let when = SystemTime::now() - Duration::from_secs(10 * 24 * 60 * 60);
    File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(when)
        .expect("mtime");
}

fn set_directory_time(path: &Path, when: SystemTime) {
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options
            .access_mode(0x100 | 0x0010_0000)
            .custom_flags(0x0200_0000);
    }
    options
        .open(path)
        .expect("open directory")
        .set_times(FileTimes::new().set_modified(when).set_accessed(when))
        .expect("directory mtime");
}

fn link_to(target: &Path, link: &Path) {
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("symlink");
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(target, link).expect("symlink");
}

struct Fixture {
    jail: Jail,
    home: String,
    relative: String,
    file: PathBuf,
    trash: PathBuf,
    vault: PathBuf,
    journal: PathBuf,
}

fn prepare(name: &str) -> Fixture {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let file_relative = format!("{relative}/{name}");
    jail.write(&file_relative, b"cache-bytes").expect("write");
    let file = jail.place(&file_relative).expect("place");
    make_old(&file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).expect("mode");
    }
    let exclusions = jail.place("no-exclusions").expect("place");
    let plan = scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("scan");
    assert_eq!(plan.candidates().len(), 1, "one old file");
    finish(jail, home, relative.to_string(), file)
}

fn finish(jail: Jail, home: String, relative: String, file: PathBuf) -> Fixture {
    let trash = jail.place("trash").expect("trash");
    let vault = jail.place("vault").expect("vault");
    let journal = jail.place("journal.jsonl").expect("journal");
    Fixture {
        jail,
        home,
        relative,
        file,
        trash,
        vault,
        journal,
    }
}

fn options<'a>(
    fixture: &'a Fixture,
    simulate: bool,
    now: SystemTime,
    permanent: bool,
    app_state: &'a dyn Fn(&str) -> AppState,
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        simulate,
        now,
        home: &fixture.home,
        exclusions: &[],
        trash_dir: &fixture.trash,
        system_trash: false,
        vault_dir: &fixture.vault,
        journal_path: &fixture.journal,
        permanent_confirmed: permanent,
        retention: Duration::from_secs(30 * 24 * 60 * 60),
        app_state,
        quarantine: None,
    }
}

fn closed(_: &str) -> AppState {
    AppState::Closed
}

#[test]
fn simulate_keeps_the_file_and_apply_then_restore_matches() {
    let sample = prepare("keep.txt");
    let mut plan = scan_plan(&sample);
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let preview = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&sample, true, now, false, &closed),
    )
    .expect("simulate");
    assert_eq!(preview.entries[0].result, "simulated");
    assert!(sample.file.is_file());
    let applied = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&sample, false, now, false, &closed),
    )
    .expect("apply");
    assert!(!applied.stopped);
    assert_eq!(
        applied.entries[0].result,
        "moved",
        "{}",
        applied.entries[0].reason.as_deref().unwrap_or("no reason")
    );
    assert!(!sample.file.exists());
    let destination = PathBuf::from(applied.entries[0].destination.clone().expect("destination"));
    assert!(destination.starts_with(&sample.trash));
    let before = fs::read(&destination).expect("trashed bytes");
    let modified_before = fs::metadata(&destination)
        .expect("meta")
        .modified()
        .expect("mtime");
    #[cfg(unix)]
    let mode_before = {
        use std::os::unix::fs::PermissionsExt;
        fs::metadata(&destination)
            .expect("meta")
            .permissions()
            .mode()
            & 0o7777
    };
    let restored = restore(&sample.journal, &id, &sample.home).expect("restore");
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&sample.file).expect("bytes"), before);
    assert_eq!(
        fs::metadata(&sample.file)
            .expect("meta")
            .modified()
            .expect("mtime"),
        modified_before
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(mode_before, 0o640);
        assert_eq!(
            fs::metadata(&sample.file)
                .expect("meta")
                .permissions()
                .mode()
                & 0o7777,
            0o640
        );
    }
    assert!(matches!(
        restore(&sample.journal, &id, &sample.home),
        Err(RestoreError::WouldOverwrite)
    ));
}

#[test]
fn a_wrong_index_without_a_hash_is_not_restored() {
    let fixture = prepare("hashed.txt");
    let mut plan = scan_plan(&fixture);
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let applied = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("apply");
    assert_eq!(
        applied.entries[0].result,
        "moved",
        "{}",
        applied.entries[0].reason.as_deref().unwrap_or("no reason")
    );
    let journal = fixture.jail.place("journal.jsonl").expect("journal");
    let text = fs::read_to_string(&journal).expect("journal text");
    let shifted = text.replace(
        "\"identity_index\":",
        "\"identity_index\":0,\"dropped_index\":",
    );
    assert_ne!(shifted, text);
    fs::write(&journal, shifted).expect("rewrite");
    reseal_journal(&journal).expect("reseal");
    assert!(matches!(
        restore(&journal, &id, &fixture.home),
        Err(RestoreError::NotIdentical)
    ));
    assert!(!fixture.file.exists());
}

#[test]
fn a_file_changed_replaced_or_moved_is_kept() {
    let changed = prepare("changed.txt");
    let mut plan = scan_plan(&changed);
    fs::write(&changed.file, b"rewritten-longer").expect("rewrite");
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&changed, false, now, false, &closed),
    )
    .expect("changed");
    assert_eq!(report.entries[0].reason.as_deref(), Some("changed"));
    assert_eq!(fs::read(&changed.file).expect("kept"), b"rewritten-longer");

    let replaced = prepare("replaced.txt");
    let mut plan = scan_plan(&replaced);
    let target = replaced
        .jail
        .place(&format!("{}/other.txt", replaced.relative))
        .expect("other");
    fs::write(&target, b"other").expect("other");
    fs::remove_file(&replaced.file).expect("remove");
    link_to(&target, &replaced.file);
    let id = plan.candidates()[0].id.clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&replaced, false, now, false, &closed),
    )
    .expect("symlink");
    assert_eq!(report.entries[0].result, "kept");
    assert!(matches!(
        report.entries[0].reason.as_deref(),
        Some("symlink") | Some("cross-filesystem")
    ));
    assert!(
        fs::symlink_metadata(&replaced.file)
            .expect("link")
            .file_type()
            .is_symlink()
    );
    assert_eq!(fs::read(&target).expect("target"), b"other");

    let moved = prepare("moved.txt");
    let mut plan = scan_plan(&moved);
    let aside = moved
        .jail
        .place(&format!("{}/aside.txt", moved.relative))
        .expect("aside");
    fs::rename(&moved.file, &aside).expect("rename");
    let id = plan.candidates()[0].id.clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&moved, false, now, false, &closed),
    )
    .expect("moved");
    assert_eq!(report.entries[0].result, "kept");
    assert_eq!(report.entries[0].reason.as_deref(), Some("unreadable"));
    assert_eq!(fs::read(&aside).expect("aside"), b"cache-bytes");
}

#[test]
fn a_failed_backup_leaves_the_source() {
    let fixture = prepare("blocked.txt");
    fs::write(
        fixture.jail.place("trash").expect("trash file"),
        b"not a dir",
    )
    .expect("block");
    fs::write(
        fixture.jail.place("vault").expect("vault file"),
        b"not a dir",
    )
    .expect("block");
    let mut plan = scan_plan(&fixture);
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("blocked");
    assert_eq!(report.entries[0].reason.as_deref(), Some("backup-failed"));
    assert_eq!(fs::read(&fixture.file).expect("source"), b"cache-bytes");
}

#[test]
fn a_restored_directory_keeps_its_modified_time() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let folder = format!("{relative}/dated");
    jail.write(&format!("{folder}/old.txt"), b"inside")
        .expect("inside");
    make_old(&jail.place(&format!("{folder}/old.txt")).expect("old"));
    let exclusions = jail.place("no-exclusions").expect("place");
    let mut plan = scan_rules(
        &[rule("host.app.dated", template, Action::Trash)],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("scan");
    assert_eq!(plan.candidates().len(), 1);
    assert!(plan.candidates()[0].directory);
    let folder_path = jail.place(&folder).expect("folder");
    let when = SystemTime::now() - Duration::from_secs(3 * 24 * 60 * 60);
    set_directory_time(&folder_path, when);
    let before = fs::metadata(&folder_path)
        .and_then(|meta| meta.modified())
        .expect("mtime before");
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let fixture = finish(jail, home, relative.to_string(), PathBuf::new());
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("directory");
    assert_eq!(
        report.entries[0].result,
        "moved",
        "{}",
        report.entries[0].reason.as_deref().unwrap_or("no reason")
    );
    restore(&fixture.journal, &id, &fixture.home).expect("restore");
    let after = fs::metadata(&folder_path)
        .and_then(|meta| meta.modified())
        .expect("mtime after");
    assert_eq!(before, after);
    assert_eq!(
        fs::read(folder_path.join("old.txt")).expect("bytes"),
        b"inside"
    );
}

#[test]
fn a_directory_moves_and_a_symlink_inside_keeps_it() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let folder = format!("{relative}/folder");
    jail.write(&format!("{folder}/old.txt"), b"inside")
        .expect("inside");
    make_old(&jail.place(&format!("{folder}/old.txt")).expect("old"));
    let exclusions = jail.place("no-exclusions").expect("place");
    let mut plan = scan_rules(
        &[rule("host.app.folder", template, Action::Trash)],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("scan");
    assert_eq!(plan.candidates().len(), 1);
    assert!(plan.candidates()[0].directory);
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let fixture = finish(jail, home, relative.to_string(), PathBuf::new());
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("directory");
    assert_eq!(
        report.entries[0].result,
        "moved",
        "{}",
        report.entries[0].reason.as_deref().unwrap_or("no reason")
    );
    assert!(!fixture.jail.place(&folder).expect("folder").exists());

    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let folder = format!("{relative}/linked");
    jail.write(&format!("{folder}/old.txt"), b"inside")
        .expect("inside");
    make_old(&jail.place(&format!("{folder}/old.txt")).expect("old"));
    let exclusions = jail.place("no-exclusions").expect("place");
    let mut plan = scan_rules(
        &[rule("host.app.linked", template, Action::Trash)],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("scan");
    let target = jail.place(&format!("{folder}/old.txt")).expect("target");
    let link = jail.place(&format!("{folder}/link")).expect("link");
    link_to(&target, &link);
    let id = plan.candidates()[0].id.clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let fixture = finish(jail, home, relative.to_string(), PathBuf::new());
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("linked");
    // A link added after the preview is content nobody saw: the folder stays.
    // Windows refuses any link inside a folder before comparing.
    let expected = if cfg!(windows) {
        "nested-mount"
    } else {
        "changed"
    };
    assert_eq!(report.entries[0].reason.as_deref(), Some(expected));
    assert!(
        fixture
            .jail
            .place(&format!("{folder}/old.txt"))
            .expect("stays")
            .is_file()
    );
}

#[test]
fn permanent_needs_a_second_confirmation_and_native_is_not_run() {
    let fixture = prepare("permanent.txt");
    let mut plan = scan_plan(&fixture);
    let id = plan.candidates()[0].id.clone();
    plan.set_disposal(&id, Disposal::Permanent)
        .expect("disposal");
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let held = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("held");
    assert_eq!(
        held.entries[0].reason.as_deref(),
        Some("second-confirmation")
    );
    assert!(fixture.file.is_file());

    let fixture = prepare("gone.txt");
    let mut plan = scan_plan(&fixture);
    let id = plan.candidates()[0].id.clone();
    plan.set_disposal(&id, Disposal::Permanent)
        .expect("disposal");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let deleted = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, true, &closed),
    )
    .expect("deleted");
    assert_eq!(deleted.entries[0].result, "deleted");
    assert!(!fixture.file.exists());

    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, _, _) = cache_layout(&home);
    let exclusions = jail.place("no-exclusions").expect("place");
    let mut plan = scan_rules(
        &[rule(
            "host.app.native",
            "",
            Action::Native {
                tool: "example-tool".to_string(),
            },
        )],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("native scan");
    let id = plan.candidates()[0].id.clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let fixture = finish(jail, home, String::new(), PathBuf::new());
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("native");
    assert_eq!(report.entries[0].reason.as_deref(), Some("native-separate"));
}

#[test]
fn an_open_app_expired_reused_and_foreign_token_are_refused() {
    let fixture = prepare("open.txt");
    let (env, template, _) = cache_layout(&fixture.home);
    let exclusions = fixture.jail.place("no-exclusions").expect("place");
    let mut chosen = rule("host.app.act", template, Action::Trash);
    chosen.requires_closed = vec!["Example".to_string()];
    let mut plan = scan_rules(&[chosen], &env, &exclusions, SystemTime::now()).expect("scan");
    let id = plan.candidates()[0].id.clone();
    let now = SystemTime::now();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let running = |_: &str| AppState::Running;
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&fixture, false, now, false, &running),
    )
    .expect("open");
    assert_eq!(report.entries[0].reason.as_deref(), Some("app-open"));
    assert!(fixture.file.is_file());

    let mut fresh = scan_plan(&fixture);
    let fresh_id = fresh.candidates()[0].id.clone();
    let fresh_token = fresh
        .issue_token(std::slice::from_ref(&fresh_id))
        .expect("fresh token");
    let late = now + Duration::from_secs(16 * 60);
    let expired = execute(
        &mut fresh,
        &fresh_token,
        std::slice::from_ref(&fresh_id),
        &options(&fixture, false, late, false, &closed),
    );
    assert!(matches!(
        expired,
        Err(ExecuteError::Token(TokenError::Expired))
    ));
    assert!(fixture.file.is_file());

    let applied = execute(
        &mut fresh,
        &fresh_token,
        std::slice::from_ref(&fresh_id),
        &options(&fixture, false, now, false, &closed),
    )
    .expect("apply after expiry check");
    assert_eq!(
        applied.entries[0].result,
        "moved",
        "{}",
        applied.entries[0].reason.as_deref().unwrap_or("no reason")
    );
    let reused = execute(
        &mut fresh,
        &fresh_token,
        std::slice::from_ref(&fresh_id),
        &options(&fixture, false, now, false, &closed),
    );
    assert!(matches!(
        reused,
        Err(ExecuteError::Token(TokenError::Reused))
    ));

    let other = prepare("other.txt");
    let other_plan = scan_plan(&other);
    let foreign = other_plan
        .issue_token(std::slice::from_ref(&other_plan.candidates()[0].id))
        .expect("foreign");
    let mut untouched = scan_plan(&other);
    let untouched_id = untouched.candidates()[0].id.clone();
    let refused = execute(
        &mut untouched,
        &foreign,
        std::slice::from_ref(&untouched_id),
        &options(&other, false, now, false, &closed),
    );
    assert!(matches!(
        refused,
        Err(ExecuteError::Token(TokenError::NotAuthentic))
    ));
}

fn scan_plan(fixture: &Fixture) -> base::Plan {
    let (env, template, _) = cache_layout(&fixture.home);
    let exclusions = fixture.jail.place("no-exclusions").expect("place");
    scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("scan")
}

#[test]
fn the_history_lists_results_and_a_stop_leaves_the_rest_untouched() {
    let sample = prepare("first.txt");
    let second = format!("{}/second.txt", sample.relative);
    sample.jail.write(&second, b"other").expect("second");
    let second_file = sample.jail.place(&second).expect("place");
    make_old(&second_file);
    let mut plan = scan_plan(&sample);
    let ids: Vec<String> = plan
        .candidates()
        .iter()
        .map(|candidate| candidate.id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
    let token = plan.issue_token(&ids).expect("token");
    let asked = std::cell::Cell::new(0);
    let stop = || {
        asked.set(asked.get() + 1);
        asked.get() > 1
    };
    let report = execute_until(
        &mut plan,
        &token,
        &ids,
        &options(&sample, false, SystemTime::now(), false, &closed),
        &stop,
    )
    .expect("apply");
    assert!(report.interrupted);
    assert_eq!(report.entries.len(), 1, "only the first item ran");
    assert_eq!(report.entries[0].result, "moved");
    let untouched = [&sample.file, &second_file]
        .iter()
        .filter(|path| path.exists())
        .count();
    assert_eq!(untouched, 1, "the second item stays in place");
    let past = history(&sample.journal).expect("history");
    assert_eq!(past.len(), 1, "{past:?}");
    assert_eq!(past[0].entry.id, report.entries[0].id);
    assert_eq!(past[0].entry.result, "moved");
    restore(&sample.journal, &past[0].entry.id, &sample.home).expect("restore");
    let results: Vec<String> = history(&sample.journal)
        .expect("history")
        .into_iter()
        .map(|item| item.entry.result)
        .collect();
    assert_eq!(results, ["moved", "restored"]);
}

fn quarantine_options<'a>(
    fixture: &'a Fixture,
    folder: &'a Path,
    key: &'a [u8; 32],
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        quarantine: Some(base::Quarantine { dir: folder, key }),
        ..options(fixture, false, SystemTime::now(), false, &closed)
    }
}

fn quarantined(fixture: &Fixture, folder: &Path, key: &[u8; 32]) -> (String, PathBuf) {
    let mut plan = scan_plan(fixture);
    let id = plan.candidates()[0].id.clone();
    plan.set_disposal(&id, Disposal::Quarantine)
        .expect("quarantine");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &quarantine_options(fixture, folder, key),
    )
    .expect("apply");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let sealed = PathBuf::from(report.entries[0].destination.clone().expect("sealed"));
    (id, sealed)
}

#[test]
fn quarantine_without_a_key_keeps_the_file() {
    let sample = prepare("threat.bin");
    let mut plan = scan_plan(&sample);
    let id = plan.candidates()[0].id.clone();
    plan.set_disposal(&id, Disposal::Quarantine)
        .expect("quarantine");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&sample, false, SystemTime::now(), false, &closed),
    )
    .expect("apply");
    assert_eq!(report.entries[0].result, "kept");
    assert_eq!(
        report.entries[0].reason.as_deref(),
        Some("no-quarantine-key")
    );
    assert!(sample.file.is_file());
}

#[test]
fn quarantine_seals_the_file_and_only_its_key_brings_it_back() {
    let sample = prepare("threat.bin");
    let folder = sample.jail.place("quarantine").expect("place");
    let key = [9u8; 32];
    let modified_before = fs::metadata(&sample.file)
        .expect("meta")
        .modified()
        .expect("mtime");
    let (id, sealed) = quarantined(&sample, &folder, &key);
    assert!(!sample.file.exists());
    assert!(sealed.starts_with(&folder));
    let bytes = fs::read(&sealed).expect("sealed bytes");
    assert!(!bytes.windows(11).any(|window| window == b"cache-bytes"));
    assert!(matches!(
        restore(&sample.journal, &id, &sample.home),
        Err(RestoreError::NeedsKey)
    ));
    assert!(matches!(
        restore_quarantined(&sample.journal, &id, &sample.home, &[8u8; 32]),
        Err(RestoreError::Altered)
    ));
    assert!(!sample.file.exists() && sealed.is_file());
    let restored = restore_quarantined(&sample.journal, &id, &sample.home, &key).expect("restore");
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&sample.file).expect("bytes"), b"cache-bytes");
    assert_eq!(
        fs::metadata(&sample.file)
            .expect("meta")
            .modified()
            .expect("mtime"),
        modified_before
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&sample.file)
                .expect("meta")
                .permissions()
                .mode()
                & 0o7777,
            0o640
        );
    }
    assert!(
        !sealed.exists(),
        "the sealed copy goes once the file is back"
    );
}

#[test]
fn a_quarantine_restore_never_overwrites_and_refuses_an_altered_seal() {
    let sample = prepare("threat.bin");
    let folder = sample.jail.place("quarantine").expect("place");
    let key = [9u8; 32];
    let (id, sealed) = quarantined(&sample, &folder, &key);
    fs::write(&sample.file, b"new file").expect("recreate");
    assert!(matches!(
        restore_quarantined(&sample.journal, &id, &sample.home, &key),
        Err(RestoreError::WouldOverwrite)
    ));
    assert_eq!(fs::read(&sample.file).expect("bytes"), b"new file");
    assert!(sealed.is_file());
    fs::remove_file(&sample.file).expect("clear");
    let mut bytes = fs::read(&sealed).expect("sealed");
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    fs::write(&sealed, &bytes).expect("alter");
    assert!(restore_quarantined(&sample.journal, &id, &sample.home, &key).is_err());
    assert!(!sample.file.exists());
}

#[test]
fn a_selection_confirmed_on_screen_is_previewed_then_moved_to_the_folder_trash() {
    let fixture = prepare("screen.bin");
    let (env, _, _) = cache_layout(&fixture.home);
    let places = base::places(host_os(), &env).expect("places");
    let settings = base::Settings {
        system_trash: false,
        ..base::Settings::default()
    };
    let mut plan = scan_plan(&fixture);
    let selection: Vec<String> = plan
        .candidates()
        .iter()
        .map(|candidate| candidate.id.clone())
        .collect();

    let preview = base::clean_selection(
        &mut plan,
        &selection,
        &places,
        &settings,
        &fixture.home,
        true,
    )
    .expect("preview");
    assert_eq!(preview.entries.len(), 1);
    assert_eq!(preview.entries[0].result, "simulated");
    assert!(fixture.file.exists(), "a preview moves nothing");

    let done = base::clean_selection(
        &mut plan,
        &selection,
        &places,
        &settings,
        &fixture.home,
        false,
    )
    .expect("run");
    assert_eq!(done.entries[0].result, "moved");
    assert!(!fixture.file.exists(), "the file left its place");
    let kept_in_trash = fs::read_dir(&places.folder_trash)
        .expect("trash")
        .filter_map(Result::ok)
        .count();
    assert_eq!(kept_in_trash, 1, "and waits in the folder trash");

    // The plan is spent: the same confirmation cannot run twice.
    assert!(
        base::clean_selection(
            &mut plan,
            &selection,
            &places,
            &settings,
            &fixture.home,
            false,
        )
        .is_err()
    );
}
