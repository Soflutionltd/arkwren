//! Interactive file review. The UI never supplies a path to move or a
//! destination. Only an unmodified preview can be used to seal files.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::{Detection, Engine, NotScanned, ScanLimits, Verdict};
use base::{Disposal, EnvMap, KeyStore, Places, ReceiptEntry, Report, RestoreError};

#[derive(Clone)]
pub struct Session {
    disk: Option<CloudOptions>,
    env: EnvMap,
    places: Places,
    home: String,
    retention: Duration,
}

#[derive(Debug)]
pub enum Error {
    NoPack,
    BadPack(String),
    Cancelled,
    Changed,
    Key,
    Restore(RestoreError),
    Failed(String),
}

pub struct Finding {
    pub path: PathBuf,
    pub rules: Vec<Detection>,
    pub bytes: u64,
    /// Absent for excluded, protected, oversized or changed files.
    pub id: Option<String>,
}

/// Descriptive file groups only. Extensions never determine whether to scan
/// a file or the verdict, including for files with no extension.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileGroup {
    Programs,
    Scripts,
    Documents,
    Archives,
    Other,
}
impl FileGroup {
    fn by_name(path: &Path) -> Self {
        let ext = path
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        match ext.as_str() {
            "exe" | "com" | "scr" | "msi" | "msp" | "dll" | "sys" | "cpl" | "ocx" | "pkg"
            | "dmg" | "so" | "dylib" | "deb" | "rpm" => Self::Programs,
            "ps1" | "psm1" | "psd1" | "bat" | "cmd" | "vbs" | "vbe" | "js" | "jse" | "hta"
            | "wsf" | "wsh" | "sh" | "command" | "py" | "lnk" | "url" => Self::Scripts,
            "doc" | "docx" | "docm" | "dotm" | "xls" | "xlsx" | "xlsm" | "xlam" | "ppt"
            | "pptx" | "pptm" | "rtf" | "pdf" | "odt" => Self::Documents,
            "zip" | "tar" | "jar" | "gz" | "tgz" | "bz2" | "7z" | "rar" | "cab" | "iso" | "xz" => {
                Self::Archives
            }
            _ => Self::Other,
        }
    }
}
pub struct Scan {
    pub groups: BTreeMap<FileGroup, usize>,
    pub large: Vec<base::LargeItem>,
    pub version: u64,
    pub rules: usize,
    pub examined: usize,
    pub flagged: Vec<Finding>,
    pub skipped: Vec<(PathBuf, NotScanned)>,
    plan: base::Plan,
}

impl Scan {
    /// Never route a detection, incomplete read or changed observation to cleanup.
    pub fn withheld_from_cleanup(&self) -> Vec<PathBuf> {
        self.flagged
            .iter()
            .map(|item| item.path.clone())
            .chain(
                self.skipped
                    .iter()
                    .filter(|(_, reason)| !matches!(reason, NotScanned::TooLarge))
                    .map(|(path, _)| path.clone()),
            )
            .chain(
                self.large
                    .iter()
                    .filter(|item| {
                        !Stamp::read(&item.path).is_ok_and(|stamp| {
                            stamp.bytes == item.bytes
                                && stamp.modified == item.modified
                                && stamp.identity == item.identity
                        })
                    })
                    .map(|item| item.path.clone()),
            )
            .collect()
    }
}

/// No public constructor. The token and ids are those used in simulation.
pub struct Preview {
    selection: Vec<String>,
    token: String,
    entries: Vec<ReceiptEntry>,
}

impl Preview {
    pub fn entries(&self) -> &[ReceiptEntry] {
        &self.entries
    }
}

#[derive(Clone, Default)]
pub struct Progress {
    /// None until enumeration finishes. Includes items we could not open.
    pub total: Option<usize>,
    pub skipped: usize,
    pub flagged: usize,
    pub matches: usize,
    pub file_finished: bool,
    pub examined: usize,
    pub path: PathBuf,
}

struct Stamp {
    bytes: u64,
    modified: SystemTime,
    identity: base::FileIdentity,
}

impl Stamp {
    fn read(path: &Path) -> std::io::Result<Self> {
        let meta = fs::symlink_metadata(path)?;
        Ok(Self {
            bytes: meta.len(),
            modified: meta.modified()?,
            identity: base::file_identity(path)?,
        })
    }

    fn matches(&self, candidate: &base::Candidate) -> bool {
        !candidate.directory
            && candidate.bytes == self.bytes
            && candidate.identity == Some(self.identity)
            && candidate.modified == Some(self.modified)
    }
}

/// The plan is built after the walk. Recheck flagged files against the
/// exact bytes bound into the plan, including matches inside archives.
fn confirms(engine: &Engine, candidate: &base::Candidate, rules: &[Detection]) -> bool {
    let Some(bytes) = base::quarantine_sample(candidate) else {
        return false;
    };
    engine.with_scanner(|scanner| {
        let limits = ScanLimits::default();
        scanner.set_timeout(limits.per_file);
        let mut matched = match scanner.scan(&bytes) {
            Ok(results) => crate::engine::verdict_of(&results),
            Err(_) => return false,
        };
        if crate::kind_of(&bytes).is_some() {
            let inside = crate::scan_archive(scanner, &bytes, limits.archives);
            matched.extend(inside.detections.into_iter().map(|(name, mut hit)| {
                hit.inner = Some(name);
                hit
            }));
        }
        matched == rules
    })
}

/// Only valid for one interactive scan. Never inherited by scheduled work.
#[derive(Clone, Copy, Debug, Default)]
pub struct CloudOptions {
    pub icloud: bool,
    pub drives: bool,
}

impl CloudOptions {
    fn provider(self, home: &Path, path: &Path) -> Option<bool> {
        let local = path.strip_prefix(home).ok()?;
        if local.starts_with("Library/CloudStorage") {
            Some(self.drives)
        } else if local.starts_with("Library/Mobile Documents") {
            Some(self.icloud)
        } else {
            None
        }
    }

    fn allow_download(self, home: &Path, path: &Path) -> bool {
        self.provider(home, path).unwrap_or_else(|| {
            self.icloud
                && path
                    .strip_prefix(home)
                    .is_ok_and(|p| p.starts_with("Desktop") || p.starts_with("Documents"))
        })
    }
}

fn exclusion(facts: &base::FsFacts, internal: bool) -> Option<&'static str> {
    if facts.cloud_placeholder {
        Some("cloud-only")
    } else if facts.symlink || facts.ancestor_symlink {
        Some("symbolic-link")
    } else if !facts.same_filesystem {
        Some("other-volume")
    } else if internal {
        Some("app-data")
    } else {
        None
    }
}

impl Session {
    pub fn new(env: &EnvMap, places: &Places, settings: &base::Settings) -> Result<Self, String> {
        Ok(Self {
            disk: None,
            env: env.clone(),
            places: places.clone(),
            home: env.get("HOME").ok_or("HOME is missing")?.to_owned(),
            retention: Duration::from_secs(u64::from(settings.retention_days) * 86_400),
        })
    }

    /// The boot volume and its data firmlinks. Do not follow mount aliases.
    pub fn disk_paths(&mut self, options: CloudOptions) -> Vec<PathBuf> {
        self.disk = Some(options);
        #[cfg(all(target_os = "macos", not(test)))]
        {
            vec![PathBuf::from("/")]
        }
        #[cfg(any(not(target_os = "macos"), test))]
        {
            vec![PathBuf::from(&self.home)]
        }
    }

    fn skip_location(&self, path: &Path) -> Option<&'static str> {
        let options = self.disk?;
        if [
            "/Volumes",
            "/dev",
            "/.vol",
            "/net",
            "/home",
            "/Network",
            "/System/Volumes",
            "/private/var/vm",
        ]
        .iter()
        .any(|p| path == Path::new(p))
        {
            return Some("reserved");
        }
        if options.provider(Path::new(&self.home), path) == Some(false) {
            return Some("cloud-disabled");
        }
        None
    }

    fn check_entry(&self, path: &Path, scope: &Path) -> std::io::Result<Option<&'static str>> {
        let home = Path::new(&self.home);
        let remote = self
            .disk
            .is_some_and(|options| options.allow_download(home, path));
        let facts = if remote {
            base::inspect_cloud_scan_path(path, scope)?
        } else {
            base::inspect_path(path, scope)?
        };
        Ok(exclusion(&facts, path.starts_with(&self.places.data_dir)))
    }

    /// The same two locations as the scheduled scan.
    pub fn quick_paths(&self) -> Vec<PathBuf> {
        ["Downloads", "Desktop"]
            .map(|name| Path::new(&self.home).join(name))
            .into()
    }

    pub fn readiness(&self) -> Result<usize, Error> {
        let (manifest, _) = crate::desktop_pack(&self.places.rule_packs)
            .map_err(Error::BadPack)?
            .ok_or(Error::NoPack)?;
        if manifest.rules.is_empty() {
            return Err(Error::NoPack);
        }
        Ok(manifest.rules.len())
    }

    pub fn scan(
        &self,
        paths: &[PathBuf],
        cancelled: &AtomicBool,
        progress: impl FnMut(Progress) + Send,
    ) -> Result<Scan, Error> {
        self.scan_live(paths, cancelled, &AtomicBool::new(false), progress)
    }

    pub fn scan_live(
        &self,
        paths: &[PathBuf],
        cancelled: &AtomicBool,
        paused: &AtomicBool,
        mut progress: impl FnMut(Progress) + Send,
    ) -> Result<Scan, Error> {
        let (manifest, engine) = crate::desktop_pack(&self.places.rule_packs)
            .map_err(Error::BadPack)?
            .ok_or(Error::NoPack)?;
        if manifest.rules.is_empty() {
            return Err(Error::NoPack);
        }
        progress(Progress::default());
        self.inspect_live(&engine, &manifest, paths, (cancelled, paused), progress)
    }

    #[cfg(test)]
    fn inspect(
        &self,
        engine: &Engine,
        manifest: &crate::PackManifest,
        paths: &[PathBuf],
        cancelled: &AtomicBool,
        progress: impl FnMut(Progress) + Send,
    ) -> Result<Scan, Error> {
        self.inspect_live(
            engine,
            manifest,
            paths,
            (cancelled, &AtomicBool::new(false)),
            progress,
        )
    }

    fn inspect_live(
        &self,
        engine: &Engine,
        manifest: &crate::PackManifest,
        paths: &[PathBuf],
        (cancelled, paused): (&AtomicBool, &AtomicBool),
        mut progress: impl FnMut(Progress) + Send,
    ) -> Result<Scan, Error> {
        let mut groups = BTreeMap::new();
        let mut inventory = Vec::new();
        let mut large = Vec::new();
        let mut pending = Vec::new();
        let mut skipped = Vec::new();
        let mut examined = 0;
        let mut detections = BTreeMap::new();
        let mut seen = HashSet::new();
        for path in paths {
            let scope = match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_file() => path.parent().unwrap_or(path),
                _ => path,
            };
            pending.push((path.clone(), scope.to_owned()));
        }
        let streaming = self.disk.is_some();
        let mut snapshot = Progress::default();
        let quick = self.quick_paths();
        while !pending.is_empty() {
            // Full-disk scans must start checking content immediately and must not
            // retain an inventory of millions of paths or a second set of them.
            while !pending.is_empty() && (!streaming || inventory.len() < 128) {
                while paused.load(Ordering::Acquire) && !cancelled.load(Ordering::Acquire) {
                    std::thread::sleep(Duration::from_millis(32));
                }
                if cancelled.load(Ordering::Relaxed) {
                    return Err(Error::Cancelled);
                }
                let Some((path, mut scope)) = pending.pop() else {
                    break;
                };
                if !streaming && !seen.insert(path.clone()) {
                    continue;
                }
                if let Some(reason) = self.skip_location(&path) {
                    skipped.push((path, NotScanned::Unreadable(reason.into())));
                    continue;
                }
                if streaming
                    && path.parent() == Some(Path::new("/"))
                    && base::inspect_path(&path, Path::new(&self.home))
                        .is_ok_and(|f| f.same_filesystem)
                {
                    scope.clone_from(&path);
                }
                if streaming && quick.contains(&path) {
                    // Preserve the explicitly allowed cleanup scopes on the data volume.
                    if base::inspect_path(&path, &scope).is_ok_and(|f| f.same_filesystem) {
                        scope.clone_from(&path);
                    }
                }
                let unavailable = |e: std::io::Error| {
                    (
                        path.clone(),
                        NotScanned::Unreadable(match e.kind() {
                            std::io::ErrorKind::PermissionDenied => "permission-denied".to_owned(),
                            std::io::ErrorKind::NotFound => "missing".to_owned(),
                            _ => e.to_string(),
                        }),
                    )
                };
                match self.check_entry(&path, &scope) {
                    Ok(None) => {}
                    Ok(Some(reason)) => {
                        skipped.push((path, NotScanned::Unreadable(reason.into())));
                        continue;
                    }
                    Err(e) => {
                        skipped.push(unavailable(e));
                        continue;
                    }
                }
                match fs::symlink_metadata(&path) {
                    Ok(meta) if meta.is_dir() => {
                        progress(Progress {
                            examined,
                            path: path.clone(),
                            skipped: skipped.len(),
                            file_finished: false,
                            ..snapshot.clone()
                        });
                        let start = pending.len();
                        match fs::read_dir(&path) {
                            Ok(entries) => {
                                for entry in entries {
                                    if cancelled.load(Ordering::Relaxed) {
                                        return Err(Error::Cancelled);
                                    }
                                    match entry {
                                        Ok(entry) => pending.push((entry.path(), scope.clone())),
                                        Err(e) => skipped.push(unavailable(e)),
                                    }
                                }
                            }
                            Err(e) => skipped.push(unavailable(e)),
                        }
                        if streaming
                            && (path == Path::new("/")
                                || path == Path::new("/Users")
                                || path == Path::new(&self.home))
                        {
                            pending[start..].sort_by_key(|(p, _)| {
                                if quick.contains(p) {
                                    4
                                } else if Path::new(&self.home).starts_with(p) {
                                    3
                                } else if p.ends_with("Applications") || p.ends_with("Documents") {
                                    2
                                } else {
                                    1
                                }
                            });
                        }
                    }
                    Ok(meta) if meta.is_file() => inventory.push((path, scope)),
                    Ok(_) => skipped.push((path, NotScanned::Unreadable("out-of-scope".into()))),
                    Err(e) => skipped.push(unavailable(e)),
                }
            }
            snapshot.total = pending
                .is_empty()
                .then_some(examined + inventory.len() + skipped.len());
            snapshot.skipped = skipped.len();
            snapshot.file_finished = false;
            progress(snapshot.clone());
            let mut inventory = std::mem::take(&mut inventory).into_iter();
            while !inventory.as_slice().is_empty() {
                let mut batch = Vec::new();
                let mut stamps = Vec::new();
                for (path, scope) in inventory.by_ref().take(128) {
                    if cancelled.load(Ordering::Acquire) {
                        return Err(Error::Cancelled);
                    }
                    let stamp = self.check_entry(&path, &scope).and_then(|reason| {
                        if let Some(reason) = reason {
                            Err(std::io::Error::other(reason))
                        } else {
                            Stamp::read(&path)
                        }
                    });
                    match stamp {
                        Ok(stamp) => {
                            batch.push(path);
                            stamps.push((stamp, scope));
                        }
                        Err(e) => {
                            snapshot.skipped += 1;
                            snapshot.file_finished = false;
                            snapshot.path = path.clone();
                            progress(snapshot.clone());
                            skipped.push((
                                path,
                                NotScanned::Unreadable(match e.kind() {
                                    std::io::ErrorKind::PermissionDenied => {
                                        "permission-denied".into()
                                    }
                                    std::io::ErrorKind::NotFound => "missing".into(),
                                    _ => e.to_string(),
                                }),
                            ));
                        }
                    }
                }
                let Some(first) = batch.first() else { continue };
                snapshot.path = first.clone();
                snapshot.file_finished = false;
                progress(snapshot.clone());
                let state = std::sync::Mutex::new((&mut snapshot, &mut progress));
                let results = crate::engine::scan_observed(
                    engine,
                    &batch,
                    ScanLimits::default(),
                    cancelled,
                    paused,
                    |path, verdict| {
                        let mut guard = state
                            .lock()
                            .unwrap_or_else(std::sync::PoisonError::into_inner);
                        let (update, send) = &mut *guard;
                        update.path = path.to_owned();
                        update.file_finished = !matches!(verdict, Verdict::NotScanned(_));
                        match verdict {
                            Verdict::NotScanned(_) => update.skipped += 1,
                            Verdict::NoMatch => update.examined += 1,
                            Verdict::Detected(hits) => {
                                update.examined += 1;
                                update.flagged += 1;
                                update.matches += hits.len();
                            }
                        }
                        send((**update).clone());
                    },
                );
                for ((path, verdict), (stamp, scope)) in results.into_iter().zip(stamps) {
                    if !matches!(verdict, Verdict::NotScanned(_)) {
                        *groups.entry(FileGroup::by_name(&path)).or_insert(0) += 1;
                    }
                    if (!streaming || quick.contains(&scope))
                        && stamp.bytes >= base::LARGE_BYTES
                        && matches!(
                            verdict,
                            Verdict::NoMatch | Verdict::NotScanned(NotScanned::TooLarge)
                        )
                    {
                        large.push(base::LargeItem {
                            path: path.clone(),
                            scope: scope.clone(),
                            identity: stamp.identity,
                            modified: stamp.modified,
                            bytes: stamp.bytes,
                        });
                    }
                    match verdict {
                        Verdict::NotScanned(reason) => skipped.push((path, reason)),
                        Verdict::NoMatch => examined += 1,
                        Verdict::Detected(rules) => {
                            examined += 1;
                            detections.insert(path, (rules, stamp, scope));
                        }
                    }
                }
            }
        }
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let found: Vec<_> = detections
            .iter()
            .filter(|(path, _)| !base::applications::inside_bundle(path))
            .filter(|(path, _)| {
                self.disk.is_none_or(|options| {
                    let home = Path::new(&self.home);
                    path.starts_with(home)
                        && options.provider(home, path).is_none()
                        && !options.allow_download(home, path)
                })
            })
            .filter_map(|(path, (rules, _, scope))| {
                Some(base::Found {
                    rule: format!("threat.{}", rules.first()?.rule),
                    path: path.clone(),
                    scope: scope.clone(),
                    disposal: Disposal::Quarantine,
                    grant: base::Grant::Chosen,
                    requires_closed: Vec::new(),
                    suggested: false,
                })
            })
            .collect();
        let plan = base::chosen_plan(
            &found,
            &self.env,
            &self.places.exclusions_file,
            SystemTime::now(),
        )
        .map_err(|error| Error::Failed(error.to_string()))?;
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        let candidates: HashMap<_, _> = plan
            .candidates()
            .iter()
            .filter_map(|candidate| Some((Path::new(candidate.path.as_deref()?), candidate)))
            .collect();
        let flagged = detections
            .into_iter()
            .map(|(path, (rules, stamp, _))| {
                let id = candidates
                    .get(path.as_path())
                    .filter(|candidate| {
                        stamp.matches(candidate)
                            && !cancelled.load(Ordering::Relaxed)
                            && confirms(engine, candidate, &rules)
                    })
                    .map(|candidate| candidate.id.clone());
                Finding {
                    path,
                    rules,
                    bytes: stamp.bytes,
                    id,
                }
            })
            .collect();
        if cancelled.load(Ordering::Relaxed) {
            return Err(Error::Cancelled);
        }
        Ok(Scan {
            groups,
            large,
            version: manifest.version,
            rules: manifest.rules.len(),
            examined,
            flagged,
            skipped,
            plan,
        })
    }

    pub fn preview(&self, scan: &mut Scan, selection: Vec<String>) -> Result<Preview, Error> {
        let allowed: HashSet<_> = scan.flagged.iter().filter_map(|f| f.id.as_ref()).collect();
        if selection.iter().any(|id| !allowed.contains(id)) {
            return Err(Error::Changed);
        }
        let token = scan
            .plan
            .issue_token(&selection)
            .map_err(|_| Error::Changed)?;
        let report = self.execute(scan, &selection, &token, None)?;
        // Never allow a kept item to become actionable after this preview.
        if report.entries.len() != selection.len()
            || report
                .entries
                .iter()
                .any(|entry| entry.result != "simulated")
        {
            return Err(Error::Changed);
        }
        Ok(Preview {
            token,
            selection,
            entries: report.entries,
        })
    }

    pub fn quarantine(
        &self,
        mut scan: Scan,
        preview: Preview,
        store: &dyn KeyStore,
    ) -> Result<Report, Error> {
        scan.plan
            .authenticate(&preview.token, &preview.selection, SystemTime::now())
            .map_err(|_| Error::Changed)?;
        let key = base::quarantine_key(store, true)
            .map_err(|_| Error::Key)?
            .ok_or(Error::Key)?;
        self.execute(&mut scan, &preview.selection, &preview.token, Some(&key))
    }

    fn execute(
        &self,
        scan: &mut Scan,
        ids: &[String],
        token: &str,
        key: Option<&[u8; 32]>,
    ) -> Result<Report, Error> {
        let exclusions = base::read_exclusions(&self.places.exclusions_file)
            .map_err(|error| Error::Failed(error.to_string()))?;
        let options = base::ExecuteOptions {
            simulate: key.is_none(),
            now: SystemTime::now(),
            home: &self.home,
            exclusions: &exclusions.iter().map(String::as_str).collect::<Vec<_>>(),
            trash_dir: &self.places.folder_trash,
            system_trash: false,
            vault_dir: &self.places.vault,
            journal_path: &self.places.journal,
            permanent_confirmed: false,
            retention: self.retention,
            app_state: &|_| base::AppState::Unknown,
            quarantine: key.map(|key| base::Quarantine {
                dir: &self.places.quarantine,
                key,
            }),
        };
        base::execute(&mut scan.plan, token, ids, &options).map_err(|error| match error {
            base::ExecuteError::Token(_) => Error::Changed,
            base::ExecuteError::Journal(error) => Error::Failed(error.to_string()),
        })
    }

    /// A signed receipt, not the contents of a directory, identifies a file.
    pub fn quarantined(&self) -> Result<Vec<ReceiptEntry>, Error> {
        base::reconcile_journal(&self.places.journal, &self.home)
            .map_err(|error| Error::Failed(error.to_string()))?;
        let history = base::history(&self.places.journal)
            .map_err(|error| Error::Failed(error.to_string()))?;
        let mut seen = HashSet::new();
        let mut held = Vec::new();
        for row in history.into_iter().rev() {
            let entry = row.entry;
            if entry.disposal != "quarantine"
                || !seen.insert(entry.id.clone())
                || !matches!(entry.result.as_str(), "moved" | "aborted")
            {
                continue;
            }
            if let Some(path) = entry.destination.as_deref().map(Path::new)
                && path.parent() == Some(&self.places.quarantine)
                && path
                    .try_exists()
                    .map_err(|error| Error::Failed(error.to_string()))?
            {
                held.push(entry);
            }
        }
        Ok(held)
    }

    pub fn restore(
        &self,
        shown: &ReceiptEntry,
        store: &dyn KeyStore,
    ) -> Result<ReceiptEntry, Error> {
        if !self.quarantined()?.contains(shown) {
            return Err(Error::Restore(RestoreError::Missing));
        }
        let key = base::quarantine_key(store, false)
            .map_err(|_| Error::Key)?
            .ok_or(Error::Key)?;
        base::restore_quarantined(&self.places.journal, &shown.id, &self.home, &key)
            .map_err(Error::Restore)
    }

    pub fn startup(&self) -> Result<Vec<Startup>, Error> {
        let root = match base::host_os() {
            base::OsKind::Windows => std::env::var("SystemDrive")
                .ok()
                .filter(|drive| {
                    drive.len() == 2
                        && drive.as_bytes()[0].is_ascii_alphabetic()
                        && drive.ends_with(':')
                })
                .map(|drive| PathBuf::from(format!("{drive}\\")))
                .ok_or_else(|| Error::Failed("SystemDrive".into()))?,
            _ => PathBuf::from("/"),
        };
        self.startup_at(&root, base::signing_of)
    }

    fn startup_at(
        &self,
        root: &Path,
        signing: impl Fn(&Path) -> base::Signing,
    ) -> Result<Vec<Startup>, Error> {
        let home = Path::new(&self.home);
        let items = base::persistence_items(base::host_os(), root, home);
        let seen = base::load_seen(&self.places.data_dir.join("persistence-seen.txt"))
            .map_err(Error::Failed)?;
        let mut flagged: BTreeMap<_, _> = crate::assess(&items, home, signing, |item| {
            !seen.is_empty() && !seen.contains(&item.key())
        })
        .into_iter()
        .map(|s| (s.item, s.clues))
        .collect();
        let mut rows: Vec<_> = items
            .into_iter()
            .map(|item| {
                let clues = flagged.remove(&item).unwrap_or_default();
                Startup { item, clues }
            })
            .collect();
        rows.sort_by_key(|row| row.clues.is_empty());
        Ok(rows)
    }
}

pub struct Startup {
    pub item: base::PersistenceItem,
    pub clues: Vec<crate::Clue>,
}

#[cfg(test)]
#[path = "../tests/support/review.rs"]
mod tests;
