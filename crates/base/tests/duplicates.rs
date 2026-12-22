//! Duplicate files, in a simulated home inside the cargo test directory only.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

use base::{
    AppState, DuplicateOptions, EnvMap, ExecuteOptions, TokenError, duplicate_plan, execute,
    find_duplicates, host_os, user_environment,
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
            "arkwren-dup-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("home");
        let root = fs::canonicalize(&root).expect("canonical");
        let text = root.to_str().expect("utf-8").to_string();
        let root = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(&text));
        Self { root }
    }

    fn write(&self, relative: &str, content: &[u8]) -> PathBuf {
        let path = relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part));
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        fs::write(&path, content).expect("write");
        path
    }

    fn text(&self) -> String {
        self.root.to_str().expect("utf-8").to_string()
    }

    fn env(&self) -> EnvMap {
        let mut raw = EnvMap::new();
        raw.set("HOME", self.text());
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

fn pattern(bytes: usize, seed: u8) -> Vec<u8> {
    (0..bytes).map(|index| (index % 251) as u8 ^ seed).collect()
}

fn search(roots: &[PathBuf]) -> base::DuplicateReport {
    find_duplicates(
        roots,
        &DuplicateOptions::default(),
        &AtomicBool::new(false),
        |_| {},
    )
    .expect("search")
}

fn names(group: &base::DuplicateGroup, root: &Path) -> Vec<String> {
    group
        .files
        .iter()
        .map(|file| {
            file.path
                .strip_prefix(root)
                .expect("inside")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect()
}

#[test]
fn only_identical_content_is_grouped() {
    let home = Home::new();
    let big = pattern(300_000, 1);
    home.write("Documents/a.bin", &big);
    home.write("Documents/sub/b.bin", &big);
    // Same size, same first 64 KiB, different end: not a duplicate.
    let mut almost = big.clone();
    almost[299_999] ^= 0xff;
    home.write("Documents/c.bin", &almost);
    // Small files, hashed whole at once.
    home.write("Documents/x.txt", b"same small text");
    home.write("Documents/y.txt", b"same small text");
    home.write("Documents/z.txt", b"other small txt");
    home.write("Documents/empty1", b"");
    home.write("Documents/empty2", b"");
    let root = home.root.join("Documents");
    let report = search(std::slice::from_ref(&root));
    assert_eq!(report.groups.len(), 2, "{report:#?}");
    assert_eq!(names(&report.groups[0], &root), ["a.bin", "sub/b.bin"]);
    assert_eq!(report.groups[0].reclaimable(), 300_000);
    assert_eq!(names(&report.groups[1], &root), ["x.txt", "y.txt"]);
    assert_eq!(
        report.groups[0].hash,
        blake3::hash(&big).to_hex().to_string()
    );
    assert_eq!(report.files_seen, 6);
}

#[test]
fn a_hard_link_is_another_name_not_a_copy() {
    let home = Home::new();
    let content = pattern(100_000, 2);
    let first = home.write("Documents/first.bin", &content);
    fs::hard_link(&first, home.root.join("Documents/link.bin")).expect("link");
    let root = home.root.join("Documents");
    let report = search(std::slice::from_ref(&root));
    assert!(report.groups.is_empty(), "{report:#?}");
    home.write("Documents/copy.bin", &content);
    let report = search(std::slice::from_ref(&root));
    assert_eq!(report.groups.len(), 1);
    let group = &report.groups[0];
    assert_eq!(group.files.len(), 2);
    let with_link = group
        .files
        .iter()
        .find(|file| !file.links.is_empty())
        .expect("links");
    assert_eq!(with_link.links.len(), 1);
}

#[test]
fn two_roots_and_an_overlap_count_each_file_once() {
    let home = Home::new();
    let content = pattern(5_000, 3);
    home.write("Documents/one.bin", &content);
    home.write("Downloads/two.bin", &content);
    let report = search(&[
        home.root.join("Documents"),
        home.root.join("Downloads"),
        home.root.join("Documents"),
    ]);
    assert_eq!(report.groups.len(), 1);
    assert_eq!(report.groups[0].files.len(), 2);
}

#[test]
fn a_cancelled_search_says_so() {
    let home = Home::new();
    home.write("Documents/a", b"x");
    let cancelled = AtomicBool::new(true);
    let result = find_duplicates(
        &[home.root.join("Documents")],
        &DuplicateOptions::default(),
        &cancelled,
        |_| {},
    );
    assert!(matches!(result, Err(base::DiskError::Cancelled)));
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
    simulate: bool,
    app_state: &'a dyn Fn(&str) -> AppState,
) -> ExecuteOptions<'a> {
    ExecuteOptions {
        simulate,
        now: SystemTime::now(),
        home,
        exclusions: &[],
        trash_dir: &places.trash,
        system_trash: false,
        vault_dir: &places.vault,
        journal_path: &places.journal,
        permanent_confirmed: false,
        retention: Duration::from_secs(30 * 86_400),
        app_state,
        quarantine: None,
    }
}

#[test]
fn the_whole_group_can_never_be_selected() {
    let home = Home::new();
    let content = pattern(70_000, 4);
    home.write("Documents/a.bin", &content);
    home.write("Documents/b.bin", &content);
    let report = search(&[home.root.join("Documents")]);
    let places = places(&home);
    let plan =
        duplicate_plan(&report, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let ids: Vec<String> = plan
        .candidates()
        .iter()
        .map(|candidate| candidate.id.clone())
        .collect();
    assert_eq!(ids.len(), 2);
    assert_eq!(plan.issue_token(&ids), Err(TokenError::LastCopy));
    assert!(plan.issue_token(&ids[..1]).is_ok());
}

#[test]
fn one_copy_goes_to_the_trash_and_the_other_stays() {
    let home = Home::new();
    let content = pattern(200_000, 5);
    let kept = home.write("Documents/keep.bin", &content);
    let gone = home.write("Documents/old/remove.bin", &content);
    let report = search(&[home.root.join("Documents")]);
    let places = places(&home);
    let mut plan =
        duplicate_plan(&report, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == gone.to_str())
        .expect("candidate")
        .id
        .clone();
    let selection = [id];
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
    assert_eq!(fs::read(&kept).expect("kept"), content);
}

#[test]
fn a_copy_changed_after_the_search_stops_the_removal() {
    let home = Home::new();
    let content = pattern(200_000, 6);
    let kept = home.write("Documents/keep.bin", &content);
    let other = home.write("Documents/other.bin", &content);
    let report = search(&[home.root.join("Documents")]);
    let places = places(&home);
    let mut plan =
        duplicate_plan(&report, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let id = plan
        .candidates()
        .iter()
        .find(|candidate| candidate.path.as_deref() == other.to_str())
        .expect("candidate")
        .id
        .clone();
    // The copy meant to stay now holds something else, same size.
    let mut changed = content.clone();
    changed[10] ^= 0xff;
    fs::write(&kept, &changed).expect("change");
    let selection = [id];
    let token = plan.issue_token(&selection).expect("token");
    let home_text = home.text();
    let report = execute(
        &mut plan,
        &token,
        &selection,
        &options(&home_text, &places, false, &closed),
    )
    .expect("execute");
    assert_eq!(report.entries[0].result, "kept");
    assert_eq!(report.entries[0].reason.as_deref(), Some("no-copy-left"));
    assert!(other.exists());
}

#[test]
fn a_copy_inside_git_is_never_proposed() {
    let home = Home::new();
    let content = pattern(1_000, 7);
    home.write("Projects/app/.git/objects/blob", &content);
    let outside = home.write("Projects/app/notes.bin", &content);
    let report = search(&[home.root.join("Projects")]);
    assert_eq!(report.groups.len(), 1);
    let places = places(&home);
    let plan =
        duplicate_plan(&report, &home.env(), &places.exclusions, SystemTime::now()).expect("plan");
    let paths: Vec<_> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| candidate.path.clone())
        .collect();
    assert_eq!(paths, [outside.to_str().expect("utf-8").to_string()]);
}

#[test]
fn desktop_search_preserves_a_copy_and_binds_the_trash_preview() {
    use base::files::{self, Search};
    let home = Home::new();
    let a = home.write("Downloads/a.txt", b"sample");
    let b = home.write("Downloads/b.txt", b"sample");
    let env = home.env();
    let places = base::places(host_os(), &env).expect("places");
    let mut settings = base::load_settings(&places.settings_file).expect("settings");
    settings.system_trash = false;
    base::save_settings(&places.settings_file, &settings).expect("private trash");
    let search = |mode| {
        files::search(
            &home.root.join("Downloads"),
            mode,
            &env,
            &places,
            &AtomicBool::new(false),
        )
        .expect("search")
    };
    let results = search(Search::Duplicates);
    assert_eq!(results.items().len(), 2);
    let all = results.items().iter().map(|c| c.id.clone()).collect();
    assert!(matches!(results.preview(all), Err(files::Error::LastCopy)));
    let results = search(Search::Duplicates);
    let (first, group) = results.rows().next().expect("first row");
    assert_eq!(first.path.as_deref(), a.to_str());
    assert_eq!(group, 1);
    let one = vec![first.id.clone()];
    let preview = results.preview(one).expect("preview");
    assert_eq!(preview.entries().len(), 1);
    assert!(a.exists() && b.exists());
    let report = preview.confirm().expect("confirm");
    assert_eq!(report.entries[0].result, "moved");
    assert!(!a.exists() && b.exists());
    let mut events = base::activity::timeline(&places).expect("history");
    let restore = events.remove(0).restore.expect("restore action");
    home.write("Downloads/a.txt", b"new");
    assert!(matches!(
        restore.clone().confirm(&home.text()),
        Err(base::RestoreError::WouldOverwrite)
    ));
    assert_eq!(fs::read(&a).expect("new file"), b"new");
    fs::remove_file(&a).expect("remove fixture");
    restore.confirm(&home.text()).expect("restore");
    assert_eq!(fs::read(&a).expect("restored"), b"sample");
    let events = base::activity::timeline(&places).expect("updated history");
    assert_eq!(events[0].record.entry.result, "restored");
    assert!(events.iter().all(|e| e.restore.is_none()));
    let results = search(Search::Largest);
    assert!(results.items().iter().all(|c| !c.directory && !c.suggested));
    assert_eq!(results.items().len(), 2);
    let one = vec![results.items()[0].id.clone()];
    let preview = results.preview(one).expect("large preview");
    settings.system_trash = true;
    base::save_settings(&places.settings_file, &settings).expect("change setting");
    assert!(matches!(preview.confirm(), Err(files::Error::Changed)));
    assert!(a.exists() && b.exists());
}

#[test]
fn shared_headers_do_not_require_full_reads_but_matching_ends_do() {
    let home = Home::new();
    let mut bytes = pattern(300_000, 1);
    home.write("data/one", &bytes);
    bytes[299_999] ^= 1;
    home.write("data/two", &bytes);
    let root = home.root.join("data");
    let report = search(std::slice::from_ref(&root));
    assert!(report.groups.is_empty());
    assert_eq!(report.bytes_read, 2 * 65_536);
    bytes[299_999] ^= 1;
    bytes[150_000] ^= 1;
    home.write("data/two", &bytes);
    let report = search(&[root]);
    assert!(report.groups.is_empty());
    assert_eq!(report.bytes_read, 2 * (65_536 + 300_000));
}

#[test]
fn document_and_app_packages_are_not_opened_as_duplicate_candidates() {
    let home = Home::new();
    for path in [
        "Library.PhotosLibrary",
        "VM.pvm",
        "Edit.xcodeproj",
        "Player.app",
        "OS.utm",
    ] {
        home.write(&format!("data/{path}/inside/item"), b"identical");
    }
    home.write("data/plain", b"identical");
    let report = search(&[home.root.join("data")]);
    assert_eq!(report.files_seen, 1);
    assert_eq!(report.bytes_read, 0);
    assert!(
        find_duplicates(
            &[home.root.join("data/VM.pvm/inside")],
            &DuplicateOptions::default(),
            &AtomicBool::new(false),
            |_| {}
        )
        .is_err()
    );
}

#[test]
fn filtered_groups_are_complete_ranked_by_redundant_bytes_and_keep_one_copy() {
    use base::files::{self, Search};
    let home = Home::new();
    for name in ["first.mov", "second.dat", "third.dat"] {
        home.write(&format!("Downloads/{name}"), b"123456");
    }
    for name in ["fourth.mov", "fifth.dat"] {
        home.write(&format!("Downloads/{name}"), b"123456789");
    }
    home.write("Downloads/a.txt", b"ignored");
    home.write("Downloads/b.txt", b"ignored");
    let env = home.env();
    let places = base::places(host_os(), &env).expect("places");
    let results = files::search_filtered(
        &home.root.join("Downloads"),
        Search::Duplicates,
        &env,
        &places,
        &AtomicBool::new(false),
        &base::FileFilter::parse("ext:mov", SystemTime::now()).expect("query"),
    )
    .expect("search");
    let rows: Vec<_> = results.rows().collect();
    assert_eq!(rows.len(), 5);
    assert_eq!(rows[0].0.bytes, 6);
    let mut selection = std::collections::BTreeSet::new();
    results.keep_copy(&rows[0].0.id, &mut selection);
    assert_eq!(selection.len(), 2);
    assert!(!selection.contains(&rows[0].0.id));
    results.keep_copy(&rows[2].0.id, &mut selection);
    assert!(selection.contains(&rows[0].0.id));
    assert!(!selection.contains(&rows[2].0.id));
    assert!(
        results
            .validate(&selection.into_iter().collect::<Vec<_>>())
            .is_ok()
    );
}
