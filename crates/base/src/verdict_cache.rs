//! The saved verdicts of the malware scan, so an unchanged file is not
//! scanned again. A verdict is kept only for the rules that gave it and for
//! the file exactly as it was: same size, same modification time, same
//! content hash. The cache holds paths and hashes, never file content.

use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::internal_files;

pub const VERDICT_FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerdictCache {
    pub format: u32,
    /// Hash of the compiled rules the verdicts come from.
    pub rules: String,
    /// By path.
    pub files: BTreeMap<String, CachedVerdict>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedVerdict {
    pub size: u64,
    /// Modification time, in nanoseconds since 1970.
    pub modified: u128,
    /// SHA-256 of the content, in lower-case hex.
    pub sha256: String,
    /// The verdict, as the scanner wrote it.
    pub verdict: String,
}

impl VerdictCache {
    pub fn empty(rules: &str) -> Self {
        Self {
            format: VERDICT_FORMAT,
            rules: rules.to_string(),
            files: BTreeMap::new(),
        }
    }
}

/// Saves the cache in one atomic write.
pub fn save_verdicts(path: &Path, cache: &VerdictCache) -> Result<(), String> {
    let text = serde_json::to_string(cache).map_err(|error| error.to_string())?;
    internal_files::rewrite_atomically(path, &text)
        .map_err(|error| format!("{}: {error}", path.display()))
}

/// The saved cache when it was made with `rules`; otherwise an empty one,
/// since verdicts of other rules say nothing about these.
pub fn load_verdicts(path: &Path, rules: &str) -> Result<VerdictCache, String> {
    let text =
        internal_files::read_text(path).map_err(|error| format!("{}: {error}", path.display()))?;
    if text.is_empty() {
        return Ok(VerdictCache::empty(rules));
    }
    let cache: VerdictCache =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", path.display()))?;
    if cache.format != VERDICT_FORMAT || cache.rules != rules {
        return Ok(VerdictCache::empty(rules));
    }
    Ok(cache)
}
