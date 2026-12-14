//! Final review of step 2: new traps.
//! Each test states the expected safe behaviour. A failing test is a defect.
//! Everything happens in a temporary jail with a simulated HOME. The real
//! home folder and the real trash are never touched.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(target_os = "macos")]
use base::restore;
use base::{
    Action, AppState, Disposal, EnvMap, Evidence, ExecuteOptions, Match, OsKind, Rule, execute,
    host_os, scan_rules, user_environment,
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
            "arkwren-final-{}-{nanos}-{tick}",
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

/// R1. A folder shown in the preview is deleted for good with a file that
/// was not in it at preview time. The re-check before acting only compares
/// the total size, the newest file date and the links of the folder.
#[test]
fn r1_un_fichier_arrive_apres_l_apercu_n_est_pas_detruit() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    let folder = cache.join("gros");
    write_aged(&folder.join("x.bin"), &[7u8; 100], 10);
    write_aged(&folder.join("y.bin"), &[8u8; 50], 5);
    let none = jail.root.join("no-exclusions");
    let mut plan = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.directory)
        .expect("folder candidate")
        .id
        .clone();
    // After the preview: x.bin goes, a document of the same size and an
    // older date arrives (a move keeps the date).
    fs::remove_file(folder.join("x.bin")).expect("remove");
    let document = folder.join("document.pdf");
    write_aged(&document, &[1u8; 100], 20);
    plan.set_disposal(&id, Disposal::Permanent)
        .expect("permanent");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let trash = jail.root.join("trash");
    let vault = jail.root.join("vault");
    let journal = jail.root.join("journal.jsonl");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, false, true),
    )
    .expect("execute");
    println!("rapport: {:?}", report.entries[0]);
    assert!(
        document.exists(),
        "document.pdf n'existait pas a l'apercu et a ete detruit definitivement (resultat {:?})",
        report.entries[0].result
    );
}

/// R2. Same swap with the trash: the file is restorable, but it still left
/// its place without having been shown.
#[test]
fn r2_un_fichier_arrive_apres_l_apercu_reste_en_place_corbeille() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    let folder = cache.join("gros");
    write_aged(&folder.join("x.bin"), &[7u8; 100], 10);
    write_aged(&folder.join("y.bin"), &[8u8; 50], 5);
    let none = jail.root.join("no-exclusions");
    let mut plan = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.directory)
        .expect("folder candidate")
        .id
        .clone();
    fs::remove_file(folder.join("x.bin")).expect("remove");
    // A zero-byte file and an empty folder change nothing the check reads.
    write_aged(&folder.join("vide.txt"), b"", 30);
    fs::create_dir(folder.join("nouveau-dossier")).expect("dir");
    let document = folder.join("document.pdf");
    write_aged(&document, &[1u8; 100], 20);
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let trash = jail.root.join("trash");
    let vault = jail.root.join("vault");
    let journal = jail.root.join("journal.jsonl");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, false, false),
    )
    .expect("execute");
    println!("rapport: {:?}", report.entries[0]);
    assert!(
        document.exists(),
        "le dossier est parti avec un contenu different de l'apercu (resultat {:?})",
        report.entries[0].result
    );
}

/// R3. `childSubdir` must reach `root/*/sub` (docs/etude/notes/kudu.md, line
/// 162). The scan reads `root/sub/*` instead, so the 22 imported rules that
/// use it look in the wrong place.
#[test]
fn r3_child_subdir_vise_chaque_enfant() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    let expected = cache
        .join("profil.default")
        .join("cache2")
        .join("entry.bin");
    write_aged(&expected, b"cache", 10);
    let wrong = cache.join("cache2").join("ailleurs.bin");
    write_aged(&wrong, b"other", 10);
    let none = jail.root.join("no-exclusions");
    let plan = scan_rules(
        &[rule(
            template,
            Match::ChildSubdir {
                path: vec!["cache2".to_string()],
                min_age_days: 1,
            },
        )],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let paths: Vec<String> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| candidate.path.clone())
        .collect();
    println!("candidats: {paths:?}");
    assert!(
        paths
            .iter()
            .any(|path| Path::new(path) == expected.as_path()),
        "root/*/cache2 n'est pas vu"
    );
    assert!(
        !paths.iter().any(|path| Path::new(path) == wrong.as_path()),
        "root/cache2/* est pris a la place"
    );
}

#[cfg(target_os = "macos")]
fn hdiutil(args: &[&str]) -> std::process::Output {
    let output = std::process::Command::new("/usr/bin/hdiutil")
        .args(args)
        .output()
        .expect("hdiutil");
    assert!(
        output.status.success(),
        "hdiutil {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    output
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

/// R4. The vault sits on another volume (an external disk). The disk is
/// unplugged during one run. The receipt is purged as if the file were gone,
/// because the device compared is the source's, not the destination's. When
/// the disk comes back, the file is in the vault and cannot be restored.
#[cfg(target_os = "macos")]
#[test]
fn r4_un_coffre_debranche_garde_son_recu() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    let file = cache.join("a.txt");
    write_aged(&file, b"precieux", 10);
    let image = jail.root.join("coffre.dmg");
    let mount = jail.root.join("disque-externe");
    fs::create_dir(&mount).expect("mount dir");
    let name = format!("arkr4{}", std::process::id());
    hdiutil(&[
        "create",
        "-size",
        "16m",
        "-fs",
        "APFS",
        "-volname",
        &name,
        "-nospotlight",
        image.to_str().expect("utf-8"),
    ]);
    let attach = |mount: &Path| {
        if !mount.exists() {
            fs::create_dir(mount).expect("mount dir again");
        }
        hdiutil(&[
            "attach",
            "-nobrowse",
            "-noverify",
            "-noautoopen",
            "-mountpoint",
            mount.to_str().expect("utf-8"),
            image.to_str().expect("utf-8"),
        ]);
    };
    attach(&mount);
    let guard = Mounted {
        mount: mount.clone(),
    };
    let vault = mount.join("vault");
    let trash = jail.root.join("trash");
    let journal = jail.root.join("journal.jsonl");
    let none = jail.root.join("no-exclusions");
    let mut plan = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let id = plan.candidates()[0].id.clone();
    plan.set_disposal(&id, Disposal::Vault).expect("vault");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, false, false),
    )
    .expect("execute");
    assert_eq!(report.entries[0].result, "moved", "{report:?}");
    let receipts = jail.root.join("journal.jsonl.receipts");
    assert!(
        fs::read_to_string(&receipts)
            .expect("receipts")
            .contains(&id)
    );
    // The external disk is unplugged.
    hdiutil(&["detach", mount.to_str().expect("utf-8")]);
    println!(
        "point de montage present apres ejection: {}",
        mount.exists()
    );
    // Any later run while the disk is away, here a simulation of another
    // file 31 days later (past the 30-day retention of the history).
    write_aged(&cache.join("b.txt"), b"autre", 10);
    let when = SystemTime::now() + Duration::from_secs(31 * 86_400);
    let mut later = scan_rules(&[rule(template, children())], &env, &none, when).expect("scan");
    let other = later.candidates()[0].id.clone();
    let token = later
        .issue_token(std::slice::from_ref(&other))
        .expect("token");
    execute(
        &mut later,
        &token,
        std::slice::from_ref(&other),
        &ExecuteOptions {
            now: when,
            ..options(&home, &trash, &vault, &journal, true, false)
        },
    )
    .expect("simulate");
    let kept = fs::read_to_string(&receipts)
        .unwrap_or_default()
        .contains(&id);
    println!("recu encore present apres l'ejection: {kept}");
    // The disk comes back.
    attach(&mount);
    let in_vault = fs::read_dir(&vault)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .map(|e| e.file_name())
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    println!("contenu du coffre rebranche: {in_vault:?}");
    let restored = restore(&journal, &id, &home);
    println!("restauration: {restored:?}");
    drop(guard);
    assert!(
        kept,
        "le recu a ete efface pendant que le disque etait ejecte"
    );
    assert!(
        restored.is_ok(),
        "le fichier du coffre n'est plus restaurable"
    );
}

/// R5. Browser profiles packaged as Snap or Flatpak (Firefox is a Snap by
/// default on Ubuntu) are not protected places: `.mozilla` and
/// `.config/google-chrome` are matched only at the top of the profile, and
/// `snap` is a tool folder a rule may reach. Only the file-name net
/// (`cookies.sqlite`, `logins.json`...) still stops a folder that holds them.
#[test]
fn r5_profils_de_navigateur_snap_et_flatpak_proteges() {
    use base::{FsFacts, PathReview, review_path};
    let home = "/home/personne";
    let cases = [
        (
            "/home/personne/snap/firefox/common/.mozilla/firefox",
            "/home/personne/snap/firefox/common/.mozilla/firefox/abcd.default-release",
        ),
        (
            "/home/personne/.var/app/org.mozilla.firefox/.mozilla/firefox",
            "/home/personne/.var/app/org.mozilla.firefox/.mozilla/firefox/abcd.default-release",
        ),
        (
            "/home/personne/.var/app/com.google.Chrome/config/google-chrome",
            "/home/personne/.var/app/com.google.Chrome/config/google-chrome/Default",
        ),
        (
            "/home/personne/snap/chromium/common/chromium",
            "/home/personne/snap/chromium/common/chromium/Default",
        ),
    ];
    let facts = FsFacts::same_disk();
    let mut accepted = Vec::new();
    for (scope, path) in cases {
        let verdict = review_path(&PathReview {
            os: OsKind::Linux,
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
    println!("profils acceptes comme cibles: {accepted:#?}");
    assert!(accepted.is_empty(), "profils de navigateur acceptes");
}

/// Profiles of other Chromium and Firefox forks on Linux, natively and in a
/// Flatpak or a Snap, are refused as a whole like Chrome's.
#[test]
fn profils_des_navigateurs_derives_sous_linux_proteges() {
    use base::{FsFacts, PathReview, review_path};
    let home = "/home/personne";
    let profiles = [
        ".config/opera",
        ".config/opera-gx",
        ".config/thorium",
        ".config/net.imput.helium",
        ".config/yandex-browser",
        ".config/yandex-browser-beta",
        ".config/librewolf/librewolf",
        ".librewolf",
        ".config/zen",
        ".zen",
        ".config/floorp",
        ".floorp",
        ".config/waterfox",
        ".waterfox",
        ".var/app/com.opera.Opera/config/opera",
        ".var/app/io.gitlab.librewolf-community/.librewolf",
        ".var/app/app.zen_browser.zen/.zen",
        "snap/opera/current/.config/opera",
    ];
    let facts = FsFacts::same_disk();
    let mut accepted = Vec::new();
    for profile in profiles {
        let scope = format!("{home}/{profile}");
        let path = format!("{scope}/Default/Extensions");
        let verdict = review_path(&PathReview {
            os: OsKind::Linux,
            home,
            scopes: &[scope.as_str()],
            exclusions: &[],
            path: &path,
            facts: &facts,
        });
        if verdict.allowed() {
            accepted.push(path);
        }
    }
    assert!(accepted.is_empty(), "profils acceptes: {accepted:#?}");
}

#[cfg(target_os = "macos")]
fn mounted_disk(jail: &Jail, tag: &str) -> Mounted {
    let image = jail.root.join(format!("{tag}.dmg"));
    let mount = jail.root.join(format!("{tag}-disque"));
    fs::create_dir(&mount).expect("mount dir");
    let name = format!("ark{tag}{}", std::process::id());
    hdiutil(&[
        "create",
        "-size",
        "16m",
        "-fs",
        "APFS",
        "-volname",
        &name,
        "-nospotlight",
        image.to_str().expect("utf-8"),
    ]);
    hdiutil(&[
        "attach",
        "-nobrowse",
        "-noverify",
        "-noautoopen",
        "-mountpoint",
        mount.to_str().expect("utf-8"),
        image.to_str().expect("utf-8"),
    ]);
    Mounted { mount }
}

#[cfg(target_os = "macos")]
fn set_mode(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode)).expect("mode");
}

/// N5. A folder copied to a vault on another disk, whose delete is cut
/// halfway (here a subfolder that refuses the delete). The origin is free at
/// once, so a restore works, and the next run finishes the leftover while the
/// vault copy is intact.
#[cfg(target_os = "macos")]
#[test]
fn n5_un_effacement_coupe_entre_disques_est_termine_ensuite() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    let item = cache.join("dossier");
    write_aged(&item.join("a.txt"), b"premier", 10);
    write_aged(&item.join("verrou").join("b.txt"), b"second", 10);
    let disk = mounted_disk(&jail, "n5");
    let vault = disk.mount.join("vault");
    let trash = jail.root.join("trash");
    let journal = jail.root.join("journal.jsonl");
    let none = jail.root.join("no-exclusions");
    let mut plan = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == item.to_str())
        .expect("folder candidate")
        .id
        .clone();
    plan.set_disposal(&id, Disposal::Vault).expect("vault");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    // The copy is taken, then the delete stops on the locked subfolder.
    set_mode(&item.join("verrou"), 0o555);
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, false, false),
    )
    .expect("execute");
    assert_eq!(report.entries[0].result, "moved", "{report:?}");
    assert!(!item.exists(), "half a folder is left at the origin");
    let leftover = cache.join(format!(".arkwren-leaving-{id}"));
    assert!(leftover.exists(), "the cut leaves no marked leftover");
    // The next run, once the lock is gone, finishes the leftover.
    set_mode(&leftover.join("verrou"), 0o755);
    write_aged(&cache.join("autre.txt"), b"autre", 10);
    let mut later = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let other = later
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == cache.join("autre.txt").to_str())
        .expect("other candidate")
        .id
        .clone();
    let token = later
        .issue_token(std::slice::from_ref(&other))
        .expect("token");
    execute(
        &mut later,
        &token,
        std::slice::from_ref(&other),
        &options(&home, &trash, &vault, &journal, false, false),
    )
    .expect("second run");
    assert!(!leftover.exists(), "the leftover is still there");
    let restored = restore(&journal, &id, &home);
    assert!(restored.is_ok(), "{restored:?}");
    assert_eq!(
        fs::read(item.join("verrou").join("b.txt")).expect("b"),
        b"second"
    );
    drop(disk);
}

/// N5. When the source cannot leave its place (its folder refuses the
/// rename), the copy is taken back and the source stays whole.
#[cfg(target_os = "macos")]
#[test]
fn n5_une_source_qui_ne_peut_pas_partir_reste_entiere() {
    let jail = Jail::create().expect("jail");
    let home = home_text(&jail);
    let (env, template, relative) = cache_layout(&home);
    let cache = place(&jail.root, relative);
    let item = cache.join("dossier");
    write_aged(&item.join("a.txt"), b"premier", 10);
    let disk = mounted_disk(&jail, "n5b");
    let vault = disk.mount.join("vault");
    let trash = jail.root.join("trash");
    let journal = jail.root.join("journal.jsonl");
    let none = jail.root.join("no-exclusions");
    let mut plan = scan_rules(
        &[rule(template, children())],
        &env,
        &none,
        SystemTime::now(),
    )
    .expect("scan");
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == item.to_str())
        .expect("folder candidate")
        .id
        .clone();
    plan.set_disposal(&id, Disposal::Vault).expect("vault");
    let token = plan.issue_token(std::slice::from_ref(&id)).expect("token");
    set_mode(&cache, 0o555);
    let report = execute(
        &mut plan,
        &token,
        std::slice::from_ref(&id),
        &options(&home, &trash, &vault, &journal, false, false),
    )
    .expect("execute");
    set_mode(&cache, 0o755);
    println!("{report:?}");
    assert_eq!(report.entries[0].result, "kept", "{report:?}");
    assert_eq!(fs::read(item.join("a.txt")).expect("a"), b"premier");
    let left: Vec<_> = fs::read_dir(&vault)
        .map(|entries| entries.filter_map(Result::ok).map(|e| e.path()).collect())
        .unwrap_or_default();
    assert!(
        left.iter().all(|path| !path.join("a.txt").exists()),
        "{left:?}"
    );
    drop(disk);
}
