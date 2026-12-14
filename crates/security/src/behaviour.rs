//! Suspicion from a bundle of clues about what starts on its own. A clue
//! alone is often harmless, so each one is named and the report shows them
//! all. This module only reports: it never moves, disables or quarantines
//! anything.

use std::path::Path;

use base::{PersistenceItem, Signing};

/// One reason to look closer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Clue {
    /// The program it runs carries no signature.
    Unsigned,
    /// Signed without an identity.
    AdHocSigned,
    /// A signature is present but does not verify.
    BrokenSignature(String),
    /// The program lives in a temporary or download folder.
    TemporaryPlace,
    /// It asks for libraries to be injected into the program.
    InjectsLibraries(Vec<String>),
    /// It names a program that is not there.
    MissingProgram,
    /// A hidden file or folder in the program's path.
    HiddenPath,
    /// It was not there at the last inventory.
    New,
}

impl Clue {
    /// How much the clue weighs: a weak clue alone is not reported.
    fn weight(&self) -> u8 {
        match self {
            Self::BrokenSignature(_) | Self::InjectsLibraries(_) => 3,
            Self::Unsigned | Self::TemporaryPlace => 2,
            Self::AdHocSigned | Self::HiddenPath | Self::MissingProgram | Self::New => 1,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspicion {
    pub item: PersistenceItem,
    pub clues: Vec<Clue>,
    pub score: u8,
}

/// Reported from this score up.
pub const REPORT_FROM: u8 = 3;

fn temporary(path: &Path, home: &Path) -> bool {
    let text = path.to_string_lossy();
    [
        "/tmp/",
        "/private/tmp/",
        "/var/tmp/",
        "/private/var/folders/",
        "/var/folders/",
        "/dev/shm/",
    ]
    .iter()
    .any(|prefix| text.starts_with(prefix))
        || path.starts_with(home.join("Downloads"))
        || text
            .to_ascii_lowercase()
            .contains("\\appdata\\local\\temp\\")
}

fn hidden(path: &Path) -> bool {
    path.components().any(|part| {
        let name = part.as_os_str().to_string_lossy();
        name.starts_with('.') && name != "." && name != ".."
    })
}

/// The clues about each item, with `signing` telling who signed a program
/// and `new` whether the item is new. Items scoring below `REPORT_FROM`
/// are left out; the rest come strongest first.
pub fn assess(
    items: &[PersistenceItem],
    home: &Path,
    signing: impl Fn(&Path) -> Signing,
    new: impl Fn(&PersistenceItem) -> bool,
) -> Vec<Suspicion> {
    let mut found = Vec::new();
    for item in items {
        let mut clues = Vec::new();
        if let Some(target) = &item.target {
            if target.is_absolute() && !target.exists() {
                clues.push(Clue::MissingProgram);
            } else if target.is_absolute() {
                match signing(target) {
                    Signing::Unsigned => clues.push(Clue::Unsigned),
                    Signing::AdHoc => clues.push(Clue::AdHocSigned),
                    Signing::Broken(reason) => clues.push(Clue::BrokenSignature(reason)),
                    Signing::Apple | Signing::Developer { .. } | Signing::Unknown(_) => {}
                }
            }
            if temporary(target, home) {
                clues.push(Clue::TemporaryPlace);
            }
            if hidden(target) {
                clues.push(Clue::HiddenPath);
            }
        }
        if !item.injected.is_empty() {
            clues.push(Clue::InjectsLibraries(item.injected.clone()));
        }
        if new(item) {
            clues.push(Clue::New);
        }
        let score = clues.iter().map(Clue::weight).sum();
        if score >= REPORT_FROM {
            found.push(Suspicion {
                item: item.clone(),
                clues,
                score,
            });
        }
    }
    found.sort_by(|left, right| {
        right
            .score
            .cmp(&left.score)
            .then(left.item.cmp(&right.item))
    });
    found
}
