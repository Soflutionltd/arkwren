//! Space taken by a folder: allocated bytes, as `du` counts them.
//!
//! The walk is `dua-core` (vendored unchanged under `vendor/dua-core`): it never
//! follows symbolic links, reads metadata in bulk on macOS and Windows, and can
//! be cancelled. This module only adds the totals:
//! - every entry counts its allocated bytes, folders included, like `du`;
//! - a file reached through several hard links counts once, at its first sight;
//! - folders on another device (a mount point) are counted but not entered;
//! - APFS clones are counted in full, like `du`, and reported apart, since part
//!   of their space may be shared with another file.
//!
//! Totals are kept per folder, never per file, so memory grows with the number
//! of folders. The one exception is Windows, which gives no link count: every
//! file's identifier is kept to recognise a second link to it.

use std::cmp::Reverse;
use std::collections::hash_map::Entry;
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

/// Totals of one walk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiskUsage {
    /// The folder or file that was measured.
    pub root: PathBuf,
    /// Allocated bytes of everything under `root`, `root` included.
    pub allocated: u64,
    /// Files, symbolic links and other non-folder entries.
    pub files: u64,
    /// Folders, `root` included.
    pub folders: u64,
    /// Extra links to a file already counted.
    pub hard_links: u64,
    /// Files that are APFS clones (macOS), and their allocated bytes.
    pub clones: u64,
    pub clone_bytes: u64,
    /// Entries whose details could not be read: not counted.
    pub unreadable: u64,
    /// Folders on another device, counted but not entered.
    pub other_devices: Vec<PathBuf>,
    /// Allocated bytes of the non-folder entries directly in the root.
    pub loose_files: u64,
    /// The largest files, largest first (`MeasureOptions::largest_files` at most).
    pub largest_files: Vec<FileFound>,
    /// The largest files not modified for `MeasureOptions::old_after`, largest first.
    pub old_files: Vec<FileFound>,
    folder_table: Vec<Folder>,
}

/// What to keep besides the folder totals.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MeasureOptions {
    /// How many of the largest files to keep.
    pub largest_files: usize,
    /// How many old files to keep, and how long unmodified a file must be to be old.
    pub old_files: usize,
    pub old_after: Duration,
}

impl Default for MeasureOptions {
    fn default() -> Self {
        Self {
            largest_files: 0,
            old_files: 0,
            old_after: Duration::from_secs(365 * 24 * 60 * 60),
        }
    }
}

/// A file kept in the largest or old lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileFound {
    pub path: PathBuf,
    pub allocated: u64,
    /// `None` when the system gave no modification date.
    pub modified: Option<SystemTime>,
}

/// One folder of the map, by its index in the walk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct FolderId(usize);

/// The total of one folder and everything under it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderTotal {
    /// Allocated bytes of files directly inside this folder.
    pub loose_files: u64,
    pub id: FolderId,
    pub path: PathBuf,
    pub allocated: u64,
    pub files: u64,
    /// Folders directly inside it.
    pub subfolders: usize,
}

/// Progress, reported at most every `PROGRESS_EVERY`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiskProgress {
    pub entries: u64,
    pub allocated: u64,
}

#[derive(Debug)]
pub enum DiskError {
    /// The root itself could not be read.
    Root(String),
    ProtectedPackage,
    /// The walk was stopped through the cancellation flag.
    Cancelled,
}

impl std::fmt::Display for DiskError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Root(reason) => write!(formatter, "{reason}"),
            Self::ProtectedPackage => write!(formatter, "protected package"),
            Self::Cancelled => write!(formatter, "cancelled"),
        }
    }
}

const PROGRESS_EVERY: Duration = Duration::from_millis(100);

#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct Folder {
    /// Index of the parent folder, `None` for the root.
    parent: Option<usize>,
    depth: usize,
    name: OsString,
    loose_files: u64,
    /// Own bytes first, then everything under it once the walk is over.
    allocated: u64,
    files: u64,
    /// Folders directly inside it, counted when the walk is over.
    subfolders: usize,
    seen: bool,
}

/// Per-worker totals, merged once the walk is over. Each worker locks only its own part.
#[derive(Default)]
struct Part {
    /// Folder records and the bytes counted into them, by folder index.
    folders: HashMap<usize, Folder>,
    allocated: u64,
    files: u64,
    folders_count: u64,
    clones: u64,
    clone_bytes: u64,
    unreadable: u64,
    loose_files: u64,
    other_devices: Vec<PathBuf>,
    root_seen: bool,
    /// Files that may have other links, counted at the merge: first sight per worker.
    links: HashMap<(u64, u64), Linked>,
    hard_links: u64,
    largest: BinaryHeap<Reverse<Ranked>>,
    old: BinaryHeap<Reverse<Ranked>>,
}

#[derive(Clone, Copy)]
struct Linked {
    allocated: u64,
    parent: Option<usize>,
    clone: bool,
}

/// A file in a top list; ordered by size, then path. `link` drops a second link at the merge.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Ranked {
    allocated: u64,
    path: PathBuf,
    modified: Option<SystemTime>,
    link: Option<(u64, u64)>,
}

/// What the workers share, read-only.
#[derive(Clone)]
struct Wanted {
    filter: Option<crate::FileFilter>,
    root_device: Option<u64>,
    largest: usize,
    old: usize,
    /// Files modified before this are old.
    old_before: Option<SystemTime>,
}

/// Measures `root` and keeps folder totals only.
pub fn measure(
    root: &Path,
    cancelled: &AtomicBool,
    progress: impl FnMut(DiskProgress),
) -> Result<DiskUsage, DiskError> {
    measure_with(root, &MeasureOptions::default(), cancelled, progress)
}

/// Measures `root`. `cancelled` stops the walk; `progress` is called from this thread.
pub fn measure_with(
    root: &Path,
    wanted: &MeasureOptions,
    cancelled: &AtomicBool,
    progress: impl FnMut(DiskProgress),
) -> Result<DiskUsage, DiskError> {
    measure_filtered(root, wanted, None, cancelled, progress)
}

/// Apply file filters before ranking. Folder totals still cover the whole tree.
pub fn measure_filtered(
    root: &Path,
    wanted: &MeasureOptions,
    filter: Option<crate::FileFilter>,
    cancelled: &AtomicBool,
    mut progress: impl FnMut(DiskProgress),
) -> Result<DiskUsage, DiskError> {
    let threads = walk_threads();
    #[cfg(target_os = "macos")]
    let options = {
        let mut options = dua_core::Options::default();
        options.apfs_clone_metadata = true;
        options
    };
    #[cfg(not(target_os = "macos"))]
    let options = dua_core::Options::default();
    let root_device = root_device(root)?;
    let wanted = Wanted {
        filter,
        root_device,
        largest: wanted.largest_files,
        old: wanted.old_files,
        old_before: SystemTime::now().checked_sub(wanted.old_after),
    };
    let parts: Arc<Vec<Mutex<Part>>> =
        Arc::new((0..threads).map(|_| Mutex::new(Part::default())).collect());
    let seen = Arc::new((AtomicU64::new(0), AtomicU64::new(0)));
    let walk_parts = Arc::clone(&parts);
    let walk_seen = Arc::clone(&seen);
    let worker_wanted = wanted.clone();
    let mut walk = dua_core::MultiWalk::prepare(threads, dua_core::Order::Completion, options)
        .visit_batches(move |worker, _, batch| {
            let Some(part) = walk_parts.get(worker) else {
                return;
            };
            // A poisoned part only means another visit panicked: its totals are still whole.
            let mut part = part
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            let before = part.allocated;
            let count = batch.len() as u64;
            for entry in batch {
                match entry {
                    Ok(entry) => add(&mut part, &worker_wanted, &entry),
                    Err(_) => part.unreadable += 1,
                }
            }
            walk_seen.0.fetch_add(count, Ordering::Relaxed);
            walk_seen
                .1
                .fetch_add(part.allocated - before, Ordering::Relaxed);
        })
        .start_paths([(0, root.to_path_buf())], move |_, entry| {
            same_device(entry, root_device)
        });
    loop {
        if cancelled.load(Ordering::Relaxed) {
            drop(walk);
            return Err(DiskError::Cancelled);
        }
        match walk.recv(Some(PROGRESS_EVERY)) {
            Ok(None) => break,
            Ok(Some((_, dua_core::RootEvent::WorkerFailed(error)))) => {
                return Err(DiskError::Root(error.to_string()));
            }
            Ok(Some(_)) => {}
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => progress(DiskProgress {
                entries: seen.0.load(Ordering::Relaxed),
                allocated: seen.1.load(Ordering::Relaxed),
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
    let usage = merge(root, parts, &wanted);
    if usage.root_seen {
        Ok(usage.usage)
    } else {
        Err(DiskError::Root(format!(
            "{}: details unreadable",
            root.display()
        )))
    }
}

/// dua uses 8 threads on macOS, where more threads slow the bulk reads down,
/// and one per core elsewhere.
pub(crate) fn walk_threads() -> usize {
    if cfg!(target_os = "macos") {
        8
    } else {
        std::thread::available_parallelism().map_or(1, std::num::NonZero::get)
    }
}

/// Counts one entry into the part of the worker that read it.
fn add(part: &mut Part, wanted: &Wanted, entry: &dua_core::Entry) {
    let root_device = wanted.root_device;
    let Some(Ok(metadata)) = &entry.metadata else {
        part.unreadable += 1;
        return;
    };
    if entry.depth == 0 {
        part.root_seen = true;
    }
    let is_folder = entry.file_type.is_dir();
    let allocated = allocated_bytes(metadata);
    let parent = entry.parent_directory_id.map(dua_core::DirectoryId::index);
    let clone = clone_of_another(metadata);
    let link = if is_folder { None } else { link_key(metadata) };
    if !is_folder && entry.file_type.is_file() {
        rank(
            part,
            wanted,
            entry,
            allocated,
            metadata.modified().ok(),
            link,
        );
    }
    if let Some(key) = link {
        match part.links.entry(key) {
            Entry::Occupied(_) => part.hard_links += 1,
            Entry::Vacant(slot) => {
                slot.insert(Linked {
                    allocated,
                    parent,
                    clone,
                });
            }
        }
        return;
    }
    if is_folder && root_device.is_some() && device(metadata) != root_device {
        part.other_devices.push(entry.path());
    }
    if is_folder {
        part.folders_count += 1;
        part.allocated += allocated;
        if clone {
            part.clones += 1;
            part.clone_bytes += allocated;
        }
        if let Some(id) = entry.directory_id {
            let folder = part.folders.entry(id.index()).or_default();
            folder.parent = parent;
            folder.depth = entry.depth;
            folder.name.clone_from(&entry.file_name);
            folder.allocated += allocated;
            folder.seen = true;
        }
    } else {
        add_file(
            part,
            Linked {
                allocated,
                parent,
                clone,
            },
        );
    }
}

/// Keeps the file if it is among the largest, or among the largest old ones.
fn rank(
    part: &mut Part,
    wanted: &Wanted,
    entry: &dua_core::Entry,
    allocated: u64,
    modified: Option<SystemTime>,
    link: Option<(u64, u64)>,
) {
    let old = matches!((modified, wanted.old_before), (Some(at), Some(before)) if at < before);
    let fits = |heap: &BinaryHeap<Reverse<Ranked>>, limit: usize| {
        limit > 0
            && (heap.len() < limit
                || heap
                    .peek()
                    .is_some_and(|Reverse(least)| allocated > least.allocated))
    };
    // A second link already kept by this worker would take a place and be
    // dropped at the merge, leaving the list one file short.
    let has_link = |heap: &BinaryHeap<Reverse<Ranked>>| {
        link.is_some() && heap.iter().any(|Reverse(kept)| kept.link == link)
    };
    let into_largest = fits(&part.largest, wanted.largest) && !has_link(&part.largest);
    let into_old = old && fits(&part.old, wanted.old) && !has_link(&part.old);
    if !into_largest && !into_old {
        return;
    }
    let path = entry.path();
    if let Some(filter) = &wanted.filter
        && (crate::applications::inside_bundle(&path)
            || entry
                .metadata
                .as_ref()
                .and_then(|value| value.as_ref().ok())
                .is_none_or(|meta| !filter.matches(&path, meta.len(), modified)))
    {
        return;
    }
    let ranked = Ranked {
        allocated,
        path,
        modified,
        link,
    };
    if into_old {
        push_bounded(&mut part.old, ranked.clone(), wanted.old);
    }
    if into_largest {
        push_bounded(&mut part.largest, ranked, wanted.largest);
    }
}

fn push_bounded(heap: &mut BinaryHeap<Reverse<Ranked>>, item: Ranked, limit: usize) {
    heap.push(Reverse(item));
    while heap.len() > limit {
        heap.pop();
    }
}

/// The kept files of every worker, largest first, one line per file even with several links.
fn top(heaps: Vec<BinaryHeap<Reverse<Ranked>>>, limit: usize) -> Vec<FileFound> {
    let mut all: Vec<Ranked> = heaps
        .into_iter()
        .flat_map(|heap| heap.into_iter().map(|Reverse(item)| item))
        .collect();
    all.sort_by(|left, right| right.cmp(left));
    let mut links = HashSet::new();
    all.into_iter()
        .filter(|item| item.link.is_none_or(|key| links.insert(key)))
        .take(limit)
        .map(|item| FileFound {
            path: item.path,
            allocated: item.allocated,
            modified: item.modified,
        })
        .collect()
}

fn add_file(part: &mut Part, file: Linked) {
    part.files += 1;
    part.allocated += file.allocated;
    if file.clone {
        part.clones += 1;
        part.clone_bytes += file.allocated;
    }
    if file.parent == Some(0) {
        part.loose_files += file.allocated;
    }
    if let Some(parent) = file.parent {
        let folder = part.folders.entry(parent).or_default();
        folder.allocated += file.allocated;
        folder.loose_files += file.allocated;
        folder.files += 1;
    }
}

struct Merged {
    usage: DiskUsage,
    root_seen: bool,
}

/// Joins the parts: a linked file counts once over all of them, then folder totals add up.
fn merge(root: &Path, parts: Vec<Mutex<Part>>, wanted: &Wanted) -> Merged {
    let mut total = Part::default();
    let mut largest = Vec::new();
    let mut old = Vec::new();
    let mut links: HashMap<(u64, u64), Linked> = HashMap::new();
    let mut table: Vec<Folder> = Vec::new();
    for part in parts {
        let part = part
            .into_inner()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        total.allocated += part.allocated;
        total.files += part.files;
        total.folders_count += part.folders_count;
        total.clones += part.clones;
        total.clone_bytes += part.clone_bytes;
        total.unreadable += part.unreadable;
        total.loose_files += part.loose_files;
        total.hard_links += part.hard_links;
        total.root_seen |= part.root_seen;
        total.other_devices.extend(part.other_devices);
        largest.push(part.largest);
        old.push(part.old);
        for (key, file) in part.links {
            match links.entry(key) {
                Entry::Occupied(_) => total.hard_links += 1,
                Entry::Vacant(slot) => {
                    slot.insert(file);
                }
            }
        }
        for (index, folder) in part.folders {
            let slot = slot(&mut table, index);
            if folder.seen {
                slot.parent = folder.parent;
                slot.depth = folder.depth;
                slot.name = folder.name;
                slot.seen = true;
            }
            slot.allocated += folder.allocated;
            slot.loose_files += folder.loose_files;
            slot.files += folder.files;
        }
    }
    for file in links.into_values() {
        add_file(&mut total, file);
    }
    for (index, folder) in std::mem::take(&mut total.folders) {
        let slot = slot(&mut table, index);
        slot.allocated += folder.allocated;
        slot.loose_files += folder.loose_files;
        slot.files += folder.files;
    }
    sum_folders(&mut table);
    total.other_devices.sort();
    Merged {
        root_seen: total.root_seen,
        usage: DiskUsage {
            root: root.to_path_buf(),
            allocated: total.allocated,
            files: total.files,
            folders: total.folders_count,
            hard_links: total.hard_links,
            clones: total.clones,
            clone_bytes: total.clone_bytes,
            unreadable: total.unreadable,
            other_devices: total.other_devices,
            loose_files: total.loose_files,
            largest_files: top(largest, wanted.largest),
            old_files: top(old, wanted.old),
            folder_table: table,
        },
    }
}

fn slot(table: &mut Vec<Folder>, index: usize) -> &mut Folder {
    if table.len() <= index {
        table.resize_with(index + 1, Folder::default);
    }
    &mut table[index]
}

/// Adds every folder's total into its parent, deepest folders first.
fn sum_folders(table: &mut [Folder]) {
    let mut order: Vec<usize> = (0..table.len()).filter(|&i| table[i].seen).collect();
    order.sort_by_key(|&index| std::cmp::Reverse(table[index].depth));
    for index in order {
        if let Some(parent) = table[index].parent {
            let (allocated, files) = (table[index].allocated, table[index].files);
            table[parent].allocated += allocated;
            table[parent].files += files;
            table[parent].subfolders += 1;
        }
    }
}

/// The device of the root, read before the walk; `None` where devices are not compared.
pub(crate) fn root_device(root: &Path) -> Result<Option<u64>, DiskError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        std::fs::symlink_metadata(root)
            .map(|metadata| Some(metadata.dev()))
            .map_err(|error| DiskError::Root(format!("{}: {error}", root.display())))
    }
    #[cfg(windows)]
    {
        std::fs::symlink_metadata(root)
            .map(|_| None)
            .map_err(|error| DiskError::Root(format!("{}: {error}", root.display())))
    }
}

/// A folder is entered only on the root's device; unreadable details mean it is not entered.
pub(crate) fn same_device(entry: &dua_core::Entry, root_device: Option<u64>) -> bool {
    let Some(expected) = root_device else {
        return true;
    };
    matches!(&entry.metadata, Some(Ok(metadata)) if device(metadata) == Some(expected))
}

impl DiskUsage {
    /// The root folder, when the root is a folder.
    #[must_use]
    pub fn root_folder(&self) -> Option<FolderTotal> {
        self.folder_table
            .first()
            .filter(|root| root.seen)
            .map(|_| self.total_of(0))
    }

    /// The folders directly under the root, largest first.
    #[must_use]
    pub fn subfolders(&self) -> Vec<FolderTotal> {
        self.children(FolderId(0))
    }

    /// Every folder that was measured, in no order: what an index stores.
    pub fn every_folder(&self) -> impl Iterator<Item = FolderTotal> + '_ {
        self.folder_table
            .iter()
            .enumerate()
            .filter(|(_, folder)| folder.seen)
            .map(|(index, _)| self.total_of(index))
    }

    /// The folders directly inside `folder`, largest first.
    #[must_use]
    pub fn children(&self, folder: FolderId) -> Vec<FolderTotal> {
        let mut found: Vec<FolderTotal> = self
            .folder_table
            .iter()
            .enumerate()
            .filter(|(_, child)| child.seen && child.parent == Some(folder.0))
            .map(|(index, _)| self.total_of(index))
            .collect();
        found.sort_by(|left, right| {
            right
                .allocated
                .cmp(&left.allocated)
                .then_with(|| left.path.cmp(&right.path))
        });
        found
    }

    fn total_of(&self, index: usize) -> FolderTotal {
        let folder = &self.folder_table[index];
        FolderTotal {
            id: FolderId(index),
            loose_files: folder.loose_files,
            path: self.folder_path(index),
            allocated: folder.allocated,
            files: folder.files,
            subfolders: folder.subfolders,
        }
    }

    fn folder_path(&self, index: usize) -> PathBuf {
        let mut names = Vec::new();
        let mut current = Some(index);
        while let Some(at) = current {
            if at == 0 {
                break;
            }
            names.push(self.folder_table[at].name.clone());
            current = self.folder_table[at].parent;
        }
        let mut path = self.root.clone();
        for name in names.into_iter().rev() {
            path.push(name);
        }
        path
    }
}

#[cfg(target_os = "macos")]
fn allocated_bytes(metadata: &dua_core::Metadata) -> u64 {
    metadata.allocated_size()
}

#[cfg(target_os = "macos")]
pub(crate) fn link_key(metadata: &dua_core::Metadata) -> Option<(u64, u64)> {
    (metadata.nlink() > 1).then(|| (metadata.dev(), metadata.ino()))
}

#[cfg(target_os = "macos")]
fn device(metadata: &dua_core::Metadata) -> Option<u64> {
    Some(metadata.dev())
}

#[cfg(target_os = "macos")]
fn clone_of_another(metadata: &dua_core::Metadata) -> bool {
    metadata.clone_id().is_some()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn allocated_bytes(metadata: &dua_core::Metadata) -> u64 {
    use std::os::unix::fs::MetadataExt;
    metadata.blocks() * 512
}

#[cfg(all(unix, not(target_os = "macos")))]
pub(crate) fn link_key(metadata: &dua_core::Metadata) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    (metadata.nlink() > 1).then(|| (metadata.dev(), metadata.ino()))
}

#[cfg(all(unix, not(target_os = "macos")))]
fn device(metadata: &dua_core::Metadata) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(metadata.dev())
}

#[cfg(all(unix, not(target_os = "macos")))]
fn clone_of_another(_: &dua_core::Metadata) -> bool {
    false
}

#[cfg(windows)]
fn allocated_bytes(metadata: &dua_core::Metadata) -> u64 {
    metadata.allocated_size()
}

#[cfg(windows)]
pub(crate) fn link_key(metadata: &dua_core::Metadata) -> Option<(u64, u64)> {
    metadata.hard_link_id()
}

/// Windows mount points and junctions are reparse points, which the walk does not enter.
#[cfg(windows)]
fn device(_: &dua_core::Metadata) -> Option<u64> {
    None
}

#[cfg(windows)]
fn clone_of_another(_: &dua_core::Metadata) -> bool {
    false
}
