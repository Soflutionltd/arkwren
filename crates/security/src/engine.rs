//! The YARA-X engine: rules compiled once and shared, one scanner reused
//! per thread, a time limit per file. A file that is too large, unreadable
//! or too slow to scan is reported as not scanned, never as clean.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::Duration;

/// Compiled rules, shared by every scanning thread.
pub struct Engine {
    rules: yara_x::Rules,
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
}

/// Why a file was not scanned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotScanned {
    TooLarge,
    Timeout,
    Unreadable(String),
    Cancelled,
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
}

impl Default for ScanLimits {
    fn default() -> Self {
        Self {
            threads: std::thread::available_parallelism().map_or(2, |count| count.get().min(8)),
            per_file: Duration::from_secs(30),
            max_bytes: 512 * 1024 * 1024,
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
                    let verdict = if cancelled.load(Ordering::Relaxed) {
                        Verdict::NotScanned(NotScanned::Cancelled)
                    } else {
                        scan_one(&mut scanner, path, limits.max_bytes)
                    };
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

fn scan_one(scanner: &mut yara_x::Scanner<'_>, path: &Path, max_bytes: u64) -> Verdict {
    match std::fs::metadata(path) {
        Ok(meta) if meta.len() > max_bytes => return Verdict::NotScanned(NotScanned::TooLarge),
        Ok(_) => {}
        Err(error) => return Verdict::NotScanned(NotScanned::Unreadable(error.to_string())),
    }
    match scanner.scan_file(path) {
        Ok(results) => {
            let found: Vec<Detection> = results
                .matching_rules()
                .map(|rule| Detection {
                    namespace: rule.namespace().to_string(),
                    rule: rule.identifier().to_string(),
                    author: rule.metadata().find_map(|(key, value)| match value {
                        yara_x::MetaValue::String(text) if key == "author" => {
                            Some(text.to_string())
                        }
                        _ => None,
                    }),
                })
                .collect();
            if found.is_empty() {
                Verdict::NoMatch
            } else {
                Verdict::Detected(found)
            }
        }
        Err(yara_x::errors::ScanError::Timeout) => Verdict::NotScanned(NotScanned::Timeout),
        Err(error) => Verdict::NotScanned(NotScanned::Unreadable(error.to_string())),
    }
}
