//! Looking inside zip, tar and gzip files, and archives inside them, in
//! memory only: nothing is ever written to disk, so a name inside an
//! archive never becomes a path. Strict limits stop a decompression bomb:
//! depth, number of entries, bytes of one entry and of the whole, the
//! compression ratio, and time. An encrypted entry or a limit reached makes
//! the archive "not scanned", never clean.

use std::io::{Cursor, Read};
use std::time::{Duration, Instant};

use crate::engine::{Detection, verdict_of};

/// Limits for one archive, its nested archives included.
#[derive(Debug, Clone, Copy)]
pub struct ArchiveLimits {
    /// Archives inside archives: the outer one is depth 1.
    pub depth: u8,
    pub entries: usize,
    /// Bytes of one entry once decompressed.
    pub entry_bytes: u64,
    /// Bytes of every entry once decompressed, nested ones included.
    pub total_bytes: u64,
    /// Decompressed bytes for one compressed byte, over the whole archive.
    pub ratio: u64,
    pub time: Duration,
}

impl Default for ArchiveLimits {
    fn default() -> Self {
        Self {
            depth: 4,
            entries: 10_000,
            entry_bytes: 128 * 1024 * 1024,
            total_bytes: 512 * 1024 * 1024,
            ratio: 250,
            time: Duration::from_secs(60),
        }
    }
}

/// Why the inside of an archive was not read whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unread {
    Encrypted,
    TooDeep,
    TooManyEntries,
    TooLarge,
    /// More decompressed bytes than the ratio allows: a likely bomb.
    Ratio,
    Timeout,
    /// The archive is damaged or uses a method this program does not read.
    Unreadable(String),
    /// The engine ran out of time on an entry.
    EngineTimeout,
    /// The engine could not scan an entry.
    EngineError(String),
}

/// What was found inside one archive.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Inside {
    /// Each detection with the path of the entry inside, `outer!inner` for
    /// nested archives.
    pub detections: Vec<(String, Detection)>,
    /// Entries, or the whole archive, that could not be read.
    pub unread: Vec<(String, Unread)>,
    pub entries: usize,
}

/// The kind of archive, from its first bytes (a tar is recognised from
/// byte 257, so 262 bytes are enough to tell).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Zip,
    Gzip,
    Tar,
}

pub fn kind_of(bytes: &[u8]) -> Option<Kind> {
    if bytes.starts_with(b"PK\x03\x04") || bytes.starts_with(b"PK\x05\x06") {
        Some(Kind::Zip)
    } else if bytes.starts_with(&[0x1f, 0x8b]) {
        Some(Kind::Gzip)
    } else if bytes.get(257..262) == Some(b"ustar") {
        Some(Kind::Tar)
    } else {
        None
    }
}

struct Walk<'s, 'r> {
    scanner: &'s mut yara_x::Scanner<'r>,
    limits: ArchiveLimits,
    started: Instant,
    compressed: u64,
    decompressed: u64,
    inside: Inside,
}

/// Reads the archive in `bytes` and scans every entry, recursively.
pub fn scan_archive(
    scanner: &mut yara_x::Scanner<'_>,
    bytes: &[u8],
    limits: ArchiveLimits,
) -> Inside {
    let mut walk = Walk {
        scanner,
        limits,
        started: Instant::now(),
        compressed: bytes.len() as u64,
        decompressed: 0,
        inside: Inside::default(),
    };
    if let Some(kind) = kind_of(bytes)
        && let Err(unread) = walk.archive(kind, bytes, "", 1)
    {
        walk.inside.unread.push((String::new(), unread));
    }
    walk.inside
}

impl Walk<'_, '_> {
    fn archive(&mut self, kind: Kind, bytes: &[u8], prefix: &str, depth: u8) -> Result<(), Unread> {
        if depth > self.limits.depth {
            return Err(Unread::TooDeep);
        }
        match kind {
            Kind::Zip => self.zip(bytes, prefix, depth),
            Kind::Gzip => {
                let mut decoder = flate2::read::MultiGzDecoder::new(bytes);
                let inner = self.read_entry(&mut decoder)?;
                self.entry(&join(prefix, "(gzip)"), &inner, depth)
            }
            Kind::Tar => self.tar(bytes, prefix, depth),
        }
    }

    fn zip(&mut self, bytes: &[u8], prefix: &str, depth: u8) -> Result<(), Unread> {
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|error| Unread::Unreadable(error.to_string()))?;
        for index in 0..archive.len() {
            self.check_time()?;
            let (name, encrypted, is_dir) = {
                let raw = archive
                    .by_index_raw(index)
                    .map_err(|error| Unread::Unreadable(error.to_string()))?;
                let name = raw
                    .name()
                    .map_or_else(|_| format!("#{index}"), |name| name.into_owned());
                (name, raw.encrypted(), raw.is_dir())
            };
            if is_dir {
                continue;
            }
            let path = join(prefix, &name);
            if encrypted {
                self.inside.unread.push((path, Unread::Encrypted));
                continue;
            }
            self.count_entry()?;
            let mut file = match archive.by_index(index) {
                Ok(file) => file,
                Err(error) => {
                    self.inside
                        .unread
                        .push((path, Unread::Unreadable(error.to_string())));
                    continue;
                }
            };
            let inner = self.read_entry(&mut file)?;
            self.entry(&path, &inner, depth)?;
        }
        Ok(())
    }

    fn tar(&mut self, bytes: &[u8], prefix: &str, depth: u8) -> Result<(), Unread> {
        let mut archive = tar::Archive::new(bytes);
        let entries = archive
            .entries()
            .map_err(|error| Unread::Unreadable(error.to_string()))?;
        for entry in entries {
            self.check_time()?;
            let mut entry = entry.map_err(|error| Unread::Unreadable(error.to_string()))?;
            if !entry.header().entry_type().is_file() {
                continue;
            }
            let name = entry.path().map_or_else(
                |_| "(unnamed)".to_string(),
                |path| path.to_string_lossy().into_owned(),
            );
            self.count_entry()?;
            let inner = self.read_entry(&mut entry)?;
            self.entry(&join(prefix, &name), &inner, depth)?;
        }
        Ok(())
    }

    /// Scans one entry, and opens it too when it is an archive.
    fn entry(&mut self, path: &str, bytes: &[u8], depth: u8) -> Result<(), Unread> {
        match self.scanner.scan(bytes) {
            Ok(results) => {
                for detection in verdict_of(&results) {
                    self.inside.detections.push((path.to_string(), detection));
                }
            }
            Err(yara_x::errors::ScanError::Timeout) => {
                self.inside
                    .unread
                    .push((path.to_string(), Unread::EngineTimeout));
            }
            Err(error) => self
                .inside
                .unread
                .push((path.to_string(), Unread::EngineError(error.to_string()))),
        }
        if let Some(kind) = kind_of(bytes) {
            self.compressed = self.compressed.saturating_add(bytes.len() as u64);
            if let Err(unread) = self.archive(kind, bytes, path, depth + 1) {
                // A limit stops everything; a damaged inner archive only
                // leaves that entry unread.
                let stops = !matches!(unread, Unread::Unreadable(_) | Unread::TooDeep);
                self.inside.unread.push((path.to_string(), unread.clone()));
                if stops {
                    return Err(unread);
                }
            }
        }
        Ok(())
    }

    /// Reads one entry whole, within every byte limit.
    fn read_entry(&mut self, reader: &mut dyn Read) -> Result<Vec<u8>, Unread> {
        let room = self
            .limits
            .entry_bytes
            .min(self.limits.total_bytes.saturating_sub(self.decompressed));
        let mut bytes = Vec::new();
        let mut buffer = [0u8; 64 * 1024];
        loop {
            self.check_time()?;
            let read = reader
                .read(&mut buffer)
                .map_err(|error| Unread::Unreadable(error.to_string()))?;
            if read == 0 {
                break;
            }
            if (bytes.len() + read) as u64 > room {
                return Err(Unread::TooLarge);
            }
            bytes.extend_from_slice(&buffer[..read]);
            self.decompressed += read as u64;
            if self.decompressed > self.compressed.max(1).saturating_mul(self.limits.ratio)
                && self.decompressed > 1024 * 1024
            {
                return Err(Unread::Ratio);
            }
        }
        Ok(bytes)
    }

    fn count_entry(&mut self) -> Result<(), Unread> {
        self.inside.entries += 1;
        if self.inside.entries > self.limits.entries {
            return Err(Unread::TooManyEntries);
        }
        Ok(())
    }

    fn check_time(&self) -> Result<(), Unread> {
        if self.started.elapsed() > self.limits.time {
            return Err(Unread::Timeout);
        }
        Ok(())
    }
}

fn join(prefix: &str, name: &str) -> String {
    if prefix.is_empty() {
        name.to_string()
    } else {
        format!("{prefix}!{name}")
    }
}
