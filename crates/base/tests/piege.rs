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
    Action, AppState, EnvMap, Evidence, ExecuteError, ExecuteOptions, Match, OsKind, Rule, execute,
    host_os, reconcile_journal, restore, scan_rules, user_environment,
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
        category: "app".to_string(),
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
    assert_eq!(plan.candidates.len(), 1, "one old file");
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
    let id = plan.candidates[0].id.clone();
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
        restore(&fixture.journal, &id).map(|entry| entry.result)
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
    let restored = restore(&fixture.journal, &id);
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
    let id2 = plan.candidates[0].id.clone();
    go(&fixture, &mut plan, &id2, later, true).unwrap();
    fs::remove_file(&fixture.file).unwrap();
    println!(
        "fichiers en corbeille {}",
        fs::read_dir(&fixture.trash).unwrap().count()
    );
    let restored = restore(&fixture.journal, &id);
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
    let first_restore =
        restore(&fixture.journal, &first).map(|_| fs::read_to_string(&fixture.file).unwrap());
    fs::remove_file(&fixture.file).ok();
    let second_restore =
        restore(&fixture.journal, &first).map(|_| fs::read_to_string(&fixture.file).unwrap());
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
        restore(&fixture.journal, id).unwrap();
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
    let id2 = plan.candidates[0].id.clone();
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
    assert!(restore(&fixture.journal, &id).is_ok());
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
    let identity = plan.candidates[0].identity.expect("identity");
    let source = PathBuf::from(plan.candidates[0].path.clone().expect("path"));
    let absent = fixture.jail.place("absent").expect("place");
    write_intention(
        &fixture.journal,
        &id,
        &source,
        &absent,
        identity.device,
        identity.index,
    );
    reconcile_journal(&fixture.journal).expect("reconcile");
    assert!(source.exists());
    assert!(!absent.exists());
    let text = fs::read_to_string(&fixture.journal).expect("journal");
    assert!(text.contains("\"result\":\"abandoned\""));
}

#[test]
fn une_intention_suivie_du_fichier_complete_le_recu() {
    let fixture = prepare("a.txt");
    let (plan, id) = one(&fixture);
    let identity = plan.candidates[0].identity.expect("identity");
    let source = PathBuf::from(plan.candidates[0].path.clone().expect("path"));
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
    reconcile_journal(&fixture.journal).expect("reconcile");
    assert!(!source.exists());
    assert!(destination.exists());
    let text = fs::read_to_string(&fixture.journal).expect("journal");
    assert!(text.contains("\"result\":\"moved\""));
}

#[test]
fn un_doute_ne_supprime_rien() {
    let fixture = prepare("a.txt");
    let (plan, id) = one(&fixture);
    let identity = plan.candidates[0].identity.expect("identity");
    let source = PathBuf::from(plan.candidates[0].path.clone().expect("path"));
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
    reconcile_journal(&fixture.journal).expect("reconcile");
    assert!(source.exists());
    assert!(destination.exists());
    let text = fs::read_to_string(&fixture.journal).expect("journal");
    assert!(text.contains("\"result\":\"needs-review\""));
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
    let restored = restore(&fixture.journal, &id);
    println!("{restored:?} pose={}", fixture.file.exists());
    assert!(restored.is_ok());
}

#[test]
fn p10_modif_pendant_le_controle() {
    let fixture = prepare("a.txt");
    let directory = fixture.file.parent().unwrap().join("gros");
    fs::create_dir(&directory).unwrap();
    let big = directory.join("big");
    File::create(&big).unwrap().set_len(3 << 30).unwrap();
    make_old(&big);
    let sibling = directory.join("aaa.txt");
    fs::write(&sibling, b"v1").unwrap();
    make_old(&sibling);
    let mut plan = scan_plan(&fixture);
    let id = plan
        .candidates
        .iter()
        .find(|candidate| candidate.directory)
        .unwrap()
        .id
        .clone();
    let sibling_for_thread = sibling.clone();
    let writer = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        File::options()
            .append(true)
            .open(&sibling_for_thread)
            .and_then(|mut file| file.write_all(b"travail"))
            .is_ok()
    });
    let started = std::time::Instant::now();
    let report = go(&fixture, &mut plan, &id, SystemTime::now(), false).unwrap();
    let elapsed = started.elapsed();
    let wrote = writer.join().unwrap();
    let still_here = directory.exists();
    let restored = restore(&fixture.journal, &id);
    println!(
        "duree {elapsed:?} ecrit={wrote} {:?} {:?} encore_la={still_here} restauration={:?}",
        report.entries[0].result,
        report.entries[0].reason,
        restored.as_ref().map(|entry| &entry.result)
    );
    assert!(
        still_here || restored.is_ok(),
        "dossier parti et non restaurable"
    );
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
    let restored = restore(&fixture.journal, &id).unwrap();
    assert_eq!(restored.result, "restored");
    assert_eq!(fs::read(&fixture.file).unwrap(), b"cache-bytes");
}
