//! Identical files.
//!
//! Files are compared in four passes, each on what the previous one left:
//! 1. same size;
//! 2. one file per identity: a second hard link frees nothing, it is listed as
//!    another name of the same file, never as a copy;
//! 3. same BLAKE3 of the first and last half of the sample budget;
//! 4. same BLAKE3 of the whole file.
//!
//! Cloud placeholders are never opened: reading one would download it. A file
//! that cannot be read is left out of every group.
//!
//! A plan built from the groups never lets a whole group be selected, and the
//! action hashes the file again and checks that another copy, outside the
//! selection, still holds the same bytes.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use crate::DiskError;
use crate::disk::{link_key, root_device, same_device, walk_threads};
use crate::plan::{Candidate, Disposal, DuplicateGuard, FileIdentity, Plan, ScanError};
use crate::plan::{candidate_id, file_identity, new_plan_key};
use crate::safety::{
    EnvMap, FsFacts, Grant, PathReview, cloud_placeholder, host_os, inspect_path, read_exclusions,
    review_chosen_path, user_environment,
};

/// Bytes read for the partial hash. Smaller files are hashed whole at once.
pub const PARTIAL_BYTES: u64 = 64 * 1024;
const PROGRESS_EVERY: Duration = Duration::from_millis(100);
const READ_CHUNK: usize = 1024 * 1024;
/// The rule id duplicate candidates carry.
pub const DUPLICATE_RULE: &str = "duplicate";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateOptions {
    /// Smaller files are not compared. Empty files never are.
    pub min_size: u64,
}

impl Default for DuplicateOptions {
    fn default() -> Self {
        Self { min_size: 1 }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DuplicateStage {
    Walk,
    Partial,
    Full,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DuplicateProgress {
    pub stage: DuplicateStage,
    /// Files seen during the walk; files hashed during a hash pass.
    pub done: u64,
    /// Files to hash in this pass, 0 during the walk.
    pub total: u64,
}

/// One copy. `links` are other names of the same file (hard links).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateFile {
    pub path: PathBuf,
    /// The folder given to the search that holds this file.
    pub root: PathBuf,
    pub modified: Option<SystemTime>,
    pub identity: FileIdentity,
    pub links: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateGroup {
    /// BLAKE3 of the content, hexadecimal.
    pub hash: String,
    pub size: u64,
    /// Two or more, sorted by path.
    pub files: Vec<DuplicateFile>,
}

impl DuplicateGroup {
    /// Bytes freed if every copy but one went away.
    #[must_use]
    pub fn reclaimable(&self) -> u64 {
        self.size
            .saturating_mul(u64::try_from(self.files.len().saturating_sub(1)).unwrap_or(u64::MAX))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DuplicateReport {
    /// Largest reclaimable space first.
    pub groups: Vec<DuplicateGroup>,
    /// Regular files at least `min_size` long.
    pub files_seen: u64,
    /// Files left out because they could not be read.
    pub unreadable: u64,
    /// Files left out because they are not downloaded (cloud placeholders).
    pub cloud_only: u64,
    /// Bytes read to compare.
    pub bytes_read: u64,
}

#[derive(Debug, Clone)]
pub(crate) struct Seen {
    pub(crate) size: u64,
    /// Boxed: exactly as long as the path, where a joined `PathBuf` keeps spare room.
    pub(crate) path: Box<Path>,
    pub(crate) root: usize,
    pub(crate) link: Option<(u64, u64)>,
    pub(crate) modified: Option<SystemTime>,
}

/// Finds identical files under `roots`. A file under two of the roots counts once.
///
/// Lists are sorted in place and filtered between passes, never copied, so
/// memory stays close to one record per file.
pub fn find_duplicates(
    roots: &[PathBuf],
    options: &DuplicateOptions,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(DuplicateProgress),
) -> Result<DuplicateReport, DiskError> {
    let stop = || cancelled.load(Ordering::Relaxed);
    let files = walk(roots, options, &stop, &mut progress, |_, _| true)?;
    compare(roots, files, &stop, progress, |_| {})
}

pub(crate) fn compare(
    roots: &[PathBuf],
    mut files: Vec<Seen>,
    cancelled: &(dyn Fn() -> bool + Sync),
    mut progress: impl FnMut(DuplicateProgress),
    mut reject: impl FnMut(&Path),
) -> Result<DuplicateReport, DiskError> {
    let files_seen = files.len() as u64;
    let mut unreadable = 0u64;
    let mut cloud_only = 0u64;
    let mut bytes_read = 0u64;

    // Passes 1 and 2: same size, one entry per identity.
    files.sort_unstable_by(|left, right| {
        (left.size, left.link, &left.path).cmp(&(right.size, right.link, &right.path))
    });
    let mut keep = vec![false; files.len()];
    let mut links_of: HashMap<usize, Vec<PathBuf>> = HashMap::new();
    let mut start = 0;
    while start < files.len() {
        let size = files[start].size;
        let end = start + files[start..].partition_point(|file| file.size == size);
        let mut first_of_identity = Vec::new();
        for index in start..end {
            let same_as_previous = index > start
                && files[index].link.is_some()
                && files[index].link == files[index - 1].link;
            if same_as_previous {
                let first = first_of_identity.last().copied().unwrap_or(index);
                links_of
                    .entry(first)
                    .or_default()
                    .push(files[index].path.to_path_buf());
            } else {
                first_of_identity.push(index);
            }
        }
        if first_of_identity.len() >= 2 {
            for index in first_of_identity {
                keep[index] = true;
            }
        } else {
            for index in start..end {
                links_of.remove(&index);
            }
        }
        start = end;
    }
    let mut new_index = vec![usize::MAX; files.len()];
    let mut next = 0;
    for (old, kept) in keep.iter().enumerate() {
        if *kept {
            new_index[old] = next;
            next += 1;
        }
    }
    let mut links: HashMap<usize, Vec<PathBuf>> = links_of
        .into_iter()
        .filter_map(|(old, paths)| keep[old].then(|| (new_index[old], paths)))
        .collect();
    let mut position = 0;
    files.retain(|_| {
        let kept = keep[position];
        position += 1;
        kept
    });
    drop(keep);
    drop(new_index);
    files.shrink_to_fit();

    // Pass 3: sample both ends of each file.
    let everyone: Vec<usize> = (0..files.len()).collect();
    let partial = hash_all(
        &files,
        &everyone,
        DuplicateStage::Partial,
        |file| Some(PARTIAL_BYTES.min(file.size)),
        cancelled,
        &mut progress,
    )?;
    for (&index, outcome) in everyone.iter().zip(&partial) {
        if !matches!(outcome, Hashed::Done(..)) {
            reject(&files[index].path);
        }
    }
    drop(everyone);
    let mut found: Vec<(u64, [u8; 32], usize)> = Vec::new();
    collect_hashes(
        &files,
        (0..files.len()).zip(partial),
        &mut found,
        &mut bytes_read,
        &mut unreadable,
        &mut cloud_only,
    );
    found.sort_unstable();
    let mut finished: Vec<(u64, [u8; 32], usize)> = Vec::new();
    let mut full_needed = Vec::new();
    for run in found.chunk_by(|left, right| left.0 == right.0 && left.1 == right.1) {
        if run.len() < 2 {
            continue;
        }
        if run[0].0 <= PARTIAL_BYTES {
            finished.extend_from_slice(run);
        } else {
            full_needed.extend(run.iter().map(|entry| entry.2));
        }
    }
    drop(found);

    // Pass 4: hash of the whole file, where the sample did not cover it.
    full_needed.sort_unstable();
    let full = hash_all(
        &files,
        &full_needed,
        DuplicateStage::Full,
        |_| None,
        cancelled,
        &mut progress,
    )?;
    for (&index, outcome) in full_needed.iter().zip(&full) {
        if !matches!(outcome, Hashed::Done(..)) {
            reject(&files[index].path);
        }
    }
    let mut whole: Vec<(u64, [u8; 32], usize)> = Vec::new();
    collect_hashes(
        &files,
        full_needed.iter().copied().zip(full),
        &mut whole,
        &mut bytes_read,
        &mut unreadable,
        &mut cloud_only,
    );
    whole.sort_unstable();
    for run in whole.chunk_by(|left, right| left.0 == right.0 && left.1 == right.1) {
        if run.len() >= 2 {
            finished.extend_from_slice(run);
        }
    }
    finished.sort_unstable();

    let mut groups = Vec::new();
    for run in finished.chunk_by(|left, right| left.0 == right.0 && left.1 == right.1) {
        let mut members = Vec::new();
        for &(_, _, index) in run {
            let seen = &files[index];
            let Ok(identity) = file_identity(&seen.path) else {
                reject(&seen.path);
                unreadable += 1;
                continue;
            };
            let mut other_names = links.remove(&index).unwrap_or_default();
            other_names.sort();
            members.push(DuplicateFile {
                path: seen.path.to_path_buf(),
                root: roots[seen.root].clone(),
                modified: seen.modified,
                identity,
                links: other_names,
            });
        }
        if members.len() < 2 {
            continue;
        }
        members.sort_by(|left, right| left.path.cmp(&right.path));
        groups.push(DuplicateGroup {
            hash: blake3::Hash::from_bytes(run[0].1).to_hex().to_string(),
            size: run[0].0,
            files: members,
        });
    }
    groups.sort_by(|left, right| {
        right
            .reclaimable()
            .cmp(&left.reclaimable())
            .then_with(|| left.files[0].path.cmp(&right.files[0].path))
    });
    Ok(DuplicateReport {
        groups,
        files_seen,
        unreadable,
        cloud_only,
        bytes_read,
    })
}

fn collect_hashes(
    files: &[Seen],
    outcomes: impl Iterator<Item = (usize, Hashed)>,
    found: &mut Vec<(u64, [u8; 32], usize)>,
    bytes_read: &mut u64,
    unreadable: &mut u64,
    cloud_only: &mut u64,
) {
    for (index, outcome) in outcomes {
        match outcome {
            Hashed::Done(hash, read) => {
                *bytes_read += read;
                found.push((files[index].size, hash, index));
            }
            Hashed::Unreadable => *unreadable += 1,
            Hashed::Cloud => *cloud_only += 1,
        }
    }
}

pub(crate) fn walk(
    roots: &[PathBuf],
    options: &DuplicateOptions,
    cancelled: &(dyn Fn() -> bool + Sync),
    progress: &mut impl FnMut(DuplicateProgress),
    enter: impl Fn(usize, &Path) -> bool + Send + Sync + 'static,
) -> Result<Vec<Seen>, DiskError> {
    if roots.is_empty() {
        return Err(DiskError::Root("no folder to search".to_string()));
    }
    if roots.iter().any(|root| {
        root.ancestors()
            .any(crate::applications::protected_container)
    }) {
        return Err(DiskError::ProtectedPackage);
    }
    let devices: Vec<Option<u64>> = roots
        .iter()
        .map(|root| root_device(root))
        .collect::<Result<_, _>>()?;
    let devices = Arc::new(devices);
    let threads = walk_threads();
    let parts: Arc<Vec<Mutex<Vec<Seen>>>> =
        Arc::new((0..threads).map(|_| Mutex::new(Vec::new())).collect());
    let counted = Arc::new(AtomicU64::new(0));
    let walk_parts = Arc::clone(&parts);
    let walk_counted = Arc::clone(&counted);
    let min_size = options.min_size.max(1);
    let descend_devices = Arc::clone(&devices);
    let mut walk = dua_core::MultiWalk::prepare(
        threads,
        dua_core::Order::Completion,
        dua_core::Options::default(),
    )
    .visit_batches(move |worker, root, batch| {
        let Some(part) = walk_parts.get(worker) else {
            return;
        };
        let mut part = part
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        for entry in batch.into_iter().flatten() {
            if !entry.file_type.is_file() {
                continue;
            }
            let Some(Ok(metadata)) = &entry.metadata else {
                continue;
            };
            let size = metadata.len();
            if size < min_size {
                continue;
            }
            walk_counted.fetch_add(1, Ordering::Relaxed);
            part.push(Seen {
                size,
                path: entry.path().into_boxed_path(),
                root,
                link: link_key(metadata),
                modified: metadata.modified().ok(),
            });
        }
    })
    .start_paths(roots.iter().cloned().enumerate(), move |root, entry| {
        descend_devices
            .get(root)
            .is_some_and(|device| same_device(entry, *device))
            && !crate::applications::protected_container(&entry.path())
            && enter(root, &entry.path())
    });
    loop {
        if cancelled() {
            drop(walk);
            return Err(DiskError::Cancelled);
        }
        match walk.recv(Some(PROGRESS_EVERY)) {
            Ok(None) => break,
            Ok(Some((_, dua_core::RootEvent::WorkerFailed(error)))) => {
                return Err(DiskError::Root(error.to_string()));
            }
            Ok(Some(_)) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => progress(DuplicateProgress {
                stage: DuplicateStage::Walk,
                done: counted.load(Ordering::Relaxed),
                total: 0,
            }),
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                return Err(DiskError::Root(
                    "the walk stopped before its end".to_string(),
                ));
            }
        }
    }
    drop(walk);
    let parts = Arc::try_unwrap(parts)
        .map_err(|_| DiskError::Root("the walk is still running".to_string()))?;
    let parts: Vec<Vec<Seen>> = parts
        .into_iter()
        .map(|part| {
            part.into_inner()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
        })
        .collect();
    let mut all: Vec<Seen> = Vec::with_capacity(parts.iter().map(Vec::len).sum());
    for part in parts {
        all.extend(part);
    }
    all.sort_by(|left, right| left.path.cmp(&right.path));
    // A file under two of the roots was seen twice.
    all.dedup_by(|later, earlier| later.path == earlier.path);
    Ok(all)
}

enum Hashed {
    Done([u8; 32], u64),
    Unreadable,
    Cloud,
}

/// Hashes every file on a few threads. `limit` gives how many bytes to read, `None` for all.
fn hash_all(
    files: &[Seen],
    wanted: &[usize],
    stage: DuplicateStage,
    limit: impl Fn(&Seen) -> Option<u64> + Sync,
    cancelled: &(dyn Fn() -> bool + Sync),
    progress: &mut impl FnMut(DuplicateProgress),
) -> Result<Vec<Hashed>, DiskError> {
    let total = wanted.len() as u64;
    let next = AtomicUsize::new(0);
    let done = AtomicU64::new(0);
    let results: Mutex<Vec<Option<Hashed>>> = Mutex::new((0..wanted.len()).map(|_| None).collect());
    let threads = std::thread::available_parallelism()
        .map_or(1, std::num::NonZero::get)
        .clamp(1, 8);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                let mut buffer = vec![0u8; READ_CHUNK];
                loop {
                    if cancelled() {
                        return;
                    }
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(file) = wanted.get(index).and_then(|&at| files.get(at)) else {
                        return;
                    };
                    let outcome = hash_file(file, limit(file), cancelled, &mut buffer);
                    results
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)[index] = Some(outcome);
                    done.fetch_add(1, Ordering::Relaxed);
                }
            });
        }
        while done.load(Ordering::Relaxed) < total && !cancelled() {
            progress(DuplicateProgress {
                stage,
                done: done.load(Ordering::Relaxed),
                total,
            });
            std::thread::sleep(PROGRESS_EVERY);
        }
    });
    if cancelled() {
        return Err(DiskError::Cancelled);
    }
    Ok(results
        .into_inner()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .into_iter()
        .map(|outcome| outcome.unwrap_or(Hashed::Unreadable))
        .collect())
}

fn hash_file(
    file: &Seen,
    limit: Option<u64>,
    cancelled: &(dyn Fn() -> bool + Sync),
    buffer: &mut [u8],
) -> Hashed {
    let path = &file.path;
    let Ok(metadata) = std::fs::symlink_metadata(path) else {
        return Hashed::Unreadable;
    };
    if cloud_placeholder(&metadata) {
        return Hashed::Cloud;
    }
    if !metadata.is_file() || metadata.len() != file.size {
        return Hashed::Unreadable;
    }
    match content_hash(path, limit, cancelled, buffer) {
        Ok(Some((hash, read))) if read == limit.unwrap_or(file.size) => Hashed::Done(hash, read),
        _ => Hashed::Unreadable,
    }
}

/// BLAKE3 of both ends within `limit` bytes, or of the whole file. `None` when cancelled.
pub(crate) fn content_hash(
    path: &Path,
    limit: Option<u64>,
    cancelled: &(dyn Fn() -> bool + Sync),
    buffer: &mut [u8],
) -> io::Result<Option<([u8; 32], u64)>> {
    let mut reader = File::open(path)?;
    if let Some(budget) = limit {
        let size = reader.metadata()?.len();
        if size > budget {
            if budget != PARTIAL_BYTES || buffer.len() < budget as usize {
                return Err(io::Error::other("invalid sample buffer"));
            }
            let sample = &mut buffer[..budget as usize];
            let (head, tail) = sample.split_at_mut(budget as usize / 2);
            reader.read_exact(head)?;
            if cancelled() {
                return Ok(None);
            }
            reader.seek(SeekFrom::Start(size - tail.len() as u64))?;
            reader.read_exact(tail)?;
            return Ok(Some((*blake3::hash(sample).as_bytes(), budget)));
        }
    }
    let mut hasher = blake3::Hasher::new();
    let mut read_total = 0u64;
    loop {
        if cancelled() {
            return Ok(None);
        }
        let read = match reader.read(buffer) {
            Ok(0) => break,
            Ok(read) => read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(error),
        };
        hasher.update_rayon(&buffer[..read]);
        read_total += read as u64;
    }
    Ok(Some((*hasher.finalize().as_bytes(), read_total)))
}

/// A plan with one candidate per copy that may be removed. A copy the checks
/// refuse (inside `.git`, excluded, a cloud file) stays as a copy only.
/// The plan never lets the whole of a group be selected.
pub fn duplicate_plan(
    report: &DuplicateReport,
    env: &EnvMap,
    exclusions_file: &Path,
    now: SystemTime,
) -> Result<Plan, ScanError> {
    let os = host_os();
    let exclusions = read_exclusions(exclusions_file)
        .map_err(|error| ScanError::Exclusions(error.to_string()))?;
    let exclusion_refs: Vec<&str> = exclusions.iter().map(String::as_str).collect();
    let resolved = user_environment(os, env);
    let home = resolved.get("HOME").unwrap_or("");
    let mut candidates = Vec::new();
    for group in &report.groups {
        let texts: Vec<Option<String>> = group
            .files
            .iter()
            .map(|file| file.path.to_str().map(str::to_string))
            .collect();
        for (file, text) in group.files.iter().zip(&texts) {
            let (Some(path), Some(scope)) = (text, file.root.to_str()) else {
                continue;
            };
            let facts = inspect_path(&file.path, &file.root).unwrap_or_else(|_| {
                let mut blocked = FsFacts::same_disk();
                blocked.same_filesystem = false;
                blocked
            });
            let allowed = review_chosen_path(&PathReview {
                os,
                home,
                scopes: &[scope],
                exclusions: &exclusion_refs,
                path,
                facts: &facts,
            })
            .allowed();
            if !allowed {
                continue;
            }
            let copies: Vec<String> = texts
                .iter()
                .flatten()
                .filter(|other| *other != path)
                .cloned()
                .collect();
            candidates.push(Candidate {
                id: candidate_id(DUPLICATE_RULE, path),
                rule: DUPLICATE_RULE.to_string(),
                risk: "low".to_string(),
                disposal: Disposal::Trash,
                restorable: true,
                suggested: false,
                path: Some(path.clone()),
                tool: None,
                identity: Some(file.identity),
                bytes: group.size,
                modified: file.modified,
                scope: Some(scope.to_string()),
                requires_closed: Vec::new(),
                category: DUPLICATE_RULE.to_string(),
                directory: false,
                destination_name: None,
                contents: String::new(),
                duplicate: Some(DuplicateGuard {
                    hash: group.hash.clone(),
                    copies,
                }),
                grant: Grant::Chosen,
            });
        }
    }
    let key = new_plan_key()?;
    Ok(Plan::new(now, now + crate::plan::PLAN_TTL, candidates, key))
}
