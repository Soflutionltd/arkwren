//! Installed apps, their removal and their leftovers, in a simulated home
//! inside the cargo test directory only. Spotlight is replaced by a stand-in.
#![cfg(target_os = "macos")]

use std::fs;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use base::{
    AppState, EnvMap, ExecuteOptions, Presence, app_removal, apps_in, chosen_plan, execute,
    host_os, leftovers, orphans, reset_files, user_environment,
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
            "arkwren-apps-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("home");
        Self {
            root: fs::canonicalize(&root).expect("canonical"),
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

    fn env(&self) -> EnvMap {
        let mut raw = EnvMap::new();
        raw.set("HOME", self.root.to_str().expect("utf-8"));
        user_environment(host_os(), &raw)
    }

    fn app(&self, name: &str, id: &str) -> PathBuf {
        let info = format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleExecutable</key><string>{name}</string>
<key>CFBundleShortVersionString</key><string>2.1</string>
</dict></plist>"#
        );
        self.write(
            &format!("Applications/{name}.app/Contents/Info.plist"),
            info.as_bytes(),
        );
        self.write(
            &format!("Applications/{name}.app/Contents/MacOS/{name}"),
            b"binary",
        );
        self.root.join(format!("Applications/{name}.app"))
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn options<'a>(
    home: &'a str,
    data: &'a std::path::Path,
    app_state: &'a dyn Fn(&str) -> AppState,
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        simulate: false,
        now: SystemTime::now(),
        home,
        exclusions: &[],
        trash_dir: data.join("trash").leak_path(),
        system_trash: false,
        vault_dir: data.join("vault").leak_path(),
        journal_path: data.join("journal.jsonl").leak_path(),
        permanent_confirmed: false,
        retention: Duration::from_secs(30 * 86_400),
        app_state,
        quarantine: None,
    }
}

trait Leak {
    fn leak_path(self) -> &'static std::path::Path;
}

impl Leak for PathBuf {
    fn leak_path(self) -> &'static std::path::Path {
        Box::leak(self.into_boxed_path())
    }
}

fn not_indexed(_: &str) -> io::Result<bool> {
    Ok(false)
}

#[test]
fn an_app_is_read_removed_when_closed_and_kept_when_open() {
    let home = Home::new();
    let bundle = home.app("Editor", "com.example.editor");
    let apps = apps_in(&home.root.join("Applications"));
    assert_eq!(apps.len(), 1);
    let app = &apps[0];
    assert_eq!(app.bundle_id.as_deref(), Some("com.example.editor"));
    assert_eq!(app.executable.as_deref(), Some("Editor"));
    assert_eq!(app.version.as_deref(), Some("2.1"));
    assert!(!app.apple);

    let found = vec![app_removal(app, &home.env()).expect("removable")];
    let data = home.root.join(".arkwren-test");
    let text = home.root.to_str().expect("utf-8").to_string();
    for (state, result) in [(AppState::Running, "kept"), (AppState::Closed, "moved")] {
        let mut plan =
            chosen_plan(&found, &home.env(), &data.join("x.txt"), SystemTime::now()).expect("plan");
        assert_eq!(plan.candidates().len(), 1);
        assert_eq!(plan.candidates()[0].requires_closed, ["Editor"]);
        let selection = [plan.candidates()[0].id.clone()];
        let token = plan.issue_token(&selection).expect("token");
        let app_state = move |_: &str| state;
        let report = execute(
            &mut plan,
            &token,
            &selection,
            &options(&text, &data, &app_state),
        )
        .expect("execute");
        assert_eq!(report.entries[0].result, result, "{report:#?}");
    }
    assert!(!bundle.exists());
}

#[test]
fn only_a_bundle_directly_in_applications_is_removable() {
    let home = Home::new();
    home.app("Editor", "com.example.editor");
    let mut app = apps_in(&home.root.join("Applications")).remove(0);
    app.folder = home.root.join("Documents");
    assert!(app_removal(&app, &home.env()).is_err());
    let mut apple = apps_in(&home.root.join("Applications")).remove(0);
    apple.bundle_id = Some("com.apple.Notes".to_string());
    apple.apple = true;
    assert!(app_removal(&apple, &home.env()).is_err());
    // A path in Applications that is not a bundle is never granted.
    let notes = home.write("Applications/notes.txt", b"mine");
    let found = vec![base::Found {
        rule: "app.remove".to_string(),
        path: notes,
        scope: home.root.join("Applications"),
        disposal: base::Disposal::Trash,
        grant: base::Grant::App,
        requires_closed: vec!["Editor".to_string()],
        suggested: false,
    }];
    let plan =
        chosen_plan(&found, &home.env(), &home.root.join("x"), SystemTime::now()).expect("plan");
    assert!(plan.candidates().is_empty());
}

#[test]
fn leftovers_wait_for_proof_that_the_app_is_gone() {
    let home = Home::new();
    home.app("Editor", "com.example.editor");
    home.write("Library/Caches/com.example.editor/cache.db", b"c");
    home.write("Library/Preferences/com.example.editor.plist", b"p");
    home.write("Library/Application Support/Editor/state.json", b"s");
    let installed = apps_in(&home.root.join("Applications"));
    let still = leftovers(
        "com.example.editor",
        Some("Editor"),
        &home.env(),
        &installed,
        &not_indexed,
    );
    assert_eq!(still, Err(Presence::Present));

    let broken = |_: &str| -> io::Result<bool> { Err(io::Error::other("index off")) };
    let unknown = leftovers(
        "com.example.editor",
        Some("Editor"),
        &home.env(),
        &[],
        &broken,
    );
    assert_eq!(unknown, Err(Presence::Unknown));

    let found = leftovers(
        "com.example.editor",
        Some("Editor"),
        &home.env(),
        &[],
        &not_indexed,
    )
    .expect("gone");
    let summary: Vec<(String, bool, String)> = found
        .iter()
        .map(|item| {
            (
                item.path
                    .strip_prefix(&home.root)
                    .expect("inside")
                    .display()
                    .to_string(),
                item.suggested,
                item.rule.clone(),
            )
        })
        .collect();
    assert_eq!(
        summary,
        [
            (
                "Library/Caches/com.example.editor".to_string(),
                true,
                "app.leftover".to_string()
            ),
            (
                "Library/Preferences/com.example.editor.plist".to_string(),
                true,
                "app.leftover".to_string()
            ),
            (
                "Library/Application Support/Editor".to_string(),
                false,
                "app.uncertain".to_string()
            ),
        ]
    );
    let plan =
        chosen_plan(&found, &home.env(), &home.root.join("x"), SystemTime::now()).expect("plan");
    assert_eq!(plan.candidates().len(), 3);
    assert_eq!(plan.candidates().iter().filter(|c| c.suggested).count(), 2);
}

#[test]
fn orphans_skip_apple_and_installed_vendors() {
    let home = Home::new();
    home.app("Editor", "com.example.editor");
    home.write("Library/Caches/org.gone.tool/a", b"x");
    home.write("Library/Caches/com.apple.Safari/a", b"x");
    home.write("Library/Caches/com.example.editor-helper/a", b"x");
    home.write("Library/Caches/plainname/a", b"x");
    let installed = apps_in(&home.root.join("Applications"));
    let found = orphans(&home.env(), &installed, &not_indexed);
    let names: Vec<String> = found
        .iter()
        .map(|item| {
            item.path
                .file_name()
                .expect("name")
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    assert_eq!(names, ["org.gone.tool"]);
    assert!(found.iter().all(|item| !item.suggested));
}

#[test]
fn a_reset_lists_the_app_files_unselected_with_the_app_closed_first() {
    let home = Home::new();
    home.app("Editor", "com.example.editor");
    home.write("Library/Caches/com.example.editor/a", b"x");
    home.write("Library/Application Support/Editor/keep", b"x");
    let app = apps_in(&home.root.join("Applications")).remove(0);
    let found = reset_files(&app, &home.env()).expect("reset");
    assert_eq!(found.len(), 1);
    assert!(!found[0].suggested);
    assert_eq!(found[0].requires_closed, ["Editor"]);
}
