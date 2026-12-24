//! Project artifacts, installers and the trash, in a simulated home inside
//! the cargo test directory only.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use base::{
    AppState, Disposal, EnvMap, ExecuteOptions, Grant, OsKind, chosen_plan, execute,
    find_artifacts, find_installers, find_traces, find_trash, host_os, user_environment,
};

struct Home {
    root: PathBuf,
}

impl Home {
    fn new() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let root = base.join(format!(
            "arkwren-find-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("home");
        let root = fs::canonicalize(&root).expect("canonical");
        let text = root.to_str().expect("utf-8").to_string();
        Self {
            root: PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text)),
        }
    }

    fn write(&self, relative: &str, content: &[u8]) -> PathBuf {
        let path = relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part));
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, content).expect("write");
        let old = SystemTime::now() - Duration::from_secs(3 * 86_400);
        fs::File::options()
            .write(true)
            .open(&path)
            .and_then(|file| file.set_modified(old))
            .expect("date");
        path
    }

    fn text(&self) -> String {
        self.root.to_str().expect("utf-8").to_string()
    }

    fn env(&self) -> EnvMap {
        let mut raw = EnvMap::new();
        raw.set("HOME", self.text());
        raw.set("XDG_DATA_HOME", format!("{}/.local/share", self.text()));
        raw.set("LOCALAPPDATA", format!(r"{}\AppData\Local", self.text()));
        raw.set("APPDATA", format!(r"{}\AppData\Roaming", self.text()));
        user_environment(host_os(), &raw)
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn git(folder: &Path, words: &[&str]) {
    let status = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
        .args(words)
        .current_dir(folder)
        .status()
        .expect("git");
    assert!(status.success(), "git {words:?}");
}

fn names(found: &[base::Found], root: &Path) -> Vec<String> {
    found
        .iter()
        .map(|item| {
            format!(
                "{} {}",
                item.rule,
                item.path
                    .strip_prefix(root)
                    .expect("inside")
                    .to_string_lossy()
                    .replace('\\', "/")
            )
        })
        .collect()
}

#[test]
fn build_folders_are_found_next_to_their_project_file() {
    let home = Home::new();
    home.write("Projects/rusty/Cargo.toml", b"[package]");
    home.write("Projects/rusty/target/debug/app", b"binary");
    home.write("Projects/web/package.json", b"{}");
    home.write("Projects/web/node_modules/dep/index.js", b"x");
    home.write(
        "Projects/web/node_modules/dep/node_modules/inner/i.js",
        b"x",
    );
    // A `target` folder with no Cargo.toml next to it is someone's data.
    home.write("Projects/notes/target/plan.txt", b"mine");
    let tag = b"Signature: 8a477f597d28d172789f06886806bc55\n";
    home.write("Projects/tool/cache/CACHEDIR.TAG", tag);
    let root = home.root.join("Projects");
    let found = find_artifacts(std::slice::from_ref(&root), &AtomicBool::new(false));
    assert_eq!(
        names(&found, &root),
        [
            "artifact.cargo rusty/target",
            "artifact.cachedir tool/cache",
            "artifact.node web/node_modules",
        ]
    );
}

#[test]
fn a_folder_with_a_tracked_file_is_never_proposed() {
    for version in ["2", "4"] {
        let home = Home::new();
        let project = home.root.join("Projects/app");
        home.write("Projects/app/Cargo.toml", b"[package]");
        home.write("Projects/app/target/kept-on-purpose.txt", b"tracked");
        home.write("Projects/app/build/x", b"");
        home.write("Projects/other/package.json", b"{}");
        home.write("Projects/other/node_modules/a.js", b"x");
        git(&project, &["init", "-q"]);
        git(
            &project,
            &["add", "-f", "Cargo.toml", "target/kept-on-purpose.txt"],
        );
        git(&project, &["update-index", "--index-version", version]);
        let other = home.root.join("Projects/other");
        git(&other, &["init", "-q"]);
        git(&other, &["add", "package.json"]);
        let root = home.root.join("Projects");
        let found = find_artifacts(std::slice::from_ref(&root), &AtomicBool::new(false));
        assert_eq!(
            names(&found, &root),
            ["artifact.node other/node_modules"],
            "index version {version}"
        );
    }
}

#[test]
fn an_unreadable_index_keeps_the_folder() {
    let home = Home::new();
    let project = home.root.join("Projects/app");
    home.write("Projects/app/package.json", b"{}");
    home.write("Projects/app/node_modules/a.js", b"x");
    git(&project, &["init", "-q"]);
    fs::write(project.join(".git/index"), b"DIRC broken").expect("break");
    let found = find_artifacts(&[home.root.join("Projects")], &AtomicBool::new(false));
    assert!(found.is_empty(), "{found:?}");
}

fn closed(_: &str) -> AppState {
    AppState::Closed
}

struct Places {
    trash: PathBuf,
    vault: PathBuf,
    journal: PathBuf,
    exclusions: PathBuf,
}

fn places(home: &Home) -> Places {
    let data = home.root.join(".arkwren-test");
    Places {
        trash: data.join("trash"),
        vault: data.join("vault"),
        journal: data.join("journal.jsonl"),
        exclusions: data.join("exclusions.txt"),
    }
}

fn options<'a>(
    home: &'a str,
    places: &'a Places,
    permanent_confirmed: bool,
    app_state: &'a dyn Fn(&str) -> AppState,
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        simulate: false,
        now: SystemTime::now(),
        home,
        exclusions: &[],
        trash_dir: &places.trash,
        system_trash: false,
        vault_dir: &places.vault,
        journal_path: &places.journal,
        permanent_confirmed,
        retention: Duration::from_secs(30 * 86_400),
        app_state,
        quarantine: None,
    }
}

#[test]
fn a_build_folder_moves_to_the_trash_whole() {
    let home = Home::new();
    home.write("Projects/rusty/Cargo.toml", b"[package]");
    let target = home.root.join("Projects/rusty/target");
    home.write("Projects/rusty/target/debug/app", &[1u8; 5_000]);
    let found = find_artifacts(&[home.root.join("Projects")], &AtomicBool::new(false));
    let places = places(&home);
    let mut plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    assert_eq!(plan.candidates().len(), 1);
    let candidate = &plan.candidates()[0];
    assert!(candidate.directory && candidate.grant == Grant::Chosen && !candidate.suggested);
    assert_eq!(candidate.bytes, 5_000);
    let selection = [candidate.id.clone()];
    let token = plan.issue_token(&selection).expect("token");
    let home_text = home.text();
    let report = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, false, &closed),
    )
    .expect("execute");
    assert_eq!(report.entries[0].result, "moved", "{report:#?}");
    assert!(!target.exists());
    assert!(home.root.join("Projects/rusty/Cargo.toml").exists());
}

#[test]
fn installers_are_listed_by_their_kind() {
    let home = Home::new();
    let wanted = match host_os() {
        OsKind::Macos => "App.dmg",
        OsKind::Windows => "Setup.msi",
        OsKind::Linux => "app.deb",
    };
    home.write(&format!("Downloads/{wanted}"), b"installer");
    home.write("Downloads/report.pdf", b"keep");
    home.write("Downloads/sub/Other.dmg", b"not searched");
    let folder = home.root.join("Downloads");
    let found = find_installers(std::slice::from_ref(&folder));
    assert_eq!(names(&found, &folder), [format!("installer {wanted}")]);
    let places = places(&home);
    let plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    assert_eq!(plan.candidates().len(), 1);
    assert_eq!(plan.candidates()[0].disposal, Disposal::Trash);
}

#[test]
fn emptying_the_trash_needs_the_second_confirmation() {
    if host_os() == OsKind::Windows {
        assert!(find_trash(&Home::new().env()).is_empty());
        return;
    }
    let home = Home::new();
    let inside = match host_os() {
        OsKind::Macos => ".Trash/old.txt",
        _ => ".local/share/Trash/files/old.txt",
    };
    let item = home.write(inside, b"old");
    let found = find_trash(&home.env());
    assert_eq!(found.len(), 1);
    let places = places(&home);
    let mut plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let candidate = &plan.candidates()[0];
    assert_eq!(candidate.disposal, Disposal::Permanent);
    assert!(!candidate.restorable);
    let selection = [candidate.id.clone()];
    let home_text = home.text();
    let token = plan.issue_token(&selection).expect("token");
    let first = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, false, &closed),
    )
    .expect("execute");
    assert_eq!(
        first.entries[0].reason.as_deref(),
        Some("second-confirmation")
    );
    assert!(item.exists());
    let mut plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let selection = [plan.candidates()[0].id.clone()];
    let token = plan.issue_token(&selection).expect("token");
    let second = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, true, &closed),
    )
    .expect("execute");
    assert_eq!(second.entries[0].result, "deleted", "{second:#?}");
    assert!(!item.exists());
}

fn chrome_profile(os: OsKind) -> &'static str {
    match os {
        OsKind::Macos => "Library/Application Support/Google/Chrome/Default",
        OsKind::Linux => ".config/google-chrome/Default",
        OsKind::Windows => "AppData/Local/Google/Chrome/User Data/Default",
    }
}

#[test]
fn only_history_files_are_traces_never_cookies_or_passwords() {
    let home = Home::new();
    let profile = chrome_profile(host_os());
    for name in [
        "History",
        "Visited Links",
        "Cookies",
        "Login Data",
        "Web Data",
        "Bookmarks",
    ] {
        home.write(&format!("{profile}/{name}"), b"x");
    }
    home.write(&profile.replace("Default", "System Profile/History"), b"x");
    let rules = base::bundled_rules().expect("rules");
    let found = find_traces(&home.env(), &rules);
    if host_os() == OsKind::Windows {
        // No bundled rule names the Windows Chromium processes, so nobody
        // can tell the browser is closed: nothing is offered.
        assert!(found.is_empty(), "{found:?}");
        return;
    }
    let mut listed: Vec<String> = found
        .iter()
        .map(|item| {
            item.path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    listed.sort();
    assert_eq!(listed, ["History", "Visited Links"]);
    assert!(found.iter().all(|item| item.grant == Grant::Trace));
    assert!(found.iter().all(|item| !item.requires_closed.is_empty()));

    let places = places(&home);
    let mut plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    assert_eq!(plan.candidates().len(), 2);
    assert!(
        plan.candidates()
            .iter()
            .all(|candidate| !candidate.suggested)
    );
    let selection: Vec<String> = plan.candidates().iter().map(|c| c.id.clone()).collect();
    let home_text = home.text();
    let running = |_: &str| AppState::Running;
    let token = plan.issue_token(&selection).expect("token");
    let kept = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, false, &running),
    )
    .expect("execute");
    assert!(
        kept.entries
            .iter()
            .all(|entry| entry.reason.as_deref() == Some("app-open")),
        "{kept:#?}"
    );
    let mut plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let selection: Vec<String> = plan.candidates().iter().map(|c| c.id.clone()).collect();
    let token = plan.issue_token(&selection).expect("token");
    let moved = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, false, &closed),
    )
    .expect("execute");
    assert!(
        moved.entries.iter().all(|entry| entry.result == "moved"),
        "{moved:#?}"
    );
    assert!(home.root.join(format!("{profile}/Cookies")).exists());
    assert!(home.root.join(format!("{profile}/Login Data")).exists());
}

#[test]
fn a_trace_grant_never_opens_another_file_of_the_profile() {
    let home = Home::new();
    let profile = chrome_profile(host_os());
    let cookies = home.write(&format!("{profile}/Cookies"), b"x");
    let found = vec![base::Found {
        rule: "privacy.chrome".to_string(),
        path: cookies.clone(),
        scope: cookies
            .parent()
            .expect("profile")
            .parent()
            .expect("data")
            .to_path_buf(),
        disposal: Disposal::Trash,
        grant: Grant::Trace,
        requires_closed: vec!["Google Chrome".to_string()],
        suggested: false,
    }];
    let places = places(&home);
    let plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    assert!(plan.candidates().is_empty());
}

#[test]
fn a_broken_startup_item_is_suggested_and_goes_to_the_vault() {
    let home = Home::new();
    let (good, broken, gone) = match host_os() {
        OsKind::Macos => {
            let agent = |label: &str, program: &str| {
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>Label</key><string>{label}</string>
<key>ProgramArguments</key><array><string>{program}</string></array></dict></plist>"#
                )
            };
            home.write(
                "Library/LaunchAgents/com.example.good.plist",
                agent("com.example.good", "/bin/ls").as_bytes(),
            );
            let gone = home.write(
                "Library/LaunchAgents/com.example.gone.plist",
                agent(
                    "com.example.gone",
                    "/Applications/Gone.app/Contents/MacOS/Gone",
                )
                .as_bytes(),
            );
            ("com.example.good", "com.example.gone", gone)
        }
        OsKind::Linux => {
            home.write(
                ".config/autostart/good.desktop",
                b"[Desktop Entry]\nName=Good\nExec=/bin/ls -l\n",
            );
            let gone = home.write(
                ".config/autostart/gone.desktop",
                b"[Desktop Entry]\nName=Gone\nExec=/opt/gone/bin/gone --tray\n",
            );
            ("Good", "Gone", gone)
        }
        OsKind::Windows => {
            let folder = "AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup";
            home.write(&format!("{folder}/Good.lnk"), b"shortcut");
            let gone = home.write(&format!("{folder}/Gone.lnk"), b"shortcut");
            ("Good", "Gone", gone)
        }
    };
    let items: Vec<base::StartupItem> = base::startup_items(&home.env())
        .into_iter()
        .filter(|item| item.own)
        .collect();
    let names: Vec<&str> = items.iter().map(|item| item.name.as_str()).collect();
    assert_eq!(names, [broken, good]);
    let found = base::startup_disable(&items);
    let places = places(&home);
    let mut plan =
        chosen_plan(&found, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    assert_eq!(plan.candidates().len(), 2);
    let suggested: Vec<String> = plan
        .candidates()
        .iter()
        .filter(|candidate| candidate.suggested)
        .map(|candidate| candidate.id.clone())
        .collect();
    assert_eq!(suggested.len(), usize::from(host_os() != OsKind::Windows));
    let selection = [plan
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == gone.to_str())
        .expect("gone item")
        .id
        .clone()];
    let token = plan.issue_token(&selection).expect("token");
    let home_text = home.text();
    let report = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, false, &closed),
    )
    .expect("execute");
    assert_eq!(report.entries[0].result, "moved", "{report:#?}");
    assert!(!gone.exists());
    let in_vault = fs::read_dir(&places.vault)
        .expect("vault")
        .flatten()
        .count();
    assert!(in_vault > 0);
}

#[test]
fn one_inventory_reserves_the_newest_copy_even_if_every_copy_is_an_installer() {
    let home = Home::new();
    let env = home.env();
    let settings = base::places(host_os(), &env).expect("places");
    let ext = match host_os() {
        OsKind::Macos => "pkg",
        OsKind::Linux => "deb",
        OsKind::Windows => "msi",
    };
    let bytes = vec![42u8; 128_000];
    let first = home.write(&format!("Downloads/first.{ext}"), &bytes);
    home.write(&format!("Desktop/second.{ext}"), &bytes);
    let newest = home.write(&format!("Downloads/newest.{ext}"), &bytes);
    fs::File::options()
        .write(true)
        .open(&newest)
        .expect("open")
        .set_modified(SystemTime::now())
        .expect("modified");
    home.write(&format!("Desktop/small.{ext}"), b"small");
    let now = SystemTime::now() + Duration::from_secs(91 * 86400);
    home.write("Downloads/archive.zip", b"old");
    let mut plan = base::inventory_plan(&env, &settings, &[], now, &|| false).expect("plan");
    assert!(plan.conflicts_with(std::slice::from_ref(&newest)));
    assert!(plan.conflicts_with(&[home.root.join("Desktop")]));
    assert!(!plan.conflicts_with(&[home.root.join("Documents")]));
    let candidates = plan.candidates();
    assert_eq!(candidates.len(), 4, "{candidates:?}");
    assert!(candidates.iter().all(|c| !c.suggested
        && c.restorable
        && c.disposal == Disposal::Trash
        && c.path.as_deref() != newest.to_str()));
    assert_eq!(
        candidates.iter().filter(|c| c.rule == "duplicate").count(),
        2
    );
    assert_eq!(
        candidates.iter().filter(|c| c.rule == "installer").count(),
        1
    );
    assert_eq!(
        candidates
            .iter()
            .filter(|c| c.rule == "old-download")
            .count(),
        1
    );
    let report = base::build_report(&env, &settings, now, &|| false).expect("report");
    assert_eq!(report, base::ScheduledReport::from_plan(&plan));
    assert_eq!((report.items, report.bytes), (4, 256_008));
    let selection = candidates
        .iter()
        .filter(|c| c.duplicate.is_some())
        .map(|c| c.id.clone())
        .collect::<Vec<_>>();
    let token = plan.issue_token(&selection).expect("selection");
    fs::write(&newest, vec![77u8; 128_000]).expect("replace keeper");
    let local = places(&home);
    let text = home.text();
    let mut opts = options(&text, &local, false, &closed);
    opts.now = now;
    let receipt = execute(&mut plan, &token, &selection, &opts).expect("recheck");
    assert!(
        receipt.entries.iter().all(|e| e.result != "moved"),
        "{receipt:?}"
    );
    assert!(first.is_file());
}

#[test]
fn expanded_review_respects_protections_and_has_no_top_hundred_limit() {
    let home = Home::new();
    let env = home.env();
    let settings = base::places(host_os(), &env).expect("places");
    let large = |name: &str, size: u64| {
        let path = home.write(name, b"x");
        fs::File::options()
            .write(true)
            .open(&path)
            .expect("open")
            .set_len(size)
            .expect("size");
        path
    };
    for index in 0..101 {
        large(&format!("Desktop/{index}.bin"), base::LARGE_BYTES + index);
    }
    large("Documents/media.bin", base::LARGE_BYTES + 101);
    let flagged = large("Movies/blocked.mov", base::LARGE_BYTES + 102);
    let excluded = large("Documents/kept.bin", base::LARGE_BYTES + 103);
    large(
        "Pictures/Family.photoslibrary/asset.raw",
        base::LARGE_BYTES + 104,
    );
    large("Downloads/Test.app/resources.bin", base::LARGE_BYTES + 105);
    large("Desktop/.hidden", base::LARGE_BYTES + 106);
    let linked = large("Music/song.bin", base::LARGE_BYTES + 107);
    fs::hard_link(&linked, home.root.join("Desktop/link.bin")).expect("link");
    home.write("Documents/project/.git/config", b"repo");
    large("Documents/project/docker.bin", base::LARGE_BYTES + 108);
    #[cfg(unix)]
    std::os::unix::fs::symlink(&excluded, home.root.join("Desktop/symlink.bin")).expect("symlink");
    fs::create_dir_all(settings.exclusions_file.parent().expect("folder")).expect("folder");
    fs::write(&settings.exclusions_file, excluded.to_str().expect("text")).expect("exclusions");
    let plan = base::inventory_plan(&env, &settings, &[&flagged], SystemTime::now(), &|| false)
        .expect("inventory");
    assert_eq!(plan.candidates().len(), 102);
    assert_eq!(
        base::ScheduledReport::from_plan(&plan).bytes,
        102 * base::LARGE_BYTES + 101 * 102 / 2
    );
    assert!(
        plan.candidates()
            .iter()
            .all(|c| c.rule == "large-file" && !c.suggested)
    );
    let report = base::analyse_and_report(&env, &settings, SystemTime::now()).expect("summary");
    let review = base::cleaning_plan(&env, &settings, &AtomicBool::new(false)).expect("review");
    assert_eq!(report.items, 103);
    assert_eq!(
        report.bytes,
        base::ScheduledReport::from_plan(&review).bytes
    );
    assert!(base::analyse_until(&env, &settings, SystemTime::now(), &|| true).is_err());
    assert_eq!(
        base::load_scheduled_report(&settings)
            .expect("read")
            .expect("saved")
            .bytes,
        report.bytes
    );
    fs::write(&settings.exclusions_file, "../bad").expect("bad exclusions");
    assert!(base::cleaning_plan(&env, &settings, &AtomicBool::new(false)).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn build_caches_keep_active_objects_and_check_owners() {
    let home = Home::new();
    let env = home.env();
    let settings = base::places(host_os(), &env).expect("places");
    let shard = "Library/Caches/Mozilla.sccache/a/b";
    let project = "Library/Developer/Xcode/DerivedData/Example";
    let old = home.write(&format!("{shard}/old"), b"cache");
    let built = home.write(
        &format!("{project}/Build/Products/Release/object"),
        b"builds",
    );
    let excluded = home.write(&format!("{shard}/excluded"), b"keep");
    let flagged = home.write(&format!("{shard}/flagged"), b"keep");
    fs::create_dir_all(settings.exclusions_file.parent().expect("folder")).expect("settings");
    // The separate device support rule remains opt-in and is excluded here.
    let support = home.root.join("Library/Developer/Xcode/iOS DeviceSupport");
    fs::write(
        &settings.exclusions_file,
        format!("{}\n{}", excluded.display(), support.display()),
    )
    .expect("exclude");
    for relative in [
        format!("{shard}/active"),
        format!("{project}/Build/Products/Debug/active"),
    ] {
        fs::write(home.write(&relative, b"new"), b"recent").expect("refresh");
    }
    home.write(
        &format!("{project}/SourcePackages/checkouts/code.swift"),
        b"source",
    );
    home.write(
        &format!("{project}/Build/Intermediates.noindex/.git/HEAD"),
        b"git",
    );
    home.write(
        "Library/Developer/Xcode/Archives/sample.xcarchive/file",
        b"archive",
    );
    home.write(
        "Library/Developer/Xcode/iOS DeviceSupport/image",
        b"support",
    );
    std::os::unix::fs::symlink(&built, old.with_file_name("link")).expect("link");
    let mut plan = base::inventory_plan(&env, &settings, &[&flagged], SystemTime::now(), &|| false)
        .expect("plan");
    let report = base::ScheduledReport::from_plan(&plan);
    assert_eq!(
        (report.items, report.bytes),
        (2, 11),
        "{:?}",
        plan.candidates()
            .iter()
            .map(|item| (&item.rule, &item.path, item.bytes))
            .collect::<Vec<_>>()
    );
    let mut selection = Vec::new();
    for item in plan.candidates() {
        assert!(!item.suggested);
        assert!(
            item.requires_closed
                .iter()
                .any(|name| name == "sccache" || name == "Xcode")
        );
        selection.push(item.id.clone());
    }
    let token = plan.issue_token(&selection).expect("token");
    let kept = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home.text(), &places(&home), false, &|_| AppState::Running),
    )
    .expect("guard");
    assert_eq!(kept.entries.len(), 2);
    assert!(old.exists() && built.exists());
}

#[test]
fn previous_review_survives_restart_cancellation_and_legacy_reports() {
    let home = Home::new();
    let env = home.env();
    let settings = base::places(host_os(), &env).expect("places");
    let path = home.write("Downloads/example.dmg", b"example");
    let summary = base::analyse_and_report(&env, &settings, SystemTime::now()).expect("analysis");
    assert_eq!(summary.items, 1);
    fs::write(&path, b"changed").expect("change");
    assert!(base::analyse_until(&env, &settings, SystemTime::now(), &|| true).is_err());
    let saved = base::load_review(&settings).expect("read").expect("saved");
    assert_eq!(saved.report.bytes, 7);
    assert_eq!(saved.groups.len(), 1);
    assert_eq!(
        saved.groups[0].files,
        [(path.to_string_lossy().into_owned(), 7)]
    );
    let file = settings.data_dir.join("scheduled-report.json");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&file).expect("metadata").permissions().mode() & 0o077,
            0
        );
    }
    fs::write(&file, br#"{"at":1,"items":1297,"bytes":32900000000}"#).expect("legacy");
    let legacy = base::load_review(&settings)
        .expect("legacy")
        .expect("found");
    assert!(legacy.groups.is_empty());
    assert_eq!(
        (legacy.report.items, legacy.report.bytes),
        (1297, 32_900_000_000)
    );
    fs::write(&file,br#"{"at":1,"items":1,"bytes":2,"groups":[{"rule":"installer","bytes":2,"files":[["fake",3]]}]}"#).expect("mismatch");
    assert!(base::load_review(&settings).is_err());
}

#[cfg(target_os = "macos")]
#[test]
fn browser_profile_caches_are_opt_in_and_do_not_include_site_data() {
    let home = Home::new();
    let env = home.env();
    let settings = base::places(host_os(), &env).expect("places");
    for root in [
        "Google/Chrome/Default",
        "BraveSoftware/Brave-Browser/Profile 2",
        "Microsoft Edge/Default",
        "Chromium/Guest Profile",
    ] {
        for relative in [
            "Cache/Cache_Data/entry",
            "Cookies",
            "Service Worker/CacheStorage/database",
            "Bookmarks",
        ] {
            home.write(&format!("Library/Caches/{root}/{relative}"), b"entry");
        }
    }
    home.write("Library/Caches/Google/Chrome/Work/Cache/other", b"unknown");
    let plan =
        base::inventory_plan(&env, &settings, &[], SystemTime::now(), &|| false).expect("scan");
    let report = base::ScheduledReport::from_plan(&plan);
    assert_eq!((report.items, report.bytes), (4, 20));
    assert!(plan.candidates().iter().all(|item| {
        !item.suggested
            && !item.requires_closed.is_empty()
            && item
                .path
                .as_deref()
                .is_some_and(|path| path.ends_with("/Cache"))
    }));
}
