//! Universal (fat) Mach-O files inside an app bundle, and the room the
//! Intel part takes. Read only: the header of each file is read, nothing
//! is changed. Java class files share the fat magic number; they are told
//! apart by the slice count and by slices that must fit in the file.

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

const FAT_MAGIC: u32 = 0xcafe_babe;
const FAT_MAGIC_64: u32 = 0xcafe_babf;
pub(crate) const CPU_X86_64: u32 = 0x0100_0007;
pub(crate) const CPU_ARM64: u32 = 0x0100_000c;
/// No real universal file holds more slices than this; a Java class file
/// read the same way gives a much larger number.
const MAX_SLICES: u32 = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Slice {
    pub cpu: u32,
    pub size: u64,
}

fn be32(bytes: &[u8], at: usize) -> Option<u32> {
    bytes
        .get(at..at + 4)
        .and_then(|part| part.try_into().ok())
        .map(u32::from_be_bytes)
}

fn be64(bytes: &[u8], at: usize) -> Option<u64> {
    bytes
        .get(at..at + 8)
        .and_then(|part| part.try_into().ok())
        .map(u64::from_be_bytes)
}

/// The slices of a universal file, or `None` for any other file.
pub fn fat_slices(path: &Path) -> Option<Vec<Slice>> {
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() < 8 {
        return None;
    }
    let mut header = vec![0u8; 8 + 32 * MAX_SLICES as usize];
    let mut file = File::open(path).ok()?;
    let mut read = 0;
    while read < header.len() {
        match file.read(&mut header[read..]) {
            Ok(0) => break,
            Ok(count) => read += count,
            Err(_) => return None,
        }
    }
    // Keep only the bytes read; `read` never exceeds the buffer.
    header.resize(read, 0);
    let magic = be32(&header, 0)?;
    let wide = match magic {
        FAT_MAGIC => false,
        FAT_MAGIC_64 => true,
        _ => return None,
    };
    let count = be32(&header, 4)?;
    if count == 0 || count > MAX_SLICES {
        return None;
    }
    let entry = if wide { 32 } else { 20 };
    let mut slices = Vec::new();
    for index in 0..count as usize {
        let at = 8 + index * entry;
        let cpu = be32(&header, at)?;
        let (offset, size) = if wide {
            (be64(&header, at + 8)?, be64(&header, at + 16)?)
        } else {
            (
                u64::from(be32(&header, at + 8)?),
                u64::from(be32(&header, at + 12)?),
            )
        };
        if offset.checked_add(size)? > meta.len() {
            return None;
        }
        slices.push(Slice { cpu, size });
    }
    Some(slices)
}

/// A universal file that runs on Apple Silicon and also carries Intel code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntelPart {
    pub path: PathBuf,
    /// Bytes of the Intel slice.
    pub intel: u64,
}

/// Every file in `bundle` with both an Apple Silicon and an Intel slice.
/// Links are not followed.
pub fn intel_parts(bundle: &Path) -> Vec<IntelPart> {
    let mut found = Vec::new();
    let mut pending = vec![bundle.to_path_buf()];
    while let Some(folder) = pending.pop() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let path = entry.path();
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && let Some(slices) = fat_slices(&path)
                && slices.iter().any(|slice| slice.cpu == CPU_ARM64)
            {
                let intel: u64 = slices
                    .iter()
                    .filter(|slice| slice.cpu == CPU_X86_64)
                    .map(|slice| slice.size)
                    .sum();
                if intel > 0 {
                    found.push(IntelPart { path, intel });
                }
            }
        }
    }
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}
