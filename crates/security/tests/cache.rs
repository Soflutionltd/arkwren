//! Verdicts reused only for unchanged files and the same rules; a file known
//! as safe keeps its detection.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use security::{
    Engine, KnownGood, OWN_RULES, RuleSource, ScanLimits, Verdict, scan_with_cache, sha256_of,
};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = base.join(format!(
            "arkwren-cache-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("folder");
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn eicar() -> Vec<u8> {
    [
        "X5O!P%@AP[4\\PZX54(P^)7CC)7}",
        "$EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!",
        "$H+H*",
    ]
    .concat()
    .into_bytes()
}

fn engine(extra: Option<&str>) -> Engine {
    let mut sources = vec![RuleSource {
        namespace: "arkwren",
        text: OWN_RULES,
    }];
    if let Some(text) = extra {
        sources.push(RuleSource {
            namespace: "extra",
            text,
        });
    }
    Engine::compile(&sources).expect("rules compile")
}

#[test]
fn an_unchanged_clean_file_is_not_scanned_again() {
    let folder = Folder::new();
    let clean = folder.0.join("clean.txt");
    let bad = folder.0.join("bad.com");
    fs::write(&clean, b"hello").expect("write");
    fs::write(&bad, eicar()).expect("write");
    let files = vec![clean.clone(), bad.clone()];
    let rules = engine(None);
    let mut cache = base::VerdictCache::empty(&rules.digest().expect("digest"));
    let none = KnownGood::default();
    let stop = AtomicBool::new(false);
    let first = scan_with_cache(
        &rules,
        &files,
        ScanLimits::default(),
        &stop,
        &mut cache,
        &none,
    );
    assert_eq!(
        first.iter().map(|item| item.cached).collect::<Vec<_>>(),
        [false, false]
    );
    assert_eq!(cache.files.len(), 1, "only the clean verdict is kept");
    let second = scan_with_cache(
        &rules,
        &files,
        ScanLimits::default(),
        &stop,
        &mut cache,
        &none,
    );
    assert!(second[0].cached && second[0].verdict == Verdict::NoMatch);
    assert!(!second[1].cached && matches!(second[1].verdict, Verdict::Detected(_)));

    // Same size, new content: scanned again, and found.
    let mut changed = eicar();
    changed.truncate(5);
    fs::write(&clean, &changed).expect("write");
    let third = scan_with_cache(
        &rules,
        &files,
        ScanLimits::default(),
        &stop,
        &mut cache,
        &none,
    );
    assert!(!third[0].cached);
    fs::write(&clean, eicar()).expect("write");
    let fourth = scan_with_cache(
        &rules,
        &files,
        ScanLimits::default(),
        &stop,
        &mut cache,
        &none,
    );
    assert!(!fourth[0].cached && matches!(fourth[0].verdict, Verdict::Detected(_)));
    assert!(
        !cache
            .files
            .contains_key(&clean.to_string_lossy().into_owned())
    );
}

#[test]
fn new_rules_empty_the_saved_cache() {
    let folder = Folder::new();
    let place = folder.0.join("verdicts.json");
    let clean = folder.0.join("clean.txt");
    fs::write(&clean, b"hello").expect("write");
    let old = engine(None);
    let old_digest = old.digest().expect("digest");
    let mut cache = base::load_verdicts(&place, &old_digest).expect("load");
    scan_with_cache(
        &old,
        std::slice::from_ref(&clean),
        ScanLimits::default(),
        &AtomicBool::new(false),
        &mut cache,
        &KnownGood::default(),
    );
    base::save_verdicts(&place, &cache).expect("save");
    assert_eq!(
        base::load_verdicts(&place, &old_digest).expect("load"),
        cache
    );
    let new = engine(Some("rule hello { strings: $a = \"hello\" condition: $a }"));
    let new_digest = new.digest().expect("digest");
    assert_ne!(new_digest, old_digest);
    let mut fresh = base::load_verdicts(&place, &new_digest).expect("load");
    assert!(fresh.files.is_empty());
    let checked = scan_with_cache(
        &new,
        &[clean],
        ScanLimits::default(),
        &AtomicBool::new(false),
        &mut fresh,
        &KnownGood::default(),
    );
    assert!(!checked[0].cached && matches!(checked[0].verdict, Verdict::Detected(_)));
}

#[test]
fn a_file_known_as_safe_keeps_its_detection() {
    let folder = Folder::new();
    let bad = folder.0.join("bad.com");
    fs::write(&bad, eicar()).expect("write");
    let hash = sha256_of(&bad).expect("hash");
    let list = format!("# test list\n\n{}\n", hash.to_uppercase());
    let known = KnownGood::from_lines(&list, "test list").expect("list");
    assert_eq!(known.len(), 1);
    let rules = engine(None);
    let mut cache = base::VerdictCache::empty(&rules.digest().expect("digest"));
    let checked = scan_with_cache(
        &rules,
        &[bad],
        ScanLimits::default(),
        &AtomicBool::new(false),
        &mut cache,
        &known,
    );
    assert!(checked[0].known_good);
    assert!(matches!(checked[0].verdict, Verdict::Detected(_)));
    assert_eq!(checked[0].sha256.as_deref(), Some(hash.as_str()));
    assert!(KnownGood::from_lines("not a hash\n", "bad list").is_err());
}
