//! The only place that may move or delete a file of the person using the app.
//!
//! Simulation and application share this function. Simulation stops before the
//! move. A token is checked in both cases and spent only when applying.
//!
//! System trash on macOS and Windows is reached by a path. The checks run
//! again immediately before that call, and the file's identity is read at the
//! destination afterwards. The gap between the last check and the system call
//! remains. A vault move and a restore do not use that gap: on Unix they use
//! `renameat` from a directory opened without following links, and on Windows
//! they rename the already opened handle.
//!
//! If the destination's identity is not the file we moved, the rest of the
//! plan stops and the receipt says why.

use std::fs::{self, File, FileTimes};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::internal_files;
use crate::plan::{Candidate, Disposal, FileIdentity, Plan, TokenError, file_identity};
use crate::safety::{
    BackupOutcome, OsKind, PathReview, action_allowed_after_backup, host_os, inspect_path,
    nested_mount_blocks, protected_place,
};

const JOURNAL_ROTATE_AT: u64 = 1024 * 1024;
const WALK_LIMIT: u64 = 100_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppState {
    Closed,
    Running,
    Unknown,
}

pub struct ExecuteOptions<'a> {
    pub simulate: bool,
    pub now: SystemTime,
    pub home: &'a str,
    pub exclusions: &'a [&'a str],
    /// Directory used when `system_trash` is false. Tests pass a folder inside
    /// their temporary jail. This function never chooses the real home.
    pub trash_dir: &'a Path,
    /// When true, macOS uses the system trash, Windows uses the recycle bin,
    /// and Linux uses the FreeDesktop trash under `trash_dir`.
    pub system_trash: bool,
    pub vault_dir: &'a Path,
    pub journal_path: &'a Path,
    pub permanent_confirmed: bool,
    pub retention: std::time::Duration,
    pub app_state: &'a dyn Fn(&str) -> AppState,
    /// Where sealed threats go, and the key that seals them. Without it a
    /// quarantine candidate is kept.
    pub quarantine: Option<Quarantine<'a>>,
}

#[derive(Clone, Copy)]
pub struct Quarantine<'a> {
    pub dir: &'a Path,
    pub key: &'a [u8; 32],
}

impl std::fmt::Debug for Quarantine<'_> {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // The key is never printed.
        formatter
            .debug_struct("Quarantine")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

#[derive(Debug)]
pub enum ExecuteError {
    Token(TokenError),
    Journal(io::Error),
}

impl std::fmt::Display for ExecuteError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Token(error) => write!(formatter, "confirmation refused: {error:?}"),
            Self::Journal(error) => write!(formatter, "journal: {error}"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReceiptEntry {
    pub id: String,
    pub rule: String,
    pub path: String,
    pub bytes: u64,
    pub disposal: String,
    pub result: String,
    pub reason: Option<String>,
    pub destination: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub entries: Vec<ReceiptEntry>,
    pub stopped: bool,
    /// The caller asked to stop: the item in progress was finished and its
    /// receipt written, the items after it were not touched.
    pub interrupted: bool,
}

/// One past result, as the history shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HistoryEntry {
    /// Seconds since the Unix epoch.
    pub at: u64,
    pub entry: ReceiptEntry,
}

#[derive(Debug)]
pub enum RestoreError {
    Missing,
    WouldOverwrite,
    NotIdentical,
    /// The key is present and the receipt does not match it.
    Altered,
    /// The key file is gone. Restoration needs a separate confirmation.
    Unsealed,
    /// The path is outside the scope that was accepted, or the confirmation
    /// does not repeat the origin and the destination.
    Refused,
    /// An intention is still open and the file has not been found.
    Unconfirmed,
    /// A quarantined file opens only with its key.
    NeedsKey,
    Io(io::Error),
}

impl std::fmt::Display for RestoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Missing => write!(formatter, "nothing to restore"),
            Self::WouldOverwrite => write!(formatter, "a file is already at the original path"),
            Self::NotIdentical => write!(formatter, "restored file does not match the receipt"),
            Self::Altered => write!(formatter, "the receipt was altered"),
            Self::Unsealed => write!(formatter, "the receipt key is missing"),
            Self::Refused => write!(formatter, "the original path is not allowed"),
            Self::Unconfirmed => write!(formatter, "the move is not confirmed"),
            Self::NeedsKey => write!(formatter, "the quarantine key is needed"),
            Self::Io(error) => write!(formatter, "{error}"),
        }
    }
}

/// Apply or simulate `selection`. Simulation does not spend the token and
/// does not move anything. Application spends the token before the first move.
pub fn execute(
    plan: &mut Plan,
    token: &str,
    selection: &[String],
    options: &ExecuteOptions<'_>,
) -> Result<Report, ExecuteError> {
    execute_until(plan, token, selection, options, &|| false)
}

/// Same as [`execute`]. `stop` is asked before each item: once it answers
/// true, the run ends there and the report says it was interrupted.
pub fn execute_until(
    plan: &mut Plan,
    token: &str,
    selection: &[String],
    options: &ExecuteOptions<'_>,
    stop: &dyn Fn() -> bool,
) -> Result<Report, ExecuteError> {
    let _lock = lock_journal(options.journal_path).map_err(ExecuteError::Journal)?;
    prepare_journal(options.journal_path, options.home).map_err(ExecuteError::Journal)?;
    reconcile_unlocked(options.journal_path, options.home).map_err(ExecuteError::Journal)?;
    if !options.simulate {
        finish_leftovers(options.journal_path).map_err(ExecuteError::Journal)?;
    }
    // The token covers the list as it was when the token was issued. A later
    // change of disposal, or any other change of that list, is refused here.
    if !plan.contents_match() {
        return Err(ExecuteError::Token(TokenError::NotAuthentic));
    }
    if options.simulate {
        plan.authenticate(token, selection, options.now)
            .map_err(ExecuteError::Token)?;
    } else {
        plan.consume(token, selection, options.now)
            .map_err(ExecuteError::Token)?;
    }
    let mut report = Report {
        entries: Vec::new(),
        stopped: false,
        interrupted: false,
    };
    let selected_paths: std::collections::HashSet<String> = plan
        .candidates()
        .iter()
        .filter(|candidate| selection.contains(&candidate.id))
        .filter_map(|candidate| candidate.path.clone())
        .collect();
    for id in selection {
        if stop() {
            report.interrupted = true;
            break;
        }
        let Some(candidate) = plan
            .candidates()
            .iter()
            .find(|candidate| candidate.id == *id)
        else {
            continue;
        };
        let entry = act_on(candidate, options, &selected_paths)?;
        let stopped = entry.result == "aborted";
        // An unconfirmed system-trash move keeps the intention open so the
        // next run can look again. A closing line would hide it forever.
        // A simulation changes nothing, so it leaves no line in the history.
        if !options.simulate && entry.reason.as_deref() != Some("trash-unconfirmed") {
            append_entry(options, &entry, candidate)?;
        }
        report.entries.push(entry);
        if stopped {
            report.stopped = true;
            break;
        }
    }
    trim_journal(options).map_err(ExecuteError::Journal)?;
    Ok(report)
}

/// Only one run reads and writes the journal at a time: two runs rewriting it
/// together would drop each other's lines. The lock is released when the
/// returned file is dropped, or by the system if the program ends.
///
/// A folder that cannot take the lock file because it is read-only cannot
/// take a rewritten journal either: no line can be lost there, and a restore
/// must still bring the file back. Only that case goes on without the lock.
fn lock_journal(path: &Path) -> io::Result<Option<File>> {
    let mut name = path
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".lock");
    let lock_path = path.with_file_name(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let opened = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .append(true)
        .open(&lock_path);
    let file = match opened {
        Ok(file) => file,
        Err(error) if read_only_folder(&error, &lock_path) => return Ok(None),
        Err(error) => return Err(error),
    };
    file.lock()?;
    Ok(Some(file))
}

fn read_only_folder(error: &io::Error, lock_path: &Path) -> bool {
    if error.kind() == io::ErrorKind::ReadOnlyFilesystem {
        return true;
    }
    let absent = matches!(
        fs::symlink_metadata(lock_path),
        Err(ref missing) if missing.kind() == io::ErrorKind::NotFound
    );
    error.kind() == io::ErrorKind::PermissionDenied
        && absent
        && lock_path
            .parent()
            .and_then(|folder| fs::metadata(folder).ok())
            .is_some_and(|meta| meta.permissions().readonly())
}

/// Every result written so far, oldest first: the older copy of the journal,
/// the journal, then the receipts kept for restoring. Intentions are left out.
pub fn history(journal_path: &Path) -> io::Result<Vec<HistoryEntry>> {
    let rotated = internal_files::rotated_path(journal_path);
    let receipts = receipts_path(journal_path);
    let mut seen = std::collections::HashSet::new();
    let mut entries = Vec::new();
    for path in [&rotated, journal_path, &receipts] {
        let text = internal_files::read_text(path)?;
        for line in text.lines().filter(|line| !line.is_empty()) {
            let Ok(record) = serde_json::from_str::<JournalLine>(line) else {
                continue;
            };
            if record.result == "intended"
                || !seen.insert((record.at, record.id.clone(), record.result.clone()))
            {
                continue;
            }
            entries.push(HistoryEntry {
                at: record.at,
                entry: ReceiptEntry {
                    id: record.id,
                    rule: record.rule,
                    path: record.path,
                    bytes: record.bytes,
                    disposal: record.disposal,
                    result: record.result,
                    reason: record.reason,
                    destination: record.destination,
                },
            });
        }
    }
    entries.sort_by_key(|entry| entry.at);
    Ok(entries)
}

pub fn erase_journal(path: &Path) -> io::Result<()> {
    let _lock = lock_journal(path)?;
    internal_files::erase(path)?;
    internal_files::erase(&receipts_path(path))?;
    internal_files::erase_one(&key_path(path))
}

pub fn restore(journal_path: &Path, id: &str, home: &str) -> Result<ReceiptEntry, RestoreError> {
    finish_restore(journal_path, id, None, home, None, None)
}

/// Restore an item, quarantined or not. A quarantined file opens only with
/// the key that sealed it, and only for its own receipt and path.
pub fn restore_quarantined(
    journal_path: &Path,
    id: &str,
    home: &str,
    key: &[u8; 32],
) -> Result<ReceiptEntry, RestoreError> {
    finish_restore(journal_path, id, None, home, Some(key), None)
}

/// Restore when the key file is gone. `origin` and `destination` must be the
/// paths shown to the person. A present key is still checked: this does not
/// accept an altered receipt. The seal shows that a line changed. It does not
/// stop a program running as the same user, because that program can read the key.
///
/// `home` is the home the caller shows. The home and the scope stored on the
/// line are not trusted: without the key, they prove nothing.
pub fn restore_acknowledged(
    journal_path: &Path,
    id: &str,
    origin: &str,
    destination: &str,
    home: &str,
) -> Result<ReceiptEntry, RestoreError> {
    finish_restore(
        journal_path,
        id,
        Some((origin, destination)),
        home,
        None,
        None,
    )
}

/// Sign every line again with the key already on disk.
/// Anyone who can read the key can do this. The seal detects a change.
pub fn reseal_journal(path: &Path) -> io::Result<()> {
    let _lock = lock_journal(path)?;
    let key = match read_key(path)? {
        KeyFile::Present(key) => key,
        KeyFile::Absent => {
            return Err(io::Error::other("receipt key is missing"));
        }
    };
    let text = internal_files::read_text(path)?;
    let mut sealed = String::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let parsed: JournalLine = serde_json::from_str(line).map_err(io::Error::other)?;
        sealed.push_str(&sealed_text(&parsed, &key)?);
        sealed.push('\n');
    }
    internal_files::rewrite_atomically(path, &sealed)
}

pub(crate) fn restore_reviewed(
    path: &Path,
    entry: &ReceiptEntry,
    home: &str,
) -> Result<ReceiptEntry, RestoreError> {
    finish_restore(path, &entry.id, None, home, None, Some(entry))
}

fn finish_restore(
    journal_path: &Path,
    id: &str,
    shown: Option<(&str, &str)>,
    home: &str,
    quarantine_key: Option<&[u8; 32]>,
    reviewed: Option<&ReceiptEntry>,
) -> Result<ReceiptEntry, RestoreError> {
    let _lock = lock_journal(journal_path).map_err(RestoreError::Io)?;
    reconcile_unlocked(journal_path, home).map_err(RestoreError::Io)?;
    let Some(record) = latest_moved(journal_path, id)? else {
        return open_or_missing(journal_path, id);
    };
    if let Some(e) = reviewed
        && (e.path != record.path
            || e.destination != record.destination
            || e.bytes != record.bytes
            || e.disposal != record.disposal
            || e.rule != record.rule
            || e.result != record.result)
    {
        return Err(RestoreError::Refused);
    }
    let sealed = match read_key(journal_path).map_err(RestoreError::Io)? {
        KeyFile::Present(key) => {
            if !mac_matches(&record, &key).map_err(RestoreError::Io)? {
                return Err(RestoreError::Altered);
            }
            true
        }
        KeyFile::Absent => {
            let Some((origin, destination)) = shown else {
                return Err(RestoreError::Unsealed);
            };
            if origin != record.path || record.destination.as_deref() != Some(destination) {
                return Err(RestoreError::Refused);
            }
            false
        }
    };
    if let Some((origin, destination)) = shown
        && (origin != record.path || record.destination.as_deref() != Some(destination))
    {
        return Err(RestoreError::Refused);
    }
    // A signed scope is part of the receipt. An unsigned line's scope was
    // written by whoever edited the file, so it is not a proof.
    if sealed && !origin_allowed(&record) {
        return Err(RestoreError::Refused);
    }
    if !ancestors_are_plain(Path::new(&record.path))
        || protected_place(host_os(), home, &record.path)
    {
        return Err(RestoreError::Refused);
    }
    let destination = PathBuf::from(record.destination.clone().unwrap_or_default());
    let original = PathBuf::from(&record.path);
    if fs::symlink_metadata(&original).is_ok() {
        return Err(RestoreError::WouldOverwrite);
    }
    let Some(parent) = original.parent() else {
        return Err(RestoreError::Io(io::Error::other("original has no parent")));
    };
    let Some(name) = original.file_name() else {
        return Err(RestoreError::Io(io::Error::other("original has no name")));
    };
    if fs::symlink_metadata(&destination).is_err() {
        return Err(RestoreError::Missing);
    }
    // The disk number is only meaningful during the run that moved the file.
    // A later restore compares the inode, the size, the date and the type.
    // A different inode needs the content hash. Doubt does not move the file.
    if !receipt_matches(&destination, &record).map_err(RestoreError::Io)? {
        return Err(RestoreError::NotIdentical);
    }
    let quarantined = record.disposal == disposal_label(Disposal::Quarantine);
    let quarantine_key = match (quarantined, quarantine_key) {
        (true, None) => return Err(RestoreError::NeedsKey),
        (true, Some(key)) => Some(key),
        (false, _) => None,
    };
    let expected = file_identity(&destination).map_err(RestoreError::Io)?;
    let created = recreate_parents(parent, home)?;
    let moved = match quarantine_key {
        Some(key) => unseal_back(&destination, &record, key, &original, parent, name),
        None => move_back(&destination, &original, parent, name, expected),
    };
    if moved.is_err() {
        // Only the folders made for this restore are taken away, deepest
        // first. `remove_dir` leaves a folder that something else filled.
        for directory in created.iter().rev() {
            if fs::remove_dir(directory).is_err() {
                break;
            }
        }
    }
    moved?;
    // The item left the Linux trash: its description goes too, or the
    // desktop would list a file that is no longer there.
    #[cfg(all(unix, not(target_os = "macos")))]
    if record.disposal == disposal_label(Disposal::Trash)
        && let Some(info) = linux_trash_info(&destination)
    {
        let _ = fs::remove_file(info);
    }
    // The date is set before the mode and the read-only attribute. Opening
    // for write after either of those is refused, and the file would already
    // be back while the receipt stayed open.
    if let Some(modified_ns) = record.modified_ns {
        set_modified_ns(&original, modified_ns).map_err(RestoreError::Io)?;
    }
    if let Some(mode) = record.mode {
        set_mode(&original, mode).map_err(RestoreError::Io)?;
    }
    if record.readonly == Some(true) {
        set_readonly(&original, true).map_err(RestoreError::Io)?;
    }
    let mode_now = current_mode(&original).map_err(RestoreError::Io)?;
    let modified_now = current_modified_ns(&original).map_err(RestoreError::Io)?;
    if record.modified_ns.is_some() && modified_now != record.modified_ns
        || record.mode.is_some() && mode_now != record.mode
    {
        return Err(RestoreError::NotIdentical);
    }
    // A quarantine receipt holds the hash of the sealed copy: the original
    // bytes were checked against the seal before the file came back.
    if record.content.is_some() && !quarantined {
        let hash = content_hash(&original).map_err(RestoreError::Io)?;
        if hash.as_deref() != record.content.as_deref() {
            return Err(RestoreError::NotIdentical);
        }
    }
    // The file is already back. Failing here would report a restore that worked.
    let _ = purge_receipts(journal_path);
    // The history shows the restore. The file is back either way: a line that
    // cannot be written is reported in the reason, not as a failed restore.
    let mut done = record.clone();
    done.at = unix_seconds(SystemTime::now());
    done.result = "restored".to_string();
    done.reason = None;
    done.holder_device = None;
    done.mac = None;
    let reason = write_journal_line(journal_path, &done)
        .err()
        .map(|error| format!("history-not-written: {error}"));
    Ok(ReceiptEntry {
        id: record.id,
        rule: record.rule,
        path: record.path,
        bytes: record.bytes,
        disposal: record.disposal,
        result: "restored".to_string(),
        reason,
        destination: record.destination,
    })
}

/// Make the folders missing above the original path, from the top down.
/// The original path already passed the protected places, so its ancestors
/// are lexically clean. Each folder made must be strictly inside the home
/// folder. A protected root such as `~/.cache` is refused as a target of
/// deletion; making it again, empty, removes nothing. An ancestor that exists
/// must be a plain folder. `create_dir` never follows a
/// link that appears in between: it fails on any existing name, and the move
/// opens every folder again without following links.
fn recreate_parents(parent: &Path, home: &str) -> Result<Vec<PathBuf>, RestoreError> {
    let mut missing = Vec::new();
    let mut cursor = parent.to_path_buf();
    loop {
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.is_dir() => break,
            Ok(_) => {
                return Err(RestoreError::Io(io::Error::new(
                    io::ErrorKind::NotADirectory,
                    "an ancestor of the original path is not a folder",
                )));
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {
                missing.push(cursor.clone());
                if !cursor.pop() || cursor.as_os_str().is_empty() {
                    return Err(RestoreError::Refused);
                }
            }
            Err(error) => return Err(RestoreError::Io(error)),
        }
    }
    let home_path = crate::safety::logical::parse(host_os(), home);
    for directory in &missing {
        let Some(text) = directory.to_str() else {
            return Err(RestoreError::Refused);
        };
        let logical = crate::safety::logical::parse(host_os(), text);
        if !crate::safety::logical::strictly_inside(&home_path, &logical) {
            return Err(RestoreError::Refused);
        }
    }
    let mut created = Vec::new();
    for directory in missing.into_iter().rev() {
        if let Err(error) = fs::create_dir(&directory) {
            for made in created.iter().rev() {
                if fs::remove_dir(made).is_err() {
                    break;
                }
            }
            return Err(RestoreError::Io(error));
        }
        created.push(directory);
    }
    Ok(created)
}

fn move_back(
    destination: &Path,
    original: &Path,
    parent: &Path,
    name: &std::ffi::OsStr,
    expected: FileIdentity,
) -> Result<(), RestoreError> {
    match move_tree(destination, parent, name, expected) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            // Copy beside the origin, then rename onto it without replacing.
            // Writing the origin in place would leave a short file if the disk
            // fills, and emptying a file the app just recreated.
            match install_verified_copy(destination, original) {
                Ok(()) => {}
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                    return Err(RestoreError::WouldOverwrite);
                }
                Err(error) => return Err(RestoreError::Io(error)),
            }
            // The file is already back. A leftover copy in the trash is not a
            // failed restore.
            let _ = delete_tree(destination);
        }
        Err(error) => return Err(RestoreError::Io(error)),
    }
    Ok(())
}

fn act_on(
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    selected_paths: &std::collections::HashSet<String>,
) -> Result<ReceiptEntry, ExecuteError> {
    if candidate.disposal == Disposal::Native {
        return Ok(entry(
            candidate,
            "kept",
            Some("native-separate".to_string()),
            None,
        ));
    }
    if candidate.disposal == Disposal::Permanent && !options.permanent_confirmed {
        return Ok(entry(
            candidate,
            "kept",
            Some("second-confirmation".to_string()),
            None,
        ));
    }
    let Some(path_text) = candidate.path.as_deref() else {
        return Ok(entry(candidate, "kept", Some("no-path".to_string()), None));
    };
    // Nobody can tell whether the program that owns these files is running.
    if crate::rules::needs_closed_apps(&candidate.category) && candidate.requires_closed.is_empty()
    {
        return Ok(entry(
            candidate,
            "kept",
            Some("app-unknown".to_string()),
            None,
        ));
    }
    for app in &candidate.requires_closed {
        match (options.app_state)(app) {
            AppState::Closed => {}
            AppState::Running => {
                return Ok(entry(candidate, "kept", Some("app-open".to_string()), None));
            }
            AppState::Unknown => {
                return Ok(entry(
                    candidate,
                    "kept",
                    Some("app-unknown".to_string()),
                    None,
                ));
            }
        }
    }
    let path = Path::new(path_text);
    let Some(scope) = candidate.scope.as_deref() else {
        return Ok(entry(candidate, "kept", Some("no-scope".to_string()), None));
    };
    if let Some(reason) = replay(path_text, scope, options, candidate.grant) {
        return Ok(entry(candidate, "kept", Some(reason), None));
    }
    if let Some(reason) = still_the_same(path, candidate) {
        return Ok(entry(candidate, "kept", Some(reason), None));
    }
    if let Some(guard) = &candidate.duplicate
        && let Some(reason) = duplicate_still_safe(path, candidate.bytes, guard, selected_paths)
    {
        return Ok(entry(candidate, "kept", Some(reason), None));
    }
    let snapshot = match snapshot(path) {
        Ok(snapshot) => snapshot,
        Err(_) => {
            return Ok(entry(
                candidate,
                "kept",
                Some("unreadable".to_string()),
                None,
            ));
        }
    };
    if options.simulate {
        return Ok(entry(candidate, "simulated", None, None));
    }
    if candidate.disposal == Disposal::Quarantine && options.quarantine.is_none() {
        return Ok(entry(
            candidate,
            "kept",
            Some("no-quarantine-key".to_string()),
            None,
        ));
    }
    let planned = planned_destination(candidate, options);
    if let Err(error) = record_intention(candidate, options, planned.as_deref(), &snapshot) {
        release_system_trash(candidate, options, planned.as_deref());
        return Err(error);
    }
    Ok(
        match place(path, candidate, options, &snapshot, planned.as_deref()) {
            Place::Kept(reason) => entry(candidate, "kept", Some(reason), None),
            Place::Copied(destination, _) => {
                let _ = delete_tree(&destination);
                entry(candidate, "kept", Some("backup-failed".to_string()), None)
            }
            Place::Deleted => entry(candidate, "deleted", None, None),
            Place::Watching => entry(
                candidate,
                "aborted",
                Some("trash-unconfirmed".to_string()),
                None,
            ),
            Place::Moved(destination, verified_hash) => {
                let recorded = Some(destination.display().to_string());
                if !arrival_matches(path, &destination, &snapshot, verified_hash.as_deref()) {
                    entry(
                        candidate,
                        "aborted",
                        Some("arrival-mismatch".to_string()),
                        recorded,
                    )
                } else {
                    entry(candidate, "moved", None, recorded)
                }
            }
            Place::Abort(reason, destination) => entry(
                candidate,
                "aborted",
                Some(reason),
                destination.map(|path| path.display().to_string()),
            ),
        },
    )
}

/// The copy still holds the bytes that were compared, and another copy
/// outside the selection still holds them too. Anything else keeps it.
fn duplicate_still_safe(
    path: &Path,
    bytes: u64,
    guard: &crate::plan::DuplicateGuard,
    selected_paths: &std::collections::HashSet<String>,
) -> Option<String> {
    let never = std::sync::atomic::AtomicBool::new(false);
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut same_content = |candidate: &Path| -> bool {
        let Ok(meta) = fs::symlink_metadata(candidate) else {
            return false;
        };
        if !meta.is_file() || meta.len() != bytes || crate::safety::cloud_placeholder(&meta) {
            return false;
        }
        matches!(
            crate::duplicates::content_hash(candidate, None, &never, &mut buffer),
            Ok(Some((hash, _))) if blake3::Hash::from_bytes(hash).to_hex().as_str() == guard.hash
        )
    };
    if !same_content(path) {
        return Some("changed".to_string());
    }
    let kept_copy = guard
        .copies
        .iter()
        .filter(|copy| !selected_paths.contains(copy.as_str()))
        .any(|copy| {
            let copy = Path::new(copy);
            // Another name of the same file is not a copy.
            file_identity(copy).ok() != file_identity(path).ok() && same_content(copy)
        });
    if kept_copy {
        None
    } else {
        Some("no-copy-left".to_string())
    }
}

fn replay(
    path: &str,
    scope: &str,
    options: &ExecuteOptions<'_>,
    grant: crate::safety::Grant,
) -> Option<String> {
    let facts = match inspect_path(Path::new(path), Path::new(scope)) {
        Ok(facts) => facts,
        Err(_) => return Some("unreadable".to_string()),
    };
    let review = PathReview {
        os: host_os(),
        home: options.home,
        scopes: &[scope],
        exclusions: options.exclusions,
        path,
        facts: &facts,
    };
    let verdict = crate::safety::review_with(&review, grant);
    if verdict.allowed() {
        None
    } else {
        Some(
            verdict
                .refusals
                .first()
                .map(|refusal| refusal.code().to_string())
                .unwrap_or_else(|| "refused".to_string()),
        )
    }
}

fn still_the_same(path: &Path, candidate: &Candidate) -> Option<String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return Some("changed".to_string()),
    };
    if meta.file_type().is_symlink() {
        return Some("symlink".to_string());
    }
    if meta.is_dir() != candidate.directory {
        return Some("changed".to_string());
    }
    let identity = match file_identity(path) {
        Ok(identity) => identity,
        Err(_) => return Some("changed".to_string()),
    };
    if candidate.identity != Some(identity) {
        return Some("changed".to_string());
    }
    if candidate.directory {
        let (bytes, newest, devices, contents) = match survey(path) {
            Ok(survey) => survey,
            Err(SurveyStop::Keep) => return Some("nested-mount".to_string()),
        };
        if nested_mount_blocks(&devices) {
            return Some("nested-mount".to_string());
        }
        if bytes != candidate.bytes
            || newest != candidate.modified
            || contents != candidate.contents
        {
            return Some("changed".to_string());
        }
    } else {
        let Some(modified) = meta.modified().ok() else {
            return Some("changed".to_string());
        };
        if meta.len() != candidate.bytes || Some(modified) != candidate.modified {
            return Some("changed".to_string());
        }
        let devices = match device_of(path, &meta) {
            Some(device) => vec![device],
            None => return Some("nested-mount".to_string()),
        };
        if nested_mount_blocks(&devices) {
            return Some("nested-mount".to_string());
        }
    }
    None
}

enum SurveyStop {
    Keep,
}

type Survey = (u64, Option<SystemTime>, Vec<u64>, String);

fn survey(path: &Path) -> Result<Survey, SurveyStop> {
    let mut bytes = 0u64;
    let mut tree = Vec::new();
    let mut newest = None;
    let mut devices = Vec::new();
    let mut seen = 0u64;
    let mut stack = vec![path.to_path_buf()];
    while let Some(directory) = stack.pop() {
        let meta = fs::symlink_metadata(&directory).map_err(|_| SurveyStop::Keep)?;
        if meta.file_type().is_symlink() {
            return Err(SurveyStop::Keep);
        }
        let Some(device) = device_of(&directory, &meta) else {
            return Err(SurveyStop::Keep);
        };
        devices.push(device);
        let entries = fs::read_dir(&directory).map_err(|_| SurveyStop::Keep)?;
        for entry in entries {
            let entry = entry.map_err(|_| SurveyStop::Keep)?;
            seen += 1;
            if seen > WALK_LIMIT {
                return Err(SurveyStop::Keep);
            }
            let child = entry.path();
            let meta = fs::symlink_metadata(&child).map_err(|_| SurveyStop::Keep)?;
            // A rename carries a link as it is, without following it. Windows
            // links and junctions stay refused.
            if meta.file_type().is_symlink() && cfg!(windows) {
                return Err(SurveyStop::Keep);
            }
            let Some(device) = device_of(&child, &meta) else {
                return Err(SurveyStop::Keep);
            };
            devices.push(device);
            // Counted like the scan counts it, entry by entry.
            tree.push(crate::plan::tree_entry(path, &child, &meta).ok_or(SurveyStop::Keep)?);
            if meta.file_type().is_symlink() {
                // Structure: no size, no date toward the totals.
                continue;
            }
            if meta.is_dir() {
                stack.push(child);
            } else if meta.is_file() {
                bytes = bytes.saturating_add(meta.len());
                if let Ok(modified) = meta.modified()
                    && newest.is_none_or(|current| modified > current)
                {
                    newest = Some(modified);
                }
            } else {
                return Err(SurveyStop::Keep);
            }
        }
    }
    Ok((bytes, newest, devices, crate::plan::tree_digest(tree)))
}

struct Snapshot {
    mode: Option<u32>,
    modified_ns: Option<u64>,
    readonly: Option<bool>,
    length: u64,
    index: u64,
    directory: bool,
}

fn snapshot(path: &Path) -> io::Result<Snapshot> {
    let meta = fs::symlink_metadata(path)?;
    let identity = file_identity(path)?;
    Ok(Snapshot {
        mode: current_mode(path)?,
        modified_ns: current_modified_ns(path)?,
        readonly: current_readonly(path)?,
        length: meta.len(),
        index: identity.index,
        directory: meta.is_dir(),
    })
}

enum Place {
    Kept(String),
    Moved(PathBuf, Option<String>),
    /// Bytes are on the other volume. The source is still in place until the
    /// content hash is durable in the journal.
    Copied(PathBuf, String),
    Deleted,
    /// The system trash may have the file, but its path is not known yet.
    /// The intention stays open.
    Watching,
    Abort(String, Option<PathBuf>),
}

fn place(
    path: &Path,
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    snapshot: &Snapshot,
    planned: Option<&Path>,
) -> Place {
    let Some(expected) = candidate.identity else {
        return Place::Kept("changed".to_string());
    };
    if candidate.disposal == Disposal::Permanent {
        // Only a rename may carry a link. Deleting walks the tree.
        match holds_link(path) {
            Ok(false) => {}
            Ok(true) => return Place::Kept("symlink".to_string()),
            Err(_) => return Place::Kept("unreadable".to_string()),
        }
        // Read again just before deleting: the same object, reached through
        // folders that are still folders, not links put in their place.
        if !still_in_place(path, expected) {
            return Place::Kept("changed".to_string());
        }
        return match delete_tree(path) {
            Ok(()) => Place::Deleted,
            Err(_) => Place::Kept("delete-failed".to_string()),
        };
    }
    let Some(name) = stored_relative_name(candidate) else {
        return Place::Kept("no-destination".to_string());
    };
    let name = name.to_string();
    if candidate.disposal == Disposal::Quarantine {
        let Some(quarantine) = options.quarantine else {
            return Place::Kept("no-quarantine-key".to_string());
        };
        return settle(
            path,
            candidate,
            options,
            snapshot,
            seal_into(path, candidate, snapshot, quarantine, &name, expected),
        );
    }
    if candidate.disposal == Disposal::Vault {
        return settle(
            path,
            candidate,
            options,
            snapshot,
            move_into(path, options.vault_dir, &name, expected),
        );
    }
    let trash = if options.system_trash {
        system_place(path, expected, options, planned)
    } else {
        move_into(path, options.trash_dir, &name, expected)
    };
    settle(
        path,
        candidate,
        options,
        snapshot,
        match trash {
            Place::Kept(reason) => {
                let vault = options.vault_dir.join(&name);
                if record_intention(candidate, options, Some(&vault), snapshot).is_err() {
                    return Place::Kept(reason);
                }
                match move_into(path, options.vault_dir, &name, expected) {
                    Place::Moved(destination, hash)
                        if action_allowed_after_backup(BackupOutcome::Saved) =>
                    {
                        Place::Moved(destination, hash)
                    }
                    Place::Moved(destination, _) => {
                        let _ = destination;
                        Place::Kept("backup-failed".to_string())
                    }
                    Place::Copied(destination, hash) => Place::Copied(destination, hash),
                    Place::Abort(reason, destination) => Place::Abort(reason, destination),
                    Place::Deleted => Place::Deleted,
                    Place::Watching => Place::Watching,
                    Place::Kept(_) => Place::Kept(reason),
                }
            }
            other => other,
        },
    )
}

fn settle(
    path: &Path,
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    snapshot: &Snapshot,
    outcome: Place,
) -> Place {
    match outcome {
        Place::Copied(destination, hash) => {
            commit_copy(path, &destination, &hash, candidate, options, snapshot)
        }
        other => other,
    }
}

/// The hash reaches the journal, and the destination directory is synced,
/// before the source is removed. A failure deletes the copy and keeps the source.
fn commit_copy(
    path: &Path,
    destination: &Path,
    hash: &str,
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    snapshot: &Snapshot,
) -> Place {
    let durable = internal_files::sync_containing_directory(destination).is_ok()
        && record_copy_hash(candidate, options, destination, snapshot, hash).is_ok();
    if !durable {
        let _ = delete_tree(destination);
        return Place::Kept("backup-failed".to_string());
    }
    // The source first leaves its place in one rename on its own disk, so a
    // cut during the delete never leaves half a folder at the origin: the
    // origin is free for a restore, and the next run finishes the leftover.
    let (Some(expected), Some(parent)) = (candidate.identity, path.parent()) else {
        let _ = delete_tree(destination);
        return Place::Kept("changed".to_string());
    };
    // An in-place edit may preserve the inode, length and timestamp even
    // while the encrypted copy is being written. Recheck before renaming.
    if candidate.disposal == Disposal::Quarantine
        && !candidate.contents.is_empty()
        && quarantine_sample(candidate).is_none()
    {
        let _ = delete_tree(destination);
        return Place::Kept("changed".to_string());
    }
    let leaving = leaving_name(&candidate.id);
    if move_tree(path, parent, leaving.as_ref(), expected).is_err() {
        let _ = delete_tree(destination);
        return Place::Kept("source-busy".to_string());
    }
    // A delete cut here is finished by `finish_leftovers` on the next run.
    let _ = delete_tree(&parent.join(&leaving));
    Place::Moved(destination.to_path_buf(), Some(hash.to_string()))
}

const LEAVING_PREFIX: &str = ".arkwren-leaving-";

fn leaving_name(id: &str) -> String {
    format!("{LEAVING_PREFIX}{id}")
}

/// Finish deleting what a cut left of a source copied to another disk. Only
/// the leftover named after a receipt is touched, and only while the copy
/// that receipt names still has the recorded content: the item was already
/// approved and its full copy is safe.
fn finish_leftovers(journal: &Path) -> io::Result<()> {
    let mut lines = Vec::new();
    for path in [
        internal_files::rotated_path(journal),
        journal.to_path_buf(),
        receipts_path(journal),
    ] {
        lines.extend(
            internal_files::read_text(&path)?
                .lines()
                .filter_map(|line| serde_json::from_str::<JournalLine>(line).ok()),
        );
    }
    for line in lines.iter().filter(|line| line.result == "moved") {
        let (Some(destination), Some(content), Some(parent)) = (
            line.destination.as_deref(),
            line.content.as_deref(),
            Path::new(&line.path).parent(),
        ) else {
            continue;
        };
        let leftover = parent.join(leaving_name(&line.id));
        let Ok(meta) = fs::symlink_metadata(&leftover) else {
            continue;
        };
        if meta.file_type().is_symlink() {
            continue;
        }
        // An unreadable copy or a failed delete keeps the leftover: the
        // next run looks again.
        if matches!(content_hash(Path::new(destination)), Ok(Some(hash)) if hash == content) {
            let _ = delete_tree(&leftover);
        }
    }
    Ok(())
}

fn move_into(path: &Path, directory: &Path, name: &str, expected: FileIdentity) -> Place {
    if fs::create_dir_all(directory).is_err() {
        return Place::Kept("backup-failed".to_string());
    }
    let destination = directory.join(name);
    if fs::symlink_metadata(&destination).is_ok() {
        return Place::Kept("destination-exists".to_string());
    }
    match move_tree(path, directory, name.as_ref(), expected) {
        Ok(()) => match file_identity(&destination) {
            Ok(identity) if identity == expected => Place::Moved(destination, None),
            Ok(_) | Err(_) => Place::Abort("arrival-mismatch".to_string(), Some(destination)),
        },
        Err(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            // The other volume's inherited rights can be wider than the
            // source. The destination folder is limited to this user first.
            if let Err(error) = limit_destination(directory) {
                return Place::Kept(format!("backup-failed: {error}"));
            }
            copy_then_remove(path, &destination)
        }
        Err(error) => Place::Kept(format!("backup-failed: {error}")),
    }
}

/// Bounded, no-follow read for the quarantine plan and its final checks.
pub(crate) fn quarantine_bytes(path: &Path, length: u64) -> Option<Vec<u8>> {
    if length > crate::QUARANTINE_LIMIT {
        return None;
    }
    let file = open_read(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(length + 1).read_to_end(&mut bytes).ok()?;
    (bytes.len() as u64 == length).then_some(bytes)
}

/// Only the exact bytes bound to a quarantine candidate may be rechecked
/// by the scanner. No path or hash is accepted separately from the plan.
pub fn quarantine_sample(candidate: &Candidate) -> Option<Vec<u8>> {
    if candidate.disposal != Disposal::Quarantine || candidate.contents.is_empty() {
        return None;
    }
    let path = Path::new(candidate.path.as_deref()?);
    if still_the_same(path, candidate).is_some() {
        return None;
    }
    let bytes = quarantine_bytes(path, candidate.bytes)?;
    (blake3::hash(&bytes).to_hex().as_str() == candidate.contents
        && still_the_same(path, candidate).is_none())
    .then_some(bytes)
}

/// Read the file, seal it with the quarantine key, and write the sealed copy
/// beside nothing else in the quarantine folder. The source stays: the copy
/// path then records the sealed copy's hash and only after that removes the
/// source. Folders, links and files that changed while read are kept.
fn seal_into(
    path: &Path,
    candidate: &Candidate,
    snapshot: &Snapshot,
    quarantine: Quarantine<'_>,
    name: &str,
    expected: FileIdentity,
) -> Place {
    if snapshot.directory {
        return Place::Kept("quarantine-files-only".to_string());
    }
    if snapshot.length > crate::quarantine::QUARANTINE_LIMIT {
        return Place::Kept("too-large-for-quarantine".to_string());
    }
    match refusal(path) {
        Ok(None) => {}
        Ok(Some(reason)) => return Place::Kept(reason.to_string()),
        Err(_) => return Place::Kept("unreadable".to_string()),
    }
    if !still_in_place(path, expected) {
        return Place::Kept("changed".to_string());
    }
    let Some(plain) = quarantine_bytes(path, snapshot.length) else {
        return Place::Kept("unreadable".to_string());
    };
    // The bytes read are the bytes that were shown: same object, same size,
    // same date after the read.
    let unchanged = file_identity(path).is_ok_and(|identity| identity == expected)
        && plain.len() as u64 == snapshot.length
        && (candidate.contents.is_empty()
            || blake3::hash(&plain).to_hex().as_str() == candidate.contents)
        && current_modified_ns(path).ok().flatten() == snapshot.modified_ns;
    if !unchanged {
        return Place::Kept("changed".to_string());
    }
    let original = candidate.path.clone().unwrap_or_default();
    let Ok(sealed) = crate::quarantine::seal(quarantine.key, &candidate.id, &original, &plain)
    else {
        return Place::Kept("seal-failed".to_string());
    };
    if fs::create_dir_all(quarantine.dir).is_err() || limit_destination(quarantine.dir).is_err() {
        return Place::Kept("backup-failed".to_string());
    }
    let destination = quarantine.dir.join(name);
    let written = (|| {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)?;
        file.write_all(&sealed)?;
        file.sync_all()
    })();
    if let Err(error) = written {
        if error.kind() != io::ErrorKind::AlreadyExists {
            let _ = delete_tree(&destination);
            return Place::Kept(format!("backup-failed: {error}"));
        }
        return Place::Kept("destination-exists".to_string());
    }
    match content_hash(&destination) {
        Ok(Some(hash)) => Place::Copied(destination, hash),
        Ok(None) | Err(_) => {
            let _ = delete_tree(&destination);
            Place::Kept("backup-failed".to_string())
        }
    }
}

/// Open a sealed copy and put the original bytes back at the origin, through
/// a new file beside it renamed without replacing anything. The sealed copy
/// goes only once the file is back with the same bytes.
fn unseal_back(
    sealed_path: &Path,
    record: &JournalLine,
    key: &[u8; 32],
    original: &Path,
    parent: &Path,
    name: &std::ffi::OsStr,
) -> Result<(), RestoreError> {
    let sealed = fs::read(sealed_path).map_err(RestoreError::Io)?;
    let plain = crate::quarantine::unseal(key, &record.id, &record.path, &sealed)
        .map_err(|_| RestoreError::Altered)?;
    let temporary = partial_beside(parent);
    let installed = (|| {
        use std::io::Write;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        file.write_all(&plain)?;
        file.sync_all()?;
        drop(file);
        if blake3::hash(&fs::read(&temporary)?) != blake3::hash(&plain) {
            return Err(io::Error::other("restored bytes differ"));
        }
        let identity = file_identity(&temporary)?;
        move_tree(&temporary, parent, name, identity)
    })();
    match installed {
        Ok(()) => {}
        Err(error) => {
            let _ = delete_tree(&temporary);
            if error.kind() == io::ErrorKind::AlreadyExists
                || fs::symlink_metadata(original).is_ok()
            {
                return Err(RestoreError::WouldOverwrite);
            }
            return Err(RestoreError::Io(error));
        }
    }
    // The file is back. A sealed copy left behind is not a failed restore.
    let _ = delete_tree(sealed_path);
    Ok(())
}

fn copy_then_remove(path: &Path, destination: &Path) -> Place {
    if let Err(error) = faithful_copy(path, destination) {
        let _ = delete_tree(destination);
        return Place::Kept(if error.kind() == io::ErrorKind::InvalidData {
            error.to_string()
        } else {
            format!("backup-failed: {error}")
        });
    }
    let verified = content_hash(destination).ok().flatten();
    let same = verified
        .as_deref()
        .is_some_and(|copied| content_hash(path).ok().flatten().as_deref() == Some(copied));
    if !action_allowed_after_backup(if same {
        BackupOutcome::Saved
    } else {
        BackupOutcome::Failed
    }) {
        let _ = delete_tree(destination);
        return Place::Kept("backup-failed".to_string());
    }
    // The source stays until the hash is in the journal. A crash after the
    // delete can then still recognise this copy.
    let Some(hash) = verified else {
        let _ = delete_tree(destination);
        return Place::Kept("backup-failed".to_string());
    };
    Place::Copied(destination.to_path_buf(), hash)
}

fn system_place(
    path: &Path,
    expected: FileIdentity,
    options: &ExecuteOptions<'_>,
    planned: Option<&Path>,
) -> Place {
    match system_trash(path, expected, options.trash_dir, planned) {
        Ok(destination) => Place::Moved(destination, None),
        Err(SystemTrash::NotMoved) => Place::Kept("trash-unavailable".to_string()),
        Err(SystemTrash::Unverified) => Place::Watching,
    }
}

enum SystemTrash {
    NotMoved,
    Unverified,
}

#[cfg(target_os = "macos")]
fn system_trash(
    path: &Path,
    expected: FileIdentity,
    _trash_dir: &Path,
    _planned: Option<&Path>,
) -> Result<PathBuf, SystemTrash> {
    // The Foundation call takes a path. Identity was checked by the caller
    // on a descriptor immediately before this function. The destination URL
    // is captured and checked below. The gap between that check and this
    // call cannot be closed: the system API has no directory-descriptor form.
    let destination = objc2::rc::autoreleasepool(|_| trash_url(path))?;
    match file_identity(&destination) {
        Ok(identity) if identity == expected => Ok(destination),
        _ => Err(SystemTrash::Unverified),
    }
}

#[cfg(target_os = "macos")]
fn trash_url(path: &Path) -> Result<PathBuf, SystemTrash> {
    let url = objc2_foundation::NSURL::from_file_path(path).ok_or(SystemTrash::NotMoved)?;
    let mut trashed = None;
    objc2_foundation::NSFileManager::defaultManager()
        .trashItemAtURL_resultingItemURL_error(&url, Some(&mut trashed))
        .map_err(|_| SystemTrash::NotMoved)?;
    let trashed = trashed.ok_or(SystemTrash::Unverified)?;
    trashed.to_file_path().ok_or(SystemTrash::Unverified)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn system_trash(
    path: &Path,
    expected: FileIdentity,
    trash_dir: &Path,
    planned: Option<&Path>,
) -> Result<PathBuf, SystemTrash> {
    // The `.trashinfo` file was created before the intention, so the name is
    // reserved and carries the real deletion date. A failed move removes it:
    // an info file without its item is an orphan for the desktop.
    let destination = planned.ok_or(SystemTrash::NotMoved)?.to_path_buf();
    let info = linux_trash_info(&destination).ok_or(SystemTrash::NotMoved)?;
    let files = trash_dir.join("files");
    let Some(name) = destination.file_name() else {
        let _ = fs::remove_file(&info);
        return Err(SystemTrash::NotMoved);
    };
    if move_tree(path, &files, name, expected).is_err() {
        let _ = fs::remove_file(&info);
        return Err(SystemTrash::NotMoved);
    }
    match file_identity(&destination) {
        Ok(identity) if identity == expected => Ok(destination),
        _ => Err(SystemTrash::Unverified),
    }
}

#[cfg(windows)]
fn system_trash(
    path: &Path,
    expected: FileIdentity,
    _trash_dir: &Path,
    _planned: Option<&Path>,
) -> Result<PathBuf, SystemTrash> {
    // The recycle bin is reached by path. The caller checked identity on the
    // nofollow handle and closed it so the shell can move the file. The gap
    // until `trash::delete` returns is the remaining race. The listing below
    // has to find that same identity; otherwise the plan stops.
    if trash::delete(path).is_err() {
        return Err(SystemTrash::NotMoved);
    }
    let items = match trash::os_limited::list() {
        Ok(items) => items,
        Err(_) => return Err(SystemTrash::Unverified),
    };
    // An older item from the same origin can still be in the bin. Every item
    // with that origin is read, and only the one with our identity counts.
    let same_origin = items
        .into_iter()
        .filter(|item| item.original_path() == path)
        .map(|item| PathBuf::from(item.id));
    pick_by_identity(same_origin, expected).ok_or(SystemTrash::Unverified)
}

/// The item whose identity is `expected`, whatever its place in the list.
/// An item that cannot be read is skipped, not taken.
#[cfg(any(test, windows))]
fn pick_by_identity(
    items: impl IntoIterator<Item = PathBuf>,
    expected: FileIdentity,
) -> Option<PathBuf> {
    items
        .into_iter()
        .find(|item| matches!(file_identity(item), Ok(identity) if identity == expected))
}

fn arrival_matches(
    source: &Path,
    destination: &Path,
    snapshot: &Snapshot,
    verified_hash: Option<&str>,
) -> bool {
    if fs::symlink_metadata(source).is_ok() {
        return false;
    }
    let Ok(identity) = file_identity(destination) else {
        return false;
    };
    let Ok(meta) = fs::symlink_metadata(destination) else {
        return false;
    };
    if identity.index == snapshot.index
        && meta.len() == snapshot.length
        && meta.is_dir() == snapshot.directory
        && current_modified_ns(destination).ok().flatten() == snapshot.modified_ns
        && current_mode(destination).ok().flatten() == snapshot.mode
    {
        // Same inode: the disk number is not required, and the bytes are not read.
        return true;
    }
    // A copy has a new inode. The content hash is then required.
    let Some(expected) = verified_hash else {
        return false;
    };
    content_hash(destination).ok().flatten().as_deref() == Some(expected)
}

fn planned_destination(candidate: &Candidate, options: &ExecuteOptions<'_>) -> Option<PathBuf> {
    if candidate.disposal == Disposal::Trash && options.system_trash {
        // Linux chooses the path before the move, so the intention can name it.
        // macOS and Windows learn the path only when the system call returns.
        return known_system_trash(candidate, options);
    }
    let directory = match candidate.disposal {
        Disposal::Trash => options.trash_dir,
        Disposal::Vault => options.vault_dir,
        Disposal::Quarantine => options.quarantine?.dir,
        Disposal::Permanent | Disposal::Native => return None,
    };
    let name = stored_relative_name(candidate)?;
    Some(directory.join(name))
}

fn known_system_trash(candidate: &Candidate, options: &ExecuteOptions<'_>) -> Option<PathBuf> {
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let source = Path::new(candidate.path.as_deref()?);
        reserve_linux_trash(options.trash_dir, source, options.now).ok()
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = (candidate, options);
        None
    }
}

/// Undo a Linux trash reservation when nothing will be moved.
fn release_system_trash(
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    planned: Option<&Path>,
) {
    #[cfg(all(unix, not(target_os = "macos")))]
    if candidate.disposal == Disposal::Trash
        && options.system_trash
        && let Some(info) = planned.and_then(linux_trash_info)
    {
        let _ = fs::remove_file(info);
    }
    #[cfg(not(all(unix, not(target_os = "macos"))))]
    {
        let _ = (candidate, options, planned);
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
const LINUX_TRASH_TRIES: u32 = 1000;

/// Reserve a name in the Linux trash as the freedesktop.org specification
/// asks: create `info/<name>.trashinfo` without replacing, then write the
/// original path and the deletion date in local time. A taken name gets a
/// number. GNOME purges by that date, so it must be the real one.
#[cfg(all(unix, not(target_os = "macos")))]
fn reserve_linux_trash(trash_dir: &Path, source: &Path, now: SystemTime) -> io::Result<PathBuf> {
    let name = source
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|name| !name.is_empty())
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "file has no name"))?;
    let files = trash_dir.join("files");
    let info = trash_dir.join("info");
    fs::create_dir_all(&files)?;
    fs::create_dir_all(&info)?;
    let body = format!(
        "[Trash Info]\nPath={}\nDeletionDate={}\n",
        percent_encode(source),
        deletion_date(now)?
    );
    for attempt in 1..=LINUX_TRASH_TRIES {
        let candidate = if attempt == 1 {
            name.to_string()
        } else {
            format!("{name}.{attempt}")
        };
        let info_path = info.join(format!("{candidate}.trashinfo"));
        let mut file = match fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&info_path)
        {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        };
        let destination = files.join(&candidate);
        if fs::symlink_metadata(&destination).is_ok() {
            drop(file);
            fs::remove_file(&info_path)?;
            continue;
        }
        let written = file
            .write_all(body.as_bytes())
            .and_then(|()| file.sync_all());
        if let Err(error) = written {
            drop(file);
            let _ = fs::remove_file(&info_path);
            return Err(error);
        }
        return Ok(destination);
    }
    Err(io::Error::new(
        io::ErrorKind::AlreadyExists,
        "no free name in the trash",
    ))
}

/// `YYYY-MM-DDThh:mm:ss` in local time, as the specification asks. A time
/// zone that cannot be read stops the reservation: the file then goes to the
/// vault, and the receipt says the trash was unavailable.
#[cfg(all(unix, not(target_os = "macos")))]
fn deletion_date(now: SystemTime) -> io::Result<String> {
    let instant = jiff::Timestamp::try_from(now).map_err(io::Error::other)?;
    let zone = jiff::tz::TimeZone::try_system().map_err(io::Error::other)?;
    Ok(instant
        .to_zoned_datetime(zone)
        .strftime("%Y-%m-%dT%H:%M:%S")
        .to_string())
}

/// `<trash>/files/<name>` has its description at `<trash>/info/<name>.trashinfo`.
#[cfg(all(unix, not(target_os = "macos")))]
fn linux_trash_info(destination: &Path) -> Option<PathBuf> {
    let files = destination.parent()?;
    if files.file_name()? != "files" {
        return None;
    }
    let name = destination.file_name()?.to_str()?;
    Some(
        files
            .parent()?
            .join("info")
            .join(format!("{name}.trashinfo")),
    )
}

fn record_intention(
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    destination: Option<&Path>,
    snapshot: &Snapshot,
) -> Result<(), ExecuteError> {
    let identity_device = candidate.identity.map(|identity| identity.device);
    let line = JournalLine {
        at: unix_seconds(options.now),
        id: candidate.id.clone(),
        rule: candidate.rule.clone(),
        path: candidate.path.clone().unwrap_or_default(),
        bytes: candidate.bytes,
        disposal: disposal_label(candidate.disposal).to_string(),
        result: "intended".to_string(),
        reason: None,
        destination: destination.map(|path| path.display().to_string()),
        content: None,
        mode: snapshot.mode,
        modified_ns: snapshot.modified_ns,
        readonly: snapshot.readonly,
        identity_device,
        identity_index: Some(snapshot.index),
        length: Some(snapshot.length),
        directory: snapshot.directory,
        scope: candidate.scope.clone(),
        home: Some(options.home.to_string()),
        holder_device: None,
        mac: None,
    };
    append_journal_line(options, &line)
}

fn record_copy_hash(
    candidate: &Candidate,
    options: &ExecuteOptions<'_>,
    destination: &Path,
    snapshot: &Snapshot,
    hash: &str,
) -> Result<(), ExecuteError> {
    let line = JournalLine {
        at: unix_seconds(options.now),
        id: candidate.id.clone(),
        rule: candidate.rule.clone(),
        path: candidate.path.clone().unwrap_or_default(),
        bytes: candidate.bytes,
        disposal: disposal_label(candidate.disposal).to_string(),
        result: "intended".to_string(),
        reason: None,
        destination: Some(destination.display().to_string()),
        content: Some(hash.to_string()),
        mode: snapshot.mode,
        modified_ns: snapshot.modified_ns,
        readonly: snapshot.readonly,
        identity_device: candidate.identity.map(|identity| identity.device),
        identity_index: Some(snapshot.index),
        length: Some(snapshot.length),
        directory: snapshot.directory,
        scope: candidate.scope.clone(),
        home: Some(options.home.to_string()),
        holder_device: None,
        mac: None,
    };
    append_journal_line(options, &line)
}

/// Close an intention that never received a result.
///
/// The file is never deleted here. A matching file still at the source drops
/// the intention. A matching copy completes the receipt. Anything still
/// unknown stays open. `home` is the caller's home, used only to look in
/// that home's trash.
pub fn reconcile_journal(path: &Path, home: &str) -> io::Result<()> {
    let _lock = lock_journal(path)?;
    reconcile_unlocked(path, home)
}

fn reconcile_unlocked(path: &Path, home: &str) -> io::Result<()> {
    // An intention written just before a rotation sits in the older file.
    let older = internal_files::read_text(&internal_files::rotated_path(path))?;
    let text = internal_files::read_text(path)?;
    let lines: Vec<JournalLine> = older
        .lines()
        .chain(text.lines())
        .filter_map(|line| serde_json::from_str::<JournalLine>(line).ok())
        .collect();
    let open = open_intentions(&lines);
    for line in open {
        if let Some(done) = reconcile_one(&line, home) {
            // A reread line is checked before it is signed again. A bad line
            // is left as it is: signing it would make the change look genuine.
            sign_reread(path, &line, &done)?;
        }
    }
    Ok(())
}

fn open_intentions(lines: &[JournalLine]) -> Vec<JournalLine> {
    let mut open = std::collections::HashMap::<String, JournalLine>::new();
    for line in lines {
        if line.result == "intended" {
            open.insert(line.id.clone(), line.clone());
        } else {
            open.remove(&line.id);
        }
    }
    open.into_values().collect()
}

fn reconcile_one(line: &JournalLine, home: &str) -> Option<JournalLine> {
    let source = Path::new(&line.path);
    let destination = line.destination.as_deref().map(PathBuf::from);
    let source_matches = matches!(later_view(source, line), Later::Matches);
    let destination_matches = destination
        .as_deref()
        .is_some_and(|path| matches!(later_view(path, line), Later::Matches));
    let (result, reason, found) = if destination_matches && !source_matches {
        // The copy is the receipt. A different file at the origin must not
        // hide it: restore then refuses to overwrite that file.
        ("moved", None, None)
    } else if source_matches {
        ("abandoned", None, None)
    } else if line.destination.is_none() {
        // The system trash had no path yet. Look even if the application
        // has already recreated a file at the origin.
        let path = find_trashed(line, home)?;
        ("moved", None, Some(path.display().to_string()))
    } else {
        return None;
    };
    let destination = found.or_else(|| line.destination.clone());
    Some(JournalLine {
        at: unix_seconds(SystemTime::now()),
        result: result.to_string(),
        reason,
        holder_device: holder_device_of(destination.as_deref()),
        destination,
        ..line.clone()
    })
}

enum Later {
    Matches,
    Differs,
    Unread,
}

/// Compare a file with a receipt that may have been written in another run.
/// The disk number is ignored: remounting a volume changes it and keeps the inode.
fn later_view(path: &Path, line: &JournalLine) -> Later {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(_) => return Later::Unread,
    };
    if meta.file_type().is_symlink() {
        return Later::Differs;
    }
    let identity = match file_identity(path) {
        Ok(identity) => identity,
        Err(_) => return Later::Unread,
    };
    let modified = current_modified_ns(path).ok().flatten();
    let mode = current_mode(path).ok().flatten();
    let index_ok = line.identity_index == Some(identity.index);
    let length_ok = line.length.is_none_or(|length| length == meta.len());
    let time_ok = line
        .modified_ns
        .is_none_or(|stored| Some(stored) == modified);
    let type_ok = line.directory == meta.is_dir();
    let mode_ok = line.mode.is_none_or(|stored| Some(stored) == mode);
    if index_ok && length_ok && time_ok && type_ok && mode_ok {
        return Later::Matches;
    }
    if !index_ok && let Some(stored) = line.content.as_deref() {
        return match content_hash(path) {
            Ok(Some(hash)) if hash == stored => Later::Matches,
            Ok(_) => Later::Differs,
            Err(_) => Later::Unread,
        };
    }
    Later::Differs
}

fn receipt_matches(path: &Path, line: &JournalLine) -> io::Result<bool> {
    match later_view(path, line) {
        Later::Matches => Ok(true),
        Later::Differs => Ok(false),
        Later::Unread => Err(io::Error::other("receipt identity unreadable")),
    }
}

/// Look for one file that matches the receipt. Several matches, or none, leave
/// the intention open. The walk does not follow links and does not move anything.
fn find_trashed(line: &JournalLine, home: &str) -> Option<PathBuf> {
    let mut found = Vec::new();
    for root in trash_roots(home) {
        collect_matches(&root, line, &mut found);
        if found.len() > 1 {
            return None;
        }
    }
    if found.len() == 1 { found.pop() } else { None }
}

fn collect_matches(root: &Path, line: &JournalLine, found: &mut Vec<PathBuf>) {
    let mut pending = vec![root.to_path_buf()];
    let mut seen = 0u64;
    while let Some(directory) = pending.pop() {
        let Ok(entries) = fs::read_dir(&directory) else {
            continue;
        };
        for entry in entries {
            let Ok(entry) = entry else {
                continue;
            };
            seen += 1;
            if seen > WALK_LIMIT {
                return;
            }
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if matches!(later_view(&path, line), Later::Matches) {
                found.push(path);
                if found.len() > 1 {
                    return;
                }
            } else if meta.is_dir() {
                pending.push(path);
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn trash_roots(home: &str) -> Vec<PathBuf> {
    let trash = Path::new(home).join(".Trash");
    match fs::symlink_metadata(&trash) {
        Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => vec![trash],
        _ => Vec::new(),
    }
}

#[cfg(windows)]
fn trash_roots(_home: &str) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if let Ok(items) = trash::os_limited::list() {
        for item in items {
            if let Some(parent) = Path::new(&item.id).parent()
                && !roots.iter().any(|root| root == parent)
            {
                roots.push(parent.to_path_buf());
            }
        }
    }
    roots
}

/// Linux trash has no single path on the receipt. The intention stays open.
#[cfg(not(any(target_os = "macos", windows)))]
fn trash_roots(_home: &str) -> Vec<PathBuf> {
    Vec::new()
}

fn stored_relative_name(candidate: &Candidate) -> Option<&str> {
    let name = candidate.destination_name.as_deref()?;
    if name.is_empty()
        || name == "."
        || name == ".."
        || name.contains(['/', '\\', ':', '\0'])
        || name.chars().any(|character| character.is_control())
    {
        return None;
    }
    Some(name)
}

fn entry(
    candidate: &Candidate,
    result: &str,
    reason: Option<String>,
    destination: Option<String>,
) -> ReceiptEntry {
    ReceiptEntry {
        id: candidate.id.clone(),
        rule: candidate.rule.clone(),
        path: candidate.path.clone().unwrap_or_default(),
        bytes: candidate.bytes,
        disposal: disposal_label(candidate.disposal).to_string(),
        result: result.to_string(),
        reason,
        destination,
    }
}

fn disposal_label(disposal: Disposal) -> &'static str {
    match disposal {
        Disposal::Trash => "trash",
        Disposal::Vault => "vault",
        Disposal::Permanent => "permanent",
        Disposal::Native => "native",
        Disposal::Quarantine => "quarantine",
    }
}

fn prepare_journal(path: &Path, home: &str) -> io::Result<()> {
    reconcile_unlocked(path, home)?;
    archive_receipts(path)?;
    purge_receipts(path)?;
    // An intention still open is copied into the new journal before the old
    // one can be rotated away a second time.
    let open = open_intention_lines(path)?;
    internal_files::rotate_if_larger(path, JOURNAL_ROTATE_AT)?;
    if fs::symlink_metadata(path).is_err() {
        internal_files::append_line(path, "")?;
        for line in &open {
            internal_files::append_line(path, line)?;
        }
    }
    Ok(())
}

/// The lines, as written and signed, of the intentions that have no result
/// yet in the journal or in its older copy.
fn open_intention_lines(path: &Path) -> io::Result<Vec<String>> {
    let older = internal_files::read_text(&internal_files::rotated_path(path))?;
    let text = internal_files::read_text(path)?;
    let lines: Vec<(&str, JournalLine)> = older
        .lines()
        .chain(text.lines())
        .filter_map(|line| Some((line, serde_json::from_str::<JournalLine>(line).ok()?)))
        .collect();
    let records: Vec<JournalLine> = lines.iter().map(|(_, record)| record.clone()).collect();
    let open: std::collections::HashSet<String> = open_intentions(&records)
        .into_iter()
        .map(|line| line.id)
        .collect();
    Ok(lines
        .into_iter()
        .filter(|(_, record)| record.result == "intended" && open.contains(&record.id))
        .map(|(line, _)| line.to_string())
        .collect())
}

fn receipts_path(journal: &Path) -> PathBuf {
    let mut name = journal
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".receipts");
    journal.with_file_name(name)
}

/// History may be rotated away. A completed move is also stored beside the
/// journal, and that file is not rotated.
fn archive_receipts(journal: &Path) -> io::Result<()> {
    let receipts = receipts_path(journal);
    let mut stored = std::collections::HashSet::<String>::new();
    let existing = internal_files::read_text(&receipts)?;
    for line in existing.lines() {
        if let Ok(parsed) = serde_json::from_str::<JournalLine>(line)
            && (parsed.result == "moved"
                || (parsed.result == "aborted" && parsed.destination.is_some()))
        {
            stored.insert(parsed.id);
        }
    }
    let mut pending = std::collections::HashMap::<String, JournalLine>::new();
    for source in [journal, &internal_files::rotated_path(journal)] {
        let text = internal_files::read_text(source)?;
        for line in text.lines() {
            if let Ok(parsed) = serde_json::from_str::<JournalLine>(line)
                && (parsed.result == "moved"
                    || (parsed.result == "aborted" && parsed.destination.is_some()))
                && !stored.contains(&parsed.id)
                && !matches!(receipt_is_gone(&parsed), Ok(true))
            {
                pending.insert(parsed.id.clone(), parsed);
            }
        }
    }
    for line in pending.into_values() {
        sign_reread(&receipts, &line, &line)?;
    }
    Ok(())
}

/// Verify a line that was read back, then sign the line that is written.
/// One passage for every reread: the recovery and the receipt archive.
/// A line that does not match the key is not signed. Without a key the line
/// stays unsigned and a later restore asks for confirmation.
fn sign_reread(path: &Path, source: &JournalLine, written: &JournalLine) -> io::Result<bool> {
    if let KeyFile::Present(key) = read_key(path)?
        && !mac_matches(source, &key)?
    {
        return Ok(false);
    }
    write_journal_line(path, written)?;
    Ok(true)
}

/// Drop a receipt that was restored, or whose file is no longer at the
/// destination. A volume that cannot be read is not an absence: that receipt
/// stays. The rewrite is the same synced temporary file used for history.
fn purge_receipts(journal: &Path) -> io::Result<()> {
    let path = receipts_path(journal);
    let text = internal_files::read_text(&path)?;
    if text.is_empty() {
        return Ok(());
    }
    let mut kept = String::new();
    let mut changed = false;
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let drop_line = match serde_json::from_str::<JournalLine>(line) {
            Ok(record) => matches!(receipt_is_gone(&record), Ok(true)),
            Err(_) => false,
        };
        if drop_line {
            changed = true;
            continue;
        }
        kept.push_str(line);
        kept.push('\n');
    }
    if changed {
        internal_files::rewrite_atomically(&path, &kept)?;
    }
    Ok(())
}

fn receipt_is_gone(record: &JournalLine) -> io::Result<bool> {
    let Some(destination) = record.destination.as_deref() else {
        return Ok(true);
    };
    let path = Path::new(destination);
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            holder_says_deleted(path, record.holder_device)
        }
        Err(error) => Err(error),
    }
}

/// `NotFound` is a deletion only when the folder that held the copy (the
/// trash or vault folder itself) is still there. When it is missing too, the
/// disk that holds it may simply be unplugged, wherever the mount point sits:
/// the receipt stays. An error while reading it keeps the receipt as well.
/// When the line names the disk of that folder, the folder must still be on
/// it: the empty mount point of an unplugged disk is on another one.
fn holder_says_deleted(path: &Path, holder_device: Option<u64>) -> io::Result<bool> {
    let Some(holder) = path
        .parent()
        .filter(|holder| !holder.as_os_str().is_empty())
    else {
        return Ok(false);
    };
    match fs::symlink_metadata(holder) {
        Ok(meta) if !meta.is_dir() => Ok(false),
        Ok(_) => match holder_device {
            Some(device) => Ok(file_identity(holder)?.device == device),
            None => Ok(true),
        },
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
    }
}

fn latest_moved(journal: &Path, id: &str) -> Result<Option<JournalLine>, RestoreError> {
    let receipts = receipts_path(journal);
    let rotated = internal_files::rotated_path(journal);
    for path in [journal, &rotated, &receipts] {
        let text = internal_files::read_text(path).map_err(RestoreError::Io)?;
        if let Some(line) = text
            .lines()
            .rev()
            .filter_map(|line| serde_json::from_str::<JournalLine>(line).ok())
            .find(|line| {
                line.id == id
                    && line.destination.is_some()
                    && (line.result == "moved" || line.result == "aborted")
            })
        {
            return Ok(Some(line));
        }
    }
    Ok(None)
}

fn open_or_missing(journal: &Path, id: &str) -> Result<ReceiptEntry, RestoreError> {
    let Some(line) = open_line(journal, id)? else {
        return Err(RestoreError::Missing);
    };
    if let KeyFile::Present(key) = read_key(journal).map_err(RestoreError::Io)?
        && !mac_matches(&line, &key).map_err(RestoreError::Io)?
    {
        return Err(RestoreError::Altered);
    }
    Err(RestoreError::Unconfirmed)
}

fn open_line(journal: &Path, id: &str) -> Result<Option<JournalLine>, RestoreError> {
    let rotated = internal_files::rotated_path(journal);
    let mut lines = Vec::new();
    for path in [journal, &rotated] {
        let text = internal_files::read_text(path).map_err(RestoreError::Io)?;
        for line in text.lines() {
            if let Ok(parsed) = serde_json::from_str::<JournalLine>(line) {
                lines.push(parsed);
            }
        }
    }
    Ok(open_intentions(&lines)
        .into_iter()
        .find(|line| line.id == id))
}

fn append_entry(
    options: &ExecuteOptions<'_>,
    entry: &ReceiptEntry,
    candidate: &Candidate,
) -> Result<(), ExecuteError> {
    let described = entry
        .destination
        .as_deref()
        .map(Path::new)
        .filter(|path| fs::symlink_metadata(path).is_ok())
        .or_else(|| {
            let source = Path::new(&entry.path);
            fs::symlink_metadata(source).is_ok().then_some(source)
        });
    let meta = described.and_then(|path| fs::symlink_metadata(path).ok());
    let original_index = candidate.identity.map(|identity| identity.index);
    let destination_index = entry
        .destination
        .as_deref()
        .and_then(|path| file_identity(Path::new(path)).ok())
        .map(|identity| identity.index);
    // Same inode: do not read the bytes. A new inode is a copy, and the hash
    // is what a later restore can check.
    let content = if destination_index.is_some() && destination_index != original_index {
        entry
            .destination
            .as_deref()
            .and_then(|path| content_hash(Path::new(path)).ok().flatten())
    } else {
        None
    };
    // A sealed copy says nothing about the original: its date, size and
    // read-only flag come from what was noted before it was sealed.
    let sealed =
        entry.disposal == disposal_label(Disposal::Quarantine) && entry.destination.is_some();
    let intention = sealed
        .then(|| recorded_intention(options.journal_path, &entry.id))
        .flatten();
    let line = JournalLine {
        at: unix_seconds(options.now),
        id: entry.id.clone(),
        rule: entry.rule.clone(),
        path: entry.path.clone(),
        bytes: entry.bytes,
        disposal: entry.disposal.clone(),
        result: entry.result.clone(),
        reason: entry.reason.clone(),
        destination: entry.destination.clone(),
        content,
        // The receipt keeps the mode of the original. A filesystem that adds
        // bits of its own, such as exFAT, must not replace that mode.
        mode: recorded_source_mode(options.journal_path, &entry.id)
            .or_else(|| described.and_then(|path| current_mode(path).ok().flatten())),
        modified_ns: match &intention {
            Some(noted) => noted.modified_ns,
            None => described.and_then(|path| current_modified_ns(path).ok().flatten()),
        },
        readonly: match &intention {
            Some(noted) => noted.readonly,
            None => described.and_then(|path| current_readonly(path).ok().flatten()),
        },
        identity_device: candidate.identity.map(|identity| identity.device),
        identity_index: original_index,
        length: meta.as_ref().map(std::fs::Metadata::len),
        directory: meta.as_ref().is_some_and(std::fs::Metadata::is_dir),
        scope: candidate.scope.clone(),
        home: Some(options.home.to_string()),
        holder_device: holder_device_of(entry.destination.as_deref()),
        mac: None,
    };
    append_journal_line(options, &line)
}

fn append_journal_line(
    options: &ExecuteOptions<'_>,
    line: &JournalLine,
) -> Result<(), ExecuteError> {
    write_journal_line(options.journal_path, line).map_err(ExecuteError::Journal)?;
    if line.result == "moved" || (line.result == "aborted" && line.destination.is_some()) {
        write_journal_line(&receipts_path(options.journal_path), line)
            .map_err(ExecuteError::Journal)?;
    }
    Ok(())
}

fn write_journal_line(path: &Path, line: &JournalLine) -> io::Result<()> {
    let key = match read_key(path)? {
        KeyFile::Present(key) => key,
        KeyFile::Absent => {
            // A missing or damaged key is not replaced while a journal already
            // exists: a new key would make the old files unrestorable. The line
            // stays unsigned, and bringing the file back needs a confirmation.
            // With no history yet, a short or overlong file is only a crash on
            // the first launch, so a real key is created.
            if history_started(path)? {
                let mut unsigned = line.clone();
                unsigned.mac = None;
                let text = serde_json::to_string(&unsigned).map_err(io::Error::other)?;
                if text.contains('\n') || text.contains('\r') {
                    return Err(io::Error::other("journal line contains a raw break"));
                }
                return internal_files::append_line(path, &text);
            }
            let key_file = key_path(path);
            if fs::symlink_metadata(&key_file).is_ok() {
                internal_files::erase_one(&key_file)?;
            }
            create_key(path)?
        }
    };
    let text = sealed_text(line, &key)?;
    if text.contains('\n') || text.contains('\r') {
        return Err(io::Error::other("journal line contains a raw break"));
    }
    internal_files::append_line(path, &text)
}

enum KeyFile {
    Present([u8; 32]),
    Absent,
}

fn key_owner(path: &Path) -> PathBuf {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return path.to_path_buf();
    };
    if let Some(stripped) = name.strip_suffix(".receipts") {
        return path.with_file_name(stripped);
    }
    if let Some(stripped) = name.strip_suffix(".1") {
        return path.with_file_name(stripped);
    }
    path.to_path_buf()
}

fn key_path(path: &Path) -> PathBuf {
    let owner = key_owner(path);
    let mut name = owner
        .file_name()
        .map(|name| name.to_os_string())
        .unwrap_or_default();
    name.push(".key");
    owner.with_file_name(name)
}

fn read_key(path: &Path) -> io::Result<KeyFile> {
    match fs::read(key_path(path)) {
        Ok(bytes) if bytes.len() == 32 => {
            let mut key = [0u8; 32];
            key.copy_from_slice(&bytes);
            Ok(KeyFile::Present(key))
        }
        // Any other length, including a longer file, is not a key.
        Ok(_) => Ok(KeyFile::Absent),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(KeyFile::Absent),
        Err(error) => Err(error),
    }
}

fn history_started(path: &Path) -> io::Result<bool> {
    let journal = key_owner(path);
    let files = [
        journal.clone(),
        internal_files::rotated_path(&journal),
        receipts_path(&journal),
    ];
    for file in files {
        if fs::symlink_metadata(&file).is_err() {
            continue;
        }
        let text = internal_files::read_text(&file)?;
        if text.lines().any(|line| !line.is_empty()) {
            return Ok(true);
        }
    }
    Ok(false)
}

fn create_key(path: &Path) -> io::Result<[u8; 32]> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|error| io::Error::other(error.to_string()))?;
    write_key_file(&key_path(path), &key)?;
    Ok(key)
}

#[cfg(unix)]
fn write_key_file(path: &Path, key: &[u8]) -> io::Result<()> {
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
    let mut file = File::options()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(key)?;
    file.sync_all()?;
    let mode = file.metadata()?.permissions().mode();
    if mode & 0o077 != 0 {
        internal_files::erase_one(path)?;
        return Err(io::Error::other("receipt key is readable by others"));
    }
    Ok(())
}

#[cfg(windows)]
fn write_key_file(path: &Path, key: &[u8]) -> io::Result<()> {
    // The bytes are written only after the access list is restricted, so a
    // crash in between leaves an empty file, not a readable key.
    let file = File::options().write(true).create_new(true).open(path)?;
    file.sync_all()?;
    drop(file);
    if let Err(error) = restrict_key(path) {
        let _ = internal_files::erase_one(path);
        return Err(error);
    }
    let wrote = (|| {
        let mut file = File::options().write(true).open(path)?;
        file.write_all(key)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(error) = wrote {
        let _ = internal_files::erase_one(path);
        return Err(error);
    }
    Ok(())
}

#[cfg(windows)]
fn restrict_key(path: &Path) -> io::Result<()> {
    platform::restrict_to_current_user(path, false)
}

#[cfg(windows)]
fn restrict_directory(directory: &Path) -> io::Result<()> {
    platform::restrict_to_current_user(directory, true)
}

fn sealed_text(line: &JournalLine, key: &[u8; 32]) -> io::Result<String> {
    let mut unsigned = line.clone();
    unsigned.mac = None;
    let canonical = serde_json::to_string(&unsigned).map_err(io::Error::other)?;
    let mac = blake3::keyed_hash(key, canonical.as_bytes())
        .to_hex()
        .to_string();
    unsigned.mac = Some(mac);
    serde_json::to_string(&unsigned).map_err(io::Error::other)
}

fn mac_matches(line: &JournalLine, key: &[u8; 32]) -> io::Result<bool> {
    let Some(provided) = line.mac.as_deref() else {
        return Ok(false);
    };
    let mut unsigned = line.clone();
    unsigned.mac = None;
    let canonical = serde_json::to_string(&unsigned).map_err(io::Error::other)?;
    let expected = blake3::keyed_hash(key, canonical.as_bytes()).to_hex();
    Ok(provided == expected.as_str())
}

fn origin_allowed(record: &JournalLine) -> bool {
    let Some(scope) = record.scope.as_deref() else {
        return false;
    };
    let path = crate::safety::logical::parse(host_os(), &record.path);
    let root = crate::safety::logical::parse(host_os(), scope);
    if !crate::safety::logical::strictly_inside(&root, &path) {
        return false;
    }
    ancestors_are_plain(Path::new(&record.path))
}

fn ancestors_are_plain(path: &Path) -> bool {
    let mut cursor = path.to_path_buf();
    while cursor.pop() {
        if cursor.as_os_str().is_empty() {
            break;
        }
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.file_type().is_symlink() => return false,
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(_) => return false,
        }
    }
    true
}

fn trim_journal(options: &ExecuteOptions<'_>) -> io::Result<()> {
    let oldest = options
        .now
        .checked_sub(options.retention)
        .map(unix_seconds)
        .unwrap_or(0);
    let text = internal_files::read_text(options.journal_path)?;
    let records: Vec<JournalLine> = text
        .lines()
        .filter_map(|line| serde_json::from_str::<JournalLine>(line).ok())
        .collect();
    // An intention without a result is never dropped, however old.
    let open: std::collections::HashSet<String> = open_intentions(&records)
        .into_iter()
        .map(|line| line.id)
        .collect();
    let mut kept = String::new();
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<JournalLine>(line) else {
            kept.push_str(line);
            kept.push('\n');
            continue;
        };
        let unresolved = record.result == "intended" && open.contains(&record.id);
        if record.at >= oldest || unresolved || destination_still_there(&record) {
            kept.push_str(line);
            kept.push('\n');
        }
    }
    internal_files::rewrite_atomically(options.journal_path, &kept)
}

fn destination_still_there(record: &JournalLine) -> bool {
    record.result == "moved"
        && record
            .destination
            .as_deref()
            .is_some_and(|path| fs::symlink_metadata(path).is_ok())
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct JournalLine {
    at: u64,
    id: String,
    rule: String,
    path: String,
    bytes: u64,
    disposal: String,
    result: String,
    reason: Option<String>,
    destination: Option<String>,
    content: Option<String>,
    mode: Option<u32>,
    modified_ns: Option<u64>,
    readonly: Option<bool>,
    #[serde(default)]
    identity_device: Option<u64>,
    #[serde(default)]
    identity_index: Option<u64>,
    #[serde(default)]
    length: Option<u64>,
    #[serde(default)]
    directory: bool,
    #[serde(default)]
    scope: Option<String>,
    #[serde(default)]
    home: Option<String>,
    /// The disk that held the trash or vault folder when the item arrived.
    /// An empty mount point left by an unplugged disk sits on another disk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    holder_device: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    mac: Option<String>,
}

fn holder_device_of(destination: Option<&str>) -> Option<u64> {
    let holder = Path::new(destination?).parent()?;
    file_identity(holder).ok().map(|identity| identity.device)
}

fn content_hash(path: &Path) -> io::Result<Option<String>> {
    if fs::symlink_metadata(path).is_err() {
        return Ok(None);
    }
    let mut hasher = blake3::Hasher::new();
    hash_path(path, Path::new(""), &mut hasher)?;
    Ok(Some(hasher.finalize().to_hex().to_string()))
}

fn holds_link(path: &Path) -> io::Result<bool> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Ok(true);
    }
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            if holds_link(&entry?.path())? {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

fn hash_path(path: &Path, relative: &Path, hasher: &mut blake3::Hasher) -> io::Result<()> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        // A link carried inside a folder counts by its target text, never by
        // what it points to. The marker keeps it apart from a file's bytes.
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update(&[1]);
        hasher.update(fs::read_link(path)?.as_os_str().as_encoded_bytes());
        return Ok(());
    }
    if meta.is_dir() {
        let mut names = Vec::new();
        for entry in fs::read_dir(path)? {
            names.push(entry?.file_name());
        }
        names.sort();
        for name in names {
            hash_path(&path.join(&name), &relative.join(&name), hasher)?;
        }
        Ok(())
    } else {
        hasher.update(relative.to_string_lossy().as_bytes());
        hasher.update(&[0]);
        let mut file = open_read(path)?;
        // Pure-Rust BLAKE3 spread over the cores: large chunks let it split.
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update_rayon(&buffer[..read]);
        }
        Ok(())
    }
}

fn current_mode(path: &Path) -> io::Result<Option<u32>> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if fs::symlink_metadata(path).is_err() {
            return Ok(None);
        }
        Ok(Some(
            fs::symlink_metadata(path)?.permissions().mode() & 0o7777,
        ))
    }
    #[cfg(not(unix))]
    {
        let _ = path;
        Ok(None)
    }
}

fn current_modified_ns(path: &Path) -> io::Result<Option<u64>> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let modified = meta.modified()?;
    let nanos = modified
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_nanos();
    u64::try_from(nanos)
        .map(Some)
        .map_err(|_| io::Error::other("mtime does not fit"))
}

fn current_readonly(path: &Path) -> io::Result<Option<bool>> {
    #[cfg(windows)]
    {
        if fs::symlink_metadata(path).is_err() {
            return Ok(None);
        }
        Ok(Some(fs::symlink_metadata(path)?.permissions().readonly()))
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(None)
    }
}

fn set_mode(path: &Path, mode: u32) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::symlink_metadata(path)?.permissions();
        permissions.set_mode(mode & 0o7777);
        fs::set_permissions(path, permissions)
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
        Ok(())
    }
}

fn set_modified_ns(path: &Path, modified_ns: u64) -> io::Result<()> {
    let modified = UNIX_EPOCH + std::time::Duration::from_nanos(modified_ns);
    let file = open_for_times(path)?;
    file.set_times(
        FileTimes::new()
            .set_modified(modified)
            .set_accessed(modified),
    )
}

/// Opens a handle that can change timestamps without write access to the
/// bytes. On Unix the owner can do that through a read-only handle. On
/// Windows `SetFileTime` needs `FILE_WRITE_ATTRIBUTES`, which a read-only
/// file still grants. A directory needs the backup flag there.
fn open_for_times(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    #[cfg(unix)]
    {
        options.read(true);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_WRITE_ATTRIBUTES: u32 = 0x100;
        const SYNCHRONIZE: u32 = 0x0010_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        options.access_mode(FILE_WRITE_ATTRIBUTES | SYNCHRONIZE);
        if fs::symlink_metadata(path)?.is_dir() {
            options.custom_flags(FILE_FLAG_BACKUP_SEMANTICS);
        }
    }
    options.open(path)
}

fn set_readonly(path: &Path, readonly: bool) -> io::Result<()> {
    let mut permissions = fs::symlink_metadata(path)?.permissions();
    permissions.set_readonly(readonly);
    fs::set_permissions(path, permissions)
}

#[cfg(unix)]
fn device_of(_path: &Path, meta: &fs::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(meta.dev())
}

#[cfg(windows)]
fn device_of(path: &Path, _meta: &fs::Metadata) -> Option<u64> {
    // `MetadataExt::volume_serial_number` is unstable. The volume comes from
    // the same safe identity read used everywhere else.
    file_identity(path).ok().map(|identity| identity.device)
}

#[cfg(unix)]
fn open_read(path: &Path) -> io::Result<File> {
    use rustix::fs::{Mode, OFlags, openat};
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("file has no parent"))?;
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("file has no name"))?;
    let directory = open_dir_nofollow(parent)?;
    let descriptor = openat(
        directory,
        name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    Ok(File::from(descriptor))
}

#[cfg(windows)]
fn open_read(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
}

#[cfg(target_os = "linux")]
fn recorded_device(raw: u64) -> io::Result<u64> {
    Ok(raw)
}

#[cfg(all(unix, not(target_os = "linux")))]
fn recorded_device(raw: i32) -> io::Result<u64> {
    u64::try_from(raw).map_err(|_| io::Error::other("device id"))
}

#[cfg(unix)]
fn move_tree(
    source: &Path,
    dest_dir: &Path,
    new_name: &std::ffi::OsStr,
    expected: FileIdentity,
) -> io::Result<()> {
    use rustix::fs::{AtFlags, Mode, OFlags, fstat, openat, statat};
    let parent = source
        .parent()
        .ok_or_else(|| io::Error::other("file has no parent"))?;
    let source_name = source
        .file_name()
        .ok_or_else(|| io::Error::other("file has no name"))?;
    let source_dir = open_dir_nofollow(parent)?;
    let source_file = openat(
        &source_dir,
        source_name,
        OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let stat = fstat(&source_file)?;
    let live = FileIdentity {
        device: recorded_device(stat.st_dev)?,
        index: stat.st_ino,
    };
    drop(source_file);
    if live != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "identity changed before the move",
        ));
    }
    let destination_dir = open_dir_nofollow(dest_dir)?;
    match statat(&destination_dir, new_name, AtFlags::SYMLINK_NOFOLLOW) {
        Ok(_) => {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "destination exists",
            ));
        }
        Err(error) if io::Error::from(error).kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    rename_no_replace(&source_dir, source_name, &destination_dir, new_name)
}

/// The check above can be outrun by a file created in between. The rename
/// itself refuses an existing name, on macOS as on Linux.
#[cfg(unix)]
fn rename_no_replace(
    source_dir: &rustix::fd::OwnedFd,
    source_name: &std::ffi::OsStr,
    destination_dir: &rustix::fd::OwnedFd,
    new_name: &std::ffi::OsStr,
) -> io::Result<()> {
    use rustix::fs::{RenameFlags, renameat_with};
    renameat_with(
        source_dir,
        source_name,
        destination_dir,
        new_name,
        RenameFlags::NOREPLACE,
    )?;
    Ok(())
}

#[cfg(unix)]
fn open_dir_nofollow(path: &Path) -> io::Result<rustix::fd::OwnedFd> {
    use rustix::fs::{CWD, Mode, OFlags, openat};
    use std::path::Component;
    if !path.is_absolute() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "directory is not absolute",
        ));
    }
    let mut directory = openat(
        CWD,
        "/",
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    for component in path.components() {
        match component {
            Component::RootDir => {}
            Component::Normal(name) => {
                directory = openat(
                    &directory,
                    name,
                    OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
                    Mode::empty(),
                )?;
            }
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "directory component is not plain",
                ));
            }
        }
    }
    Ok(directory)
}

#[cfg(windows)]
fn move_tree(
    source: &Path,
    dest_dir: &Path,
    new_name: &std::ffi::OsStr,
    expected: FileIdentity,
) -> io::Result<()> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    const DELETE: u32 = 0x0001_0000;
    const FILE_READ_ATTRIBUTES: u32 = 0x80;
    const GENERIC_READ: u32 = 0x8000_0000;
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const FILE_LIST_DIRECTORY: u32 = 0x1;
    const FILE_ADD_FILE: u32 = 0x2;
    const FILE_ADD_SUBDIRECTORY: u32 = 0x4;
    const FILE_TRAVERSE: u32 = 0x20;
    const FILE_SHARE_READ: u32 = 0x1;
    const FILE_SHARE_WRITE: u32 = 0x2;
    let tag =
        |step: &str, error: io::Error| io::Error::new(error.kind(), format!("{step}: {error}"));
    if reparse_ancestor(source).map_err(|error| tag("ancestor", error))?
        || reparse_ancestor(dest_dir).map_err(|error| tag("ancestor", error))?
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "ancestor is a reparse point",
        ));
    }
    let meta = fs::symlink_metadata(source)?;
    if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "source is a reparse point",
        ));
    }
    let file = File::options()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES | GENERIC_READ | SYNCHRONIZE)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(source)
        .map_err(|error| tag("open-source", error))?;
    let owned = winapi_util::Handle::from_file(file);
    let info = winapi_util::file::information(&owned).map_err(|error| tag("identity", error))?;
    let live = FileIdentity {
        device: info.volume_serial_number(),
        index: info.file_index(),
    };
    if live != expected {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "identity changed before the move",
        ));
    }
    // Open the directory itself. A link or a junction is refused from this
    // handle, and the rename uses this same handle, not the path.
    let directory = File::options()
        .access_mode(
            FILE_LIST_DIRECTORY
                | FILE_ADD_FILE
                | FILE_ADD_SUBDIRECTORY
                | FILE_TRAVERSE
                | SYNCHRONIZE,
        )
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(dest_dir)
        .map_err(|error| tag("open-directory", error))?;
    let directory_owned = winapi_util::Handle::from_file(directory);
    let directory_info = winapi_util::file::information(&directory_owned)
        .map_err(|error| tag("directory-identity", error))?;
    if directory_info.file_attributes() & u64::from(FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "destination is a reparse point (device {}, index {})",
                directory_info.volume_serial_number(),
                directory_info.file_index()
            ),
        ));
    }
    platform::rename_opened_no_replace(owned.as_file(), directory_owned.as_file(), new_name)
        .map_err(|error| tag("rename", error))
}

#[cfg(windows)]
fn reparse_ancestor(path: &Path) -> io::Result<bool> {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
    let mut cursor = path.parent();
    while let Some(directory) = cursor {
        if directory.as_os_str().is_empty() {
            break;
        }
        if directory.parent().is_none() {
            break;
        }
        let meta = fs::symlink_metadata(directory)?;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Ok(true);
        }
        cursor = directory.parent();
    }
    Ok(false)
}

fn faithful_copy(source: &Path, destination: &Path) -> io::Result<()> {
    copy_verified(source, destination, false)
}

/// Copy onto a name created for this call. The destination is never replaced.
fn copy_verified(source: &Path, destination: &Path, exclusive: bool) -> io::Result<()> {
    if let Some(reason) = refusal(source)? {
        return Err(io::Error::new(io::ErrorKind::InvalidData, reason));
    }
    copy_tree_at(source, destination, exclusive)?;
    if content_hash(source)?.as_deref() != content_hash(destination)?.as_deref() {
        let _ = delete_tree(destination);
        return Err(io::Error::other("copied bytes differ"));
    }
    Ok(())
}

/// Put `source` at `destination` without ever opening `destination` itself.
/// A crash or a full disk leaves the temporary sibling, not a short file at
/// the origin. That sibling is not the restored file: only the final name is.
fn install_verified_copy(source: &Path, destination: &Path) -> io::Result<()> {
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other("original has no parent"))?;
    let name = destination
        .file_name()
        .ok_or_else(|| io::Error::other("original has no name"))?;
    let temporary = partial_beside(parent);
    let installed = (|| {
        copy_verified(source, &temporary, true)?;
        internal_files::sync_containing_directory(&temporary)?;
        let identity = file_identity(&temporary)?;
        move_tree(&temporary, parent, name, identity)
    })();
    if let Err(error) = installed {
        let _ = delete_tree(&temporary);
        return Err(error);
    }
    Ok(())
}

fn partial_beside(parent: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TICK: AtomicU64 = AtomicU64::new(0);
    parent.join(format!(
        ".arkwren-partial-{}-{}",
        std::process::id(),
        TICK.fetch_add(1, Ordering::Relaxed)
    ))
}

fn refusal(path: &Path) -> io::Result<Option<&'static str>> {
    let meta = fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() {
        return Ok(Some("symlink"));
    }
    if extra_link(path, &meta)? {
        return Ok(Some("hard-link"));
    }
    #[cfg(windows)]
    if let Some(reason) = windows_refusal(path, &meta)? {
        return Ok(Some(reason));
    }
    if meta.is_dir() {
        for entry in fs::read_dir(path)? {
            if let Some(reason) = refusal(&entry?.path())? {
                return Ok(Some(reason));
            }
        }
    }
    Ok(None)
}

#[cfg(unix)]
fn extra_link(path: &Path, meta: &fs::Metadata) -> io::Result<bool> {
    use std::os::unix::fs::MetadataExt;
    let _ = path;
    Ok(meta.is_file() && meta.nlink() > 1)
}

#[cfg(windows)]
fn windows_refusal(path: &Path, meta: &fs::Metadata) -> io::Result<Option<&'static str>> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static TICK: AtomicU64 = AtomicU64::new(0);
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("file has no parent"))?;
    let probe = parent.join(format!(
        ".arkwren-probe-{}-{}",
        std::process::id(),
        TICK.fetch_add(1, Ordering::Relaxed)
    ));
    if meta.is_dir() {
        fs::create_dir(&probe)?;
    } else {
        File::create(&probe)?;
    }
    let found = platform::copy_refusal(path, &probe);
    let removed = delete_tree(&probe);
    match (found, removed) {
        (Ok(reason), Ok(())) => Ok(reason),
        (Err(error), _) => Err(error),
        (Ok(_), Err(error)) => Err(error),
    }
}

#[cfg(windows)]
fn extra_link(path: &Path, meta: &fs::Metadata) -> io::Result<bool> {
    if !meta.is_file() {
        return Ok(false);
    }
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
    const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)?;
    let handle = winapi_util::Handle::from_file(file);
    let info = winapi_util::file::information(&handle)?;
    Ok(info.number_of_links() > 1)
}

fn copy_tree_at(source: &Path, destination: &Path, exclusive: bool) -> io::Result<()> {
    let meta = fs::symlink_metadata(source)?;
    if meta.file_type().is_symlink() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "symlink"));
    }
    if meta.is_dir() {
        fs::create_dir(destination)?;
        // Private until the real mode is applied, so the copy is not open
        // while its children are still being written.
        #[cfg(unix)]
        set_mode(destination, 0o700)?;
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            if let Err(error) = copy_tree_at(
                &entry.path(),
                &destination.join(entry.file_name()),
                exclusive,
            ) {
                let _ = delete_tree(destination);
                return Err(error);
            }
        }
    } else if meta.is_file() {
        let mut input = open_read(source)?;
        let mut output = create_private(destination, exclusive)?;
        if let Err(error) = io::copy(&mut input, &mut output) {
            if exclusive {
                let _ = delete_tree(destination);
            }
            return Err(error);
        }
        if let Err(error) = output.sync_all() {
            if exclusive {
                let _ = delete_tree(destination);
            }
            return Err(error);
        }
    } else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"));
    }
    if let Err(error) = copy_metadata(source, destination) {
        let _ = delete_tree(destination);
        return Err(error);
    }
    Ok(())
}

fn create_private(destination: &Path, exclusive: bool) -> io::Result<File> {
    let mut options = File::options();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        // Owner-only until the original mode is applied below.
        options.mode(0o600);
    }
    if exclusive {
        options.create_new(true);
    } else {
        options.create(true).truncate(true);
    }
    options.open(destination)
}

fn recorded_source_mode(journal: &Path, id: &str) -> Option<u32> {
    recorded_intention(journal, id).and_then(|record| record.mode)
}

/// The last intention line written for `id`: what the original looked like.
fn recorded_intention(journal: &Path, id: &str) -> Option<JournalLine> {
    let text = internal_files::read_text(journal).ok()?;
    let mut found = None;
    for line in text.lines() {
        if line.is_empty() {
            continue;
        }
        let Ok(record) = serde_json::from_str::<JournalLine>(line) else {
            continue;
        };
        if record.id == id && record.result == "intended" {
            found = Some(record);
        }
    }
    found
}

/// The copy must still carry every permission bit of the original. Bits the
/// filesystem adds on its own are not a loss.
fn mode_carried(source: u32, copy: u32) -> bool {
    let source = source & 0o7777;
    let copy = copy & 0o7777;
    source & copy == source
}

fn copy_metadata(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(unix)]
    copy_xattrs(source, destination)?;
    // Times go on before the mode, the read-only attribute and any access
    // rule. A write handle is refused once those are in place.
    let meta = fs::symlink_metadata(source)?;
    let modified = meta.modified()?;
    let accessed = meta.accessed().unwrap_or(modified);
    apply_times(destination, accessed, modified)?;
    if let Some(mode) = current_mode(source)? {
        set_mode(destination, mode)?;
        let copied = current_mode(destination)?.unwrap_or(0);
        if !mode_carried(mode, copied) {
            return Err(io::Error::other("copied permissions are narrower"));
        }
    }
    #[cfg(windows)]
    set_readonly(destination, meta.permissions().readonly())?;
    #[cfg(target_os = "macos")]
    {
        copy_user_flags(source, destination)?;
        copy_access_rules(source, destination)?;
    }
    Ok(())
}

fn limit_destination(directory: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        restrict_directory(directory)
    }
    #[cfg(not(windows))]
    {
        let _ = directory;
        Ok(())
    }
}

/// Lines printed by `ls -le`. The index is discarded. A permission line such
/// as the file's own mode does not start with that index.
#[cfg(any(test, target_os = "macos"))]
fn access_rules(listing: &str) -> Vec<String> {
    listing
        .lines()
        .filter_map(|line| {
            let (index, rule) = line.trim().split_once(':')?;
            if index.chars().all(|character| character.is_ascii_digit()) {
                let rule = rule.trim();
                if rule.is_empty() {
                    None
                } else {
                    Some(rule.to_string())
                }
            } else {
                None
            }
        })
        .collect()
}

#[cfg(target_os = "macos")]
fn rules_carried(source: &[String], copy: &[String]) -> bool {
    source
        .iter()
        .all(|rule| copy.iter().any(|found| found == rule))
}

#[cfg(target_os = "macos")]
fn copy_user_flags(source: &Path, destination: &Path) -> io::Result<()> {
    let wanted = user_flags(source)?;
    let octal = format!("{:o}", wanted);
    run_macos(
        "/usr/bin/chflags",
        &[std::ffi::OsStr::new(&octal), destination.as_os_str()],
    )?;
    let copied = user_flags(destination)?;
    if wanted & copied != wanted {
        return Err(io::Error::other("copied flags lost a user flag"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn user_flags(path: &Path) -> io::Result<u32> {
    use std::os::macos::fs::MetadataExt;
    // Owner flags. Compression, tracking and the data vault are set by the
    // system, so a copy is not refused for carrying or lacking them.
    const USER_SET_FLAGS: u32 = 0x0000_0001 | 0x0000_0002 | 0x0000_0004 | 0x0000_0008 | 0x0000_8000;
    Ok(fs::symlink_metadata(path)?.st_flags() & USER_SET_FLAGS)
}

#[cfg(target_os = "macos")]
fn copy_access_rules(source: &Path, destination: &Path) -> io::Result<()> {
    use std::ffi::OsStr;
    let source_text = run_macos("/bin/ls", &[OsStr::new("-le"), source.as_os_str()])?;
    let rules = access_rules(&source_text);
    for rule in &rules {
        run_macos(
            "/bin/chmod",
            &[OsStr::new("+a"), OsStr::new(rule), destination.as_os_str()],
        )?;
    }
    let copied = access_rules(&run_macos(
        "/bin/ls",
        &[OsStr::new("-le"), destination.as_os_str()],
    )?);
    if !rules_carried(&rules, &copied) {
        return Err(io::Error::other("copied access list lost a rule"));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
fn run_macos(program: &str, args: &[&std::ffi::OsStr]) -> io::Result<String> {
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    let started = std::time::Instant::now();
    loop {
        if started.elapsed() > std::time::Duration::from_secs(10) {
            let _ = child.kill();
            return Err(io::Error::other(format!("{program} exceeded 10 seconds")));
        }
        match child.try_wait()? {
            Some(status) => {
                let output = child.wait_with_output()?;
                if status.success() {
                    return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
                }
                let note = format!(
                    "{} {}",
                    String::from_utf8_lossy(&output.stdout),
                    String::from_utf8_lossy(&output.stderr)
                );
                let note: String = note.chars().take(200).collect();
                return Err(io::Error::other(format!("{program} failed: {note}")));
            }
            None => std::thread::sleep(std::time::Duration::from_millis(20)),
        }
    }
}

fn apply_times(path: &Path, accessed: SystemTime, modified: SystemTime) -> io::Result<()> {
    let file = open_for_times(path)?;
    file.set_times(
        FileTimes::new()
            .set_accessed(accessed)
            .set_modified(modified),
    )?;
    // Windows refuses to flush a handle that can only change attributes.
    // The date is already set. A writable file is flushed through a second
    // handle. A read-only file cannot be opened that way, so the directory
    // is synced instead.
    match file.sync_all() {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
            drop(file);
            match File::options().write(true).open(path) {
                Ok(writable) => writable.sync_all(),
                Err(denied) if denied.kind() == io::ErrorKind::PermissionDenied => {
                    internal_files::sync_containing_directory(path)
                }
                Err(denied) => Err(denied),
            }
        }
        Err(error) => Err(error),
    }
}

#[cfg(unix)]
fn copy_xattrs(source: &Path, destination: &Path) -> io::Result<()> {
    use rustix::buffer::spare_capacity;
    use rustix::fs::{
        XattrFlags, lgetxattr, lgetxattr_query, llistxattr, llistxattr_query, lsetxattr,
    };
    let size = match llistxattr_query(source) {
        Ok(size) => size,
        Err(error) if xattr_absent(&error) => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if size == 0 {
        return Ok(());
    }
    let mut listed = Vec::with_capacity(size);
    llistxattr(source, spare_capacity(&mut listed)).map_err(io::Error::from)?;
    let names: Vec<Vec<u8>> = listed
        .split(|byte| *byte == 0)
        .filter(|name| !name.is_empty())
        .map(|name| name.to_vec())
        .collect();
    for name in names {
        let value_len = match lgetxattr_query(source, &name) {
            Ok(len) => len,
            Err(error) if xattr_absent(&error) => continue,
            Err(error) => return Err(error.into()),
        };
        let mut value = vec![0u8; value_len];
        if value_len > 0 {
            lgetxattr(source, &name, &mut value[..]).map_err(io::Error::from)?;
        }
        if let Err(error) = lsetxattr(destination, &name, &value, XattrFlags::empty()) {
            let already = xattr_value(destination, &name).is_some_and(|found| found == value);
            if !already {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!("xattr: {}", String::from_utf8_lossy(&name)),
                ));
            }
            let _ = error;
        }
    }
    Ok(())
}

#[cfg(unix)]
fn xattr_value(path: &Path, name: &[u8]) -> Option<Vec<u8>> {
    use rustix::fs::{lgetxattr, lgetxattr_query};
    let len = lgetxattr_query(path, name).ok()?;
    let mut value = vec![0u8; len];
    if len > 0 {
        lgetxattr(path, name, &mut value[..]).ok()?;
    }
    Some(value)
}

#[cfg(unix)]
fn xattr_absent(error: &rustix::io::Errno) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Unsupported | io::ErrorKind::NotFound
    )
}

fn still_in_place(path: &Path, expected: FileIdentity) -> bool {
    let mut cursor = path.to_path_buf();
    while cursor.pop() && !cursor.as_os_str().is_empty() {
        match fs::symlink_metadata(&cursor) {
            Ok(meta) if meta.is_dir() && !meta.file_type().is_symlink() => {}
            _ => return false,
        }
    }
    let unlinked = fs::symlink_metadata(path).is_ok_and(|meta| !meta.file_type().is_symlink());
    unlinked && file_identity(path).is_ok_and(|identity| identity == expected)
}

fn delete_tree(path: &Path) -> io::Result<()> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    if meta.file_type().is_symlink() || meta.is_file() {
        fs::remove_file(path)
    } else if meta.is_dir() {
        fs::remove_dir_all(path)
    } else {
        Err(io::Error::new(io::ErrorKind::InvalidInput, "not a file"))
    }
}

#[cfg(any(test, all(unix, not(target_os = "macos"))))]
fn percent_encode(path: &Path) -> String {
    let mut encoded = String::new();
    for byte in path.to_string_lossy().bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'/' | b'-' | b'_' | b'.' | b'~') {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MaintenanceError {
    /// Not a task this door runs on this system.
    NotOffered,
    /// Needs administrator rights: left to the service.
    NeedsAdmin,
    /// The app named must be closed first.
    AppOpen(String),
    /// The database is not there.
    NotFound,
    /// The database failed its check; nothing was changed, or the copy was put back.
    Damaged(String),
    Failed(String),
}

/// Runs a program with separate arguments and no shell, stopped after
/// `limit`; its output is kept to 64 KB.
fn run_tool(program: &str, args: &[&str], limit: std::time::Duration) -> Result<String, String> {
    let mut child = std::process::Command::new(program)
        .args(args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|error| format!("{program}: {error}"))?;
    let started = std::time::Instant::now();
    loop {
        if started.elapsed() > limit {
            let _ = child.kill();
            return Err(format!("{program} exceeded {} seconds", limit.as_secs()));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = child
                    .wait_with_output()
                    .map_err(|error| format!("{program}: {error}"))?;
                let text = |bytes: &[u8]| -> String {
                    String::from_utf8_lossy(bytes)
                        .trim()
                        .chars()
                        .take(65_536)
                        .collect()
                };
                return if status.success() {
                    Ok(text(&output.stdout))
                } else {
                    Err(format!("{} {}", text(&output.stdout), text(&output.stderr))
                        .trim()
                        .to_string())
                };
            }
            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
            Err(error) => return Err(format!("{program}: {error}")),
        }
    }
}

/// The few maintenance commands this door starts, by task and system.
fn quick_command(task: &str) -> Result<(&'static str, &'static [&'static str]), MaintenanceError> {
    let os = host_os();
    match (task, os) {
        ("quicklook-cache", OsKind::Macos) => Ok(("/usr/bin/qlmanage", &["-r", "cache"])),
        ("dns-flush", OsKind::Windows) => Ok((r"C:\Windows\System32\ipconfig.exe", &["/flushdns"])),
        ("dns-flush", OsKind::Linux) => Ok(("/usr/bin/resolvectl", &["flush-caches"])),
        ("dns-flush", OsKind::Macos) => Err(MaintenanceError::NeedsAdmin),
        ("homebrew-cleanup", OsKind::Macos) => crate::maintenance::homebrew()
            .map(|brew| (brew, &["cleanup"] as &'static [&'static str]))
            .ok_or(MaintenanceError::NotFound),
        ("simulators-unavailable", OsKind::Macos) => {
            Ok(("/usr/bin/xcrun", &["simctl", "delete", "unavailable"]))
        }
        _ => Err(MaintenanceError::NotOffered),
    }
}

/// The program and arguments a quick task runs, for the preview.
pub fn maintenance_command(task: &str) -> Result<String, MaintenanceError> {
    let (program, args) = quick_command(task)?;
    Ok(std::iter::once(program)
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join(" "))
}

/// Runs a task that resets a cache the system rebuilds by itself. With
/// `simulate`, only says what would run.
pub fn run_quick_maintenance(
    task: &str,
    apps: &crate::apps::RunningApps,
    simulate: bool,
) -> Result<String, MaintenanceError> {
    let (program, args) = quick_command(task)?;
    if let Some(app) =
        crate::maintenance::maintenance_task(host_os(), task).and_then(|item| item.requires_closed)
        && apps.state(app) != AppState::Closed
    {
        return Err(MaintenanceError::AppOpen(app.to_string()));
    }
    if simulate {
        return maintenance_command(task);
    }
    run_tool(program, args, std::time::Duration::from_secs(900)).map_err(MaintenanceError::Failed)
}

/// The maintenance commands that need administrator rights. Only the
/// background service starts them.
fn admin_command(task: &str) -> Result<(&'static str, &'static [&'static str]), MaintenanceError> {
    match (task, host_os()) {
        ("dns-flush", OsKind::Macos) => Ok(("/usr/bin/dscacheutil", &["-flushcache"])),
        _ => Err(MaintenanceError::NotOffered),
    }
}

/// The program and arguments an administrator task runs, for the preview.
pub fn admin_maintenance_command(task: &str) -> Result<String, MaintenanceError> {
    let (program, args) = admin_command(task)?;
    Ok(std::iter::once(program)
        .chain(args.iter().copied())
        .collect::<Vec<_>>()
        .join(" "))
}

/// Runs a task that needs administrator rights. With `simulate`, only says
/// what would run. Without the rights, the system's own refusal comes back.
pub fn run_admin_maintenance(task: &str, simulate: bool) -> Result<String, MaintenanceError> {
    let (program, args) = admin_command(task)?;
    if simulate {
        return admin_maintenance_command(task);
    }
    run_tool(program, args, std::time::Duration::from_secs(60)).map_err(MaintenanceError::Failed)
}

/// Runs, or simulates, the selection the person confirmed on screen. The
/// items go to the trash chosen in the settings (or to the vault when the
/// plan says so): never a permanent deletion, never a quarantine. An item
/// whose app is open, or whose state cannot be read, is kept.
pub fn clean_selection(
    plan: &mut Plan,
    selection: &[String],
    places: &crate::Places,
    settings: &crate::Settings,
    home: &str,
    simulate: bool,
) -> Result<Report, String> {
    let token = plan
        .issue_token(selection)
        .map_err(|error| format!("{error:?}"))?;
    let exclusions =
        crate::read_exclusions(&places.exclusions_file).map_err(|error| error.to_string())?;
    let exclusion_refs: Vec<&str> = exclusions.iter().map(String::as_str).collect();
    let running = crate::running_apps();
    let app_state = |name: &str| match &running {
        Ok(running) => running.state(name),
        Err(_) => AppState::Unknown,
    };
    let options = ExecuteOptions {
        simulate,
        now: SystemTime::now(),
        home,
        exclusions: &exclusion_refs,
        trash_dir: if settings.system_trash {
            &places.system_trash
        } else {
            &places.folder_trash
        },
        system_trash: settings.system_trash,
        vault_dir: &places.vault,
        journal_path: &places.journal,
        permanent_confirmed: false,
        retention: std::time::Duration::from_secs(u64::from(settings.retention_days) * 86_400),
        app_state: &app_state,
        quarantine: None,
    };
    execute(plan, &token, selection, &options).map_err(|error| error.to_string())
}

/// What turning the scheduled scan on or off does, or would do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScheduleChange {
    /// The launch agent file, written or removed.
    pub file: PathBuf,
    /// Its new content; `None` when the schedule is off.
    pub text: Option<String>,
    /// The commands, as they are run.
    pub commands: Vec<String>,
    pub simulated: bool,
}

/// The name the system knows the scheduled scan by.
pub fn scan_agent_label() -> String {
    format!("{}.scan", crate::PRODUCT.identifier)
}

pub fn scan_agent_file(home: &Path) -> PathBuf {
    home.join("Library")
        .join("LaunchAgents")
        .join(format!("{}.plist", scan_agent_label()))
}

/// The launch agent that runs `program scan` at half past noon: every day,
/// every Monday, or the first of each month. launchd runs a missed time
/// when the computer wakes. `None` when the schedule is off.
pub fn scan_agent_text(
    program: &Path,
    schedule: crate::Schedule,
) -> Result<Option<String>, String> {
    let when = match schedule {
        crate::Schedule::Off => return Ok(None),
        crate::Schedule::Daily => "",
        crate::Schedule::Weekly => "        <key>Weekday</key>\n        <integer>1</integer>\n",
        crate::Schedule::Monthly => "        <key>Day</key>\n        <integer>1</integer>\n",
    };
    let program = program
        .to_str()
        .filter(|_| program.is_absolute())
        .ok_or("the scan program needs an absolute, readable path")?
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    Ok(Some(format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>Label</key>
    <string>{label}</string>
    <key>ProgramArguments</key>
    <array>
        <string>{program}</string>
        <string>scan</string>
    </array>
    <key>StartCalendarInterval</key>
    <dict>
        <key>Hour</key>
        <integer>12</integer>
        <key>Minute</key>
        <integer>30</integer>
{when}    </dict>
    <key>ProcessType</key>
    <string>Background</string>
    <key>LowPriorityIO</key>
    <true/>
</dict>
</plist>
"#,
        label = scan_agent_label(),
    )))
}

/// Turns the scheduled scan on, changes its rhythm, or turns it off, for
/// the person whose session this is. macOS only: a launch agent in their
/// own Library, loaded with `launchctl`. Simulated, it changes nothing and
/// says what it would do.
pub fn apply_scan_schedule(
    home: &Path,
    program: &Path,
    schedule: crate::Schedule,
    uid: u32,
    simulate: bool,
) -> Result<ScheduleChange, String> {
    if host_os() != OsKind::Macos {
        return Err("the scheduled scan is not offered on this system yet".to_string());
    }
    let file = scan_agent_file(home);
    let text = scan_agent_text(program, schedule)?;
    if text.is_some() && !program.is_file() {
        return Err(format!(
            "the scan program is missing: {}",
            program.display()
        ));
    }
    let domain = format!("gui/{uid}");
    let target = format!("{domain}/{}", scan_agent_label());
    let file_text = file.to_str().ok_or("the launch agent path is not text")?;
    const LAUNCHCTL: &str = "/bin/launchctl";
    let limit = std::time::Duration::from_secs(30);
    let stop = format!("{LAUNCHCTL} bootout {target}");
    let start = format!("{LAUNCHCTL} bootstrap {domain} {file_text}");
    if simulate {
        let mut commands = vec![stop];
        if text.is_some() {
            commands.push(start);
        }
        return Ok(ScheduleChange {
            file,
            text,
            commands,
            simulated: true,
        });
    }
    let mut commands = Vec::new();
    let home_text = home.to_str().ok_or("invalid home")?;
    let loc = crate::places(
        host_os(),
        &crate::EnvMap::from_pairs(&[("HOME", home_text)]),
    )
    .map_err(|e| e.to_string())?;
    let _schedule_gate = crate::desktop::acquire(&loc)
        .map_err(|e| e.to_string())?
        .ok_or("schedule busy")?;
    // `print` succeeds only for a loaded agent: one that is not loaded has
    // nothing to stop.
    if run_tool(LAUNCHCTL, &["print", &target], limit).is_ok() {
        run_tool(LAUNCHCTL, &["bootout", &target], limit)?;
        commands.push(stop);
    }
    match &text {
        Some(text) => {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder).map_err(|error| error.to_string())?;
            }
            internal_files::rewrite_atomically(&file, text).map_err(|error| error.to_string())?;
            run_tool(LAUNCHCTL, &["bootstrap", &domain, file_text], limit)?;
            commands.push(start);
        }
        None => internal_files::erase_one(&file).map_err(|error| error.to_string())?,
    }
    Ok(ScheduleChange {
        file,
        text,
        commands,
        simulated: false,
    })
}

/// The scan program: `arkwren-service`, beside the program that is running.
pub fn scan_program() -> Result<PathBuf, String> {
    let current = std::env::current_exe().map_err(|error| error.to_string())?;
    let folder = current
        .parent()
        .ok_or("the running program has no folder")?;
    let name = if cfg!(windows) {
        "arkwren-service.exe"
    } else {
        "arkwren-service"
    };
    Ok(folder.join(name))
}

/// The owner of the home folder: the person whose session gets the agent.
#[cfg(unix)]
fn owner_of(home: &Path) -> Result<u32, String> {
    use std::os::unix::fs::MetadataExt;
    Ok(fs::metadata(home).map_err(|error| error.to_string())?.uid())
}

#[cfg(not(unix))]
fn owner_of(_home: &Path) -> Result<u32, String> {
    Err("the scheduled scan is not offered on this system yet".to_string())
}

/// Changes the scan schedule for real and, only once the system accepted
/// it, saves the choice: the setting never says more than what runs.
pub fn set_scan_schedule(
    settings_file: &Path,
    home: &Path,
    schedule: crate::Schedule,
) -> Result<ScheduleChange, String> {
    let mut settings = crate::load_settings(settings_file).map_err(|error| error.to_string())?;
    let change = apply_scan_schedule(home, &scan_program()?, schedule, owner_of(home)?, false)?;
    settings.scan_schedule = schedule;
    crate::save_settings(settings_file, &settings).map_err(|error| error.to_string())?;
    Ok(change)
}

/// Where each app keeps the database a compaction may rewrite, under the
/// home folder; Mail keeps it in a folder named after its format version,
/// and the highest one is the one in use.
pub fn compactable_database(task: &str, home: &Path) -> Option<(PathBuf, &'static str)> {
    let library = home.join("Library");
    match task {
        "compact-safari" => Some((library.join("Safari").join("History.db"), "Safari")),
        "compact-messages" => Some((library.join("Messages").join("chat.db"), "Messages")),
        "compact-mail" => {
            let mail = library.join("Mail");
            let version = fs::read_dir(&mail)
                .ok()?
                .flatten()
                .filter_map(|entry| {
                    entry
                        .file_name()
                        .to_str()
                        .and_then(|name| name.strip_prefix('V'))
                        .and_then(|number| number.parse::<u32>().ok())
                })
                .max()?;
            Some((
                mail.join(format!("V{version}"))
                    .join("MailData")
                    .join("Envelope Index"),
                "Mail",
            ))
        }
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactReport {
    pub database: PathBuf,
    pub before: u64,
    /// Equal to `before` in a simulation.
    pub after: u64,
    /// The folder holding the copy taken first (none in a simulation).
    pub backup: Option<PathBuf>,
}

fn quick_check(database: &str) -> Result<(), MaintenanceError> {
    let answer = run_tool(
        "/usr/bin/sqlite3",
        &["-readonly", database, "PRAGMA quick_check;"],
        std::time::Duration::from_secs(300),
    )
    .map_err(MaintenanceError::Failed)?;
    if answer == "ok" {
        Ok(())
    } else {
        Err(MaintenanceError::Damaged(answer))
    }
}

/// Pin the database shown in the preview, including its Mail version.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompactTarget {
    path: PathBuf,
    identity: FileIdentity,
    bytes: u64,
    modified: SystemTime,
}
impl CompactTarget {
    pub fn capture(path: &Path) -> Result<Self, MaintenanceError> {
        if !ancestors_are_plain(path) {
            return Err(MaintenanceError::NotFound);
        }
        let meta = fs::symlink_metadata(path).map_err(|_| MaintenanceError::NotFound)?;
        if !meta.is_file() {
            return Err(MaintenanceError::NotFound);
        }
        for suffix in ["-wal", "-shm", "-journal"] {
            let mut companion = path.as_os_str().to_owned();
            companion.push(suffix);
            match fs::symlink_metadata(companion) {
                Ok(meta) if meta.is_file() => {}
                Err(e) if e.kind() == io::ErrorKind::NotFound => {}
                _ => return Err(MaintenanceError::NotFound),
            }
        }
        Ok(Self {
            path: path.to_owned(),
            identity: file_identity(path).map_err(|_| MaintenanceError::NotFound)?,
            bytes: meta.len(),
            modified: meta.modified().map_err(|_| MaintenanceError::NotFound)?,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    fn check(&self, path: &Path) -> Result<(), MaintenanceError> {
        if self.path != path || *self != Self::capture(path)? {
            return Err(MaintenanceError::Failed(
                "database changed since preview".into(),
            ));
        }
        Ok(())
    }
    pub fn confirm(
        &self,
        task: &str,
        home: &Path,
        apps: &crate::RunningApps,
        backups: &Path,
    ) -> Result<CompactReport, MaintenanceError> {
        compact_checked(task, home, apps, backups, false, Some(self))
    }
}

/// Rewrites an app's database without its free pages (SQLite `VACUUM`),
/// only with the app closed and the database passing its check. A copy of
/// the database and of its journal files is taken first into `backups`;
/// if the check fails after, the copy is put back.
pub fn compact_database(
    task: &str,
    home: &Path,
    apps: &crate::apps::RunningApps,
    backups: &Path,
    simulate: bool,
) -> Result<CompactReport, MaintenanceError> {
    compact_checked(task, home, apps, backups, simulate, None)
}

fn compact_checked(
    task: &str,
    home: &Path,
    apps: &crate::RunningApps,
    backups: &Path,
    simulate: bool,
    reviewed: Option<&CompactTarget>,
) -> Result<CompactReport, MaintenanceError> {
    if host_os() != OsKind::Macos {
        return Err(MaintenanceError::NotOffered);
    }
    let Some((database, app)) = compactable_database(task, home) else {
        return Err(MaintenanceError::NotOffered);
    };
    if apps.state(app) != AppState::Closed {
        return Err(MaintenanceError::AppOpen(app.to_string()));
    }
    let target = CompactTarget::capture(&database)?;
    if let Some(reviewed) = reviewed {
        reviewed.check(&database)?;
    }
    let before = target.bytes;
    let Some(text) = database.to_str() else {
        return Err(MaintenanceError::Failed(
            "the path is not valid text".to_string(),
        ));
    };
    quick_check(text)?;
    if simulate {
        return Ok(CompactReport {
            database,
            before,
            after: before,
            backup: None,
        });
    }
    target.check(&database)?;
    if !ancestors_are_plain(&backups.join("backup")) {
        return Err(MaintenanceError::NotFound);
    }
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| MaintenanceError::Failed(error.to_string()))?
        .as_nanos();
    let backup = backups.join(format!("{task}-{stamp:x}"));
    fs::create_dir_all(&backup).map_err(|error| MaintenanceError::Failed(error.to_string()))?;
    let mut copied = Vec::new();
    for suffix in ["", "-wal", "-shm"] {
        let source = PathBuf::from(format!("{text}{suffix}"));
        match fs::symlink_metadata(&source) {
            Ok(meta) if meta.is_file() => {}
            Err(e) if !suffix.is_empty() && e.kind() == io::ErrorKind::NotFound => continue,
            _ => return Err(MaintenanceError::NotFound),
        }
        let Some(name) = source.file_name() else {
            return Err(MaintenanceError::Failed("no file name".to_string()));
        };
        let copy = backup.join(name);
        let length = fs::copy(&source, &copy)
            .map_err(|error| MaintenanceError::Failed(format!("{}: {error}", source.display())))?;
        let original = fs::metadata(&source)
            .map_err(|error| MaintenanceError::Failed(error.to_string()))?
            .len();
        if length != original {
            return Err(MaintenanceError::Failed(format!(
                "{}: the copy is not complete",
                source.display()
            )));
        }
        copied.push((source, copy));
    }
    target.check(&database)?;
    let compacted = run_tool(
        "/usr/bin/sqlite3",
        &[text, "VACUUM;"],
        std::time::Duration::from_secs(600),
    );
    let checked = compacted
        .map_err(MaintenanceError::Failed)
        .and_then(|_| quick_check(text));
    if let Err(error) = checked {
        for (source, copy) in &copied {
            if !ancestors_are_plain(source)
                || !fs::symlink_metadata(source).is_ok_and(|m| m.is_file())
            {
                return Err(MaintenanceError::Failed(format!(
                    "unsafe restore target, backup in {}",
                    backup.display()
                )));
            }
            fs::copy(copy, source).map_err(|put_back| {
                MaintenanceError::Failed(format!(
                    "{error:?}; putting the copy back failed too: {put_back}; the copy is in {}",
                    backup.display()
                ))
            })?;
        }
        return Err(error);
    }
    let after = fs::metadata(&database)
        .map_err(|error| MaintenanceError::Failed(error.to_string()))?
        .len();
    Ok(CompactReport {
        database,
        before,
        after,
        backup: Some(backup),
    })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThinReport {
    pub app: PathBuf,
    /// Files that carried an Intel slice.
    pub files: usize,
    /// Bytes the Intel slices took.
    pub saved: u64,
    /// Where the original went, in the trash. None in a simulation.
    pub trashed: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThinError {
    /// Only on a Mac with Apple Silicon.
    NotOffered,
    /// Not an app this task touches, with the reason.
    NotEligible(&'static str),
    AppOpen(String),
    /// Nothing to remove.
    NothingToSave,
    /// The original does not pass the signature check: nothing could prove the copy.
    UnsignedOriginal(String),
    /// The thinned copy failed the check; it was removed and the app is untouched.
    SignatureBroken(String),
    Failed(String),
}

#[cfg(target_os = "macos")]
/// The bundle identifier and executable name from `Contents/Info.plist`.
fn bundle_names(app: &Path) -> Option<(String, String)> {
    let info = plist::Value::from_file(app.join("Contents").join("Info.plist")).ok()?;
    let dictionary = info.as_dictionary()?;
    let id = dictionary
        .get("CFBundleIdentifier")?
        .as_string()?
        .to_string();
    let executable = dictionary
        .get("CFBundleExecutable")?
        .as_string()?
        .to_string();
    Some((id, executable))
}

#[cfg(target_os = "macos")]
/// Why an app is not one this task touches, if it is not.
fn thin_refusal(app: &Path, home: &Path) -> Option<&'static str> {
    let in_place = app.parent().is_some_and(|parent| {
        parent == Path::new("/Applications") || parent == home.join("Applications")
    });
    if !in_place {
        return Some("not directly in /Applications or ~/Applications");
    }
    if app.extension().is_none_or(|extension| extension != "app")
        || !fs::symlink_metadata(app).is_ok_and(|meta| meta.is_dir())
    {
        return Some("not an app bundle");
    }
    let Some((id, _)) = bundle_names(app) else {
        return Some("no readable Info.plist");
    };
    if id.starts_with("com.apple.") {
        return Some("an Apple app");
    }
    if fs::symlink_metadata(app.join("Contents").join("_MASReceipt")).is_ok() {
        return Some("an App Store app");
    }
    None
}

#[cfg(target_os = "macos")]
fn verified(app: &Path) -> Result<(), String> {
    let Some(text) = app.to_str() else {
        return Err("the path is not valid text".to_string());
    };
    run_tool(
        "/usr/bin/codesign",
        &["--verify", "--deep", "--strict", text],
        std::time::Duration::from_secs(600),
    )
    .map(|_| ())
}

#[cfg(target_os = "macos")]
fn gatekeeper_accepts(app: &Path) -> bool {
    app.to_str().is_some_and(|text| {
        run_tool(
            "/usr/sbin/spctl",
            &["--assess", "--type", "execute", text],
            std::time::Duration::from_secs(120),
        )
        .is_ok()
    })
}

/// Removes the Intel part of an app's universal files, on a copy: the copy
/// is made with `ditto` beside the app, thinned with `lipo`, and must pass
/// `codesign --verify --deep --strict` (and Gatekeeper, when the original
/// passed it). Only then does the original go to the trash and the copy
/// take its name. Apple apps, App Store apps and apps that are open are
/// refused. The `home` names `~/Applications`.
#[cfg(target_os = "macos")]
pub fn thin_app(
    app: &Path,
    home: &Path,
    apps: &crate::apps::RunningApps,
    simulate: bool,
) -> Result<ThinReport, ThinError> {
    if std::env::consts::ARCH != "aarch64" {
        return Err(ThinError::NotOffered);
    }
    if let Some(reason) = thin_refusal(app, home) {
        return Err(ThinError::NotEligible(reason));
    }
    let Some((_, executable)) = bundle_names(app) else {
        return Err(ThinError::NotEligible("no readable Info.plist"));
    };
    if apps.state(&executable) != AppState::Closed {
        return Err(ThinError::AppOpen(executable));
    }
    let parts = crate::universal::intel_parts(app);
    if parts.is_empty() {
        return Err(ThinError::NothingToSave);
    }
    let saved: u64 = parts.iter().map(|part| part.intel).sum();
    verified(app).map_err(ThinError::UnsignedOriginal)?;
    if simulate {
        return Ok(ThinReport {
            app: app.to_path_buf(),
            files: parts.len(),
            saved,
            trashed: None,
        });
    }
    let copy = thinned_copy(app, &parts)?;
    let trashed = objc2::rc::autoreleasepool(|_| trash_url(app)).map_err(|_| {
        let _ = fs::remove_dir_all(&copy);
        ThinError::Failed(
            "the original could not go to the trash; the app is untouched".to_string(),
        )
    })?;
    if let Err(error) = fs::rename(&copy, app) {
        return Err(ThinError::Failed(format!(
            "the original is in the trash at {} and the thinned copy at {}; moving the copy failed: {error}",
            trashed.display(),
            copy.display()
        )));
    }
    Ok(ThinReport {
        app: app.to_path_buf(),
        files: parts.len(),
        saved,
        trashed: Some(trashed),
    })
}

/// A copy of `app` beside it, without the Intel slices of `parts`, that
/// passes the signature check (and Gatekeeper when the original does). On
/// any failure the copy is removed and the app is as it was.
#[cfg(target_os = "macos")]
fn thinned_copy(app: &Path, parts: &[crate::universal::IntelPart]) -> Result<PathBuf, ThinError> {
    let failed = |error: String| ThinError::Failed(error);
    let (Some(parent), Some(name)) = (app.parent(), app.file_name()) else {
        return Err(ThinError::NotEligible("not an app bundle"));
    };
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| failed(error.to_string()))?
        .as_nanos();
    let copy = parent.join(format!(
        ".{}.arkwren-thin-{stamp:x}",
        name.to_string_lossy()
    ));
    let (Some(source_text), Some(copy_text)) = (app.to_str(), copy.to_str()) else {
        return Err(ThinError::Failed("the path is not valid text".to_string()));
    };
    let outcome = (|| -> Result<(), ThinError> {
        run_tool(
            "/usr/bin/ditto",
            &[source_text, copy_text],
            std::time::Duration::from_secs(1800),
        )
        .map_err(failed)?;
        for part in parts {
            let relative = part
                .path
                .strip_prefix(app)
                .map_err(|error| failed(error.to_string()))?;
            let target = copy.join(relative);
            let thinned = PathBuf::from(format!("{}.arkwren-lipo", target.display()));
            let (Some(target_text), Some(thinned_text)) = (target.to_str(), thinned.to_str())
            else {
                return Err(failed("the path is not valid text".to_string()));
            };
            run_tool(
                "/usr/bin/lipo",
                &[target_text, "-remove", "x86_64", "-output", thinned_text],
                std::time::Duration::from_secs(300),
            )
            .map_err(failed)?;
            let permissions = fs::metadata(&target)
                .map_err(|error| failed(error.to_string()))?
                .permissions();
            fs::set_permissions(&thinned, permissions)
                .map_err(|error| failed(error.to_string()))?;
            fs::rename(&thinned, &target).map_err(|error| failed(error.to_string()))?;
        }
        verified(&copy).map_err(ThinError::SignatureBroken)?;
        if gatekeeper_accepts(app) && !gatekeeper_accepts(&copy) {
            return Err(ThinError::SignatureBroken(
                "Gatekeeper accepts the original but not the thinned copy".to_string(),
            ));
        }
        Ok(())
    })();
    if let Err(error) = outcome {
        // The copy is this task's own work: removing it leaves the app as it was.
        let _ = fs::remove_dir_all(&copy);
        return Err(error);
    }
    Ok(copy)
}

#[cfg(not(target_os = "macos"))]
pub fn thin_app(
    _app: &Path,
    _home: &Path,
    _apps: &crate::apps::RunningApps,
    _simulate: bool,
) -> Result<ThinReport, ThinError> {
    Err(ThinError::NotOffered)
}

/// Reads and changes a user setting. The real one runs `/usr/bin/gsettings`;
/// tests give a store in memory. Only this door changes a setting, and only
/// one on the closed list of `crate::privacy`.
pub trait SettingStore {
    fn read_value(&self, schema: &str, key: &str) -> Result<String, String>;
    fn put_value(&self, schema: &str, key: &str, value: &str) -> Result<(), String>;
}

/// The GSettings of the session, through `/usr/bin/gsettings`.
#[derive(Debug, Default)]
pub struct GSettings {
    /// Extra environment for the program, such as a test backend.
    env: Vec<(std::ffi::OsString, std::ffi::OsString)>,
}

impl GSettings {
    pub fn session() -> Self {
        Self::default()
    }

    pub fn with_env(env: Vec<(std::ffi::OsString, std::ffi::OsString)>) -> Self {
        Self { env }
    }

    fn run(&self, args: &[&str]) -> Result<String, String> {
        const PROGRAM: &str = "/usr/bin/gsettings";
        let mut child = std::process::Command::new(PROGRAM)
            .args(args)
            .envs(self.env.iter().map(|(name, value)| (name, value)))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .map_err(|error| format!("{PROGRAM}: {error}"))?;
        let started = std::time::Instant::now();
        loop {
            if started.elapsed() > std::time::Duration::from_secs(10) {
                let _ = child.kill();
                return Err(format!("{PROGRAM} exceeded 10 seconds"));
            }
            match child.try_wait() {
                Ok(Some(status)) => {
                    let output = child
                        .wait_with_output()
                        .map_err(|error| format!("{PROGRAM}: {error}"))?;
                    let text = |bytes: &[u8]| -> String {
                        String::from_utf8_lossy(bytes)
                            .trim()
                            .chars()
                            .take(400)
                            .collect()
                    };
                    return if status.success() {
                        Ok(text(&output.stdout))
                    } else {
                        Err(text(&output.stderr))
                    };
                }
                Ok(None) => std::thread::sleep(std::time::Duration::from_millis(20)),
                Err(error) => return Err(format!("{PROGRAM}: {error}")),
            }
        }
    }
}

impl SettingStore for GSettings {
    fn read_value(&self, schema: &str, key: &str) -> Result<String, String> {
        self.run(&["get", schema, key])
    }

    fn put_value(&self, schema: &str, key: &str, value: &str) -> Result<(), String> {
        self.run(&["set", schema, key, value]).map(|_| ())
    }
}

/// One setting change in the log, and whether it was set back.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettingRecord {
    pub id: String,
    pub schema: String,
    pub key: String,
    pub before: String,
    pub after: String,
    /// Seconds since 1970.
    pub at: u64,
    #[serde(default)]
    pub undone: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SettingError {
    /// Not on the closed list of settings this tool may change.
    NotOffered,
    /// The value is no longer the one shown or recorded: nothing was changed.
    Changed {
        now: String,
    },
    UnknownChange,
    AlreadyUndone,
    Failed(String),
}

#[derive(Serialize, Deserialize)]
struct UndoLine {
    undone: String,
}

fn append_line(log: &Path, line: &str) -> Result<(), SettingError> {
    let failed = |error: io::Error| SettingError::Failed(format!("{}: {error}", log.display()));
    if let Some(parent) = log.parent() {
        fs::create_dir_all(parent).map_err(failed)?;
    }
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log)
        .map_err(failed)?;
    file.write_all(format!("{line}\n").as_bytes())
        .map_err(failed)?;
    file.sync_all().map_err(failed)
}

/// Every change in the log, oldest first, with the ones set back marked.
pub fn setting_changes(log: &Path) -> Result<Vec<SettingRecord>, String> {
    let text = match fs::read_to_string(log) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(format!("{}: {error}", log.display())),
    };
    let mut records: Vec<SettingRecord> = Vec::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        if let Ok(record) = serde_json::from_str::<SettingRecord>(line) {
            records.push(record);
        } else if let Ok(undo) = serde_json::from_str::<UndoLine>(line) {
            if let Some(record) = records.iter_mut().find(|record| record.id == undo.undone) {
                record.undone = true;
            }
        } else {
            return Err(format!("{}: unreadable line", log.display()));
        }
    }
    Ok(records)
}

/// Sets one setting of the closed list from `from`, the value shown to the
/// person, to the suggested value. The log line with the value before is
/// written first; the value is read back after.
pub fn change_setting(
    log: &Path,
    store: &dyn SettingStore,
    schema: &str,
    key: &str,
    from: &str,
) -> Result<SettingRecord, SettingError> {
    let Some(choice) = crate::privacy::privacy_choice(schema, key) else {
        return Err(SettingError::NotOffered);
    };
    let now = store
        .read_value(schema, key)
        .map_err(SettingError::Failed)?;
    if now != from {
        return Err(SettingError::Changed { now });
    }
    let at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| SettingError::Failed(error.to_string()))?;
    let record = SettingRecord {
        id: format!("{:x}", at.as_nanos()),
        schema: schema.to_string(),
        key: key.to_string(),
        before: now,
        after: choice.suggested.to_string(),
        at: at.as_secs(),
        undone: false,
    };
    let line =
        serde_json::to_string(&record).map_err(|error| SettingError::Failed(error.to_string()))?;
    append_line(log, &line)?;
    store
        .put_value(schema, key, choice.suggested)
        .map_err(SettingError::Failed)?;
    let read_back = store
        .read_value(schema, key)
        .map_err(SettingError::Failed)?;
    if read_back != choice.suggested {
        return Err(SettingError::Failed(format!(
            "{schema} {key} reads {read_back} after the change"
        )));
    }
    Ok(record)
}

/// Sets a change back to the value before, only when the setting still has
/// the value this tool gave it.
pub fn undo_setting(
    log: &Path,
    store: &dyn SettingStore,
    id: &str,
) -> Result<SettingRecord, SettingError> {
    let records = setting_changes(log).map_err(SettingError::Failed)?;
    let Some(record) = records.into_iter().find(|record| record.id == id) else {
        return Err(SettingError::UnknownChange);
    };
    if record.undone {
        return Err(SettingError::AlreadyUndone);
    }
    if crate::privacy::privacy_choice(&record.schema, &record.key).is_none() {
        return Err(SettingError::NotOffered);
    }
    let now = store
        .read_value(&record.schema, &record.key)
        .map_err(SettingError::Failed)?;
    if now != record.after && now != record.before {
        return Err(SettingError::Changed { now });
    }
    if now == record.after {
        store
            .put_value(&record.schema, &record.key, &record.before)
            .map_err(SettingError::Failed)?;
        let read_back = store
            .read_value(&record.schema, &record.key)
            .map_err(SettingError::Failed)?;
        if read_back != record.before {
            return Err(SettingError::Failed(format!(
                "{} {} reads {read_back} after setting it back",
                record.schema, record.key
            )));
        }
    }
    let line = serde_json::to_string(&UndoLine {
        undone: record.id.clone(),
    })
    .map_err(|error| SettingError::Failed(error.to_string()))?;
    append_line(log, &line)?;
    Ok(SettingRecord {
        undone: true,
        ..record
    })
}

/// Keep the previous application in the private staging folder. A failed
/// exec returns to this process, so restore the original names atomically.
#[cfg(target_os = "macos")]
impl crate::updates::Ready {
    pub fn install(mut self) -> Result<(), crate::updates::Error> {
        use std::os::unix::process::CommandExt;
        self.recheck()?;
        let binary = self.installed.join("Contents/MacOS/arkwren-app");
        let result = replace_application(&self.staged, &self.installed, || {
            std::process::Command::new(binary)
                .arg("--background-update")
                .exec()
        });
        if matches!(result, Err(crate::updates::Error::Recovery)) {
            self.preserve = true;
        }
        result
    }
}

#[cfg(target_os = "macos")]
pub(crate) fn replace_application(
    staged: &std::path::Path,
    installed: &std::path::Path,
    relaunch: impl FnOnce() -> std::io::Error,
) -> Result<(), crate::updates::Error> {
    use crate::updates::Error;
    use rustix::fs::{CWD, RenameFlags, renameat_with};
    let exchange = || renameat_with(CWD, staged, CWD, installed, RenameFlags::EXCHANGE);
    exchange().map_err(|_| Error::Installation)?;
    let _launch_error = relaunch();
    exchange().map_err(|_| Error::Recovery)?;
    Err(Error::Restart)
}

#[cfg(test)]
mod tests {
    #[test]
    fn edit_while_sealing_does_not_remove_the_source() {
        use super::*;
        let folder = std::env::temp_dir().join(format!("arkwren-seal-{}", std::process::id()));
        fs::create_dir(&folder).expect("temporary home");
        let absolute = fs::canonicalize(&folder).expect("root");
        let name = absolute.to_str().expect("path");
        let home = name.strip_prefix(r"\\?\").unwrap_or(name);
        let root = Path::new(home);
        let path = root.join("sample");
        let journal = root.join("journal");
        let vault = root.join("sealed");
        fs::write(&path, b"before").expect("sample");
        let found = crate::Found {
            rule: "threat.sample".into(),
            path: path.clone(),
            scope: root.to_owned(),
            disposal: Disposal::Quarantine,
            grant: crate::Grant::Chosen,
            requires_closed: Vec::new(),
            suggested: false,
        };
        let now = SystemTime::now();
        let env = crate::EnvMap::from_pairs(&[("HOME", home)]);
        let plan = crate::chosen_plan(&[found], &env, &root.join("excluded"), now).expect("plan");
        let item = &plan.candidates()[0];
        let before = snapshot(&path).expect("snapshot");
        let store = Quarantine {
            dir: &vault,
            key: &[1; 32],
        };
        let options = ExecuteOptions {
            simulate: false,
            now,
            home,
            exclusions: &[],
            trash_dir: root,
            system_trash: false,
            vault_dir: root,
            journal_path: &journal,
            permanent_confirmed: false,
            retention: std::time::Duration::from_secs(86_400),
            app_state: &|_| AppState::Unknown,
            quarantine: Some(store),
        };
        prepare_journal(&journal, home).expect("journal");
        let name = stored_relative_name(item).expect("name");
        record_intention(item, &options, Some(&vault.join(name)), &before).expect("intention");
        let copy = seal_into(
            &path,
            item,
            &before,
            store,
            name,
            item.identity.expect("identity"),
        );
        assert!(matches!(copy, Place::Copied(..)));
        fs::write(&path, b"edited").expect("in-place edit");
        let file = File::options().write(true).open(&path).expect("open");
        file.set_modified(item.modified.expect("time"))
            .expect("reset timestamp");
        drop(file);
        assert!(
            matches!(settle(&path, item, &options, &before, copy), Place::Kept(reason) if reason == "changed")
        );
        assert_eq!(fs::read(&path).expect("kept"), b"edited");
        assert!(!vault.join(name).exists());
        fs::remove_dir_all(folder).expect("remove fixture");
    }

    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    mod thinning {
        use super::super::*;

        fn fake_app(home: &Path, id: &str) -> PathBuf {
            let app = home.join("Applications").join("Example.app");
            let contents = app.join("Contents");
            fs::create_dir_all(contents.join("MacOS")).expect("folders");
            fs::write(
                contents.join("Info.plist"),
                format!(
                    r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>{id}</string>
<key>CFBundleExecutable</key><string>Example</string>
<key>CFBundlePackageType</key><string>APPL</string>
</dict></plist>"#
                ),
            )
            .expect("plist");
            fs::copy("/usr/bin/true", contents.join("MacOS").join("Example")).expect("binary");
            let signed = std::process::Command::new("/usr/bin/codesign")
                .args(["--force", "--deep", "--sign", "-"])
                .arg(&app)
                .output()
                .expect("codesign");
            assert!(signed.status.success(), "{signed:?}");
            app
        }

        fn test_home(name: &str) -> PathBuf {
            let path =
                std::env::temp_dir().join(format!("arkwren-thin-{name}-{}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).expect("home");
            path
        }

        #[test]
        fn the_copy_loses_its_intel_part_and_keeps_a_valid_signature() {
            let home = test_home("copy");
            let app = fake_app(&home, "com.example.thin");
            assert_eq!(thin_refusal(&app, &home), None);
            let parts = crate::universal::intel_parts(&app);
            assert_eq!(parts.len(), 1);
            let copy = thinned_copy(&app, &parts).expect("thinned copy");
            let thinned = crate::universal::fat_slices(&copy.join("Contents/MacOS/Example"));
            assert!(
                thinned.is_none_or(|slices| slices
                    .iter()
                    .all(|slice| slice.cpu != crate::universal::CPU_X86_64)),
                "the Intel slice is gone"
            );
            assert!(verified(&copy).is_ok());
            assert_eq!(
                crate::universal::intel_parts(&app).len(),
                1,
                "the original is untouched"
            );
            let _ = fs::remove_dir_all(&home);
        }

        #[test]
        fn apple_store_and_misplaced_apps_are_refused() {
            let home = test_home("refused");
            let app = fake_app(&home, "com.apple.example");
            assert_eq!(thin_refusal(&app, &home), Some("an Apple app"));
            let other = home.join("Elsewhere.app");
            fs::create_dir_all(&other).expect("folder");
            assert_eq!(
                thin_refusal(&other, &home),
                Some("not directly in /Applications or ~/Applications")
            );
            let store = test_home("store");
            let store_app = fake_app(&store, "com.example.store");
            fs::create_dir_all(store_app.join("Contents/_MASReceipt")).expect("receipt");
            assert_eq!(thin_refusal(&store_app, &store), Some("an App Store app"));
            let running =
                crate::apps::RunningApps::from_names(["example".to_string()]).expect("apps");
            let fresh = test_home("open");
            let open_app = fake_app(&fresh, "com.example.open");
            assert_eq!(
                thin_app(&open_app, &fresh, &running, true),
                Err(ThinError::AppOpen("Example".to_string()))
            );
            let closed =
                crate::apps::RunningApps::from_names(["finder".to_string()]).expect("apps");
            let report = thin_app(&open_app, &fresh, &closed, true).expect("simulation");
            assert!(report.saved > 0 && report.trashed.is_none());
            for folder in [home, store, fresh] {
                let _ = fs::remove_dir_all(folder);
            }
        }
    }
    use super::percent_encode;
    use std::path::Path;

    #[test]
    fn an_open_intention_survives_the_rotation_of_the_journal() {
        let base = std::env::temp_dir().join(format!("arkwren-rotate-{}", std::process::id()));
        std::fs::create_dir_all(&base).expect("folder");
        let journal = base.join("journal.jsonl");
        let gone = base.join("gone").display().to_string();
        let line = |id: &str, result: &str| {
            serde_json::json!({
                "at": 1, "id": id, "rule": "r", "path": gone, "bytes": 1,
                "disposal": "trash", "result": result, "reason": null,
                "destination": gone, "content": null, "mode": null,
                "modified_ns": null, "readonly": null
            })
            .to_string()
        };
        let mut text = line("open", "intended");
        text.push('\n');
        let filler = line("done", "abandoned");
        while (text.len() as u64) <= super::JOURNAL_ROTATE_AT {
            text.push_str(&filler);
            text.push('\n');
        }
        std::fs::write(&journal, text).expect("journal");
        super::prepare_journal(&journal, &base.display().to_string()).expect("prepare");
        let current = std::fs::read_to_string(&journal).expect("current journal");
        std::fs::remove_dir_all(&base).expect("cleanup");
        assert!(current.contains("\"id\":\"open\""), "{current}");
        assert!(!current.contains("\"id\":\"done\""));
    }

    #[cfg(unix)]
    #[test]
    fn a_parent_swapped_for_a_link_stops_a_permanent_deletion() {
        let base = std::fs::canonicalize(std::env::temp_dir())
            .expect("temp")
            .join(format!("arkwren-swap-{}", std::process::id()));
        let parent = base.join("cache");
        let file = parent.join("a.txt");
        std::fs::create_dir_all(&parent).expect("folders");
        std::fs::write(&file, b"cache").expect("file");
        let identity = crate::plan::file_identity(&file).expect("identity");
        assert!(super::still_in_place(&file, identity));
        // Another folder with the same file takes the place of `cache`.
        let elsewhere = base.join("elsewhere");
        std::fs::rename(&parent, &elsewhere).expect("move away");
        std::os::unix::fs::symlink(&elsewhere, &parent).expect("link");
        assert!(!super::still_in_place(&file, identity));
        std::fs::remove_dir_all(&base).expect("cleanup");
    }

    #[test]
    fn a_journal_reason_cannot_break_the_line() {
        let text = serde_json::json!({ "reason": "line\nbreak\u{0001}" }).to_string();
        assert!(!text.contains('\n'));
        assert!(text.contains("\\n"));
    }

    #[test]
    fn the_receipt_keeps_the_original_mode() {
        let directory = std::env::temp_dir().join(format!(
            "arkwren-mode-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir(&directory).expect("dir");
        let journal = directory.join("journal.jsonl");
        std::fs::write(
            &journal,
            "{\"at\":1,\"id\":\"1\",\"rule\":\"r\",\"path\":\"/a\",\"bytes\":1,\"disposal\":\"trash\",\"result\":\"intended\",\"reason\":null,\"destination\":null,\"content\":null,\"mode\":384,\"modified_ns\":null,\"readonly\":null}\n{\"at\":2,\"id\":\"1\",\"rule\":\"r\",\"path\":\"/a\",\"bytes\":1,\"disposal\":\"trash\",\"result\":\"intended\",\"reason\":null,\"destination\":null,\"content\":null,\"mode\":448,\"modified_ns\":null,\"readonly\":null}\n",
        )
        .expect("journal");
        assert_eq!(super::recorded_source_mode(&journal, "1"), Some(448));
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn copied_permissions_keep_the_original_bits() {
        assert!(super::mode_carried(0o600, 0o700));
        assert!(super::mode_carried(0o644, 0o644));
        assert!(!super::mode_carried(0o644, 0o600));
    }

    #[test]
    fn an_access_rule_line_is_kept() {
        let listing = "-rw-r--r--  1 user staff 1 Dec 11 21:00 file\n 0: group:staff deny write\n";
        assert_eq!(
            super::access_rules(listing),
            vec!["group:staff deny write".to_string()]
        );
    }

    #[test]
    fn the_trashed_item_is_found_by_identity_not_by_order() {
        let directory = std::env::temp_dir().join(format!(
            "arkwren-pick-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir(&directory).expect("dir");
        let older = directory.join("older");
        let ours = directory.join("ours");
        std::fs::write(&older, b"older").expect("older");
        std::fs::write(&ours, b"ours").expect("ours");
        let expected = crate::plan::file_identity(&ours).expect("identity");
        let missing = directory.join("missing");
        let picked =
            super::pick_by_identity([missing.clone(), older.clone(), ours.clone()], expected);
        assert_eq!(picked, Some(ours));
        assert_eq!(super::pick_by_identity([missing, older], expected), None);
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[cfg(unix)]
    #[test]
    fn the_rename_never_replaces_an_existing_name() {
        let directory = std::env::temp_dir().join(format!(
            "arkwren-noreplace-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir(&directory).expect("dir");
        std::fs::write(directory.join("moving"), b"moving").expect("moving");
        std::fs::write(directory.join("there"), b"there").expect("there");
        let canonical = std::fs::canonicalize(&directory).expect("canonical");
        let source = super::open_dir_nofollow(&canonical).expect("source dir");
        let destination = super::open_dir_nofollow(&canonical).expect("destination dir");
        let refused = super::rename_no_replace(
            &source,
            std::ffi::OsStr::new("moving"),
            &destination,
            std::ffi::OsStr::new("there"),
        );
        assert_eq!(
            refused.expect_err("an existing name").kind(),
            std::io::ErrorKind::AlreadyExists
        );
        assert_eq!(
            std::fs::read(directory.join("there")).expect("there"),
            b"there"
        );
        assert_eq!(
            std::fs::read(directory.join("moving")).expect("moving"),
            b"moving"
        );
        let _ = std::fs::remove_dir_all(&directory);
    }

    #[test]
    fn percent_encoding_keeps_slashes_and_escapes_spaces() {
        let encoded = percent_encode(Path::new("/tmp/a b"));
        assert!(encoded.contains("%20"));
        assert!(encoded.starts_with('/'));
    }
}
