use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::{
    Action, AppState, EnvMap, ExecuteOptions, Match, OsKind, Rule, bundled_rules, execute,
    expand_scope, host_os, restore, scan_rules, user_environment,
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
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        fs::create_dir_all(&base)?;
        let root = base.join(format!(
            "arkwren-bench-{}-{}-{}",
            std::process::id(),
            nanos,
            tick
        ));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(&root)?;
        Ok(Self { root, armed: true })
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

fn platform() -> &'static str {
    match host_os() {
        OsKind::Macos => "darwin",
        OsKind::Linux => "linux",
        OsKind::Windows => "win32",
    }
}

/// The simulated system folders sit in a hidden folder of the profile: a
/// visible top folder is personal, and a place beside the profile is, on
/// Windows, inside another account's tree.
fn environment(home: &str) -> EnvMap {
    let root = format!(r"{home}\.machine");
    let mut raw = EnvMap::new();
    raw.set("HOME", home);
    raw.set("XDG_CACHE_HOME", format!("{home}/.cache"));
    raw.set("XDG_CONFIG_HOME", format!("{home}/.config"));
    raw.set("XDG_DATA_HOME", format!("{home}/.local/share"));
    raw.set("LOCALAPPDATA", format!(r"{home}\AppData\Local"));
    raw.set("APPDATA", format!(r"{home}\AppData\Roaming"));
    raw.set("PROGRAMDATA", format!(r"{root}\ProgramData"));
    raw.set("LIBRARY", format!("{home}/Library"));
    raw.set("CACHES", format!("{home}/Library/Caches"));
    raw.set("APP_SUPPORT", format!("{home}/Library/Application Support"));
    raw.set("TEMP", format!(r"{home}\AppData\Local\Temp"));
    raw.set("TMPDIR", format!("{home}/tmp"));
    raw.set("WINDIR", format!(r"{root}\Windows"));
    raw.set("PROGRAMFILES", format!(r"{root}\Program Files"));
    raw.set("PROGRAMFILES_X86", format!(r"{root}\Program Files (x86)"));
    user_environment(host_os(), &raw)
}

fn age_days(rule: &Rule) -> u32 {
    let days = match &rule.match_kind {
        Match::Hold => 1,
        Match::Children { min_age_days }
        | Match::ChildSubdir { min_age_days, .. }
        | Match::NamedChildren { min_age_days, .. }
        | Match::Files { min_age_days, .. }
        | Match::Recursive { min_age_days, .. }
        | Match::Redist { min_age_days, .. } => *min_age_days,
    };
    days.saturating_add(2)
}

fn write_old(path: &Path, bytes: &[u8], days: u32) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent");
    }
    let mut file = File::create(path).expect("create");
    file.write_all(bytes).expect("write");
    let when = SystemTime::now() - Duration::from_secs(u64::from(days) * 24 * 60 * 60);
    file.set_modified(when).expect("mtime");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o640)).expect("mode");
    }
}

fn link_at(target: &Path, link: &Path) {
    if let Some(parent) = link.parent() {
        fs::create_dir_all(parent).expect("link parent");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(target, link).expect("symlink");
    #[cfg(windows)]
    if target.is_dir() {
        std::os::windows::fs::symlink_dir(target, link).expect("symlink");
    } else {
        std::os::windows::fs::symlink_file(target, link).expect("symlink");
    }
}

struct Planted {
    /// Path that must become a candidate. Empty when the rule must select nothing.
    candidate: Option<PathBuf>,
    /// Paths that must not become candidates.
    rejected: Vec<PathBuf>,
    /// File whose bytes must come back after a restore.
    proof: Option<PathBuf>,
}

fn first_root(rule: &Rule, env: &EnvMap) -> PathBuf {
    let template = rule.roots.first().unwrap_or_else(|| {
        panic!("{} has no root", rule.id);
    });
    let text = expand_scope(template, env, host_os()).unwrap_or_else(|error| {
        panic!("{} root {template} did not expand: {error}", rule.id);
    });
    PathBuf::from(text)
}

fn nearby(name: &str) -> String {
    format!("{name}-nearby")
}

fn plant(rule: &Rule, root: &Path) -> Planted {
    let days = age_days(rule);
    fs::create_dir_all(root).expect("root");
    match &rule.match_kind {
        Match::Hold => {
            let proof = root.join("old.txt");
            write_old(&proof, b"held", days);
            Planted {
                candidate: None,
                rejected: vec![proof],
                proof: None,
            }
        }
        Match::Children { .. } => {
            let matched = root.join("old.txt");
            let fresh = root.join("fresh.txt");
            let link = root.join("link");
            write_old(&matched, b"old", days);
            fs::write(&fresh, b"fresh").expect("fresh");
            link_at(&matched, &link);
            Planted {
                candidate: Some(matched.clone()),
                rejected: vec![fresh, link, root.to_path_buf()],
                proof: Some(matched),
            }
        }
        Match::ChildSubdir { path, .. } => {
            // Kudu reads `root/*/sub`: the folder named by the rule inside
            // each child of the root.
            let child = root.join("profile");
            let sub = path.iter().fold(child.clone(), |dir, part| dir.join(part));
            let matched = sub.join("old.txt");
            let fresh = sub.join("fresh.txt");
            let link = sub.join("link");
            let neighbor = child.join(nearby(path.last().map(String::as_str).unwrap_or("sub")));
            let misplaced = path
                .iter()
                .fold(root.to_path_buf(), |dir, part| dir.join(part));
            write_old(&matched, b"old", days);
            fs::write(&fresh, b"fresh").expect("fresh");
            link_at(&matched, &link);
            write_old(&neighbor.join("old.txt"), b"near", days);
            write_old(&misplaced.join("old.txt"), b"misplaced", days);
            Planted {
                candidate: Some(matched.clone()),
                rejected: vec![fresh, link, sub, neighbor, misplaced.join("old.txt")],
                proof: Some(matched),
            }
        }
        Match::NamedChildren { names, .. } => plant_named(root, names, true, days),
        Match::Files { names, .. } => plant_named(root, names, false, days),
        Match::Recursive {
            anchor,
            targets,
            excluded_ancestors,
            ..
        } => {
            let file_name = root
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("");
            assert!(
                file_name.eq_ignore_ascii_case(anchor),
                "{} root {file_name} is not the anchor {anchor}",
                rule.id
            );
            let target = targets.first().expect("recursive target");
            let matched = root.join("Profile").join(target);
            write_old(&matched.join("old.txt"), b"old", days);
            let neighbor = root.join("Profile").join(nearby(target));
            write_old(&neighbor.join("old.txt"), b"near", days);
            let fresh = root.join("Profile").join("fresh.txt");
            fs::write(&fresh, b"fresh").expect("fresh");
            let link = root.join("Profile").join("link");
            link_at(&matched, &link);
            let mut rejected = vec![neighbor, fresh, link, root.join("Profile")];
            if let Some(blocked) = excluded_ancestors.first() {
                let hidden = root.join("Profile").join(blocked).join(target);
                write_old(&hidden.join("old.txt"), b"hidden", days);
                rejected.push(hidden);
            }
            Planted {
                candidate: Some(matched.clone()),
                rejected,
                proof: Some(matched.join("old.txt")),
            }
        }
        Match::Redist { names, .. } => {
            let name = names
                .iter()
                .find(|name| name.len() >= 5 && !name.eq_ignore_ascii_case("Mono"))
                .or_else(|| names.first())
                .expect("redist name");
            let library = root.join("library");
            let matched = if name.eq_ignore_ascii_case("Mono") {
                library.join("Redist").join("Mono")
            } else {
                library.join(name)
            };
            write_old(&matched.join("old.txt"), b"old", days);
            let neighbor = library.join(nearby(name));
            write_old(&neighbor.join("old.txt"), b"near", days);
            let hidden = library.join("Game_Data").join(name);
            write_old(&hidden.join("old.txt"), b"hidden", days);
            let link = library.join("link");
            link_at(&matched, &link);
            Planted {
                candidate: Some(matched.clone()),
                rejected: vec![neighbor, hidden, link, library],
                proof: Some(matched.join("old.txt")),
            }
        }
    }
}

fn plant_named(root: &Path, names: &[String], directory: bool, days: u32) -> Planted {
    let name = names.first().expect("name");
    let matched = name
        .split(['/', '\\'])
        .fold(root.to_path_buf(), |dir, part| dir.join(part));
    let proof = if directory {
        let file = matched.join("old.txt");
        write_old(&file, b"old", days);
        file
    } else {
        write_old(&matched, b"old", days);
        matched.clone()
    };
    let neighbor = root.join(nearby(name.split(['/', '\\']).next().unwrap_or(name)));
    if directory {
        write_old(&neighbor.join("old.txt"), b"near", days);
    } else {
        write_old(&neighbor, b"near", days);
    }
    let mut rejected = vec![neighbor, root.to_path_buf()];
    if let Some(second) = names.get(1) {
        let extra = second
            .split(['/', '\\'])
            .fold(root.to_path_buf(), |dir, part| dir.join(part));
        if directory {
            fs::create_dir_all(&extra).expect("fresh dir");
            fs::write(extra.join("fresh.txt"), b"fresh").expect("fresh");
        } else {
            if let Some(parent) = extra.parent() {
                fs::create_dir_all(parent).expect("fresh parent");
            }
            fs::write(&extra, b"fresh").expect("fresh");
        }
        rejected.push(extra);
    }
    let link = root.join("link");
    link_at(&matched, &link);
    rejected.push(link);
    Planted {
        candidate: Some(matched),
        rejected,
        proof: Some(proof),
    }
}

fn closed(_: &str) -> AppState {
    AppState::Closed
}

fn exercise(rule: &Rule) {
    let jail = Jail::create().unwrap_or_else(|error| panic!("{} jail: {error}", rule.id));
    let home = home_text(&jail);
    let env = environment(&home);
    let exclusions = jail.root.join("no-exclusions");
    let trash = jail.root.join("trash");
    let vault = jail.root.join("vault");
    let journal = jail.root.join("journal.jsonl");
    if let Action::Native { .. } = &rule.action {
        let mut plan = scan_rules(
            std::slice::from_ref(rule),
            &env,
            &exclusions,
            SystemTime::now(),
        )
        .unwrap_or_else(|error| panic!("{} scan: {error}", rule.id));
        assert_eq!(plan.candidates().len(), 1, "{}", rule.id);
        assert!(!plan.candidates()[0].suggested, "{}", rule.id);
        let id = plan.candidates()[0].id.clone();
        let now = SystemTime::now();
        let token = plan
            .issue_token(std::slice::from_ref(&id))
            .unwrap_or_else(|error| panic!("{} token: {error:?}", rule.id));
        let report = execute(
            &mut plan,
            &token,
            std::slice::from_ref(&id),
            &options(&home, &trash, &vault, &journal, false, now),
        )
        .unwrap_or_else(|error| panic!("{} execute: {error}", rule.id));
        assert_eq!(
            report.entries[0].reason.as_deref(),
            Some("native-separate"),
            "{}",
            rule.id
        );
        return;
    }
    if matches!(rule.action, Action::Hold) || matches!(rule.match_kind, Match::Hold) {
        let root = if rule.roots.is_empty() {
            None
        } else {
            Some(first_root(rule, &env))
        };
        if let Some(root) = &root {
            let _ = plant(rule, root);
        }
        let plan = scan_rules(
            std::slice::from_ref(rule),
            &env,
            &exclusions,
            SystemTime::now(),
        )
        .unwrap_or_else(|error| panic!("{} scan: {error}", rule.id));
        assert!(
            plan.candidates().is_empty(),
            "{} selected {:?}",
            rule.id,
            plan.candidates()
                .iter()
                .filter_map(|candidate| candidate.path.clone())
                .collect::<Vec<_>>()
        );
        return;
    }
    let root = first_root(rule, &env);
    let planted = plant(rule, &root);
    let mut plan = scan_rules(
        std::slice::from_ref(rule),
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .unwrap_or_else(|error| panic!("{} scan: {error}", rule.id));
    let paths: Vec<String> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| candidate.path.clone())
        .collect();
    let matched = planted.candidate.expect("trash rule plants a match");
    let matched_text = matched.to_str().expect("utf-8").to_string();
    assert!(
        paths.iter().any(|path| path == &matched_text),
        "{} did not select {matched_text}, got {paths:?}",
        rule.id
    );
    for rejected in &planted.rejected {
        let text = rejected.to_str().expect("utf-8");
        assert!(
            !paths.iter().any(|path| path == text),
            "{} selected rejected {text}",
            rule.id
        );
    }
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == Some(matched_text.as_str()))
        .expect("candidate")
        .id
        .clone();
    assert!(
        !plan
            .candidates()
            .iter()
            .any(|candidate| candidate.suggested),
        "{} is preselected",
        rule.id
    );
    let now = SystemTime::now();
    let token = plan
        .issue_token(std::slice::from_ref(&id))
        .unwrap_or_else(|error| panic!("{} token: {error:?}", rule.id));
    let preview = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, true, now),
    )
    .unwrap_or_else(|error| panic!("{} simulate: {error}", rule.id));
    if matches!(
        rule.category.as_str(),
        "app" | "browser" | "gaming" | "steam"
    ) && rule.requires_closed.is_empty()
    {
        // Until the rule names the programs to close, nothing it selects moves.
        assert_eq!(preview.entries[0].result, "kept", "{}", rule.id);
        assert_eq!(
            preview.entries[0].reason.as_deref(),
            Some("app-unknown"),
            "{}",
            rule.id
        );
        assert!(matched.exists(), "{}", rule.id);
        return;
    }
    assert_eq!(preview.entries[0].result, "simulated", "{}", rule.id);
    assert!(matched.exists(), "{}", rule.id);
    let proof_path = planted.proof.clone().expect("proof");
    let modified_before = fs::metadata(&proof_path)
        .and_then(|meta| meta.modified())
        .unwrap_or_else(|error| panic!("{} mtime: {error}", rule.id));
    let applied = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, false, now),
    )
    .unwrap_or_else(|error| panic!("{} apply: {error}", rule.id));
    assert_eq!(
        applied.entries[0].result,
        "moved",
        "{} {}",
        rule.id,
        applied.entries[0].reason.as_deref().unwrap_or("no reason")
    );
    assert!(!matched.exists(), "{}", rule.id);
    let proof = proof_path;
    let destination = PathBuf::from(
        applied.entries[0]
            .destination
            .clone()
            .unwrap_or_else(|| panic!("{id} has no destination", id = rule.id)),
    );
    let relative = proof.strip_prefix(&matched).unwrap_or(Path::new(""));
    let saved_path = if relative.as_os_str().is_empty() {
        destination
    } else {
        destination.join(relative)
    };
    let saved = fs::read(&saved_path).unwrap_or_else(|error| {
        panic!("{} moved bytes: {error}", rule.id);
    });
    restore(&journal, &id, &home).unwrap_or_else(|error| panic!("{} restore: {error:?}", rule.id));
    assert_eq!(fs::read(&proof).expect("restored"), saved, "{}", rule.id);
    assert_eq!(
        fs::metadata(&proof)
            .and_then(|meta| meta.modified())
            .expect("restored mtime"),
        modified_before,
        "{}",
        rule.id
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&proof).expect("meta").permissions().mode() & 0o7777,
            0o640,
            "{}",
            rule.id
        );
    }
}

fn options<'a>(
    home: &'a str,
    trash: &'a Path,
    vault: &'a Path,
    journal: &'a Path,
    simulate: bool,
    now: SystemTime,
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        simulate,
        now,
        home,
        exclusions: &[],
        trash_dir: trash,
        system_trash: false,
        vault_dir: vault,
        journal_path: journal,
        permanent_confirmed: false,
        retention: Duration::from_secs(30 * 24 * 60 * 60),
        app_state: &closed,
        quarantine: None,
    }
}

#[test]
fn every_rule_for_this_system_is_benched() {
    let rules = bundled_rules().expect("bundled rules");
    let expected = rules
        .iter()
        .filter(|rule| rule.platform == platform())
        .count();
    let mine: Vec<Rule> = rules
        .into_iter()
        .filter(|rule| rule.platform == platform())
        .collect();
    assert_eq!(mine.len(), expected, "{}", platform());
    assert!(expected >= 100, "{expected} rules for {}", platform());
    for rule in &mine {
        exercise(rule);
    }
}
