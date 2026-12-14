//! Second final review of step 2: traps (seconde relecture).
//! Each test states the expected safe behaviour. A failing test is a defect.
//! Everything happens in a temporary jail with a simulated HOME. The real
//! home folder and the real trash are never touched.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use base::{
    Action, AppState, Disposal, EnvMap, Evidence, ExecuteOptions, Match, OsKind, Rule, execute,
    host_os, restore, scan_rules, user_environment,
};

struct Jail {
    root: PathBuf,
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
            "arkwren-second-{}-{nanos}-{tick}",
            std::process::id()
        ));
        fs::create_dir(&root)?;
        // Windows canonical paths carry the `\\?\` prefix; the scan reads the
        // plain form, as the simulated HOME gives it.
        let canonical = fs::canonicalize(&root)?;
        let plain = canonical
            .to_str()
            .and_then(|text| text.strip_prefix(r"\\?\"))
            .map(PathBuf::from)
            .unwrap_or(canonical);
        Ok(Self { root: plain })
    }
}

impl Drop for Jail {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn home_text(jail: &Jail) -> String {
    jail.root.to_str().expect("utf-8").to_string()
}

/// Same layout as the existing tests: a cache root inside the simulated home.
fn cache_layout(home: &str) -> (EnvMap, &'static str, &'static str) {
    let mut raw = EnvMap::new();
    raw.set("HOME", home);
    match host_os() {
        OsKind::Macos => {}
        OsKind::Linux => raw.set("XDG_CACHE_HOME", format!("{home}/.cache")),
        OsKind::Windows => raw.set("LOCALAPPDATA", format!(r"{home}\AppData\Local")),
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

fn rule(root: &str, match_kind: Match) -> Rule {
    Rule {
        schema: None,
        schema_version: 1,
        id: "host.system.final".to_string(),
        revision: 1,
        platform: platform().to_string(),
        category: "system".to_string(),
        risk: "regenerable".to_string(),
        preselected: false,
        restorable: true,
        roots: vec![root.to_string()],
        match_kind,
        action: Action::Trash,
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

fn children() -> Match {
    Match::Children { min_age_days: 1 }
}

fn write_aged(path: &Path, bytes: &[u8], days: u64) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).expect("parent");
    }
    let mut file = File::create(path).expect("create");
    file.write_all(bytes).expect("write");
    file.set_modified(SystemTime::now() - Duration::from_secs(days * 86_400))
        .expect("mtime");
}

fn closed(_: &str) -> AppState {
    AppState::Closed
}

fn options<'a>(
    home: &'a str,
    trash: &'a Path,
    vault: &'a Path,
    journal: &'a Path,
    simulate: bool,
    permanent: bool,
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        simulate,
        now: SystemTime::now(),
        home,
        exclusions: &[],
        trash_dir: trash,
        system_trash: false,
        vault_dir: vault,
        journal_path: journal,
        permanent_confirmed: permanent,
        retention: Duration::from_secs(30 * 86_400),
        app_state: &closed,
        quarantine: None,
    }
}

fn place(root: &Path, relative: &str) -> PathBuf {
    relative
        .split(['/', '\\'])
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

#[cfg(target_os = "macos")]
fn moved_into_vault(
    jail: &Jail,
    home: &str,
    env: &EnvMap,
    template: &str,
    vault: &Path,
) -> (String, PathBuf, PathBuf) {
    let trash = jail.root.join("trash");
    let journal = jail.root.join("journal.jsonl");
    let none = jail.root.join("no-exclusions");
    let mut plan =
        scan_rules(&[rule(template, children())], env, &none, SystemTime::now()).expect("scan");
    let id = plan.candidates()[0].id.clone();
    plan.set_disposal(&id, Disposal::Vault).expect("vault");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(home, &trash, vault, &journal, false, false),
    )
    .expect("execute");
    assert_eq!(report.entries[0].result, "moved", "{report:?}");
    let destination = PathBuf::from(report.entries[0].destination.clone().expect("dest"));
    (id, destination, journal)
}

#[cfg(target_os = "macos")]
fn hdiutil(args: &[&str]) {
    let output = std::process::Command::new("/usr/bin/hdiutil")
        .args(args)
        .output()
        .expect("hdiutil");
    assert!(
        output.status.success(),
        "hdiutil {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "macos")]
struct Mounted {
    mount: PathBuf,
}

#[cfg(target_os = "macos")]
impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil")
            .arg("detach")
            .arg("-force")
            .arg(&self.mount)
            .output();
    }
}

/// S1. Same family as R4, other shape: the vault folder is the mount point
/// itself (a static Linux mount such as `/mnt/usb` stays as an empty folder
/// when the disk is away). The empty folder must not be read as proof that
/// the file was deleted. A real disk image is mounted, then ejected, and the
/// empty folder is put back where the mount point was.
#[cfg(target_os = "macos")]
#[test]
fn s1_coffre_au_point_de_montage_garde_son_recu() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    write_aged(&cache.join("a.txt"), b"precieux", 10);
    let image = jail.root.join("usb.dmg");
    let mount = jail.root.join("mnt-usb");
    fs::create_dir(&mount).expect("mount point");
    let name = format!("arks1{}", std::process::id());
    let image_text = image.to_str().expect("utf-8").to_string();
    let mount_text = mount.to_str().expect("utf-8").to_string();
    hdiutil(&[
        "create",
        "-size",
        "16m",
        "-fs",
        "APFS",
        "-volname",
        &name,
        "-nospotlight",
        &image_text,
    ]);
    let attach = || {
        if !mount.exists() {
            fs::create_dir(&mount).expect("mount point again");
        }
        hdiutil(&[
            "attach",
            "-nobrowse",
            "-noverify",
            "-noautoopen",
            "-mountpoint",
            &mount_text,
            &image_text,
        ]);
    };
    attach();
    let guard = Mounted {
        mount: mount.clone(),
    };
    let (id, _destination, journal) = moved_into_vault(&jail, &home, &env, template, &mount);
    // The disk goes away: the empty mount point stays, as a static mount does.
    hdiutil(&["detach", &mount_text]);
    if !mount.exists() {
        fs::create_dir(&mount).expect("empty mount point");
    }
    // A simulation 31 days later, while the disk is away.
    write_aged(&cache.join("b.txt"), b"autre", 10);
    let when = SystemTime::now() + Duration::from_secs(31 * 86_400);
    let none = jail.root.join("no-exclusions");
    let mut later = scan_rules(&[rule(template, children())], &env, &none, when).expect("scan");
    let other = later.candidates()[0].id.clone();
    let token = later
        .issue_token(std::slice::from_ref(&other))
        .expect("token");
    let trash = jail.root.join("trash");
    execute(
        &mut later,
        &token,
        std::slice::from_ref(&other),
        &ExecuteOptions {
            now: when,
            ..options(&home, &trash, &mount, &journal, true, false)
        },
    )
    .expect("simulate");
    let receipts = jail.root.join("journal.jsonl.receipts");
    let kept = fs::read_to_string(&receipts)
        .unwrap_or_default()
        .contains(&id);
    println!("recu garde: {kept}");
    // The disk comes back.
    attach();
    let restored = restore(&journal, &id, &home);
    println!("restauration: {restored:?}");
    drop(guard);
    assert!(
        kept,
        "le recu a ete efface pendant que le disque etait absent"
    );
    assert!(
        restored.is_ok(),
        "le fichier est dans le coffre rebranche mais n'est plus restaurable"
    );
}

/// S2. Two runs at the same time on the same journal (the app and the
/// command line, or the service of step 6). Nothing locks the journal: a
/// rewrite by one run (trim) can drop lines the other run appended in
/// between. The test counts the history lines of the second run.
#[test]
fn s2_deux_executions_simultanees_ne_perdent_aucune_ligne() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    const COUNT: usize = 120;
    for index in 0..COUNT {
        write_aged(&cache.join(format!("f{index}.bin")), b"x", 10);
    }
    // A second root for the other run.
    let other_template = template.replace("com.example.act", "com.example.other");
    let other_relative = relative.replace("com.example.act", "com.example.other");
    write_aged(&place(&jail.root, &other_relative).join("o.bin"), b"o", 10);
    let none = jail.root.join("no-exclusions");
    let trash = jail.root.join("trash");
    let vault = jail.root.join("vault");
    let journal = jail.root.join("journal.jsonl");
    let mut plan = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let ids: Vec<String> = plan.candidates().iter().map(|c| c.id.clone()).collect();
    assert_eq!(ids.len(), COUNT);
    for id in &ids {
        plan.set_disposal(id, Disposal::Vault).expect("vault");
    }
    let token = plan.issue_token(&ids).expect("token");
    let mut other_rule = rule(&other_template, children());
    other_rule.id = "host.system.other".to_string();
    let mut other = scan_rules(&[other_rule], &env, &none, SystemTime::now()).expect("scan");
    let other_ids: Vec<String> = other.candidates().iter().map(|c| c.id.clone()).collect();
    let other_token = other.issue_token(&other_ids).expect("token");
    // A first run creates the key and the journal, so both threads start
    // from the same state.
    execute(
        &mut other,
        &other_token,
        &other_ids,
        &options(&home, &trash, &vault, &journal, true, false),
    )
    .expect("first simulate");
    let done = std::sync::atomic::AtomicBool::new(false);
    let mut simulations = 0u32;
    std::thread::scope(|scope| {
        scope.spawn(|| {
            let report = execute(
                &mut plan,
                &token,
                &ids,
                &options(&home, &trash, &vault, &journal, false, false),
            );
            done.store(true, Ordering::SeqCst);
            let report = report.expect("execute");
            assert!(report.entries.iter().all(|entry| entry.result == "moved"));
        });
        while !done.load(Ordering::SeqCst) {
            let _ = execute(
                &mut other,
                &other_token,
                &other_ids,
                &options(&home, &trash, &vault, &journal, true, false),
            );
            simulations += 1;
        }
    });
    let text = fs::read_to_string(&journal).expect("journal");
    let mut missing_intended = 0;
    let mut missing_moved = 0;
    for id in &ids {
        let has = |result: &str| {
            text.lines().any(|line| {
                line.contains(id.as_str()) && line.contains(&format!("\"result\":\"{result}\""))
            })
        };
        if !has("intended") {
            missing_intended += 1;
        }
        if !has("moved") {
            missing_moved += 1;
        }
    }
    let mut restorable = 0;
    for id in &ids {
        if restore(&journal, id, &home).is_ok() {
            restorable += 1;
        }
    }
    println!(
        "simulations paralleles: {simulations}; lignes perdues: intended {missing_intended}, moved {missing_moved}; restaurables: {restorable}/{COUNT}"
    );
    assert_eq!(restorable, COUNT, "fichiers du coffre non restaurables");
    assert_eq!(
        missing_intended + missing_moved,
        0,
        "des lignes du journal ont ete effacees par l'autre execution"
    );
}

/// S3. The protected places are a safety net under the rules. A few places
/// that hold personal data are still accepted as targets (logical check only).
#[test]
fn s3_donnees_personnelles_hors_du_filet() {
    use base::{FsFacts, PathReview, review_path};
    let facts = FsFacts::same_disk();
    let cases: [(OsKind, &str, &str, &str); 6] = [
        (
            OsKind::Macos,
            "/Users/personne",
            "/Users/personne/Library/Containers",
            "/Users/personne/Library/Containers/com.example.notes/Data/Documents",
        ),
        (
            OsKind::Macos,
            "/Users/personne",
            "/Users/personne/Library/Application Support/Signal",
            "/Users/personne/Library/Application Support/Signal/sql",
        ),
        (
            OsKind::Linux,
            "/home/personne",
            "/home/personne/.config/Signal",
            "/home/personne/.config/Signal/sql",
        ),
        (
            OsKind::Linux,
            "/home/personne",
            "/home/personne/.local/share/evolution",
            "/home/personne/.local/share/evolution/mail",
        ),
        (
            OsKind::Linux,
            "/home/personne",
            "/home/personne/.config/vivaldi",
            "/home/personne/.config/vivaldi/Default",
        ),
        (
            OsKind::Windows,
            r"C:\Users\personne",
            r"C:\Users\personne\AppData\Roaming\Signal",
            r"C:\Users\personne\AppData\Roaming\Signal\sql",
        ),
    ];
    let mut accepted = Vec::new();
    for (os, home, scope, path) in cases {
        let verdict = review_path(&PathReview {
            os,
            home,
            scopes: &[scope],
            exclusions: &[],
            path,
            facts: &facts,
        });
        if verdict.allowed() {
            accepted.push(path);
        }
    }
    println!("acceptes comme cibles: {accepted:#?}");
    assert!(accepted.is_empty(), "donnees personnelles acceptees");
}
