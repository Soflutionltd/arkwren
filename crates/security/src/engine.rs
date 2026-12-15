//! The YARA-X engine: rules compiled once and shared, one scanner reused
//! per thread, a time limit per file. A file that is too large, unreadable
//! or too slow to scan is reported as not scanned, never as clean.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

use crate::archives::{ArchiveLimits, Unread, kind_of, scan_archive};

/// Compiled rules, shared by every scanning thread.
pub struct Engine {
    rules: yara_x::Rules,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("Engine")
    }
}

/// One source of rules: its namespace and its text.
pub struct RuleSource<'a> {
    pub namespace: &'a str,
    pub text: &'a str,
}

impl Engine {
    /// Compiles every source. One rule that does not compile refuses the
    /// whole set: a package is used whole or not at all.
    pub fn compile(sources: &[RuleSource<'_>]) -> Result<Self, String> {
        let mut compiler = yara_x::Compiler::new();
        for source in sources {
            compiler.new_namespace(source.namespace);
            compiler
                .add_source(source.text)
                .map_err(|error| format!("{}: {error}", source.namespace))?;
        }
        Ok(Self {
            rules: compiler.build(),
        })
    }

    /// The compiled form, to ship rules already compiled.
    pub fn to_bytes(&self) -> Result<Vec<u8>, String> {
        self.rules.serialize().map_err(|error| error.to_string())
    }

    /// SHA-256 of the compiled rules, in hex: verdicts are only reused
    /// with the very rules that gave them.
    pub fn digest(&self) -> Result<String, String> {
        use sha2::Digest;
        Ok(hex(&sha2::Sha256::digest(self.to_bytes()?)))
    }

    /// Runs `work` with a fresh scanner over these rules.
    pub fn with_scanner<T>(&self, work: impl FnOnce(&mut yara_x::Scanner<'_>) -> T) -> T {
        work(&mut yara_x::Scanner::new(&self.rules))
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        yara_x::Rules::deserialize(bytes)
            .map(|rules| Self { rules })
            .map_err(|error| error.to_string())
    }
}

/// One rule that matched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Detection {
    pub namespace: String,
    pub rule: String,
    /// The rule's `author` metadata, shown with the detection.
    pub author: Option<String>,
    /// The entry inside an archive where it matched, `outer!inner` when
    /// archives are nested; `None` for the file itself.
    pub inner: Option<String>,
}

/// Why a file was not scanned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotScanned {
    TooLarge,
    Timeout,
    Unreadable(String),
    Cancelled,
    /// The file is an archive and part of it could not be read: the entry
    /// (empty for the archive itself) and why.
    Archive(String, Unread),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    /// Scanned whole, no rule matched.
    NoMatch,
    Detected(Vec<Detection>),
    NotScanned(NotScanned),
}

/// Limits of one scan.
#[derive(Debug, Clone, Copy)]
pub struct ScanLimits {
    pub threads: usize,
    pub per_file: Duration,
    /// Larger files are not scanned rather than scanned in part.
    pub max_bytes: u64,
    pub archives: ArchiveLimits,
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            threads: std::thread::available_parallelism().map_or(2, |count| count.get().min(8)),
            per_file: Duration::from_secs(30),
            max_bytes: 512 * 1024 * 1024,
            archives: ArchiveLimits::default(),
        }
    }
}

/// Scans every file, in the order given; each result goes with its path.
pub fn scan_files(
    engine: &Engine,
    files: &[PathBuf],
    limits: ScanLimits,
    cancelled: &AtomicBool,
) -> Vec<(PathBuf, Verdict)> {
    scan_observed(
        engine,
        files,
        limits,
        cancelled,
        &AtomicBool::new(false),
        |_, _| {},
    )
}

/// The observer runs after each verdict, independently of other workers.
/// A pause holds the next file, never interrupts a scanner mid-file.
pub(crate) fn scan_observed(
    engine: &Engine,
    files: &[PathBuf],
    limits: ScanLimits,
    cancelled: &AtomicBool,
    paused: &AtomicBool,
    observe: impl Fn(&std::path::Path, &Verdict) + Sync,
) -> Vec<(PathBuf, Verdict)> {
    let next = AtomicUsize::new(0);
    let results: Mutex<Vec<Option<Verdict>>> = Mutex::new(vec![None; files.len()]);
    std::thread::scope(|scope| {
        for _ in 0..limits.threads.max(1) {
            scope.spawn(|| {
                let mut scanner = yara_x::Scanner::new(&engine.rules);
                // The timeout counts in whole seconds inside YARA-X.
                scanner.set_timeout(limits.per_file.max(Duration::from_secs(1)));
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(path) = files.get(index) else {
                        break;
                    };
                    while paused.load(Ordering::Acquire) && !cancelled.load(Ordering::Acquire) {
                        std::thread::sleep(Duration::from_millis(32));
                    }
                    let verdict = if cancelled.load(Ordering::Relaxed) {
                        Verdict::NotScanned(NotScanned::Cancelled)
                    } else {
                        scan_one(&mut scanner, path, &limits)
                    };
                    observe(path, &verdict);
                    if let Ok(mut slots) = results.lock() {
                        slots[index] = Some(verdict);
                    }
                }
            });
        }
    });
    let slots = results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    files
        .iter()
        .cloned()
        .zip(slots)
        .map(|(path, verdict)| {
            let verdict = verdict.unwrap_or(Verdict::NotScanned(NotScanned::Unreadable(
                "the scanning thread stopped".to_string(),
            )));
            (path, verdict)
        })
        .collect()
}

fn scan_one(scanner: &mut yara_x::Scanner<'_>, path: &Path, limits: &ScanLimits) -> Verdict {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > limits.max_bytes => {
            return Verdict::NotScanned(NotScanned::TooLarge);
        }
        Ok(_) => {}
        Err(error) => return Verdict::NotScanned(NotScanned::Unreadable(error.to_string())),
    }
    let mut found = match scanner.scan_file(path) {
        Ok(results) => verdict_of(&results),
        Err(yara_x::errors::ScanError::Timeout) => {
            return Verdict::NotScanned(NotScanned::Timeout);
        }
        Err(error) => return Verdict::NotScanned(NotScanned::Unreadable(error.to_string())),
    };
    let mut unread = None;
    match archive_bytes(path) {
        Ok(Some(bytes)) => {
            let inside = scan_archive(scanner, &bytes, limits.archives);
            found.extend(inside.detections.into_iter().map(|(entry, mut detection)| {
                detection.inner = Some(entry);
                detection
            }));
            unread = inside.unread.into_iter().next();
        }
        Ok(None) => {}
        Err(error) => return Verdict::NotScanned(NotScanned::Unreadable(error.to_string())),
    }
    if !found.is_empty() {
        Verdict::Detected(found)
    } else if let Some((entry, why)) = unread {
        Verdict::NotScanned(NotScanned::Archive(entry, why))
    } else {
        Verdict::NoMatch
    }
}

/// The whole file when it starts like an archive this program opens.
fn archive_bytes(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut head = [0u8; 262];
    let mut filled = 0;
    while filled < head.len() {
        let read = file.read(&mut head[filled..])?;
        if read == 0 {
            break;
        }
        filled += read;
    }
    if kind_of(&head[..filled]).is_none() {
        return Ok(None);
    }
    std::fs::read(path).map(Some)
}

/// The rules that matched in one scan.
pub(crate) fn verdict_of(results: &yara_x::ScanResults<'_, '_>) -> Vec<Detection> {
    results
        .matching_rules()
        .map(|rule| Detection {
            namespace: rule.namespace().to_string(),
            rule: rule.identifier().to_string(),
            author: rule.metadata().find_map(|(key, value)| match value {
                yara_x::MetaValue::String(text) if key == "author" => Some(text.to_string()),
                _ => None,
            }),
            inner: None,
        })
        .collect()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
