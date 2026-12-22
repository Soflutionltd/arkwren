use std::path::Path;

use crate::safety::Grant;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// How a candidate would be removed. The scan only proposes trash or a native
/// tool. Vault and permanent deletion are chosen later, by an explicit gesture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Disposal {
    Trash,
    Vault,
    Permanent,
    Native,
    /// Sealed with a key into the quarantine folder, for a detected threat.
    /// Files only; restored only with the same key.
    Quarantine,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileIdentity {
    pub device: u64,
    pub index: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Candidate {
    pub id: String,
    pub rule: String,
    pub risk: String,
    pub disposal: Disposal,
    pub restorable: bool,
    /// True only for a verified regenerable trash rule that the rule file
    /// itself marks as preselected. The scan never turns a candidate on.
    pub suggested: bool,
    pub path: Option<String>,
    pub tool: Option<String>,
    pub identity: Option<FileIdentity>,
    pub bytes: u64,
    pub modified: Option<SystemTime>,
    /// Root that proposed this path. Execution replays the path checks against it.
    pub scope: Option<String>,
    pub requires_closed: Vec<String>,
    /// Category of the rule that proposed it, such as `app` or `system`.
    pub category: String,
    pub directory: bool,
    /// File name inside the trash directory or the vault. The directory itself
    /// is chosen at execution. Permanent deletion and a native tool have none.
    pub destination_name: Option<String>,
    /// BLAKE3 for a quarantine file, empty for other files.
    /// Digest of everything a folder holds: each entry's
    /// place, kind, and for a file its size, date and number, for a link what
    /// it names. Anything added, removed or changed after the preview stops
    /// the action.
    pub contents: String,
    /// Set for a copy of a duplicate file: the action hashes it again and
    /// needs another copy, outside the selection, with the same content.
    pub duplicate: Option<DuplicateGuard>,
    /// What let this path be proposed: a rule's root, a folder the person
    /// chose (duplicates, build folders, installers), or a named browser
    /// history file. The checks before acting use the same grant.
    pub grant: Grant,
}

/// What the action checks before removing one copy of a duplicate file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGuard {
    /// BLAKE3 of the whole content, hexadecimal.
    pub hash: String,
    /// The other copies, by path.
    pub copies: Vec<String>,
}

/// One entry of a folder, as the scan and the check before acting both see
/// it. `None` when its date cannot be read: the folder is then kept.
pub(crate) fn tree_entry(
    folder: &Path,
    entry: &Path,
    meta: &std::fs::Metadata,
) -> Option<(Vec<u8>, Vec<u8>)> {
    let place = entry.strip_prefix(folder).ok()?;
    let mut payload = Vec::new();
    if meta.file_type().is_symlink() {
        payload.push(b'l');
        payload.extend(
            std::fs::read_link(entry)
                .ok()?
                .as_os_str()
                .as_encoded_bytes(),
        );
    } else if meta.is_dir() {
        payload.push(b'd');
    } else {
        payload.push(b'f');
        payload.extend(meta.len().to_le_bytes());
        let since = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
        payload.extend(since.as_nanos().to_le_bytes());
        #[cfg(unix)]
        payload.extend(std::os::unix::fs::MetadataExt::ino(meta).to_le_bytes());
    }
    Some((place.as_os_str().as_encoded_bytes().to_vec(), payload))
}

/// Same digest for the scan and for the check before acting.
pub(crate) fn tree_digest(mut entries: Vec<(Vec<u8>, Vec<u8>)>) -> String {
    entries.sort();
    let mut hasher = blake3::Hasher::new();
    hasher.update(b"tree-v1");
    for (place, payload) in entries {
        hasher.update(&(place.len() as u64).to_le_bytes());
        hasher.update(&place);
        hasher.update(&(payload.len() as u64).to_le_bytes());
        hasher.update(&payload);
    }
    hasher.finalize().to_hex().to_string()
}

/// A cleanup plan. The candidate list is readable and not replaceable.
///
/// ```compile_fail
/// fn sneak(plan: &mut base::Plan) {
///     plan.candidates.clear();
/// }
/// ```
#[derive(Debug)]
pub struct Plan {
    pub id: String,
    pub created_at: SystemTime,
    pub expires_at: SystemTime,
    candidates: Vec<Candidate>,
    digest: [u8; 32],
    key: [u8; 32],
    consumed: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DisposalError {
    UnknownCandidate,
    NativeSeparate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenError {
    EmptySelection,
    DuplicateCandidate,
    UnknownCandidate,
    /// The selection holds every copy of a duplicate file: one must stay.
    LastCopy,
    Expired,
    Reused,
    NotAuthentic,
}

impl Candidate {
    /// A code that stays the same from one scan to the next for the same
    /// rule and the same path (or tool). `id` changes with every scan, so
    /// that each action gets its own receipt.
    pub fn code(&self) -> String {
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"item-v1\0");
        hasher.update(self.rule.as_bytes());
        hasher.update(&[0]);
        hasher.update(
            self.path
                .as_deref()
                .or(self.tool.as_deref())
                .unwrap_or("")
                .as_bytes(),
        );
        hasher.finalize().to_hex().as_str().to_string()
    }
}

impl Plan {
    /// What the plan shows, independent of the ids of this scan: the same
    /// items, sizes, dates, contents and destinations give the same text.
    /// A later scan with the same fingerprint found exactly what was shown.
    pub fn fingerprint(&self) -> String {
        self.fingerprint_with("")
    }

    /// The fingerprint, bound to choices made outside the plan that change
    /// where the items go (such as the system trash or a folder).
    pub fn fingerprint_with(&self, context: &str) -> String {
        let mut lines: Vec<String> = self
            .candidates
            .iter()
            .map(|candidate| {
                let modified = candidate
                    .modified
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map_or(0, |duration| duration.as_nanos());
                let identity = candidate
                    .identity
                    .map(|identity| format!("{}:{}", identity.device, identity.index))
                    .unwrap_or_default();
                format!(
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
                    candidate.code(),
                    disposal_name(candidate.disposal),
                    candidate.bytes,
                    modified,
                    identity,
                    u8::from(candidate.directory),
                    candidate.risk,
                    candidate.contents,
                    u8::from(candidate.suggested),
                    candidate.category,
                    candidate.requires_closed.join(","),
                    candidate
                        .duplicate
                        .as_ref()
                        .map(|guard| guard.hash.as_str())
                        .unwrap_or(""),
                )
            })
            .collect();
        lines.sort();
        let mut hasher = blake3::Hasher::new();
        hasher.update(b"plan-v1\0");
        hasher.update(context.as_bytes());
        hasher.update(&[0]);
        for line in &lines {
            hasher.update(line.as_bytes());
        }
        hasher.finalize().to_hex().as_str().to_string()
    }

    pub(crate) fn new(
        created_at: SystemTime,
        expires_at: SystemTime,
        mut candidates: Vec<Candidate>,
        key: [u8; 32],
    ) -> Self {
        candidates.sort_by(|left, right| left.id.cmp(&right.id));
        for candidate in &mut candidates {
            let name = relative_destination(candidate);
            candidate.destination_name = name;
        }
        let digest = digest_of(&candidates);
        let id = blake3::hash(&digest).to_hex().as_str().to_string();
        Self {
            id,
            created_at,
            expires_at,
            candidates,
            digest,
            key,
            consumed: false,
        }
    }

    /// Read the list. The list, the digest and the key cannot be replaced
    /// from outside this crate.
    pub fn candidates(&self) -> &[Candidate] {
        &self.candidates
    }

    /// Plan::new sorts the immutable candidate IDs once, before signing.
    pub(crate) fn by_id(&self, id: &str) -> Option<&Candidate> {
        let index = self
            .candidates
            .partition_point(|item| item.id.as_str() < id);
        self.candidates.get(index).filter(|item| item.id == id)
    }

    pub fn digest(&self) -> &[u8; 32] {
        &self.digest
    }

    /// True when the stored digest is still the digest of the current list.
    pub(crate) fn contents_match(&self) -> bool {
        digest_of(&self.candidates) == self.digest
    }

    /// Choose trash, vault or permanent deletion before issuing a token.
    /// Stores the relative destination name and rebuilds the digest, so a
    /// token issued earlier no longer matches.
    pub fn set_disposal(&mut self, id: &str, disposal: Disposal) -> Result<(), DisposalError> {
        if disposal == Disposal::Native {
            return Err(DisposalError::NativeSeparate);
        }
        let Some(candidate) = self
            .candidates
            .iter_mut()
            .find(|candidate| candidate.id == id)
        else {
            return Err(DisposalError::UnknownCandidate);
        };
        if candidate.disposal == Disposal::Native {
            return Err(DisposalError::NativeSeparate);
        }
        candidate.disposal = disposal;
        if disposal == Disposal::Permanent {
            candidate.restorable = false;
        }
        let name = relative_destination(candidate);
        candidate.destination_name = name;
        self.digest = digest_of(&self.candidates);
        Ok(())
    }

    /// Opaque token for this exact set of candidate ids. The interface does
    /// not have the key, so it cannot mint a token for a different selection.
    pub fn issue_token(&self, selection: &[String]) -> Result<String, TokenError> {
        let selection = normalize_selection(self, selection)?;
        let mac = blake3::keyed_hash(
            &self.key,
            &payload(&self.digest, &selection, self.expires_at),
        );
        Ok(mac.to_hex().as_str().to_string())
    }

    /// Same checks as [`Plan::consume`], without spending the token.
    /// Simulation uses this. Applying the plan uses `consume`.
    pub fn authenticate(
        &self,
        token: &str,
        selection: &[String],
        now: SystemTime,
    ) -> Result<(), TokenError> {
        let selection = normalize_selection(self, selection)?;
        if now >= self.expires_at {
            return Err(TokenError::Expired);
        }
        if self.consumed {
            return Err(TokenError::Reused);
        }
        let expected = blake3::keyed_hash(
            &self.key,
            &payload(&self.digest, &selection, self.expires_at),
        );
        let provided = blake3::Hash::from_hex(token).map_err(|_| TokenError::NotAuthentic)?;
        if provided != expected {
            return Err(TokenError::NotAuthentic);
        }
        Ok(())
    }

    /// Checks expiry, single use, and that the token was issued for this plan
    /// and this selection. A token from another plan, or for other ids, is
    /// rejected. The second successful call is rejected as well.
    pub fn consume(
        &mut self,
        token: &str,
        selection: &[String],
        now: SystemTime,
    ) -> Result<(), TokenError> {
        self.authenticate(token, selection, now)?;
        self.consumed = true;
        Ok(())
    }
}

fn normalize_selection(plan: &Plan, selection: &[String]) -> Result<Vec<String>, TokenError> {
    if selection.is_empty() {
        return Err(TokenError::EmptySelection);
    }
    let mut ids = selection.to_vec();
    ids.sort();
    if ids.windows(2).any(|pair| pair[0] == pair[1]) {
        return Err(TokenError::DuplicateCandidate);
    }
    for id in &ids {
        if plan.by_id(id).is_none() {
            return Err(TokenError::UnknownCandidate);
        }
    }
    let chosen_paths: std::collections::HashSet<&str> = plan
        .candidates
        .iter()
        .filter(|candidate| ids.binary_search(&candidate.id).is_ok())
        .filter_map(|candidate| candidate.path.as_deref())
        .collect();
    for candidate in &plan.candidates {
        if let Some(guard) = &candidate.duplicate
            && ids.binary_search(&candidate.id).is_ok()
            && guard
                .copies
                .iter()
                .all(|copy| chosen_paths.contains(copy.as_str()))
        {
            return Err(TokenError::LastCopy);
        }
    }
    Ok(ids)
}

fn payload(digest: &[u8; 32], selection: &[String], expires_at: SystemTime) -> Vec<u8> {
    let mut bytes = digest.to_vec();
    for id in selection {
        bytes.push(0);
        bytes.extend(id.as_bytes());
    }
    let secs = expires_at
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    bytes.extend(secs.to_le_bytes());
    bytes
}

fn digest_of(candidates: &[Candidate]) -> [u8; 32] {
    let mut encoded = Vec::new();
    for candidate in candidates {
        let modified = candidate
            .modified
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|duration| duration.as_secs())
            .unwrap_or(0);
        let identity = match candidate.identity {
            Some(identity) => format!("{}:{}", identity.device, identity.index),
            None => String::new(),
        };
        let duplicate = candidate
            .duplicate
            .as_ref()
            .map(|guard| format!("{}:{}", guard.hash, guard.copies.join("\u{1}")))
            .unwrap_or_default();
        let duplicate = format!("{duplicate}\t{}", grant_code(candidate.grant));
        let line = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            candidate.id,
            candidate.rule,
            candidate.risk,
            disposal_name(candidate.disposal),
            candidate.path.as_deref().unwrap_or(""),
            candidate.tool.as_deref().unwrap_or(""),
            identity,
            candidate.bytes,
            modified,
            candidate.scope.as_deref().unwrap_or(""),
            candidate.requires_closed.join(","),
            candidate.category,
            u8::from(candidate.directory),
            candidate.destination_name.as_deref().unwrap_or(""),
            candidate.contents,
            duplicate,
        );
        encoded.extend(line.as_bytes());
    }
    *blake3::hash(&encoded).as_bytes()
}

fn grant_code(grant: Grant) -> u8 {
    match grant {
        Grant::Rule => 0,
        Grant::Chosen => 1,
        Grant::Trace => 2,
        Grant::App => 3,
    }
}

fn relative_destination(candidate: &Candidate) -> Option<String> {
    match candidate.disposal {
        Disposal::Permanent | Disposal::Native => None,
        Disposal::Trash | Disposal::Vault | Disposal::Quarantine => {
            let stem = candidate
                .path
                .as_deref()
                .and_then(|path| Path::new(path).file_name())
                .and_then(|name| name.to_str())
                .filter(|name| plain_component(name))
                .unwrap_or("item");
            let suffix = if candidate.disposal == Disposal::Quarantine {
                ".quarantined"
            } else {
                ""
            };
            Some(format!("{}-{stem}{suffix}", candidate.id))
        }
    }
}

fn plain_component(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains(['/', '\\', ':', '\0', '\t', '\n', '\r'])
        && !name.chars().any(|character| character.is_control())
}

fn disposal_name(disposal: Disposal) -> &'static str {
    match disposal {
        Disposal::Trash => "trash",
        Disposal::Vault => "vault",
        Disposal::Permanent => "permanent",
        Disposal::Native => "native",
        Disposal::Quarantine => "quarantine",
    }
}

pub(crate) fn candidate_id(rule: &str, target: &str) -> String {
    // The same path cleaned again must not reuse the previous receipt. A
    // counter covers two actions in the same nanosecond. The path and the
    // inode are not part of what makes the id unique.
    static TICK: AtomicU64 = AtomicU64::new(0);
    let tick = TICK.fetch_add(1, Ordering::Relaxed);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut hasher = blake3::Hasher::new();
    hasher.update(rule.as_bytes());
    hasher.update(&[0]);
    hasher.update(target.as_bytes());
    hasher.update(&[0]);
    hasher.update(&tick.to_le_bytes());
    hasher.update(&nanos.to_le_bytes());
    hasher.update(&std::process::id().to_le_bytes());
    hasher.finalize().to_hex()[..32].to_string()
}
