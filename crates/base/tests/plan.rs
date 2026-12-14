use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::{
    Action, Disposal, EnvMap, Evidence, Match, OsKind, Rule, TokenError, host_os, scan_rules,
    user_environment,
};

struct Jail {
    root: PathBuf,
    armed: bool,
}

impl Jail {
    fn create() -> io::Result<Self> {
        // Parallel tests can share a process and a coarse clock. The counter
        // keeps two jails from choosing the same directory.
        static TICK: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let tick = TICK.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "arkwren-plan-{}-{}-{}",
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

    fn close(mut self) -> io::Result<()> {
        self.armed = false;
        fs::remove_dir_all(&self.root)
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
            "${HOME}/Library/Caches/com.example.plan",
            "Library/Caches/com.example.plan",
        ),
        OsKind::Linux => (
            "${XDG_CACHE_HOME}/com.example.plan",
            ".cache/com.example.plan",
        ),
        OsKind::Windows => (
            "${LOCALAPPDATA}/com.example.plan",
            r"AppData\Local\com.example.plan",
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

fn rule(id: &str, root: &str, kind: Match, action: Action) -> Rule {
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
        match_kind: kind,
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

#[test]
fn scan_keeps_fresh_files_symlinks_and_nested_rules() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    jail.write(&format!("{relative}/keep.txt"), b"old")
        .expect("keep");
    jail.write(&format!("{relative}/fresh.txt"), b"new")
        .expect("fresh");
    jail.write(&format!("{relative}/nested/inner.txt"), b"inner")
        .expect("inner");
    make_old(&jail.place(&format!("{relative}/keep.txt")).expect("place"));
    make_old(
        &jail
            .place(&format!("{relative}/nested/inner.txt"))
            .expect("place"),
    );
    let link = jail.place(&format!("{relative}/link")).expect("place");
    #[cfg(unix)]
    std::os::unix::fs::symlink(
        jail.place(&format!("{relative}/keep.txt")).expect("target"),
        &link,
    )
    .expect("symlink");
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(
        jail.place(&format!("{relative}/keep.txt")).expect("target"),
        &link,
    )
    .expect("symlink");

    let parent = rule(
        "host.app.parent",
        template,
        Match::Children { min_age_days: 1 },
        Action::Trash,
    );
    let child_root = format!("{template}/nested");
    let child = rule(
        "host.app.child",
        &child_root,
        Match::Children { min_age_days: 1 },
        Action::Trash,
    );
    let exclusions = jail.place("no-exclusions").expect("place");
    let plan = scan_rules(&[parent, child], &env, &exclusions, SystemTime::now()).expect("scan");
    let paths: Vec<&str> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| candidate.path.as_deref())
        .collect();
    assert!(
        paths.iter().any(|path| path.ends_with("keep.txt")),
        "{paths:?}"
    );
    assert!(
        paths.iter().all(|path| !path.ends_with("fresh.txt")),
        "{paths:?}"
    );
    assert!(
        paths.iter().all(|path| !path.ends_with("link")),
        "{paths:?}"
    );
    let inner = plan
        .candidates()
        .iter()
        .find(|candidate| {
            candidate
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("inner.txt"))
        })
        .expect("inner");
    assert_eq!(inner.rule, "host.app.child");
    assert!(
        plan.candidates()
            .iter()
            .all(|candidate| !candidate.suggested)
    );
    jail.close().expect("close");
}

#[test]
fn mono_rule_does_not_take_a_unity_engine() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let mut raw = EnvMap::new();
    raw.set("HOME", &home);
    let env = user_environment(host_os(), &raw);
    jail.write(
        ".steam/steamapps/common/Game_Data/Mono/engine.dll",
        b"unity",
    )
    .expect("unity");
    jail.write(".steam/steamapps/common/Redist/Mono/redist.dll", b"redist")
        .expect("redist");
    make_old(
        &jail
            .place(".steam/steamapps/common/Game_Data/Mono/engine.dll")
            .expect("place"),
    );
    make_old(
        &jail
            .place(".steam/steamapps/common/Redist/Mono/redist.dll")
            .expect("place"),
    );
    let rule = rule(
        "host.steam.redist",
        "${HOME}/.steam/steamapps",
        Match::Redist {
            names: vec!["Mono".to_string()],
            min_age_days: 1,
        },
        Action::Trash,
    );
    let exclusions = jail.place("no-exclusions").expect("place");
    let plan = scan_rules(&[rule], &env, &exclusions, SystemTime::now()).expect("scan");
    let paths: Vec<&str> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| candidate.path.as_deref())
        .collect();
    assert!(
        paths.iter().any(|path| path.contains("Redist")),
        "{paths:?}"
    );
    assert!(
        paths.iter().all(|path| !path.contains("Game_Data")),
        "{paths:?}"
    );
    jail.close().expect("close");
}

#[test]
fn an_empty_variable_adds_no_candidate() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let mut raw = EnvMap::new();
    raw.set("HOME", &home);
    raw.set("XDG_CACHE_HOME", "");
    let env = user_environment(host_os(), &raw);
    jail.write(".cache/com.example.plan/keep.txt", b"old")
        .expect("decoy");
    let rule = rule(
        "host.app.cache",
        "${XDG_CACHE_HOME}/com.example.plan",
        Match::Children { min_age_days: 1 },
        Action::Trash,
    );
    let exclusions = jail.place("no-exclusions").expect("place");
    let plan = scan_rules(&[rule], &env, &exclusions, SystemTime::now()).expect("scan");
    assert!(plan.candidates().is_empty());
    jail.close().expect("close");
}

#[test]
fn unreadable_exclusions_stop_the_scan() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, _) = cache_layout(&home);
    let directory = jail.place("exclusions-dir").expect("place");
    fs::create_dir(&directory).expect("dir");
    let rule = rule(
        template,
        template,
        Match::Children { min_age_days: 1 },
        Action::Trash,
    );
    let error = scan_rules(&[rule], &env, &directory, SystemTime::now()).expect_err("stop");
    let text = error.to_string();
    assert!(text.contains("cannot be read"), "{text}");
    jail.close().expect("close");
}

#[test]
fn digest_changes_when_the_file_changes_and_tokens_are_bound() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let file = format!("{relative}/keep.txt");
    jail.write(&file, b"one").expect("write");
    make_old(&jail.place(&file).expect("place"));
    let rule = rule(
        "host.app.cache",
        template,
        Match::Children { min_age_days: 1 },
        Action::Trash,
    );
    let exclusions = jail.place("no-exclusions").expect("place");
    let now = SystemTime::now();
    let mut first = scan_rules(std::slice::from_ref(&rule), &env, &exclusions, now).expect("first");
    assert_eq!(first.candidates().len(), 1);
    let id = first.candidates()[0].id.clone();
    let token = first.issue_token(std::slice::from_ref(&id)).expect("token");
    assert!(first.issue_token(&[]).is_err());
    assert_eq!(
        first.consume(&token, &["other".to_string()], now),
        Err(TokenError::UnknownCandidate)
    );
    assert_eq!(
        first.consume(&token, &[id.clone(), id.clone()], now),
        Err(TokenError::DuplicateCandidate)
    );

    jail.write(&file, b"one-plus").expect("rewrite");
    make_old(&jail.place(&file).expect("place"));
    let mut second = scan_rules(&[rule], &env, &exclusions, now).expect("second");
    assert_ne!(first.digest(), second.digest());
    let late = now + Duration::from_secs(16 * 60);
    assert_eq!(
        first.consume(&token, std::slice::from_ref(&id), late),
        Err(TokenError::Expired)
    );
    first
        .consume(&token, std::slice::from_ref(&id), now)
        .expect("apply");
    assert_eq!(first.consume(&token, &[id], now), Err(TokenError::Reused));
    let second_id = second.candidates()[0].id.clone();
    assert_eq!(
        second.consume(&token, &[second_id], now),
        Err(TokenError::NotAuthentic)
    );
    jail.close().expect("close");
}

#[test]
fn native_tools_are_listed_and_held_rules_are_not() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, _, _) = cache_layout(&home);
    let native = rule(
        "host.app.pnpm",
        "",
        Match::Hold,
        Action::Native {
            tool: "pnpm-prune".to_string(),
        },
    );
    let held = rule(
        "host.database.browser",
        "${HOME}",
        Match::Hold,
        Action::Hold,
    );
    let exclusions = jail.place("no-exclusions").expect("place");
    let plan = scan_rules(&[native, held], &env, &exclusions, SystemTime::now()).expect("scan");
    assert_eq!(plan.candidates().len(), 1);
    assert_eq!(plan.candidates()[0].disposal, Disposal::Native);
    assert!(!plan.candidates()[0].restorable);
    assert!(!plan.candidates()[0].suggested);
    assert!(plan.candidates()[0].path.is_none());
    jail.close().expect("close");
}

#[test]
fn the_fingerprint_and_item_codes_survive_a_rescan_and_follow_changes() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let file = format!("{relative}/keep.txt");
    jail.write(&file, b"one").expect("write");
    make_old(&jail.place(&file).expect("place"));
    let rule = rule(
        "host.app.cache",
        template,
        Match::Children { min_age_days: 1 },
        Action::Trash,
    );
    let exclusions = jail.place("no-exclusions").expect("place");
    let now = SystemTime::now();
    let scan = || scan_rules(std::slice::from_ref(&rule), &env, &exclusions, now).expect("scan");
    let first = scan();
    let again = scan();
    assert_eq!(first.candidates().len(), 1);
    assert_ne!(first.candidates()[0].id, again.candidates()[0].id);
    assert_eq!(first.candidates()[0].code(), again.candidates()[0].code());
    assert_eq!(first.fingerprint(), again.fingerprint());

    let mut vault = scan();
    let id = vault.candidates()[0].id.clone();
    vault.set_disposal(&id, Disposal::Vault).expect("vault");
    assert_ne!(first.fingerprint(), vault.fingerprint());

    jail.write(&file, b"one-plus").expect("rewrite");
    make_old(&jail.place(&file).expect("place"));
    let changed = scan();
    assert_eq!(first.candidates()[0].code(), changed.candidates()[0].code());
    assert_ne!(first.fingerprint(), changed.fingerprint());
    jail.close().expect("close");
}
