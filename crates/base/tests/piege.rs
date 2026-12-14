//! Hostile tests from the step 2 review.
//! Each test arrives in the commit that fixes it. The assertions are the
//! review's. Windows uses the read-only attribute where the review used a
//! Unix mode.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::{
    Action, AppState, Disposal, EnvMap, Evidence, ExecuteError, ExecuteOptions, Match, OsKind,
    RestoreError, Rule, TokenError, execute, host_os, reconcile_journal, reseal_journal, restore,
    restore_acknowledged, scan_rules, user_environment,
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

    /// A directory cleaned up by someone else. Drop does not remove it.
    fn inert(root: PathBuf) -> Self {
        Self { root, armed: false }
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

/// A path as a person writes it: without the `\\?\` form Windows gives
/// a canonical path.
fn plain_text(path: &Path) -> String {
    let text = path.to_str().expect("utf-8 temp path");
    text.strip_prefix(r"\\?\").unwrap_or(text).to_string()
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

struct Fixture {
    jail: Jail,
    home: String,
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
    let trash = jail.place("trash").expect("trash");
    let vault = jail.place("vault").expect("vault");
    let journal = jail.place("journal.jsonl").expect("journal");
    Fixture {
        jail,
        home,
        file,
        trash,
        vault,
        journal,
    }
}

/// Home is `home_dir`. The journal, the trash and the vault live in `store`,
/// so a full home volume does not block the journal.
fn fixture_on(home_dir: &Path, store: &Jail, name: &str, bytes: &[u8]) -> Fixture {
    let canonical = fs::canonicalize(home_dir).expect("home");
    let home = {
        let text = canonical.to_str().expect("utf-8 temp path");
        text.strip_prefix(r"\\?\").unwrap_or(text).to_string()
    };
    let (_, _, relative) = cache_layout(&home);
    let mut file = canonical.clone();
    for segment in format!("{relative}/{name}").split(['/', '\\']) {
        file.push(segment);
    }
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent).expect("cache dir");
    }
    fs::write(&file, bytes).expect("write");
    make_old(&file);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&file, fs::Permissions::from_mode(0o640)).expect("mode");
    }
    Fixture {
        jail: Jail::inert(canonical),
        home,
        file,
        trash: store.place("trash").expect("trash"),
        vault: store.place("vault").expect("vault"),
        journal: store.place("journal.jsonl").expect("journal"),
    }
}

fn options<'a>(
    fixture: &'a Fixture,
    simulate: bool,
    now: SystemTime,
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
        permanent_confirmed: false,
        retention: Duration::from_secs(30 * 24 * 60 * 60),
        app_state,
        quarantine: None,
    }
}

fn closed(_: &str) -> AppState {
    AppState::Closed
}

fn go(
    fixture: &Fixture,
    plan: &mut base::Plan,
    id: &String,
    now: SystemTime,
    simulate: bool,
) -> Result<base::Report, ExecuteError> {
    let token = plan.issue_token(std::slice::from_ref(id)).expect("token");
    execute(
        plan,
        &token,
        std::slice::from_ref(id),
        &options(fixture, simulate, now, &closed),
    )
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

fn one(fixture: &Fixture) -> (base::Plan, String) {
    let (env, template, _) = cache_layout(&fixture.home);
    let exclusions = fixture.jail.place("no-exclusions").expect("place");
    let plan = scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &exclusions,
        SystemTime::now(),
    )
    .expect("scan");
    let id = plan.candidates()[0].id.clone();
    (plan, id)
}

/// Make the journal read-only until the returned guard is dropped. The guard
/// puts back the permissions the file had before.
fn lock_journal(path: &Path) -> ReleaseJournal {
    let original = fs::metadata(path).expect("metadata").permissions();
    let mut locked = original.clone();
    locked.set_readonly(true);
    fs::set_permissions(path, locked).expect("readonly");
    ReleaseJournal {
        path: path.to_path_buf(),
        original,
    }
}

struct ReleaseJournal {
    path: PathBuf,
    original: fs::Permissions,
}

impl Drop for ReleaseJournal {
    fn drop(&mut self) {
        let _ = fs::set_permissions(&self.path, self.original.clone());
    }
}

fn json_escape(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

fn write_intention(
    journal: &Path,
    id: &str,
    source: &Path,
    destination: &Path,
    device: u64,
    index: u64,
) {
    let source = json_escape(source.to_str().expect("utf-8"));
    let destination = json_escape(destination.to_str().expect("utf-8"));
    let line = format!(
        r#"{{"at":1,"id":"{id}","rule":"host.app.act","path":"{source}","bytes":1,"disposal":"trash","result":"intended","reason":null,"destination":"{destination}","content":null,"mode":null,"modified_ns":null,"readonly":null,"identity_device":{device},"identity_index":{index}}}"#
    );
    fs::write(journal, format!("{line}\n")).expect("intention");
}

#[test]
fn p01_journal_non_inscriptible_ne_doit_rien_deplacer() {
    let fixture = prepare("a.txt");
    fs::write(&fixture.journal, "").unwrap();
    let _release = lock_journal(&fixture.journal);
    let (mut plan, id) = one(&fixture);
    let executed = go(&fixture, &mut plan, &id, SystemTime::now(), false);
    println!(
        "execute={executed:?} restore={:?}",
        restore(&fixture.journal, &id, &fixture.home).map(|entry| entry.result)
    );
    assert!(fixture.file.exists(), "fichier deplace sans recu");
}

#[test]
fn p02_rotation_du_journal_garde_la_restauration() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let line = fs::read_to_string(&fixture.journal)
        .unwrap()
        .trim()
        .replace(&id, "autre")
        + "\n";
    println!(
        "octets par ligne {}, lignes avant rotation {}",
        line.len(),
        1024 * 1024 / line.len()
    );
    let mut journal = File::options().append(true).open(&fixture.journal).unwrap();
    for _ in 0..(1024 * 1024 / line.len() + 2) {
        journal.write_all(line.as_bytes()).unwrap();
    }
    drop(journal);
    fs::write(&fixture.file, b"new").unwrap();
    make_old(&fixture.file);
    let (mut plan, id2) = one(&fixture);
    go(&fixture, &mut plan, &id2, SystemTime::now(), true).unwrap();
    fs::remove_file(&fixture.file).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home);
    println!("{restored:?}");
    assert!(restored.is_ok());
}

#[test]
fn p03_retention_garde_les_recus_des_fichiers_encore_la() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    fs::write(&fixture.file, b"new").unwrap();
    make_old(&fixture.file);
    let (env, template, _) = cache_layout(&fixture.home);
    let later = SystemTime::now() + Duration::from_secs(31 * 86400);
    let mut plan = scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &fixture.jail.place("no").unwrap(),
        later,
    )
    .unwrap();
    let id2 = plan.candidates()[0].id.clone();
    go(&fixture, &mut plan, &id2, later, true).unwrap();
    fs::remove_file(&fixture.file).unwrap();
    println!(
        "fichiers en corbeille {}",
        fs::read_dir(&fixture.trash).unwrap().count()
    );
    let restored = restore(&fixture.journal, &id, &fixture.home);
    println!("{restored:?}");
    assert!(restored.is_ok());
}

#[test]
fn p04_meme_chemin_nettoye_trois_fois() {
    let fixture = prepare("a.txt");
    let mut out = vec![];
    let mut first = String::new();
    for i in 0..3 {
        fs::write(&fixture.file, format!("version{i}")).unwrap();
        make_old(&fixture.file);
        let (mut plan, id) = one(&fixture);
        if i == 0 {
            first = id.clone();
        }
        let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
        out.push((
            id == first,
            report.entries[0].result.clone(),
            report.entries[0].reason.clone(),
        ));
    }
    println!("{out:?}");
    fs::remove_file(&fixture.file).ok();
    let first_restore = restore(&fixture.journal, &first, &fixture.home)
        .map(|_| fs::read_to_string(&fixture.file).unwrap());
    fs::remove_file(&fixture.file).ok();
    let second_restore = restore(&fixture.journal, &first, &fixture.home)
        .map(|_| fs::read_to_string(&fixture.file).unwrap());
    println!("1re restauration {first_restore:?} 2e {second_restore:?}");
    // The review's file also required the second restore to succeed. After the
    // first restore the copy is back at the original path, and the test then
    // deletes it. A second call has nothing left to move. That assertion is
    // not kept. The three moves and the first version are the requirement.
    assert!(out.iter().all(|row| row.1 == "moved"));
    assert_eq!(first_restore.ok().as_deref(), Some("version0"));
    assert!(second_restore.is_err());
}

#[test]
fn q01_trois_versions_restaurables() {
    let fixture = prepare("a.txt");
    let mut ids = vec![];
    for i in 0..3 {
        fs::write(&fixture.file, format!("version{i}")).unwrap();
        make_old(&fixture.file);
        let (mut plan, id) = one(&fixture);
        let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
        assert_eq!(report.entries[0].result, "moved");
        ids.push(id);
    }
    for (i, id) in ids.iter().enumerate() {
        restore(&fixture.journal, id, &fixture.home).unwrap();
        assert_eq!(
            fs::read_to_string(&fixture.file).unwrap(),
            format!("version{i}")
        );
        fs::remove_file(&fixture.file).unwrap();
    }
}

#[test]
fn q03_ligne_coupee_puis_nettoyage() {
    let fixture = prepare("a.txt");
    fs::write(&fixture.journal, "{\"at\":1,\"id\":\"cou").unwrap();
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let text = fs::read_to_string(&fixture.journal).unwrap();
    assert!(text.lines().any(|line| {
        line.starts_with('{')
            && line.contains("intended")
            && line.contains(&id)
            && !line.contains("\"cou")
    }));
}

fn receipts(journal: &Path) -> PathBuf {
    let mut name = journal.file_name().unwrap().to_os_string();
    name.push(".receipts");
    journal.with_file_name(name)
}

#[test]
fn q04_recus_purges_quand_le_fichier_n_est_plus_la() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    fs::remove_file(report.entries[0].destination.as_ref().unwrap()).unwrap();
    fs::write(&fixture.file, b"new").unwrap();
    make_old(&fixture.file);
    let (env, template, _) = cache_layout(&fixture.home);
    let later = SystemTime::now() + Duration::from_secs(400 * 86400);
    let none = fixture.jail.place("no").unwrap();
    let mut plan = scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &none,
        later,
    )
    .unwrap();
    let id2 = plan.candidates()[0].id.clone();
    go(&fixture, &mut plan, &id2, later, true).unwrap();
    assert!(
        !fs::read_to_string(receipts(&fixture.journal))
            .unwrap()
            .contains(&id)
    );
}

#[test]
fn a_second_rotation_still_restores() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    inflate(&fixture.journal, &id);
    fs::write(&fixture.file, b"new").unwrap();
    make_old(&fixture.file);
    let (mut plan, id2) = one(&fixture);
    go(&fixture, &mut plan, &id2, SystemTime::now(), true).unwrap();
    inflate(&fixture.journal, &id2);
    let (mut plan, id3) = one(&fixture);
    go(&fixture, &mut plan, &id3, SystemTime::now(), true).unwrap();
    fs::remove_file(&fixture.file).unwrap();
    assert!(restore(&fixture.journal, &id, &fixture.home).is_ok());
}

fn inflate(journal: &Path, id: &str) {
    let line = fs::read_to_string(journal)
        .unwrap()
        .trim()
        .replace(id, "autre")
        + "\n";
    let mut file = File::options().append(true).open(journal).unwrap();
    for _ in 0..(1024 * 1024 / line.len() + 2) {
        file.write_all(line.as_bytes()).unwrap();
    }
}

#[test]
fn une_intention_sans_deplacement_laisse_le_fichier() {
    let fixture = prepare("a.txt");
    let (plan, id) = one(&fixture);
    let identity = plan.candidates()[0].identity.expect("identity");
    let source = PathBuf::from(plan.candidates()[0].path.clone().expect("path"));
    let absent = fixture.jail.place("absent").expect("place");
    write_intention(
        &fixture.journal,
        &id,
        &source,
        &absent,
        identity.device,
        identity.index,
    );
    reconcile_journal(&fixture.journal, &fixture.home).expect("reconcile");
    assert!(source.exists());
    assert!(!absent.exists());
    let text = fs::read_to_string(&fixture.journal).expect("journal");
    assert!(text.contains("\"result\":\"abandoned\""));
}

#[test]
fn une_intention_suivie_du_fichier_complete_le_recu() {
    let fixture = prepare("a.txt");
    let (plan, id) = one(&fixture);
    let identity = plan.candidates()[0].identity.expect("identity");
    let source = PathBuf::from(plan.candidates()[0].path.clone().expect("path"));
    let destination = fixture.jail.place("trash/kept.txt").expect("place");
    fs::create_dir_all(destination.parent().expect("parent")).expect("dir");
    fs::rename(&source, &destination).expect("rename");
    write_intention(
        &fixture.journal,
        &id,
        &source,
        &destination,
        identity.device,
        identity.index,
    );
    reconcile_journal(&fixture.journal, &fixture.home).expect("reconcile");
    assert!(!source.exists());
    assert!(destination.exists());
    let text = fs::read_to_string(&fixture.journal).expect("journal");
    assert!(text.contains("\"result\":\"moved\""));
}

#[test]
fn un_doute_ne_supprime_rien() {
    let fixture = prepare("a.txt");
    let (plan, id) = one(&fixture);
    let identity = plan.candidates()[0].identity.expect("identity");
    let source = PathBuf::from(plan.candidates()[0].path.clone().expect("path"));
    let destination = fixture.jail.place("trash/copie.txt").expect("place");
    fs::create_dir_all(destination.parent().expect("parent")).expect("dir");
    fs::copy(&source, &destination).expect("copy");
    write_intention(
        &fixture.journal,
        &id,
        &source,
        &destination,
        identity.device,
        identity.index,
    );
    reconcile_journal(&fixture.journal, &fixture.home).expect("reconcile");
    assert!(source.exists());
    assert!(destination.exists());
    let text = fs::read_to_string(&fixture.journal).expect("journal");
    assert!(text.contains("\"result\":\"abandoned\""));
}

#[test]
fn q02_coupure_apres_deplacement() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let text = fs::read_to_string(&fixture.journal).unwrap();
    let only: String = text
        .lines()
        .filter(|line| line.contains("intended"))
        .map(|line| format!("{line}\n"))
        .collect();
    fs::write(&fixture.journal, only).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home);
    println!("{restored:?} pose={}", fixture.file.exists());
    assert!(restored.is_ok());
}

#[test]
fn p10_modif_pendant_le_controle() {
    let fixture = prepare("a.txt");
    let directory = fixture.file.parent().unwrap().join("gros");
    fs::create_dir(&directory).unwrap();
    let sibling = directory.join("aaa.txt");
    fs::write(&sibling, b"v1").unwrap();
    make_old(&sibling);
    let mut plan = scan_plan(&fixture);
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.directory)
        .unwrap()
        .id
        .clone();
    // The old race started writing after the move had already finished.
    // The file changes before the move, so the check has to see it.
    fs::write(&sibling, b"v1-changed").unwrap();
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    assert_eq!(
        report.entries[0].result, "kept",
        "{:?}",
        report.entries[0].reason
    );
    assert!(directory.exists());
    assert_eq!(fs::read(&sibling).unwrap(), b"v1-changed");
}

#[test]
fn p11_autre_volume() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&fixture.file, fs::Permissions::from_mode(0o751)).expect("mode");
        make_old(&fixture.file);
    }
    let modified = fs::metadata(&fixture.file)
        .expect("meta")
        .modified()
        .expect("mtime");
    let bytes = fs::read(&fixture.file).expect("bytes");
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    assert!(
        !same_volume(&fixture.file, &fixture.trash),
        "the second folder is on the same volume"
    );
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = PathBuf::from(report.entries[0].destination.clone().expect("destination"));
    assert_eq!(fs::read(&destination).expect("copied"), bytes);
    assert_eq!(
        fs::metadata(&destination)
            .expect("meta")
            .modified()
            .expect("mtime"),
        modified
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&destination)
                .expect("meta")
                .permissions()
                .mode()
                & 0o7777,
            0o751
        );
    }
    let restored = restore(&fixture.journal, &id, &fixture.home);
    assert!(restored.is_ok(), "{restored:?}");
    assert_eq!(fs::read(&fixture.file).expect("restored bytes"), bytes);
    assert_eq!(
        fs::metadata(&fixture.file)
            .expect("meta")
            .modified()
            .expect("mtime"),
        modified
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&fixture.file)
                .expect("meta")
                .permissions()
                .mode()
                & 0o7777,
            0o751
        );
    }
}

fn verrouiller_lecture_seule(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o444)).expect("mode");
    }
    #[cfg(windows)]
    {
        let mut permissions = fs::metadata(path).expect("meta").permissions();
        permissions.set_readonly(true);
        fs::set_permissions(path, permissions).expect("readonly");
    }
}

#[cfg(unix)]
fn vieillir_sans_ecrire(path: &Path) {
    let when = SystemTime::now() - Duration::from_secs(10 * 24 * 60 * 60);
    File::options()
        .read(true)
        .open(path)
        .expect("open for time")
        .set_times(std::fs::FileTimes::new().set_modified(when))
        .expect("mtime");
}

fn droits_lecture_seule(path: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(path).expect("meta").permissions().mode() & 0o777,
            0o444
        );
    }
    #[cfg(windows)]
    {
        assert!(fs::metadata(path).expect("meta").permissions().readonly());
    }
}

fn un_fichier_verrouille_revient(cross: bool, lock: impl Fn(&Path), check: impl Fn(&Path)) {
    let mut fixture = prepare("a.txt");
    let held = cross.then(|| other_volume(&fixture.jail));
    if let Some(volume) = &held {
        fixture.trash = volume.root.join("trash");
        fixture.vault = volume.root.join("vault");
        fs::create_dir_all(&fixture.trash).expect("trash");
        fs::create_dir_all(&fixture.vault).expect("vault");
        assert!(
            !same_volume(&fixture.file, &fixture.trash),
            "the second folder is on the same volume"
        );
    }
    lock(&fixture.file);
    #[cfg(unix)]
    vieillir_sans_ecrire(&fixture.file);
    let modified = fs::metadata(&fixture.file)
        .expect("meta")
        .modified()
        .expect("mtime");
    let bytes = fs::read(&fixture.file).expect("bytes");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = PathBuf::from(report.entries[0].destination.clone().expect("destination"));
    let restored = restore(&fixture.journal, &id, &fixture.home).expect("restore");
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).expect("bytes"), bytes);
    assert_eq!(
        fs::metadata(&fixture.file)
            .expect("meta")
            .modified()
            .expect("mtime"),
        modified
    );
    check(&fixture.file);
    assert!(!destination.exists(), "the copy is still in the trash");
    // A copy on another volume is not treated as gone: its disk number is not
    // the one recorded for the original, so the receipt stays. On the same
    // disk the receipt is removed, which is what failed when the date could
    // not be set.
    if !cross {
        let kept = fs::read_to_string(receipts(&fixture.journal)).unwrap_or_default();
        assert!(!kept.contains(&id), "the receipt stayed open:\n{kept}");
    }
}

#[test]
fn un_fichier_en_lecture_seule_revient_du_meme_disque() {
    un_fichier_verrouille_revient(false, verrouiller_lecture_seule, droits_lecture_seule);
}

#[test]
fn un_fichier_en_lecture_seule_revient_d_un_autre_volume() {
    un_fichier_verrouille_revient(true, verrouiller_lecture_seule, droits_lecture_seule);
}

#[cfg(target_os = "macos")]
fn interdire_l_ecriture(path: &Path) {
    let text = path.to_str().expect("path");
    tool("/bin/chmod", &["+a", "group:staff deny write", text]);
}

#[cfg(target_os = "macos")]
fn la_regle_est_revenue(path: &Path) {
    let listing = tool("/bin/ls", &["-le", path.to_str().expect("path")]);
    let text = String::from_utf8_lossy(&listing.stdout);
    assert!(text.contains("group:staff deny write"), "{text}");
}

#[cfg(target_os = "macos")]
#[test]
fn une_regle_qui_interdit_l_ecriture_revient_du_meme_disque() {
    un_fichier_verrouille_revient(false, interdire_l_ecriture, la_regle_est_revenue);
}

#[cfg(target_os = "macos")]
#[test]
fn une_regle_qui_interdit_l_ecriture_revient_d_un_autre_volume() {
    un_fichier_verrouille_revient(true, interdire_l_ecriture, la_regle_est_revenue);
}

#[cfg(target_os = "macos")]
#[test]
fn un_drapeau_utilisateur_est_copie() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    let path = fixture.file.to_str().expect("path");
    tool("/usr/bin/chflags", &["hidden,nodump", path]);
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = report.entries[0].destination.clone().expect("destination");
    let listing = tool("/bin/ls", &["-lO", &destination]);
    let text = String::from_utf8_lossy(&listing.stdout);
    assert!(text.contains("hidden"), "{text}");
    assert!(text.contains("nodump"), "{text}");
}

#[cfg(target_os = "macos")]
#[test]
fn une_regle_d_acces_est_copiee() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    let path = fixture.file.to_str().expect("path");
    tool("/bin/chmod", &["+a", "group:staff deny execute", path]);
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = report.entries[0].destination.clone().expect("destination");
    let listing = tool("/bin/ls", &["-le", &destination]);
    let text = String::from_utf8_lossy(&listing.stdout);
    assert!(text.contains("group:staff deny execute"), "{text}");
}

#[cfg(windows)]
#[test]
fn une_entree_posee_sur_le_fichier_laisse_loriginal() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    let text = fixture.file.to_string_lossy();
    let plain = text.trim_start_matches(r"\\?\").to_string();
    tool(
        r"C:\Windows\System32\icacls.exe",
        &[&plain, "/deny", "*S-1-1-0:(X)"],
    );
    make_old(&fixture.file);
    let bytes = fs::read(&fixture.file).expect("bytes");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(report.entries[0].result, "kept", "{:?}", report.entries[0]);
    assert_eq!(report.entries[0].reason.as_deref(), Some("acl"));
    assert_eq!(fs::read(&fixture.file).expect("source"), bytes);
}

#[cfg(windows)]
#[test]
fn la_copie_n_est_pas_plus_ouverte() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = report.entries[0].destination.clone().expect("destination");
    let script_path = fixture.jail.place("copy-acl.ps1").expect("script");
    fs::write(
        &script_path,
        r#"param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
$acl = Get-Acl -LiteralPath $Path
$me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
Write-Output "ME=$me"
foreach ($ace in @($acl.Access)) {
    $sid = $ace.IdentityReference.Translate([System.Security.Principal.SecurityIdentifier]).Value
    Write-Output ("ACE=" + $sid)
}
"#,
    )
    .expect("write script");
    let script = script_path.to_str().expect("script path");
    let output = powershell(&["-File", script, "-Path", &destination]);
    let mut me = None;
    let mut aces = Vec::new();
    for line in output.lines() {
        if let Some(value) = line.strip_prefix("ME=") {
            me = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("ACE=") {
            aces.push(value.trim().to_string());
        }
    }
    let me = me.expect("current sid");
    assert!(!aces.is_empty(), "{output}");
    for sid in &aces {
        assert_eq!(sid, &me, "copy is open to someone else:\n{output}");
    }
}

/// A full destination must not keep a short copy, and the source stays whole.
#[test]
fn une_copie_coupee_a_l_aller_garde_la_source() {
    let mut fixture = prepare("a.txt");
    let volume = tight_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    assert!(
        !same_volume(&fixture.file, &fixture.trash),
        "the second folder is on the same volume"
    );
    let bytes = vec![7u8; 80 << 20];
    fs::write(&fixture.file, &bytes).expect("large file");
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "kept",
        "{:?}",
        report.entries[0].reason
    );
    assert_eq!(fs::read(&fixture.file).expect("source"), bytes);
    assert_eq!(
        fs::read_dir(&fixture.trash).expect("trash").count(),
        0,
        "a partial copy stayed in the trash"
    );
    assert_eq!(
        fs::read_dir(&fixture.vault).expect("vault").count(),
        0,
        "a partial copy stayed in the vault"
    );
}

/// A full origin must not be left with a short file that looks restored.
#[test]
fn une_copie_coupee_ne_laisse_rien_a_l_origine() {
    let store = Jail::create().expect("store");
    // The home has to sit on the small volume, and that path must stay outside
    // the refused prefixes. macOS refuses everything under /Volumes.
    let volume = origin_volume(&store);
    let home_dir = volume.root.join("maison");
    fs::create_dir(&home_dir).expect("home");
    let bytes = vec![9u8; 8 << 20];
    let mut fixture = fixture_on(&home_dir, &store, "gros.bin", &bytes);
    fixture.trash = store.place("trash").expect("trash");
    fixture.vault = store.place("vault").expect("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    assert!(
        same_volume(&home_dir, &volume.root),
        "the home left the small volume"
    );
    assert!(
        !same_volume(&fixture.file, &fixture.trash),
        "the trash is on the same volume as the origin"
    );
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = PathBuf::from(report.entries[0].destination.clone().expect("destination"));
    assert_eq!(
        fs::metadata(&destination).expect("copy").len(),
        bytes.len() as u64
    );
    assert!(!fixture.file.exists());
    let filler = volume.root.join("plein");
    let mut filler_file = File::create(&filler).expect("filler");
    let chunk = vec![1u8; 1 << 20];
    let mut written = 0u64;
    while filler_file.write_all(&chunk).is_ok() {
        written += chunk.len() as u64;
        if written > 256 << 20 {
            panic!("the volume accepted more than 256 MiB; it is not the small volume");
        }
    }
    let _ = filler_file.sync_all();
    drop(filler_file);
    let failed = restore(&fixture.journal, &id, &fixture.home);
    assert!(failed.is_err(), "{failed:?}");
    assert!(
        !fixture.file.exists(),
        "a partial file was left at the origin"
    );
    let parent = fixture.file.parent().expect("parent");
    let partials = fs::read_dir(parent)
        .expect("cache dir")
        .filter_map(|entry| entry.ok())
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with(".arkwren-partial-")
        })
        .count();
    assert_eq!(partials, 0, "a temporary copy was left next to the origin");
    assert_eq!(
        fs::metadata(&destination).expect("copy").len(),
        bytes.len() as u64
    );
    fs::remove_file(&filler).expect("free the volume");
    let restored = restore(&fixture.journal, &id, &fixture.home).expect("retry");
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).expect("restored"), bytes);
}

/// A leftover temporary name is not the file that came back.
#[test]
fn un_reste_temporaire_n_est_pas_le_fichier() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    let bytes = fs::read(&fixture.file).expect("bytes");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    assert!(!fixture.file.exists());
    let planted = fixture.file.with_file_name(".arkwren-partial-plante");
    fs::write(&planted, b"pas-le-fichier").expect("plant");
    let restored = restore(&fixture.journal, &id, &fixture.home).expect("restore");
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).expect("origin"), bytes);
    assert_eq!(fs::read(&planted).expect("leftover"), b"pas-le-fichier");
}

#[test]
fn un_lien_physique_reste_sur_place() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    let link = fixture.file.with_file_name("a-link.txt");
    fs::hard_link(&fixture.file, &link).expect("hard link");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(report.entries[0].result, "kept", "{report:?}");
    assert!(
        report.entries[0]
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("hard-link")),
        "{:?}",
        report.entries[0].reason
    );
    assert!(fixture.file.exists());
    assert!(link.exists());
}

#[cfg(unix)]
#[test]
fn un_attribut_etendu_est_copie() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    #[cfg(target_os = "linux")]
    let name = "user.arkwren";
    #[cfg(target_os = "macos")]
    let name = "com.example.arkwren";
    rustix::fs::lsetxattr(
        &fixture.file,
        name,
        b"keep",
        rustix::fs::XattrFlags::empty(),
    )
    .expect("set xattr");
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = PathBuf::from(report.entries[0].destination.clone().expect("destination"));
    let mut value = [0u8; 4];
    rustix::fs::lgetxattr(&destination, name, &mut value[..]).expect("read xattr");
    assert_eq!(&value, b"keep");
}

#[cfg(windows)]
#[test]
fn un_flux_ntfs_reste_sur_place() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).expect("trash");
    fs::create_dir_all(&fixture.vault).expect("vault");
    // A verbatim \\?\ path does not parse the stream colon. Writing the
    // stream also refreshes the file date, so the scan would skip it.
    let plain = fixture
        .file
        .to_str()
        .expect("utf-8")
        .trim_start_matches(r"\\?\");
    fs::write(format!("{plain}:arkextra"), b"hidden").expect("stream");
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).expect("move");
    assert_eq!(report.entries[0].result, "kept", "{report:?}");
    assert!(
        report.entries[0]
            .reason
            .as_deref()
            .is_some_and(|reason| reason.contains("alternate-stream")),
        "{:?}",
        report.entries[0].reason
    );
    assert!(fixture.file.exists());
}

struct OtherVolume {
    root: PathBuf,
    _held: std::sync::MutexGuard<'static, ()>,
    cleanup: Option<Box<dyn FnOnce()>>,
}

impl Drop for OtherVolume {
    fn drop(&mut self) {
        if let Some(cleanup) = self.cleanup.take() {
            cleanup();
        }
    }
}

/// A volume small enough that a large copy cannot finish.
/// On Linux the CI job mounts it and passes the path. A missing path is a
/// failure, not a skipped test.
fn tight_volume(jail: &Jail) -> OtherVolume {
    #[cfg(target_os = "linux")]
    {
        let _ = jail;
        let held = volume_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let mounted = std::env::var("ARKWREN_SMALL_VOLUME").unwrap_or_else(|_| {
            panic!("ARKWREN_SMALL_VOLUME is not set; CI must mount a small tmpfs and pass its path")
        });
        let mounted = PathBuf::from(mounted);
        if !mounted.is_dir() {
            panic!(
                "ARKWREN_SMALL_VOLUME {} is not a directory",
                mounted.display()
            );
        }
        let root = mounted.join(format!(
            "job-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap_or_else(|error| {
            panic!("cannot use the small volume {}: {error}", root.display())
        });
        let remove = root.clone();
        OtherVolume {
            root,
            _held: held,
            cleanup: Some(Box::new(move || {
                let _ = fs::remove_dir_all(remove);
            })),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        other_volume(jail)
    }
}

/// Small volume used as a home. On macOS the image is mounted inside the
/// jail: a mount under /Volumes is refused before the scan.
fn origin_volume(jail: &Jail) -> OtherVolume {
    #[cfg(target_os = "macos")]
    {
        let held = volume_lock()
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let image = jail.place("origin.dmg").expect("image path");
        let mount = jail.place("montage").expect("mount");
        fs::create_dir(&mount).expect("mount dir");
        let name = format!(
            "ark{}{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        tool(
            "/usr/bin/hdiutil",
            &[
                "create",
                "-size",
                "48m",
                "-fs",
                "APFS",
                "-volname",
                &name,
                "-nospotlight",
                image.to_str().expect("image path"),
            ],
        );
        tool(
            "/usr/bin/hdiutil",
            &[
                "attach",
                "-nobrowse",
                "-noverify",
                "-noautoopen",
                "-mountpoint",
                mount.to_str().expect("mount path"),
                image.to_str().expect("image path"),
            ],
        );
        let detach = mount.clone();
        let image_path = image.clone();
        OtherVolume {
            root: mount,
            _held: held,
            cleanup: Some(Box::new(move || {
                let _ = std::process::Command::new("/usr/bin/hdiutil")
                    .arg("detach")
                    .arg("-force")
                    .arg(&detach)
                    .output();
                let _ = fs::remove_file(image_path);
            })),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        tight_volume(jail)
    }
}

fn volume_lock() -> &'static std::sync::Mutex<()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    &LOCK
}

fn other_volume(jail: &Jail) -> OtherVolume {
    let held = volume_lock()
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    #[cfg(target_os = "linux")]
    {
        let _ = jail;
        let root = PathBuf::from(format!(
            "/dev/shm/arkwren-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        fs::create_dir(&root)
            .unwrap_or_else(|error| panic!("cannot create {root:?} on the other volume: {error}"));
        let remove = root.clone();
        OtherVolume {
            root,
            _held: held,
            cleanup: Some(Box::new(move || {
                let _ = fs::remove_dir_all(remove);
            })),
        }
    }
    #[cfg(target_os = "macos")]
    {
        let image = jail.place("volume.dmg").expect("image path");
        let name = format!(
            "ark{}{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        );
        tool(
            "/usr/bin/hdiutil",
            &[
                "create",
                "-size",
                "32m",
                "-fs",
                "APFS",
                "-volname",
                &name,
                "-nospotlight",
                image.to_str().expect("image path"),
            ],
        );
        let attached = tool(
            "/usr/bin/hdiutil",
            &[
                "attach",
                "-nobrowse",
                "-noverify",
                "-noautoopen",
                image.to_str().expect("image path"),
            ],
        );
        let text = String::from_utf8_lossy(&attached.stdout);
        let mount = text
            .split_whitespace()
            .find(|word| word.starts_with("/Volumes/"))
            .unwrap_or_else(|| panic!("hdiutil did not print a mount point:\n{text}"))
            .to_string();
        let detach = mount.clone();
        let image_path = image.clone();
        OtherVolume {
            root: PathBuf::from(mount),
            _held: held,
            cleanup: Some(Box::new(move || {
                let _ = std::process::Command::new("/usr/bin/hdiutil")
                    .args(["detach", &detach])
                    .output();
                let _ = fs::remove_file(image_path);
            })),
        }
    }
    #[cfg(windows)]
    {
        let letter = ('D'..='Z')
            .rev()
            .find(|letter| !Path::new(&format!("{letter}:\\")).exists())
            .expect("no free drive letter");
        let image = jail.place("volume.vhd").expect("image path");
        let script = jail.place("diskpart-create.txt").expect("script");
        let image_text = image.display().to_string();
        let body = format!(
            "create vdisk file=\"{image_text}\" maximum=64 type=expandable\r\nselect vdisk file=\"{image_text}\"\r\nattach vdisk\r\ncreate partition primary\r\nformat fs=ntfs quick\r\nassign letter={letter}\r\n"
        );
        fs::write(&script, body).expect("script");
        tool(
            r"C:\Windows\System32\diskpart.exe",
            &["/s", script.to_str().expect("script path")],
        );
        let root = PathBuf::from(format!("{letter}:\\arkwren"));
        fs::create_dir(&root)
            .unwrap_or_else(|error| panic!("mounted volume is not usable: {error}"));
        let detach_script = jail.place("diskpart-detach.txt").expect("detach script");
        let detach_image = image_text.clone();
        OtherVolume {
            root,
            _held: held,
            cleanup: Some(Box::new(move || {
                let body = format!("select vdisk file=\"{detach_image}\"\r\ndetach vdisk\r\n");
                let _ = fs::write(&detach_script, body);
                let script = detach_script.to_str().map(str::to_string);
                for _ in 0..8 {
                    if let Some(path) = script.as_deref() {
                        let _ = std::process::Command::new(r"C:\Windows\System32\diskpart.exe")
                            .args(["/s", path])
                            .output();
                    }
                    if fs::remove_file(&image).is_ok() || fs::symlink_metadata(&image).is_err() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
            })),
        }
    }
    #[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
    {
        let _ = (jail, held);
        panic!("this system has no second-volume setup");
    }
}

#[cfg(any(target_os = "macos", windows))]
fn tool(program: &str, args: &[&str]) -> std::process::Output {
    run_tool(program, args, &[])
}

#[cfg(any(target_os = "macos", windows))]
fn run_tool(program: &str, args: &[&str], removed: &[&str]) -> std::process::Output {
    let mut command = std::process::Command::new(program);
    command
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    for name in removed {
        command.env_remove(name);
    }
    let mut child = command
        .spawn()
        .unwrap_or_else(|error| panic!("{program} did not start: {error}"));
    let started = std::time::Instant::now();
    loop {
        if started.elapsed() > Duration::from_secs(60) {
            let _ = child.kill();
            panic!("{program} exceeded 60 seconds");
        }
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(error) => panic!("{program} wait failed: {error}"),
        }
    }
    let output = child
        .wait_with_output()
        .unwrap_or_else(|error| panic!("{program} output failed: {error}"));
    if !output.status.success() {
        panic!(
            "{program} failed\n{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
    output
}

fn same_volume(left: &Path, right: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        fs::metadata(left).expect("left").dev() == fs::metadata(right).expect("right").dev()
    }
    #[cfg(windows)]
    {
        left.components().next() == right.components().next()
    }
}

#[test]
fn p09_restaurer_verifie_avant_de_poser() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let destination = report.entries[0].destination.clone().expect("destination");
    fs::write(destination, b"contenu remplace").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(refused.is_err(), "{refused:?}");
    assert!(!fixture.file.exists());
}

#[test]
fn p15_journal_modifie_redirige_la_restauration() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    // Inside the accepted folder, so the path check would allow the restore.
    // Only the signature can refuse it.
    let ailleurs = fixture.file.with_file_name("ailleurs.txt");
    let text = fs::read_to_string(&fixture.journal).unwrap();
    let origin = json_escape(&report.entries[0].path);
    let target = json_escape(ailleurs.to_str().unwrap());
    let shifted = text.replace(&origin, &target);
    assert_ne!(shifted, text);
    fs::write(&fixture.journal, shifted).unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(matches!(refused, Err(RestoreError::Altered)), "{refused:?}");
    assert!(!ailleurs.exists());
    assert!(!fixture.file.exists());
}

#[test]
fn une_cle_absente_exige_une_confirmation() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let origin = report.entries[0].path.clone();
    let destination = report.entries[0].destination.clone().expect("destination");
    fs::remove_file(key_file(&fixture.journal)).unwrap();
    let missing = restore(&fixture.journal, &id, &fixture.home);
    assert!(matches!(missing, Err(RestoreError::Unsealed)));
    assert!(!fixture.file.exists());
    let wrong = restore_acknowledged(&fixture.journal, &id, &origin, "pas-la", &fixture.home);
    assert!(wrong.is_err(), "{wrong:?}");
    assert!(!fixture.file.exists());
    let restored =
        restore_acknowledged(&fixture.journal, &id, &origin, &destination, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[cfg(unix)]
#[test]
fn la_cle_nest_lisible_que_par_l_utilisateur() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let mode = fs::metadata(key_file(&fixture.journal))
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(mode, 0o600);
}

/// A key that is not 32 bytes is ignored. While a journal exists it is not
/// replaced, and a confirmed restore still works.
#[test]
fn une_cle_abimee_avec_historique_n_est_pas_remplacee() {
    for length in [0usize, 5, 64] {
        let fixture = prepare("a.txt");
        let (mut plan, id) = one(&fixture);
        let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
        let origin = report.entries[0].path.clone();
        let destination = report.entries[0].destination.clone().expect("destination");
        let key = key_file(&fixture.journal);
        fs::write(&key, vec![1u8; length]).unwrap();
        let missing = restore(&fixture.journal, &id, &fixture.home);
        assert!(
            matches!(missing, Err(RestoreError::Unsealed)),
            "length {length}: {missing:?}"
        );
        let restored =
            restore_acknowledged(&fixture.journal, &id, &origin, &destination, &fixture.home)
                .unwrap_or_else(|error| panic!("length {length}: {error:?}"));
        assert_eq!(restored.result, "restored");
        fs::write(&fixture.file, b"encore").unwrap();
        make_old(&fixture.file);
        let (mut plan, id) = one(&fixture);
        let again = go(&fixture, &mut plan, &id, SystemTime::now(), false)
            .unwrap_or_else(|error| panic!("length {length}: {error:?}"));
        assert_eq!(again.entries[0].result, "moved", "{again:?}");
        assert_eq!(
            fs::metadata(&key).unwrap().len(),
            length as u64,
            "length {length} was replaced"
        );
    }
}

/// A damaged key before any receipt is replaced, otherwise the first launch
/// would stay unsigned forever.
#[test]
fn une_cle_abimee_sans_historique_est_creee() {
    for length in [0usize, 5, 64] {
        let fixture = prepare("a.txt");
        let key = key_file(&fixture.journal);
        fs::write(&key, vec![9u8; length]).unwrap();
        let (mut plan, id) = one(&fixture);
        let report = go(&fixture, &mut plan, &id, SystemTime::now(), false)
            .unwrap_or_else(|error| panic!("length {length}: {error:?}"));
        assert_eq!(report.entries[0].result, "moved", "{report:?}");
        assert_eq!(fs::metadata(&key).unwrap().len(), 32, "length {length}");
        let restored = restore(&fixture.journal, &id, &fixture.home)
            .unwrap_or_else(|error| panic!("length {length}: {error:?}"));
        assert_eq!(restored.result, "restored");
    }
}

/// Removing the key after a move must not mint a replacement on the next cleanup.
#[test]
fn une_cle_effacee_n_est_pas_recreee() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let key = key_file(&fixture.journal);
    fs::remove_file(&key).unwrap();
    fs::write(&fixture.file, b"new").unwrap();
    make_old(&fixture.file);
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    assert_eq!(report.entries[0].result, "moved", "{report:?}");
    assert!(!key.exists(), "a replacement key was created");
}

#[cfg(windows)]
#[test]
fn la_liste_d_acces_de_la_cle_est_relue() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let key = key_file(&fixture.journal);
    assert_eq!(fs::metadata(&key).unwrap().len(), 32);
    let text = key.to_string_lossy();
    let plain = text.trim_start_matches(r"\\?\").to_string();
    let script_path = fixture.jail.place("acl.ps1").expect("script");
    fs::write(
        &script_path,
        r#"param([Parameter(Mandatory = $true)][string]$Path)
$ErrorActionPreference = 'Stop'
Write-Output "PATH=$Path"
if (Test-Path -LiteralPath $Path) { Write-Output "EXISTS=True" } else { Write-Output "EXISTS=False" }
$acl = Get-Acl -LiteralPath $Path
$me = [System.Security.Principal.WindowsIdentity]::GetCurrent().User.Value
Write-Output "ME=$me"
if ($acl.AreAccessRulesProtected) { Write-Output "PROTECTED=True" } else { Write-Output "PROTECTED=False" }
foreach ($ace in @($acl.Access)) {
    $sid = $ace.IdentityReference.Translate([System.Security.Principal.SecurityIdentifier]).Value
    Write-Output ("ACE=" + $sid + "|" + $ace.FileSystemRights + "|" + $ace.IsInherited + "|" + $ace.AccessControlType)
}
"#,
    )
    .expect("write script");
    let script = script_path.to_str().expect("script path");
    let output = powershell(&["-File", script, "-Path", &plain]);
    let mut me = None;
    let mut protected = false;
    let mut aces = Vec::new();
    for line in output.lines() {
        if let Some(value) = line.strip_prefix("ME=") {
            me = Some(value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("PROTECTED=") {
            protected = value.trim().eq_ignore_ascii_case("True");
        } else if let Some(value) = line.strip_prefix("ACE=") {
            aces.push(value.trim().to_string());
        }
    }
    let me = me.expect("current sid");
    assert!(protected, "inheritance was left on:\n{output}");
    assert!(!aces.is_empty(), "no access entry:\n{output}");
    for ace in &aces {
        let mut parts = ace.split('|');
        let sid = parts.next().unwrap_or("");
        let rights = parts.next().unwrap_or("");
        let inherited = parts.next().unwrap_or("");
        assert!(
            only_read_and_write(rights),
            "rights are too wide:\n{output}"
        );
        let kind = parts.next().unwrap_or("");
        assert_eq!(sid, me, "entry is not the current user:\n{output}");
        assert_eq!(inherited, "False", "entry is inherited:\n{output}");
        assert_eq!(kind, "Allow", "entry is not a grant:\n{output}");
    }
}

#[cfg(windows)]
fn only_read_and_write(rights: &str) -> bool {
    let mut read = false;
    let mut write = false;
    for token in rights.split(',') {
        match token.trim() {
            "Read" => read = true,
            "Write" => write = true,
            "Synchronize" => {}
            _ => return false,
        }
    }
    read && write
}

#[cfg(windows)]
fn powershell(args: &[&str]) -> String {
    let mut command = vec![
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
    ];
    command.extend_from_slice(args);
    // PowerShell 7's module path makes Windows PowerShell fail to load Get-Acl.
    let output = run_tool(
        r"C:\Windows\System32\WindowsPowerShell\v1.0\powershell.exe",
        &command,
        &["PSModulePath"],
    );
    String::from_utf8_lossy(&output.stdout).to_string()
}

fn key_file(journal: &Path) -> PathBuf {
    let name = journal.file_name().expect("name").to_string_lossy();
    journal.with_file_name(format!("{name}.key"))
}

#[test]
fn p05_un_changement_de_mode_apres_le_jeton_laisse_le_fichier() {
    let fixture = prepare("precieux.txt");
    let mut plan = scan_plan(&fixture);
    let id = plan.candidates()[0].id.clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    plan.set_disposal(&id, Disposal::Permanent)
        .expect("disposal");
    let mut options = options(&fixture, false, SystemTime::now(), &closed);
    options.permanent_confirmed = true;
    let refused = execute(&mut plan, &token, std::slice::from_ref(&id), &options);
    assert!(matches!(
        refused,
        Err(ExecuteError::Token(TokenError::NotAuthentic))
    ));
    assert_eq!(fs::read(&fixture.file).expect("stays"), b"cache-bytes");
}

#[test]
fn un_autre_numero_de_disque_se_restaure() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let text = fs::read_to_string(&fixture.journal).unwrap();
    let shifted = text.replace(
        "\"identity_device\":",
        "\"identity_device\":424242,\"was\":",
    );
    assert_ne!(shifted, text);
    fs::write(&fixture.journal, shifted).unwrap();
    reseal_journal(&fixture.journal).expect("reseal");
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

fn only_intended(journal: &Path) -> String {
    fs::read_to_string(journal)
        .unwrap()
        .lines()
        .filter(|line| line.contains("\"result\":\"intended\""))
        .map(|line| format!("{line}\n"))
        .collect()
}

#[test]
fn une_reprise_ne_signe_pas_une_ligne_falsifiee() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let cible = fixture.file.with_file_name("pirate.txt");
    let text = only_intended(&fixture.journal);
    let shifted = text.replace(
        &json_escape(&report.entries[0].path),
        &json_escape(cible.to_str().unwrap()),
    );
    assert_ne!(shifted, text);
    fs::write(&fixture.journal, shifted).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(matches!(refused, Err(RestoreError::Altered)), "{refused:?}");
    assert!(!cible.exists());
    assert!(!fixture.file.exists());
}

#[test]
fn une_archive_ne_signe_pas_une_ligne_falsifiee() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let cible = fixture.file.with_file_name("pirate.txt");
    let text = fs::read_to_string(&fixture.journal).unwrap();
    let shifted = text.replace(
        &json_escape(&report.entries[0].path),
        &json_escape(cible.to_str().unwrap()),
    );
    assert_ne!(shifted, text);
    fs::write(&fixture.journal, shifted).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    fs::write(&fixture.file, b"new").unwrap();
    make_old(&fixture.file);
    let (mut plan, id2) = one(&fixture);
    go(&fixture, &mut plan, &id2, SystemTime::now(), true).unwrap();
    fs::write(&fixture.journal, "").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(refused.is_err(), "{refused:?}");
    assert!(!cible.exists());
}

#[test]
fn un_cache_recree_refuse_de_recouvrir() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    fs::write(&fixture.journal, only_intended(&fixture.journal)).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    fs::write(&fixture.file, b"recree par l'application").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(
        matches!(refused, Err(RestoreError::WouldOverwrite)),
        "{refused:?}"
    );
    assert_eq!(
        fs::read(&fixture.file).unwrap(),
        b"recree par l'application"
    );
    fs::remove_file(&fixture.file).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[test]
fn une_intention_introuvable_reste_ouverte() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let destination = PathBuf::from(report.entries[0].destination.clone().unwrap());
    fs::write(&fixture.journal, only_intended(&fixture.journal)).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    fs::remove_file(&destination).unwrap();
    let open = restore(&fixture.journal, &id, &fixture.home);
    assert!(matches!(open, Err(RestoreError::Unconfirmed)), "{open:?}");
    assert!(!fixture.file.exists());
}

#[test]
fn un_chemin_protege_est_refuse_meme_signe() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let stolen = PathBuf::from(&fixture.home).join(".ssh").join("stolen");
    let scope = fixture.file.parent().unwrap();
    let text = fs::read_to_string(&fixture.journal).unwrap();
    let shifted = text
        .replace(
            &json_escape(&report.entries[0].path),
            &json_escape(stolen.to_str().unwrap()),
        )
        .replace(
            &format!("\"scope\":\"{}\"", json_escape(scope.to_str().unwrap())),
            &format!("\"scope\":\"{}\"", json_escape(&fixture.home)),
        );
    assert_ne!(shifted, text);
    fs::write(&fixture.journal, shifted).unwrap();
    reseal_journal(&fixture.journal).unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(matches!(refused, Err(RestoreError::Refused)), "{refused:?}");
    assert!(!stolen.exists());
    assert!(!fixture.file.exists());
}

#[test]
fn un_chemin_protege_est_refuse_sans_cle() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let stolen = PathBuf::from(&fixture.home).join(".ssh").join("stolen");
    let destination = report.entries[0].destination.clone().unwrap();
    let scope = fixture.file.parent().unwrap();
    let text = fs::read_to_string(&fixture.journal).unwrap();
    let shifted = text
        .replace(
            &json_escape(&report.entries[0].path),
            &json_escape(stolen.to_str().unwrap()),
        )
        .replace(
            &format!("\"scope\":\"{}\"", json_escape(scope.to_str().unwrap())),
            &format!("\"scope\":\"{}\"", json_escape(&fixture.home)),
        );
    fs::write(&fixture.journal, shifted).unwrap();
    fs::remove_file(key_file(&fixture.journal)).unwrap();
    let refused = restore_acknowledged(
        &fixture.journal,
        &id,
        stolen.to_str().unwrap(),
        &destination,
        &fixture.home,
    );
    assert!(matches!(refused, Err(RestoreError::Refused)), "{refused:?}");
    assert!(!stolen.exists());
}

#[test]
fn une_copie_coupee_se_restaure() {
    let mut fixture = prepare("a.txt");
    let volume = other_volume(&fixture.jail);
    fixture.trash = volume.root.join("trash");
    fixture.vault = volume.root.join("vault");
    fs::create_dir_all(&fixture.trash).unwrap();
    fs::create_dir_all(&fixture.vault).unwrap();
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let kept = only_intended(&fixture.journal);
    assert!(
        kept.contains("\"content\":\""),
        "the intention has no content hash"
    );
    fs::write(&fixture.journal, kept).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[test]
fn un_numero_de_disque_change_dans_la_reprise() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let text = only_intended(&fixture.journal);
    let shifted = text.replace(
        "\"identity_device\":",
        "\"identity_device\":424242,\"was\":",
    );
    assert_ne!(shifted, text);
    fs::write(&fixture.journal, shifted).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    reseal_journal(&fixture.journal).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[cfg(unix)]
#[test]
fn un_nettoyage_de_recu_impossible_reste_un_succes() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let folder = fixture.jail.place("interne").unwrap();
    fs::create_dir(&folder).unwrap();
    let journal = folder.join("journal.jsonl");
    fs::rename(&fixture.journal, &journal).unwrap();
    fs::rename(receipts(&fixture.journal), receipts(&journal)).unwrap();
    fs::rename(key_file(&fixture.journal), key_file(&journal)).unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o555)).unwrap();
    let restored = restore(&journal, &id, &fixture.home);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    let restored = restored.unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[cfg(target_os = "macos")]
#[test]
fn une_corbeille_est_relue_meme_si_le_cache_revient() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let destination = PathBuf::from(report.entries[0].destination.clone().unwrap());
    let trash = PathBuf::from(&fixture.home).join(".Trash");
    fs::create_dir_all(&trash).unwrap();
    let hidden = trash.join("a.txt");
    fs::rename(&destination, &hidden).unwrap();
    let text = only_intended(&fixture.journal).replace(
        &format!(
            "\"destination\":\"{}\"",
            json_escape(destination.to_str().unwrap())
        ),
        "\"destination\":null",
    );
    assert!(text.contains("\"destination\":null"));
    fs::write(&fixture.journal, text).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    reseal_journal(&fixture.journal).unwrap();
    fs::write(&fixture.file, b"recree").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(
        matches!(refused, Err(RestoreError::WouldOverwrite)),
        "{refused:?}"
    );
    assert!(hidden.exists());
    fs::remove_file(&fixture.file).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[cfg(target_os = "linux")]
#[test]
fn la_corbeille_linux_nomme_sa_destination() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let mut options = options(&fixture, false, SystemTime::now(), &closed);
    options.system_trash = true;
    let token = plan.issue_token(std::slice::from_ref(&id)).unwrap();
    let report = execute(&mut plan, &token, std::slice::from_ref(&id), &options).unwrap();
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    let destination = report.entries[0].destination.clone().unwrap();
    assert!(destination.contains("/files/"), "{destination}");
    fs::write(&fixture.journal, only_intended(&fixture.journal)).unwrap();
    fs::remove_file(receipts(&fixture.journal)).unwrap();
    fs::write(&fixture.file, b"recree").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(
        matches!(refused, Err(RestoreError::WouldOverwrite)),
        "{refused:?}"
    );
    fs::remove_file(&fixture.file).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[test]
fn p13_le_dossier_parent_disparu_est_recree() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    assert_eq!(report.entries[0].result, "moved");
    let parent = fixture.file.parent().unwrap().to_path_buf();
    let grandparent = parent.parent().unwrap().to_path_buf();
    fs::remove_dir(&parent).unwrap();
    fs::remove_dir(&grandparent).unwrap();
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
    assert!(fs::symlink_metadata(&parent).unwrap().is_dir());
}

#[test]
fn p13_un_recu_refuse_ne_recree_aucun_dossier() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let destination = PathBuf::from(report.entries[0].destination.clone().unwrap());
    let parent = fixture.file.parent().unwrap().to_path_buf();
    fs::remove_dir(&parent).unwrap();
    fs::remove_file(&destination).unwrap();
    fs::write(&destination, b"another file").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(refused.is_err(), "{refused:?}");
    assert!(fs::symlink_metadata(&parent).is_err());
}

#[cfg(unix)]
#[test]
fn p13_un_parent_qui_n_est_pas_un_dossier_bloque_la_restauration() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let parent = fixture.file.parent().unwrap().to_path_buf();
    fs::remove_dir(&parent).unwrap();
    fs::write(&parent, b"a file where the folder was").unwrap();
    let refused = restore(&fixture.journal, &id, &fixture.home);
    assert!(refused.is_err(), "{refused:?}");
    assert_eq!(fs::read(&parent).unwrap(), b"a file where the folder was");
}

#[cfg(target_os = "linux")]
fn trash_into_linux(fixture: &Fixture, plan: &mut base::Plan, id: &String) -> PathBuf {
    let mut options = options(fixture, false, SystemTime::now(), &closed);
    options.system_trash = true;
    let token = plan.issue_token(std::slice::from_ref(id)).unwrap();
    let report = execute(plan, &token, std::slice::from_ref(id), &options).unwrap();
    assert_eq!(
        report.entries[0].result, "moved",
        "{:?}",
        report.entries[0].reason
    );
    PathBuf::from(report.entries[0].destination.clone().unwrap())
}

#[cfg(target_os = "linux")]
fn info_of(destination: &Path) -> PathBuf {
    let name = destination.file_name().unwrap().to_str().unwrap();
    destination
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("info")
        .join(format!("{name}.trashinfo"))
}

#[cfg(target_os = "linux")]
#[test]
fn p08_la_corbeille_linux_porte_la_vraie_date() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let destination = trash_into_linux(&fixture, &mut plan, &id);
    let body = fs::read_to_string(info_of(&destination)).unwrap();
    let date = body
        .lines()
        .find_map(|line| line.strip_prefix("DeletionDate="))
        .unwrap();
    let year: u32 = date[..4].parse().unwrap();
    assert!(year >= 2026, "{body}");
    assert_eq!(date.len(), "2026-12-14T10:00:00".len(), "{body}");
    assert!(body.contains("Path=/"), "{body}");
}

#[cfg(target_os = "linux")]
#[test]
fn p08_deux_noms_identiques_dans_la_corbeille_linux() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let first = trash_into_linux(&fixture, &mut plan, &id);
    fs::write(&fixture.file, b"second-bytes").unwrap();
    make_old(&fixture.file);
    let (mut plan, second_id) = one(&fixture);
    let second = trash_into_linux(&fixture, &mut plan, &second_id);
    assert_ne!(first, second);
    assert!(info_of(&first).is_file());
    assert!(info_of(&second).is_file());
    assert_eq!(fs::read(&first).unwrap(), b"cache-bytes");
    assert_eq!(fs::read(&second).unwrap(), b"second-bytes");
    let restored = restore(&fixture.journal, &second_id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"second-bytes");
    assert!(!info_of(&second).exists());
    assert!(info_of(&first).is_file());
}

#[cfg(target_os = "linux")]
#[test]
fn p08_la_restauration_retire_la_description() {
    let fixture = prepare("a.txt");
    let (mut plan, id) = one(&fixture);
    let destination = trash_into_linux(&fixture, &mut plan, &id);
    let info = info_of(&destination);
    assert!(info.is_file());
    restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert!(!info.exists());
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}

#[cfg(unix)]
#[test]
fn p06_des_exclusions_illisibles_arretent_tout() {
    use std::os::unix::fs::PermissionsExt;
    let fixture = prepare("a.txt");
    let folder = fixture.jail.place("conf").unwrap();
    fs::create_dir(&folder).unwrap();
    let list = folder.join("exclusions");
    fs::write(&list, "/x\n").unwrap();
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o000)).unwrap();
    let forbidden = base::read_exclusions(&list);
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(forbidden.is_err(), "{forbidden:?}");
    let link = fixture.jail.place("broken-link").unwrap();
    std::os::unix::fs::symlink(fixture.jail.place("nowhere").unwrap(), &link).unwrap();
    let broken = base::read_exclusions(&link);
    assert!(broken.is_err(), "{broken:?}");
    let absent = base::read_exclusions(&fixture.jail.place("absent").unwrap());
    assert!(matches!(absent.as_deref(), Ok([])), "{absent:?}");
}

#[test]
fn p07_une_exclusion_accentuee_sous_l_autre_forme_est_respectee() {
    let fixture = prepare("a.txt");
    let folder = fixture.file.parent().unwrap();
    let decomposed = folder.join("donne\u{301}es.txt");
    fs::write(&decomposed, b"x").unwrap();
    make_old(&decomposed);
    let composed = folder.join("DONN\u{c9}ES.txt");
    let list = fixture.jail.place("exclusions").unwrap();
    fs::write(&list, format!("{}\n", plain_text(&composed))).unwrap();
    let (env, template, _) = cache_layout(&fixture.home);
    let plan = scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &list,
        SystemTime::now(),
    )
    .unwrap();
    let names: Vec<_> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| candidate.path.clone())
        .collect();
    assert_eq!(names.len(), 1, "{names:?}");
    assert!(names[0].ends_with("a.txt"), "{names:?}");
}

fn folder_with_kept_file(fixture: &Fixture) -> PathBuf {
    let folder = fixture.file.parent().unwrap().join("folder");
    fs::create_dir(&folder).unwrap();
    let kept = folder.join("keep.txt");
    fs::write(&kept, b"x").unwrap();
    make_old(&kept);
    kept
}

#[test]
fn p14_une_exclusion_ajoutee_apres_l_apercu_protege_le_dossier() {
    let fixture = prepare("a.txt");
    let kept = folder_with_kept_file(&fixture);
    let mut plan = scan_plan(&fixture);
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.directory)
        .unwrap()
        .id
        .clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).unwrap();
    let kept_text = plain_text(&kept);
    let exclusions = [kept_text.as_str()];
    let mut options = options(&fixture, false, SystemTime::now(), &closed);
    options.exclusions = &exclusions;
    let report = execute(&mut plan, &token, std::slice::from_ref(&id), &options).unwrap();
    assert_eq!(report.entries[0].result, "kept", "{:?}", report.entries[0]);
    assert!(kept.is_file());
}

#[test]
fn p14_un_dossier_qui_contient_une_exclusion_n_est_pas_propose() {
    let fixture = prepare("a.txt");
    let kept = folder_with_kept_file(&fixture);
    let list = fixture.jail.place("exclusions").unwrap();
    fs::write(&list, format!("{}\n", plain_text(&kept))).unwrap();
    let (env, template, _) = cache_layout(&fixture.home);
    let plan = scan_rules(
        &[rule("host.app.act", template, Action::Trash)],
        &env,
        &list,
        SystemTime::now(),
    )
    .unwrap();
    assert!(
        plan.candidates()
            .iter()
            .all(|candidate| !candidate.directory),
        "{:?}",
        plan.candidates()
    );
    assert!(
        plan.candidates()
            .iter()
            .any(|candidate| candidate.path.as_deref() == Some(plain_text(&fixture.file).as_str())),
        "the rest of the rule still works: {:?}",
        plan.candidates()
    );
}

fn grants(os: OsKind, home: &str, template: &str) -> bool {
    let mut raw = EnvMap::new();
    raw.set("HOME", home);
    base::expand_scope(template, &user_environment(os, &raw), os).is_ok()
}

#[test]
fn p08_les_racines_personnelles_ne_deviennent_pas_des_racines_de_regle() {
    let cases = [
        (OsKind::Macos, "/Users/me", "${HOME}/Downloads"),
        (OsKind::Macos, "/Users/me", "${HOME}/Documents"),
        (OsKind::Macos, "/Users/me", "${APP_SUPPORT}/Google/Chrome"),
        (
            OsKind::Macos,
            "/Users/me",
            "${APP_SUPPORT}/Google/Chrome/Default",
        ),
        (OsKind::Macos, "/Users/me", "${APP_SUPPORT}/Firefox"),
        (OsKind::Macos, "/Users/me", "${HOME}/Library/Thunderbird"),
        (OsKind::Macos, "/Users/me", "${APP_SUPPORT}/Exodus"),
        (OsKind::Macos, "/Users/me", "${HOME}/Library/Ethereum"),
        (OsKind::Macos, "/Users/me", "${HOME}/Google Drive"),
        (OsKind::Linux, "/home/me", "${HOME}/Downloads"),
        (OsKind::Linux, "/home/me", "${HOME}/Bureau"),
        (OsKind::Linux, "/home/me", "${HOME}/Images"),
        (OsKind::Linux, "/home/me", "${HOME}/.local/share"),
        (OsKind::Linux, "/home/me", "${HOME}/.ethereum"),
        (OsKind::Windows, r"C:\Users\me", "${HOME}/Downloads"),
        (
            OsKind::Windows,
            r"C:\Users\me",
            "${HOME}/AppData/Local/Google/Chrome/User Data",
        ),
        (
            OsKind::Windows,
            r"C:\Users\me",
            "${HOME}/AppData/Roaming/Bitcoin",
        ),
        (
            OsKind::Windows,
            r"C:\Users\me",
            "${HOME}/AppData/Local/Microsoft/Outlook",
        ),
    ];
    let granted: Vec<_> = cases
        .iter()
        .filter(|(os, home, template)| grants(*os, home, template))
        .collect();
    assert!(granted.is_empty(), "{granted:#?}");
}

#[test]
fn p08_les_vrais_caches_restent_nettoyables() {
    let cases = [
        (OsKind::Macos, "/Users/me", "${CACHES}/Google/Chrome"),
        (
            OsKind::Macos,
            "/Users/me",
            "${APP_SUPPORT}/Google/Chrome/Default/Code Cache",
        ),
        (
            OsKind::Macos,
            "/Users/me",
            "${APP_SUPPORT}/Microsoft Edge/Default/GPUCache",
        ),
        (OsKind::Macos, "/Users/me", "${HOME}/go/pkg/mod/cache"),
        (OsKind::Linux, "/home/me", "${HOME}/.cache/google-chrome"),
        (OsKind::Linux, "/home/me", "${HOME}/anaconda3/pkgs"),
        (
            OsKind::Windows,
            r"C:\Users\me",
            "${HOME}/AppData/Local/Google/Chrome/User Data/Default/Cache",
        ),
        (OsKind::Windows, r"C:\Users\me", "${HOME}/scoop/cache"),
    ];
    let refused: Vec<_> = cases
        .iter()
        .filter(|(os, home, template)| !grants(*os, home, template))
        .collect();
    assert!(refused.is_empty(), "{refused:#?}");
}

#[cfg(unix)]
fn framework_with_link(fixture: &Fixture) -> PathBuf {
    let project = fixture.file.parent().unwrap().join("Project");
    let versions = project.join("Build/X.framework/Versions");
    fs::create_dir_all(versions.join("A")).unwrap();
    let binary = versions.join("A/X");
    fs::write(&binary, b"bin").unwrap();
    make_old(&binary);
    std::os::unix::fs::symlink("A", versions.join("Current")).unwrap();
    project
}

#[cfg(unix)]
fn folder_candidate(plan: &base::Plan) -> String {
    plan.candidates()
        .iter()
        .find(|candidate| candidate.directory)
        .unwrap()
        .id
        .clone()
}

#[cfg(unix)]
#[test]
fn p12_un_dossier_avec_un_lien_interne_est_propose() {
    let fixture = prepare("a.txt");
    framework_with_link(&fixture);
    let plan = scan_plan(&fixture);
    assert_eq!(plan.candidates().len(), 2, "{:?}", plan.candidates());
}

#[cfg(unix)]
#[test]
fn p12_le_lien_part_et_revient_tel_quel() {
    let fixture = prepare("a.txt");
    let project = framework_with_link(&fixture);
    let link = project.join("Build/X.framework/Versions/Current");
    let mut plan = scan_plan(&fixture);
    let id = folder_candidate(&plan);
    let token = plan.issue_token(std::slice::from_ref(&id)).unwrap();
    let options = options(&fixture, false, SystemTime::now(), &closed);
    let report = execute(&mut plan, &token, std::slice::from_ref(&id), &options).unwrap();
    assert_eq!(report.entries[0].result, "moved", "{:?}", report.entries[0]);
    assert!(!project.exists());
    let restored = restore(&fixture.journal, &id, &fixture.home).unwrap();
    assert_eq!(restored.result, "restored", "{restored:?}");
    assert_eq!(fs::read_link(&link).unwrap(), PathBuf::from("A"));
    assert_eq!(fs::read(link.join("X")).unwrap(), b"bin");
}

#[cfg(unix)]
#[test]
fn p12_la_suppression_definitive_garde_un_dossier_avec_un_lien() {
    let fixture = prepare("a.txt");
    let project = framework_with_link(&fixture);
    let mut plan = scan_plan(&fixture);
    let id = folder_candidate(&plan);
    plan.set_disposal(&id, Disposal::Permanent).unwrap();
    let token = plan.issue_token(std::slice::from_ref(&id)).unwrap();
    let mut options = options(&fixture, false, SystemTime::now(), &closed);
    options.permanent_confirmed = true;
    let report = execute(&mut plan, &token, std::slice::from_ref(&id), &options).unwrap();
    assert_eq!(report.entries[0].result, "kept", "{:?}", report.entries[0]);
    assert_eq!(report.entries[0].reason.as_deref(), Some("symlink"));
    assert!(project.join("Build/X.framework/Versions/A/X").is_file());
}

#[test]
fn p20_une_regle_d_app_sans_app_a_fermer_garde_ses_fichiers() {
    let fixture = prepare("a.txt");
    let (env, template, _) = cache_layout(&fixture.home);
    let mut app_rule = rule("host.app.act", template, Action::Trash);
    app_rule.category = "app".to_string();
    let exclusions = fixture.jail.place("no-exclusions").unwrap();
    let mut plan = scan_rules(&[app_rule], &env, &exclusions, SystemTime::now()).unwrap();
    let id = plan.candidates()[0].id.clone();
    let token = plan.issue_token(std::slice::from_ref(&id)).unwrap();
    let options = options(&fixture, false, SystemTime::now(), &closed);
    let report = execute(&mut plan, &token, std::slice::from_ref(&id), &options).unwrap();
    assert_eq!(report.entries[0].result, "kept");
    assert_eq!(report.entries[0].reason.as_deref(), Some("app-unknown"));
    assert!(fixture.file.is_file());
}

#[test]
fn p20_une_regle_de_jeu_sans_app_a_fermer_garde_ses_fichiers() {
    for category in ["gaming", "steam"] {
        let fixture = prepare("a.txt");
        let (env, template, _) = cache_layout(&fixture.home);
        let mut game_rule = rule("host.app.act", template, Action::Trash);
        game_rule.category = category.to_string();
        let exclusions = fixture.jail.place("no-exclusions").unwrap();
        let mut plan = scan_rules(&[game_rule], &env, &exclusions, SystemTime::now()).unwrap();
        let id = plan.candidates()[0].id.clone();
        let token = plan.issue_token(std::slice::from_ref(&id)).unwrap();
        let options = options(&fixture, false, SystemTime::now(), &closed);
        let report = execute(&mut plan, &token, std::slice::from_ref(&id), &options).unwrap();
        assert_eq!(report.entries[0].result, "kept", "{category}");
        assert_eq!(report.entries[0].reason.as_deref(), Some("app-unknown"));
        assert!(fixture.file.is_file(), "{category}");
    }
}
