use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Fixture {
    home: PathBuf,
    session: Session,
}

fn closed() -> Result<RunningApps, String> {
    RunningApps::from_names(["Other".into()])
}

fn open() -> Result<RunningApps, String> {
    RunningApps::from_names(["Sketchpad".into()])
}

fn stable_file(path: PathBuf) {
    fs::File::options()
        .write(true)
        .open(path)
        .expect("fixture")
        .set_modified(SystemTime::now() - Duration::from_secs(86_400))
        .expect("age");
}

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "app-review-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).expect("temporary home");
        let home = fs::canonicalize(root).expect("absolute home");
        let env = EnvMap::from_pairs(&[("HOME", home.to_str().expect("path"))]);
        let places = crate::places(host_os(), &env).expect("places");
        let settings = Settings {
            system_trash: false,
            ..Settings::default()
        };
        let mut session = Session::new(&env, &places, &settings).expect("session");
        session.folders = vec![home.join("Applications")];
        session.indexed = |_| Ok(false);
        session.running = closed;
        let fixture = Self { home, session };
        fixture.bundle("Sketchpad", "org.example.sketch");
        fixture
    }

    fn bundle(&self, name: &str, id: &str) {
        let path = self.home.join(format!("Applications/{name}.app/Contents"));
        fs::create_dir_all(path.join("MacOS")).expect("bundle");
        fs::write(
            path.join("Info.plist"),
            format!(
                r#"<plist version="1.0"><dict>
            <key>CFBundleIdentifier</key><string>{id}</string>
            <key>CFBundleExecutable</key><string>{name}</string>
            <key>CFBundleShortVersionString</key><string>1.0</string>
            </dict></plist>"#
            ),
        )
        .expect("info");
        fs::write(path.join("MacOS").join(name), b"sample").expect("data");
        stable_file(path.join("Info.plist"));
        stable_file(path.join("MacOS").join(name));
    }

    fn files(&self) -> (PathBuf, PathBuf) {
        let root = self.home.join("Library/Caches");
        let exact = root.join("org.example.sketch");
        let uncertain = root.join("Sketchpad");
        for folder in [&exact, &uncertain] {
            fs::create_dir_all(folder).expect("cache");
            fs::write(folder.join("data"), b"fixture").expect("data");
            stable_file(folder.join("data"));
        }
        (exact, uncertain)
    }

    fn app(&self) -> App {
        self.session
            .inventory()
            .apps
            .into_iter()
            .find(|app| app.info.name == "Sketchpad")
            .expect("app")
    }

    fn remove(&self) -> Outcome {
        let preview = self.session.preview(self.app()).expect("preview");
        assert_eq!(preview.entries().len(), 1);
        assert!(self.home.join("Applications/Sketchpad.app").exists());
        let outcome = preview.confirm().expect("remove");
        assert!(outcome.removed());
        outcome
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.home).expect("cleanup");
    }
}

#[test]
fn separate_previews_only_move_chosen_items_and_restore() {
    let f = Fixture::new();
    let (exact, uncertain) = f.files();
    let app = f.app();
    assert_eq!(app.info.version.as_deref(), Some("1.0"));
    assert!(app.allocated(&AtomicBool::new(false)).is_some());
    let removed = f.remove();
    assert!(!app.info.path.exists());
    assert!(uncertain.exists() && exact.exists());
    let review = removed.remnants().expect("leftovers");
    assert_eq!(review.items().len(), 2);
    assert!(review.items().iter().all(|i| !i.suggested));
    let id = review
        .items()
        .iter()
        .find(|i| i.rule == "app.leftover")
        .expect("exact")
        .id
        .clone();
    let preview = review.preview(vec![id]).expect("files");
    assert!(exact.exists());
    let outcome = preview.confirm().expect("move");
    assert_eq!(outcome.entries()[0].result, "moved");
    assert!(uncertain.exists() && !exact.exists());
    assert!(!outcome.removed());
    for row in [outcome.entries(), removed.entries()].concat() {
        crate::restore(&f.session.places.journal, &row.id, &f.session.home).expect("restore");
    }
    assert!(app.info.path.exists() && exact.exists() && uncertain.exists());
}

#[test]
fn newly_updated_bundle_stays_put() {
    let f = Fixture::new();
    let app = f.app();
    fs::write(app.info.path.join("update"), b"new").expect("fresh file");
    assert!(matches!(
        f.session.preview(app.clone()),
        Err(Error::Protected)
    ));
    assert!(app.info.path.exists());
}

#[test]
fn protects_apple_self_and_unknown_processes() {
    let mut f = Fixture::new();
    f.bundle("System", "com.apple.example");
    f.bundle("Self", PRODUCT.identifier);
    f.session.running = || Err("unavailable".into());
    for app in f.session.inventory().apps {
        let expected = if app.info.name == "Sketchpad" {
            Error::Unknown
        } else {
            Error::Protected
        };
        assert_eq!(app.blocked(), Some(expected));
        assert!(f.session.preview(app).is_err());
    }
}

#[test]
fn opening_the_app_after_preview_blocks_confirmation() {
    let f = Fixture::new();
    let app = f.app();
    let mut preview = f.session.preview(app.clone()).expect("preview");
    preview.session.running = open;
    assert!(matches!(preview.confirm(), Err(Error::Running)));
    assert!(app.info.path.exists());
}

#[test]
fn replacing_a_bundle_or_changing_its_contents_keeps_it() {
    let f = Fixture::new();
    let app = f.app();
    fs::rename(&app.info.path, f.home.join("old")).expect("rename fixture");
    f.bundle("Sketchpad", "org.example.sketch");
    assert!(matches!(f.session.preview(app), Err(Error::Changed)));
    let app = f.app();
    let preview = f.session.preview(app.clone()).expect("preview");
    fs::write(app.info.path.join("added"), b"new").expect("edit");
    let outcome = preview.confirm().expect("kept");
    assert!(!outcome.removed());
    assert!(outcome.remnants().is_err());
    assert!(app.info.path.exists());
}

#[test]
fn spotlight_failure_installed_vendor_and_reinstallation_keep_data() {
    let f = Fixture::new();
    let (exact, uncertain) = f.files();
    let mut removed = f.remove();
    removed.session.indexed = |_| Err(io::Error::other("no index"));
    assert!(matches!(removed.remnants(), Err(Error::Inventory)));
    removed.session.indexed = |_| Ok(true);
    assert!(matches!(removed.remnants(), Err(Error::Present)));
    removed.session.indexed = |_| Ok(false);
    let review = removed.remnants().expect("review");
    let ids = review.items().iter().map(|i| i.id.clone()).collect();
    let preview = review.preview(ids).expect("preview");
    f.bundle("Companion", "org.example.related");
    assert!(matches!(removed.remnants(), Err(Error::Present)));
    assert!(matches!(preview.confirm(), Err(Error::Present)));
    assert!(exact.exists() && uncertain.exists());
}

#[test]
fn rejects_empty_or_unlisted_selection_and_incomplete_inventory() {
    let f = Fixture::new();
    f.files();
    let removed = f.remove();
    assert!(removed.remnants().expect("items").preview(vec![]).is_err());
    assert!(
        removed
            .remnants()
            .expect("items")
            .preview(vec!["unknown".into()])
            .is_err()
    );
    fs::create_dir(f.home.join("Applications/Unreadable.app")).expect("bundle");
    assert!(matches!(removed.remnants(), Err(Error::Inventory)));
}

#[test]
fn name_and_identifier_collisions_never_offer_an_installed_apps_data() {
    let f = Fixture::new();
    let other_id = "net.another.editor";
    f.bundle("Other", other_id);
    f.bundle(other_id, "org.removed.editor");
    let other_cache = f.home.join("Library/Caches").join(other_id);
    fs::create_dir_all(&other_cache).expect("cache");
    fs::write(other_cache.join("file"), b"keep").expect("data");
    stable_file(other_cache.join("file"));
    let app = f
        .session
        .inventory()
        .apps
        .into_iter()
        .find(|app| app.info.name == other_id)
        .expect("app");
    let removed = f
        .session
        .preview(app)
        .expect("preview")
        .confirm()
        .expect("remove");
    assert!(removed.remnants().expect("review").items().is_empty());
    assert!(other_cache.exists());
    let removed = f.remove();
    f.bundle("org.example.sketch", "net.other.tool");
    assert!(matches!(removed.remnants(), Err(Error::Present)));
}

#[test]
fn reinstall_at_original_path_and_missing_candidates_invalidate_preview() {
    let f = Fixture::new();
    let (exact, uncertain) = f.files();
    let removed = f.remove();
    let prepare = || {
        let review = removed.remnants().expect("review");
        let ids = review.items().iter().map(|item| item.id.clone()).collect();
        review.preview(ids).expect("preview")
    };
    let preview = prepare();
    fs::rename(&uncertain, f.home.join("elsewhere")).expect("moved");
    assert!(matches!(preview.confirm(), Err(Error::Changed)));
    assert!(exact.exists());
    let preview = prepare();
    f.bundle("Sketchpad", "com.reinstalled.app");
    assert!(matches!(preview.confirm(), Err(Error::Present)));
    assert!(exact.exists());
}

#[test]
fn exclusion_added_after_preview_is_applied_to_the_original_plan() {
    let f = Fixture::new();
    let (exact, _) = f.files();
    let review = f.remove().remnants().expect("files");
    let ids = review
        .items()
        .iter()
        .filter(|item| item.rule == "app.leftover")
        .map(|item| item.id.clone())
        .collect();
    let preview = review.preview(ids).expect("preview");
    let exclusions = &f.session.places.exclusions_file;
    fs::create_dir_all(exclusions.parent().expect("parent")).expect("directory");
    fs::write(exclusions, exact.to_str().expect("path")).expect("exclude");
    let outcome = preview.confirm().expect("report");
    assert_eq!(outcome.entries()[0].result, "kept");
    assert!(exact.exists());
}

#[test]
fn inventory_includes_the_main_executable_but_not_its_resources() {
    let fixture = Fixture::new();
    let inventory = fixture.session.inventory();
    let program = fixture
        .home
        .join("Applications/Sketchpad.app/Contents/MacOS/Sketchpad");
    assert_eq!(inventory.executables(), vec![program.clone()]);
    assert!(inside_bundle(&program));
    assert!(!inside_bundle(
        &fixture.home.join("Downloads/Sketchpad.zip")
    ));
}
