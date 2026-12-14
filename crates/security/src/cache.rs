//! Verdicts reused for unchanged files, and files known as safe.
//!
//! Only "no rule matched" is reused, and only when the size, modification
//! time and SHA-256 are the same and the rules too: a detection or a file
//! that was not scanned whole is always scanned again. A file known as safe
//! keeps its detection: the report shows both, nothing is hidden.

use std::collections::HashSet;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::UNIX_EPOCH;

use base::{CachedVerdict, VerdictCache};
use sha2::Digest;

use crate::engine::{Engine, ScanLimits, Verdict, hex, scan_files};

const NO_MATCH: &str = "no-match";

/// SHA-256 hashes of files known as safe, from a local list.
#[derive(Debug, Default)]
pub struct KnownGood {
    hashes: HashSet<String>,
    /// Where the list comes from, shown with each match.
    pub source: String,
}

impl KnownGood {
    /// One SHA-256 per line in hex; blank lines and lines starting with `#`
    /// are skipped. Anything else refuses the whole list.
    pub fn from_lines(text: &str, source: &str) -> Result<Self, String> {
        let mut hashes = HashSet::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if line.len() != 64 || !line.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err(format!("{source}: line {} is not a SHA-256", number + 1));
            }
            hashes.insert(line.to_ascii_lowercase());
        }
        Ok(Self {
            hashes,
            source: source.to_string(),
        })
    }

    pub fn contains(&self, sha256: &str) -> bool {
        self.hashes.contains(sha256)
    }

    pub fn len(&self) -> usize {
        self.hashes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.hashes.is_empty()
    }
}

/// One file checked.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checked {
    pub path: PathBuf,
    pub verdict: Verdict,
    /// The verdict comes from the cache, not from a new scan.
    pub cached: bool,
    /// The content is on the list of files known as safe.
    pub known_good: bool,
    pub sha256: Option<String>,
}

struct Seen {
    size: u64,
    modified: u128,
    sha256: String,
}

fn seen(path: &Path, max_bytes: u64) -> Option<Seen> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > max_bytes {
        return None;
    }
    let modified = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_nanos();
    Some(Seen {
        size: meta.len(),
        modified,
        sha256: sha256_of(path).ok()?,
    })
}

/// SHA-256 of a file's content, read in pieces.
pub fn sha256_of(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = sha2::Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex(&hasher.finalize()))
}

/// Scans what the cache cannot vouch for, then updates the cache. The
/// cache must be the one loaded for these rules (see `base::load_verdicts`).
pub fn scan_with_cache(
    engine: &Engine,
    files: &[PathBuf],
    limits: ScanLimits,
    cancelled: &AtomicBool,
    cache: &mut VerdictCache,
    known: &KnownGood,
) -> Vec<Checked> {
    let seen: Vec<Option<Seen>> = files
        .iter()
        .map(|path| seen(path, limits.max_bytes))
        .collect();
    let reusable = |index: usize| -> bool {
        let (Some(now), Some(before)) = (&seen[index], cache.files.get(&key(&files[index]))) else {
            return false;
        };
        before.verdict == NO_MATCH
            && before.size == now.size
            && before.modified == now.modified
            && before.sha256 == now.sha256
    };
    let to_scan: Vec<PathBuf> = (0..files.len())
        .filter(|&index| !reusable(index))
        .map(|index| files[index].clone())
        .collect();
    let mut scanned = scan_files(engine, &to_scan, limits, cancelled).into_iter();
    let mut checked = Vec::with_capacity(files.len());
    for (index, path) in files.iter().enumerate() {
        let sha256 = seen[index].as_ref().map(|now| now.sha256.clone());
        let known_good = sha256.as_deref().is_some_and(|hash| known.contains(hash));
        if reusable(index) {
            checked.push(Checked {
                path: path.clone(),
                verdict: Verdict::NoMatch,
                cached: true,
                known_good,
                sha256,
            });
            continue;
        }
        let verdict = match scanned.next() {
            Some((scanned_path, verdict)) if scanned_path == *path => verdict,
            _ => Verdict::NotScanned(crate::engine::NotScanned::Unreadable(
                "the scan results are out of order".to_string(),
            )),
        };
        checked.push(Checked {
            path: path.clone(),
            verdict,
            cached: false,
            known_good,
            sha256,
        });
    }
    for (index, entry) in checked.iter().enumerate() {
        let name = key(&entry.path);
        match (&entry.verdict, &seen[index]) {
            (Verdict::NoMatch, Some(now)) if !entry.cached => {
                cache.files.insert(
                    name,
                    CachedVerdict {
                        size: now.size,
                        modified: now.modified,
                        sha256: now.sha256.clone(),
                        verdict: NO_MATCH.to_string(),
                    },
                );
            }
            (Verdict::NoMatch, _) => {}
            _ => {
                cache.files.remove(&name);
            }
        }
    }
    checked
}

fn key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}
