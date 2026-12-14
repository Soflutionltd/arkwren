//! Suspicion from clues: reported with reasons, weak clues alone left out.

use std::path::{Path, PathBuf};

use base::{PersistenceItem, Reach, Signing};
use security::{Clue, assess};

fn item(target: &Path, injected: &[&str]) -> PersistenceItem {
    PersistenceItem {
        kind: "launch-agent",
        reach: Reach::User,
        path: PathBuf::from("/Users/someone/Library/LaunchAgents/x.plist"),
        target: Some(target.to_path_buf()),
        injected: injected.iter().map(|text| text.to_string()).collect(),
    }
}

#[test]
fn clues_add_up_and_only_strong_bundles_are_reported() {
    // Not the system's temporary folder: that place is itself a clue.
    let folder = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("arkwren-behaviour-{}", std::process::id()));
    std::fs::create_dir_all(folder.join(".hidden")).expect("folder");
    let unsigned_hidden = folder.join(".hidden").join("agent");
    let developer = folder.join("signed");
    let adhoc = folder.join("adhoc");
    for path in [&unsigned_hidden, &developer, &adhoc] {
        std::fs::write(path, b"x").expect("write");
    }
    let home = Path::new("/Users/someone");
    let items = vec![
        item(&unsigned_hidden, &[]),
        item(&developer, &[]),
        item(&adhoc, &[]),
        item(&developer, &["/tmp/inject.dylib"]),
        item(&folder.join("gone"), &[]),
    ];
    let signing = |path: &Path| {
        if path == unsigned_hidden {
            Signing::Unsigned
        } else if path == adhoc {
            Signing::AdHoc
        } else {
            Signing::Developer {
                authority: "Developer ID Application: Example (TEAM)".to_string(),
                team: "TEAM".to_string(),
            }
        }
    };
    let found = assess(&items, home, signing, |_| false);
    let _ = std::fs::remove_dir_all(&folder);
    assert_eq!(found.len(), 2, "{found:#?}");
    // Both score 3: the order between equals follows the items.
    let clues: Vec<&Vec<Clue>> = found.iter().map(|suspicion| &suspicion.clues).collect();
    assert!(clues.contains(&&vec![Clue::InjectsLibraries(vec![
        "/tmp/inject.dylib".to_string()
    ])]));
    assert!(clues.contains(&&vec![Clue::Unsigned, Clue::HiddenPath]));
    let again = assess(&items[2..3], home, |_| Signing::AdHoc, |_| true);
    assert_eq!(
        again.len(),
        0,
        "ad hoc and new together stay below the threshold"
    );
    // A full path on each system, in its temporary folder, that does not exist.
    let payload = if cfg!(windows) {
        r"C:\Users\someone\AppData\Local\Temp\payload"
    } else {
        "/tmp/payload"
    };
    let temporary = item(Path::new(payload), &[]);
    let found = assess(&[temporary], home, |_| Signing::Unsigned, |_| true);
    assert_eq!(
        found[0].clues,
        [Clue::MissingProgram, Clue::TemporaryPlace, Clue::New]
    );
}
