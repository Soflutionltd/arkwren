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
