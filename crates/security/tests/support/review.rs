use super::*;
use std::cell::RefCell;
use std::sync::atomic::AtomicUsize;

#[derive(Default)]
struct MemoryKey(RefCell<Option<Vec<u8>>>);

impl KeyStore for MemoryKey {
    fn load(&self) -> std::io::Result<Option<Vec<u8>>> {
        Ok(self.0.borrow().clone())
    }
    fn store(&self, key: &[u8]) -> std::io::Result<()> {
        self.0.replace(Some(key.to_vec()));
        Ok(())
    }
}

struct Fixture {
    root: PathBuf,
    session: Session,
    engine: Engine,
    manifest: crate::PackManifest,
}

const MARKER: &[u8] = b"review-sample";

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let temp =
            std::env::var_os("CARGO_TARGET_TMPDIR").map_or_else(std::env::temp_dir, PathBuf::from);
        let root = temp.join(format!(
            "security-review-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).expect("unique home");
        let absolute = fs::canonicalize(root).expect("home");
        let name = absolute.to_str().expect("path");
        let home = name.strip_prefix(r"\\?\").unwrap_or(name);
        let root = PathBuf::from(home);
        let mut env = EnvMap::from_pairs(&[("HOME", home)]);
        env.set("APPDATA", root.join("Roaming").to_string_lossy());
        env.set("LOCALAPPDATA", root.join("Local").to_string_lossy());
        let places = base::places(base::host_os(), &env).expect("places");
        let session = Session::new(&env, &places, &base::Settings::default()).expect("session");
        for folder in session.quick_paths() {
            fs::create_dir(folder).expect("folder");
        }
        let source = crate::SourceFile {
            origin: "review",
            file: "review.yar",
            text: r#"rule Sample { strings: $s = "review-sample" condition: $s }"#,
            licence: crate::LicenceOrigin::Repository("MIT".into()),
            denied: &[],
        };
        let key = [37; 32];
        let (bytes, _) =
            crate::build_pack(&[source], crate::ALLOWED_IN_MAIN_PACK, 2, &key).expect("pack");
        let (manifest, engine) =
            crate::open_pack(&bytes, &crate::public_key(&key), None).expect("open");
        Self {
            root,
            session,
            engine,
            manifest,
        }
    }

    fn scan(&self) -> Scan {
        self.session
            .inspect(
                &self.engine,
                &self.manifest,
                &self.session.quick_paths(),
                &AtomicBool::new(false),
                |_| {},
            )
            .expect("scan")
    }

    fn sample(&self) -> PathBuf {
        let path = self.root.join("Downloads/sample.txt");
        fs::write(&path, MARKER).expect("sample");
        path
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).expect("remove fixture");
    }
}

#[test]
fn only_the_previewed_file_is_sealed_then_restored_without_overwriting() {
    let fixture = Fixture::new();
    let session = &fixture.session;
    let key = MemoryKey::default();
    let path = fixture.sample();
    let other = fixture.root.join("Desktop/other");
    fs::write(&other, MARKER).expect("second");
    fs::write(fixture.root.join("Desktop/ordinary"), b"ordinary").expect("ordinary");
    let mut scan = fixture.scan();
    assert_eq!(scan.examined, 3);
    assert_eq!(scan.flagged.len(), 2);
    assert!(scan.withheld_from_cleanup().contains(&path));
    assert!(scan.withheld_from_cleanup().contains(&other));
    assert!(scan.skipped.is_empty());
    let row = scan.flagged.iter().find(|f| f.path == path).expect("found");
    assert_eq!(row.rules[0].rule, "Sample");
    let id = row.id.clone().expect("selectable");
    assert!(session.preview(&mut scan, vec![]).is_err());
    assert!(session.preview(&mut scan, vec!["other".into()]).is_err());
    let preview = session.preview(&mut scan, vec![id]).expect("preview");
    assert_eq!(preview.entries().len(), 1);
    assert_eq!(Path::new(&preview.entries()[0].path), path);
    assert!(path.exists() && key.0.borrow().is_none());
    assert!(session.quarantined().expect("none").is_empty());
    let report = session.quarantine(scan, preview, &key).expect("seal");
    assert_eq!(report.entries[0].result, "moved");
    assert!(!path.exists() && other.exists());
    let held = session.quarantined().expect("list");
    assert_eq!(held.len(), 1);
    assert_ne!(
        fs::read(held[0].destination.as_ref().expect("destination")).expect("file"),
        MARKER
    );
    let absent = MemoryKey::default();
    assert!(matches!(
        session.restore(&held[0], &absent),
        Err(Error::Key)
    ));
    assert!(absent.0.borrow().is_none());
    fs::write(&path, b"new").expect("new file");
    assert!(matches!(
        session.restore(&held[0], &key),
        Err(Error::Restore(RestoreError::WouldOverwrite))
    ));
    assert_eq!(fs::read(&path).expect("untouched"), b"new");
    fs::remove_file(&path).expect("clear test file");
    session.restore(&held[0], &key).expect("restore");
    assert_eq!(fs::read(&path).expect("original"), MARKER);
    assert!(session.quarantined().expect("empty").is_empty());
    assert!(session.restore(&held[0], &key).is_err());
}

#[test]
fn changed_bytes_with_identical_timestamp_and_length_stay_in_place() {
    let fixture = Fixture::new();
    let path = fixture.sample();
    let session = &fixture.session;
    let mut scan = fixture.scan();
    let id = scan.flagged[0].id.clone().expect("selectable");
    let preview = session.preview(&mut scan, vec![id]).expect("preview");
    let modified = fs::metadata(&path).expect("file").modified().expect("time");
    let changed = vec![b'x'; MARKER.len()];
    fs::write(&path, &changed).expect("replace");
    fs::File::options()
        .write(true)
        .open(&path)
        .expect("file")
        .set_modified(modified)
        .expect("time");
    let report = session
        .quarantine(scan, preview, &MemoryKey::default())
        .expect("confirm");
    assert_eq!(report.entries[0].result, "kept");
    assert_eq!(fs::read(path).expect("kept"), changed);
}

#[test]
fn cancelled_missing_and_untrusted_are_not_clean_results() {
    let fixture = Fixture::new();
    let session = &fixture.session;
    let paths = session.quick_paths();
    let stop = AtomicBool::new(false);
    assert!(matches!(
        session.scan(&paths, &stop, |_| {}),
        Err(Error::NoPack)
    ));
    base::store_pack(&session.places.rule_packs, b"invalid").expect("store");
    assert!(matches!(
        session.scan(&paths, &stop, |_| {}),
        Err(Error::BadPack(_))
    ));
    fixture.sample();
    let cancelled = session.inspect(&fixture.engine, &fixture.manifest, &paths, &stop, |_| {
        stop.store(true, Ordering::Relaxed)
    });
    assert!(matches!(cancelled, Err(Error::Cancelled)));
}

#[test]
fn exclusions_and_unreadable_paths_cannot_be_selected() {
    let fixture = Fixture::new();
    let path = fixture.sample();
    let session = &fixture.session;
    fs::create_dir_all(&session.places.data_dir).expect("folder");
    fs::write(
        &session.places.exclusions_file,
        path.to_string_lossy().as_bytes(),
    )
    .expect("exclude");
    let paths = [path.clone(), path.clone(), fixture.root.join("missing")];
    let scan = session
        .inspect(
            &fixture.engine,
            &fixture.manifest,
            &paths,
            &AtomicBool::new(false),
            |_| {},
        )
        .expect("scan");
    assert_eq!(scan.examined, 1);
    assert_eq!(scan.flagged.len(), 1);
    assert!(scan.flagged[0].id.is_none());
    assert_eq!(scan.skipped.len(), 1);
    assert!(path.exists());
}

#[cfg(unix)]
#[test]
fn links_are_never_walked() {
    let fixture = Fixture::new();
    fixture.sample();
    std::os::unix::fs::symlink(&fixture.root, fixture.root.join("Desktop/loop")).expect("link");
    let scan = fixture.scan();
    assert_eq!(scan.flagged.len(), 1);
    assert_eq!(scan.skipped.len(), 1);
}

#[cfg(target_os = "macos")]
#[test]
fn startup_lists_items_in_a_simulated_root_without_altering_them() {
    let fixture = Fixture::new();
    let folder = fixture.root.join("Library/LaunchAgents");
    fs::create_dir_all(&folder).expect("agents");
    let agent = folder.join("example.plist");
    fs::write(&agent, b"<plist><dict></dict></plist>").expect("agent");
    let entries = fixture
        .session
        .startup_at(&fixture.root.join("system"), |_| base::Signing::Unsigned)
        .expect("startup");
    assert!(entries.iter().any(|e| e.item.path == agent));
    assert!(agent.exists());
}

#[test]
fn preview_is_bound_to_one_scan_and_missing_files_are_not_offered() {
    let fixture = Fixture::new();
    let path = fixture.sample();
    let session = &fixture.session;
    let mut scan = fixture.scan();
    let id = scan.flagged[0].id.clone().expect("selectable");
    let preview = session
        .preview(&mut scan, vec![id.clone()])
        .expect("preview");
    let key = MemoryKey::default();
    assert!(matches!(
        session.quarantine(fixture.scan(), preview, &key),
        Err(Error::Changed)
    ));
    assert!(path.exists() && key.0.borrow().is_none());
    fs::remove_file(path).expect("remove fixture file");
    assert!(matches!(
        session.preview(&mut scan, vec![id]),
        Err(Error::Changed)
    ));
}

#[test]
fn an_interrupted_receipt_is_recovered_before_listing_and_restoring() {
    let fixture = Fixture::new();
    let path = fixture.sample();
    let session = &fixture.session;
    let mut scan = fixture.scan();
    let id = scan.flagged[0].id.clone().expect("selectable");
    let preview = session.preview(&mut scan, vec![id]).expect("preview");
    let key = MemoryKey::default();
    let report = session.quarantine(scan, preview, &key).expect("apply");
    assert_eq!(report.entries[0].result, "moved");
    let journal = &session.places.journal;
    let text = fs::read_to_string(journal).expect("history");
    let (intentions, last) = text.trim_end().rsplit_once('\n').expect("receipt");
    assert!(last.contains("moved") && intentions.contains("intended"));
    fs::write(journal, format!("{intentions}\n")).expect("simulate power loss");
    let held = session.quarantined().expect("list after restart");
    assert_eq!(held.len(), 1);
    session.restore(&held[0], &key).expect("restore");
    assert_eq!(fs::read(path).expect("file"), MARKER);
}

#[test]
fn desktop_progress_counts_each_verdict_once_across_batches() {
    let f = Fixture::new();
    f.sample();
    for i in 0..132 {
        fs::write(f.root.join(format!("Desktop/{i}.PS1")), b"ordinary text").expect("text");
    }
    fs::write(f.root.join("Downloads/blank.exe"), b"ordinary text").expect("text");
    let mut previous = 0;
    let mut files = 0;
    let mut hits = 0;
    let report = f
        .session
        .inspect(
            &f.engine,
            &f.manifest,
            &f.session.quick_paths(),
            &AtomicBool::new(false),
            |p| {
                if let Some(total) = p.total {
                    assert_eq!(total, 134);
                    assert!(previous <= p.examined + p.skipped && p.examined + p.skipped <= total);
                    previous = p.examined + p.skipped;
                    files += usize::from(p.file_finished);
                    hits = p.matches;
                }
            },
        )
        .expect("scan");
    assert_eq!((files, previous, hits), (134, 134, 1));
    assert_eq!(report.groups.get(&FileGroup::Scripts), Some(&132));
    assert_eq!(report.groups.get(&FileGroup::Programs), Some(&1));
    assert_eq!(report.groups.get(&FileGroup::Other), Some(&1));
    assert_eq!(report.flagged.len(), 1);
}

#[test]
fn size_report_does_not_count_an_oversized_file_as_scanned_or_suggest_removal() {
    let f = Fixture::new();
    let path = f.root.join("Downloads/large.bin");
    fs::File::create(&path)
        .expect("create")
        .set_len(513 * 1024 * 1024)
        .expect("resize");
    let report = f.scan();
    assert_eq!(report.large.len(), 1);
    assert_eq!(report.examined, 0);
    assert_eq!(report.skipped, vec![(path.clone(), NotScanned::TooLarge)]);
    let plan = |flagged: &[&Path]| {
        base::storage_plan(
            &f.session.env,
            &f.session.places.exclusions_file,
            &report.large,
            flagged,
            &|| false,
        )
        .expect("plan")
    };
    let has_file = |p: &base::Plan| {
        p.candidates()
            .iter()
            .any(|c| c.path.as_deref() == path.to_str())
    };
    let p = plan(&[]);
    assert!(has_file(&p));
    assert!(
        p.candidates()
            .iter()
            .filter(|c| c.rule == "large-file")
            .all(|c| !c.suggested && c.disposal == Disposal::Trash)
    );
    assert!(!has_file(&plan(&[path.as_path()])));
    assert!(!report.withheld_from_cleanup().contains(&path));
    fs::write(&path, b"replaced").expect("replace");
    assert!(report.withheld_from_cleanup().contains(&path));
    assert!(!has_file(&plan(&[])));
}

#[test]
fn paused_review_can_be_cancelled_before_the_first_verdict() {
    let f = Fixture::new();
    f.sample();
    let stop = AtomicBool::new(false);
    let hold = AtomicBool::new(true);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            std::thread::sleep(Duration::from_millis(40));
            stop.store(true, Ordering::Release);
        });
        let result = f.session.inspect_live(
            &f.engine,
            &f.manifest,
            &f.session.quick_paths(),
            (&stop, &hold),
            |p| assert!(!p.file_finished),
        );
        assert!(matches!(result, Err(Error::Cancelled)));
    });
}

#[test]
fn bundle_detections_are_reported_but_not_individually_quarantined() {
    let fixture = Fixture::new();
    let folder = fixture.root.join("Applications/Sample.app/Contents/MacOS");
    fs::create_dir_all(&folder).expect("mock app");
    let file = folder.join("Sample");
    fs::write(&file, MARKER).expect("sample");
    let mut paths = fixture.session.quick_paths();
    paths.push(file.clone());
    let scan = fixture
        .session
        .inspect(
            &fixture.engine,
            &fixture.manifest,
            &paths,
            &AtomicBool::new(false),
            |_| {},
        )
        .expect("scan");
    assert_eq!(scan.flagged.len(), 1);
    assert_eq!(scan.flagged[0].path, file);
    assert!(scan.flagged[0].id.is_none());
    assert_eq!(fs::read(file).expect("untouched"), MARKER);
}

#[test]
fn cloud_link_and_volume_exclusions_are_distinct() {
    let mut facts = base::FsFacts::same_disk();
    assert_eq!(exclusion(&facts, false), None);
    assert_eq!(exclusion(&facts, true), Some("app-data"));
    facts.same_filesystem = false;
    assert_eq!(exclusion(&facts, false), Some("other-volume"));
    facts.ancestor_symlink = true;
    assert_eq!(exclusion(&facts, false), Some("symbolic-link"));
    facts.cloud_placeholder = true;
    assert_eq!(exclusion(&facts, false), Some("cloud-only"));
}

#[test]
fn disk_stream_covers_every_batch_and_keeps_providers_opt_in() {
    let mut f = Fixture::new();
    let docs = f.root.join("Documents");
    let gdrive = f.root.join("Library/CloudStorage/GoogleDrive-test");
    let icloud = f.root.join("Library/Mobile Documents/com~apple~CloudDocs");
    for folder in [&docs, &gdrive, &icloud] {
        fs::create_dir_all(folder).expect("fixture");
    }
    for i in 0..878 {
        fs::write(docs.join(format!("{i}.txt")), b"local").expect("sample");
    }
    fs::write(gdrive.join("remote.txt"), MARKER).expect("drive");
    fs::write(icloud.join("remote.txt"), MARKER).expect("icloud");
    assert_eq!(f.scan().examined, 0);
    for (icloud, drives) in [(false, false), (true, false), (false, true), (true, true)] {
        let options = CloudOptions { icloud, drives };
        let paths = f.session.disk_paths(options);
        assert_eq!(paths, [f.root.clone()]);
        let mut finished = 0;
        let mut last = 0;
        let report = f
            .session
            .inspect(
                &f.engine,
                &f.manifest,
                &paths,
                &AtomicBool::new(false),
                |p| {
                    assert!(p.examined >= last);
                    last = p.examined;
                    finished += usize::from(p.file_finished);
                },
            )
            .expect("disk");
        let clouds = usize::from(icloud) + usize::from(drives);
        assert_eq!(finished, 878 + clouds);
        assert_eq!(report.examined, finished);
        assert_eq!(report.flagged.len(), clouds);
        assert!(report.flagged.iter().all(|f| f.id.is_none()));
        assert_eq!(report.skipped.len(), 2 - clouds);
    }
}

#[cfg(unix)]
#[test]
fn excluded_links_do_not_inflate_coverage() {
    let f = Fixture::new();
    let folder = f.root.join("Desktop");
    for i in 0..129 {
        fs::write(folder.join(format!("local-{i}")), b"local").expect("local");
    }
    for i in 0..749 {
        std::os::unix::fs::symlink("local-0", folder.join(format!("link-{i}"))).expect("link");
    }
    let scan = f.scan();
    assert_eq!((scan.examined, scan.skipped.len()), (129, 749));
    assert!(
        scan.skipped
            .iter()
            .all(|(_, why)| *why == NotScanned::Unreadable("symbolic-link".into()))
    );
}

#[test]
fn detecting_an_installer_invalidates_the_previous_storage_review() {
    let f = Fixture::new();
    let name = match base::host_os() {
        base::OsKind::Macos => "sample.pkg",
        base::OsKind::Windows => "sample.msi",
        base::OsKind::Linux => "sample.deb",
    };
    let path = f.root.join("Downloads").join(name);
    fs::write(&path, MARKER).expect("sample");
    let plan = |blocked: &[&Path]| {
        base::inventory_plan(
            &f.session.env,
            &f.session.places,
            blocked,
            SystemTime::now(),
            &|| false,
        )
        .expect("inventory")
    };
    let before = plan(&[]);
    assert_eq!(before.candidates().len(), 1);
    let withheld = f.scan().withheld_from_cleanup();
    assert!(before.conflicts_with(&withheld));
    let blocked = withheld.iter().map(|p| p.as_path()).collect::<Vec<_>>();
    assert!(plan(&blocked).candidates().is_empty());
    assert!(path.exists());
}
