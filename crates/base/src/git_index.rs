//! Reads the paths a git repository tracks, from its index file, without
//! running git. Format: gitformat-index(5), versions 2, 3 and 4.
//!
//! Anything this reader does not understand (split index, unknown version,
//! truncated file) is an error, and the caller keeps the folder.

use std::fs;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Tracked {
    /// Paths relative to the work tree, `/` between names. A sparse-index
    /// directory entry ends with `/`.
    paths: Vec<Vec<u8>>,
}

impl Tracked {
    /// True when `relative` (with `/`) is tracked, or holds a tracked path.
    pub(crate) fn covers(&self, relative: &[u8]) -> bool {
        let mut prefix = relative.to_vec();
        prefix.push(b'/');
        let start = self
            .paths
            .partition_point(|path| path.as_slice() < relative);
        self.paths[start..]
            .iter()
            .take_while(|path| path.starts_with(relative))
            .any(|path| path.as_slice() == relative || path.starts_with(&prefix))
            // A sparse directory entry that holds `relative`.
            || self
                .paths
                .iter()
                .any(|path| path.ends_with(b"/") && relative.starts_with(path))
    }
}

/// The work tree that holds `path`, and its git directory: the nearest
/// ancestor with a `.git` folder, or a `.git` file naming one.
pub(crate) fn repository_of(path: &Path) -> Result<Option<(PathBuf, PathBuf)>, String> {
    let mut cursor = Some(path);
    while let Some(folder) = cursor {
        let dot_git = folder.join(".git");
        match fs::symlink_metadata(&dot_git) {
            Ok(meta) if meta.is_dir() => return Ok(Some((folder.to_path_buf(), dot_git))),
            Ok(meta) if meta.is_file() => {
                let text = fs::read_to_string(&dot_git)
                    .map_err(|error| format!("{}: {error}", dot_git.display()))?;
                let named = text
                    .lines()
                    .find_map(|line| line.strip_prefix("gitdir:"))
                    .map(str::trim)
                    .ok_or_else(|| format!("{}: no gitdir line", dot_git.display()))?;
                let git_dir = if Path::new(named).is_absolute() {
                    PathBuf::from(named)
                } else {
                    folder.join(named)
                };
                return Ok(Some((folder.to_path_buf(), git_dir)));
            }
            Ok(_) => {
                return Err(format!(
                    "{}: neither a folder nor a file",
                    dot_git.display()
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("{}: {error}", dot_git.display())),
        }
        cursor = folder.parent();
    }
    Ok(None)
}

/// What the repository tracks. A repository without an index tracks nothing yet.
pub(crate) fn tracked(git_dir: &Path) -> Result<Tracked, String> {
    let index = git_dir.join("index");
    let bytes = match fs::read(&index) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return Ok(Tracked { paths: Vec::new() });
        }
        Err(error) => return Err(format!("{}: {error}", index.display())),
    };
    let hash_size = hash_size(git_dir)?;
    let mut paths =
        parse(&bytes, hash_size).map_err(|error| format!("{}: {error}", index.display()))?;
    paths.sort();
    Ok(Tracked { paths })
}

/// 20 bytes (SHA-1) unless the repository's config says SHA-256.
fn hash_size(git_dir: &Path) -> Result<usize, String> {
    let config = git_dir.join("config");
    let text = match fs::read_to_string(&config) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("{}: {error}", config.display())),
    };
    let sha256 = text.lines().any(|line| {
        let line: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        line.eq_ignore_ascii_case("objectformat=sha256")
    });
    Ok(if sha256 { 32 } else { 20 })
}

fn parse(bytes: &[u8], hash_size: usize) -> Result<Vec<Vec<u8>>, &'static str> {
    let mut reader = Reader { bytes, at: 0 };
    if reader.take(4)? != b"DIRC" {
        return Err("not a git index");
    }
    let version = reader.u32()?;
    if !(2..=4).contains(&version) {
        return Err("unknown index version");
    }
    let count = reader.u32()?;
    let mut paths = Vec::with_capacity(usize::try_from(count).unwrap_or(0).min(1 << 20));
    let mut previous: Vec<u8> = Vec::new();
    for _ in 0..count {
        let start = reader.at;
        // ctime, mtime (2 x 8), dev, ino, mode, uid, gid, size (6 x 4).
        reader.take(40)?;
        reader.take(hash_size)?;
        let flags = reader.u16()?;
        if flags & 0x4000 != 0 {
            if version < 3 {
                return Err("extended flag in a version 2 index");
            }
            reader.u16()?;
        }
        let path = if version == 4 {
            let remove = reader.varint()?;
            let suffix = reader.until_nul()?;
            let keep = previous
                .len()
                .checked_sub(usize::try_from(remove).map_err(|_| "bad prefix")?)
                .ok_or("bad prefix")?;
            let mut path = previous[..keep].to_vec();
            path.extend_from_slice(suffix);
            path
        } else {
            let name = reader.until_nul()?.to_vec();
            // 1 to 8 NUL bytes in all, so the entry ends on a multiple of 8.
            let length = reader.at - start;
            let padded = length.div_ceil(8) * 8;
            reader.take(padded - length)?;
            name
        };
        previous.clone_from(&path);
        paths.push(path);
    }
    // A split index keeps most entries in another file: not read here.
    let checksum_at = bytes.len().checked_sub(hash_size).ok_or("truncated")?;
    while reader.at + 8 <= checksum_at {
        let signature = reader.take(4)?;
        let size = usize::try_from(reader.u32()?).map_err(|_| "bad extension")?;
        if signature == b"link" {
            return Err("split index");
        }
        reader.take(size)?;
    }
    Ok(paths)
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], &'static str> {
        let end = self.at.checked_add(count).ok_or("truncated")?;
        let slice = self.bytes.get(self.at..end).ok_or("truncated")?;
        self.at = end;
        Ok(slice)
    }

    fn u32(&mut self) -> Result<u32, &'static str> {
        let raw = self.take(4)?;
        Ok(u32::from_be_bytes([raw[0], raw[1], raw[2], raw[3]]))
    }

    fn u16(&mut self) -> Result<u16, &'static str> {
        let raw = self.take(2)?;
        Ok(u16::from_be_bytes([raw[0], raw[1]]))
    }

    fn until_nul(&mut self) -> Result<&'a [u8], &'static str> {
        let rest = self.bytes.get(self.at..).ok_or("truncated")?;
        let end = rest.iter().position(|byte| *byte == 0).ok_or("truncated")?;
        let name = &rest[..end];
        self.at += end + 1;
        Ok(name)
    }

    /// The OFS_DELTA offset encoding (git's `decode_varint`).
    fn varint(&mut self) -> Result<u64, &'static str> {
        let mut byte = self.take(1)?[0];
        let mut value = u64::from(byte & 0x7f);
        while byte & 0x80 != 0 {
            value = value.checked_add(1).ok_or("bad varint")?;
            if value >> 57 != 0 {
                return Err("bad varint");
            }
            byte = self.take(1)?[0];
            value = (value << 7) + u64::from(byte & 0x7f);
        }
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry_v2(name: &[u8]) -> Vec<u8> {
        let mut entry = vec![0u8; 40 + 20];
        let flags = u16::try_from(name.len()).expect("short");
        entry.extend_from_slice(&flags.to_be_bytes());
        entry.extend_from_slice(name);
        let length = entry.len() + 1;
        entry.resize(length.div_ceil(8) * 8, 0);
        entry
    }

    #[test]
    fn version_2_paths_are_read_and_a_folder_with_one_is_covered() {
        let mut bytes = b"DIRC".to_vec();
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend(entry_v2(b"build/keep.txt"));
        bytes.extend(entry_v2(b"src/main.rs"));
        bytes.extend(vec![0u8; 20]);
        let mut paths = parse(&bytes, 20).expect("parse");
        paths.sort();
        let tracked = Tracked { paths };
        assert!(tracked.covers(b"build"));
        assert!(tracked.covers(b"src/main.rs"));
        assert!(!tracked.covers(b"target"));
        assert!(!tracked.covers(b"buil"));
        assert!(!tracked.covers(b"src/main"));
    }

    #[test]
    fn a_truncated_index_is_an_error() {
        let mut bytes = b"DIRC".to_vec();
        bytes.extend_from_slice(&2u32.to_be_bytes());
        bytes.extend_from_slice(&3u32.to_be_bytes());
        bytes.extend(entry_v2(b"a"));
        assert!(parse(&bytes, 20).is_err());
        assert!(parse(b"XXXX", 20).is_err());
    }

    #[test]
    fn the_varint_matches_git() {
        // 0x80 0x00 is 128 in git's offset encoding.
        let mut reader = Reader {
            bytes: &[0x80, 0x00, 0x05],
            at: 0,
        };
        assert_eq!(reader.varint(), Ok(128));
        assert_eq!(reader.varint(), Ok(5));
    }
}
