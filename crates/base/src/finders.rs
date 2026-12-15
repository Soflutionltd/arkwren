//! Cleaners that need more than a rule's root: project build folders,
//! installer files and the trash. Each one only lists paths; the plan is
//! built by `chosen_plan`, which surveys every item with the chosen-folder
//! checks, and acting goes through `act.rs` like every other item.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

use crate::git_index;
use crate::plan::{Candidate, Disposal, Plan, ScanError, Survey, survey_directory};
use crate::plan::{candidate_id, file_identity, new_plan_key, path_allowed};
use crate::rules::Rule;
use crate::safety::{
    CHROMIUM_TRACES, EnvMap, Grant, OsKind, chromium_data_roots, chromium_profile_name,
    cloud_placeholder, firefox_profiles_root, host_os, read_exclusions, user_environment,
};

/// One path a finder proposes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    /// `artifact.<ecosystem>`, `installer` or `trash`.
    pub rule: String,
    pub path: PathBuf,
    /// The folder the search started from: the checks before acting replay against it.
    pub scope: PathBuf,
    pub disposal: Disposal,
    /// What lets it be proposed, and the check before acting uses again.
    pub grant: Grant,
    /// Programs that must be closed first, as the system names them.
    pub requires_closed: Vec<String>,
    /// Selected for the person in the preview. Most finders leave it off.
    pub suggested: bool,
}

/// What a project leaves behind that a build recreates, by the file that marks the project.
const ECOSYSTEMS: &[(&str, &[&str], &[&str])] = &[
    ("cargo", &["Cargo.toml"], &["target"]),
    (
        "node",
        &["package.json"],
        &[
            "node_modules",
            ".next",
            ".nuxt",
            ".svelte-kit",
            ".turbo",
            ".parcel-cache",
        ],
    ),
    ("maven", &["pom.xml"], &["target"]),
    (
        "gradle",
        &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ],
        &["build", ".gradle"],
    ),
    ("swift", &["Package.swift"], &[".build"]),
    ("dart", &["pubspec.yaml"], &[".dart_tool", "build"]),
    (
        "python",
        &[
            "pyproject.toml",
            "setup.py",
            "setup.cfg",
            "requirements.txt",
        ],
        &[
            ".pytest_cache",
            ".mypy_cache",
            ".ruff_cache",
            ".tox",
            ".nox",
            "__pycache__",
        ],
    ),
    ("elixir", &["mix.exs"], &["_build", "deps"]),
    ("haskell", &["stack.yaml"], &[".stack-work"]),
    ("ocaml", &["dune-project"], &["_build"]),
    ("elm", &["elm.json"], &["elm-stuff"]),
    (
        "zig",
        &["build.zig"],
        &["zig-cache", ".zig-cache", "zig-out"],
    ),
];

/// The tag that marks a cache folder (bford.info/cachedir).
const CACHEDIR_SIGNATURE: &[u8] = b"Signature: 8a477f597d28d172789f06886806bc55";
const MAX_DEPTH: usize = 12;
const MAX_FOLDERS: usize = 200_000;

/// Build folders of projects under `roots`. A folder is listed only when the
/// project's marker file sits next to it (or it carries a cache tag), and
/// never when its repository tracks anything inside it or its index cannot
/// be read. Folders inside a listed one are not searched.
pub fn find_artifacts(roots: &[PathBuf], cancelled: &AtomicBool) -> Vec<Found> {
    let mut found = Vec::new();
    let mut visited = 0usize;
    for root in roots {
        let mut pending = vec![(root.clone(), 0usize)];
        while let Some((folder, depth)) = pending.pop() {
            if cancelled.load(Ordering::Relaxed) || visited >= MAX_FOLDERS {
                return found;
            }
            visited += 1;
            let Ok(read) = fs::read_dir(&folder) else {
                continue;
            };
            let mut names = Vec::new();
            let mut folders = Vec::new();
            for entry in read.flatten() {
                let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                    continue;
                };
                let name = entry.file_name();
                if meta.is_dir() && !cloud_placeholder(&meta) {
                    folders.push(name.clone());
                }
                names.push(name);
            }
            let has = |name: &str| names.iter().any(|entry| entry == name);
            for child in &folders {
                let Some(name) = child.to_str() else {
                    continue;
                };
                let path = folder.join(child);
                let ecosystem = ECOSYSTEMS
                    .iter()
                    .find(|(_, markers, targets)| {
                        targets.contains(&name) && markers.iter().any(|marker| has(marker))
                    })
                    .map(|(ecosystem, _, _)| *ecosystem)
                    .or_else(|| cache_tagged(&path).then_some("cachedir"));
                if let Some(ecosystem) = ecosystem {
                    if untracked(&path) {
                        found.push(Found {
                            rule: format!("artifact.{ecosystem}"),
                            path,
                            scope: root.clone(),
                            disposal: Disposal::Trash,
                            grant: Grant::Chosen,
                            requires_closed: Vec::new(),
                            suggested: false,
                        });
                    }
                    continue;
                }
                if depth + 1 < MAX_DEPTH && searchable(name, depth) {
                    pending.push((path, depth + 1));
                }
            }
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    found
}

/// Hidden folders, the system's own folders and repositories are not searched.
fn searchable(name: &str, depth: usize) -> bool {
    if name.starts_with('.') {
        return false;
    }
    !(depth == 0 && matches!(name, "Library" | "AppData" | "Applications"))
}

fn cache_tagged(folder: &Path) -> bool {
    let mut buffer = [0u8; CACHEDIR_SIGNATURE.len()];
    fs::File::open(folder.join("CACHEDIR.TAG"))
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut buffer))
        .is_ok_and(|()| buffer == CACHEDIR_SIGNATURE)
}

/// True when no repository holds `folder`, or its repository tracks nothing in it.
fn untracked(folder: &Path) -> bool {
    let Ok(found) = git_index::repository_of(folder) else {
        return false;
    };
    let Some((work_tree, git_dir)) = found else {
        return true;
    };
    let Ok(relative) = folder.strip_prefix(&work_tree) else {
        return false;
    };
    let Some(relative) = relative.to_str() else {
        return false;
    };
    let relative = relative.replace('\\', "/");
    match git_index::tracked(&git_dir) {
        Ok(tracked) => !tracked.covers(relative.as_bytes()),
        Err(_) => false,
    }
}

/// Installer files directly in `folders` (Downloads, Desktop): disk images
/// and packages on macOS, setup programs on Windows, packages on Linux.
pub fn find_installers(folders: &[PathBuf]) -> Vec<Found> {
    let extensions: &[&str] = match host_os() {
        OsKind::Macos => &["dmg", "pkg", "mpkg"],
        OsKind::Windows => &["exe", "msi", "msix", "msixbundle", "appx", "appxbundle"],
        OsKind::Linux => &["deb", "rpm", "appimage", "flatpakref", "snap"],
    };
    let mut found = Vec::new();
    for folder in folders {
        let Ok(read) = fs::read_dir(folder) else {
            continue;
        };
        for entry in read.flatten() {
            let path = entry.path();
            let installer = path
                .extension()
                .and_then(|extension| extension.to_str())
                .is_some_and(|extension| {
                    extensions
                        .iter()
                        .any(|wanted| extension.eq_ignore_ascii_case(wanted))
                });
            let is_file = fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file());
            if installer && is_file {
                found.push(Found {
                    rule: "installer".to_string(),
                    path,
                    scope: folder.clone(),
                    disposal: Disposal::Trash,
                    grant: Grant::Chosen,
                    requires_closed: Vec::new(),
                    suggested: false,
                });
            }
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    found
}

/// What sits in the person's trash. Emptying it cannot be undone: the items
/// are proposed for permanent deletion only, which needs a second confirmation.
/// On Windows the recycle bin is left to the system.
pub fn find_trash(env: &EnvMap) -> Vec<Found> {
    let resolved = user_environment(host_os(), env);
    let Some(home) = resolved.get("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let folder = match host_os() {
        OsKind::Macos => home.join(".Trash"),
        OsKind::Linux => resolved
            .get("XDG_DATA_HOME")
            .map_or_else(|| home.join(".local").join("share"), PathBuf::from)
            .join("Trash")
            .join("files"),
        OsKind::Windows => return Vec::new(),
    };
    let Ok(read) = fs::read_dir(&folder) else {
        return Vec::new();
    };
    let mut found: Vec<Found> = read
        .flatten()
        .filter(|entry| entry.file_name() != ".DS_Store")
        .map(|entry| Found {
            rule: "trash".to_string(),
            path: entry.path(),
            scope: folder.clone(),
            disposal: Disposal::Permanent,
            grant: Grant::Chosen,
            requires_closed: Vec::new(),
            suggested: false,
        })
        .collect();
    found.sort_by(|left, right| left.path.cmp(&right.path));
    found
}

/// Browser history files, as privacy traces: history, visited links, top
/// sites and shortcuts of Chromium browsers (Chrome, Chromium, Edge, Brave,
/// Vivaldi) and the form history of Firefox. Cookies, passwords, bookmarks
/// and card data are never listed. Each file needs its browser closed, named
/// as the bundled browser rule names it; a browser with no names is skipped.
/// A Firefox form history with a write-ahead log beside it was not closed
/// cleanly and is skipped too.
pub fn find_traces(env: &EnvMap, rules: &[Rule]) -> Vec<Found> {
    let os = host_os();
    let resolved = user_environment(os, env);
    let Some(home) = resolved.get("HOME").map(PathBuf::from) else {
        return Vec::new();
    };
    let platform = match os {
        OsKind::Macos => "darwin",
        OsKind::Linux => "linux",
        OsKind::Windows => "win32",
    };
    let closed_for = |browser: &str| -> Vec<String> {
        let id = format!("{platform}.browser.{browser}");
        rules
            .iter()
            .find(|rule| rule.id == id)
            .map(|rule| rule.requires_closed.clone())
            .unwrap_or_default()
    };
    let chromium = ["chrome", "chromium", "edge", "brave", "vivaldi"];
    let mut found = Vec::new();
    for (root, browser) in chromium_data_roots(os).iter().zip(chromium) {
        let requires_closed = closed_for(browser);
        if requires_closed.is_empty() {
            continue;
        }
        let data = root.iter().fold(home.clone(), |path, part| path.join(part));
        let Ok(read) = fs::read_dir(&data) else {
            continue;
        };
        for profile in read.flatten() {
            let is_profile = profile
                .file_name()
                .to_str()
                .is_some_and(|name| chromium_profile_name(name.as_bytes()));
            if !is_profile {
                continue;
            }
            for name in CHROMIUM_TRACES {
                let path = profile.path().join(name);
                if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file()) {
                    found.push(Found {
                        rule: format!("privacy.{browser}"),
                        path,
                        scope: data.clone(),
                        disposal: Disposal::Trash,
                        grant: Grant::Trace,
                        requires_closed: requires_closed.clone(),
                        suggested: false,
                    });
                }
            }
        }
    }
    let requires_closed = closed_for("firefox");
    let profiles = firefox_profiles_root(os)
        .iter()
        .fold(home.clone(), |path, part| path.join(part));
    if !requires_closed.is_empty()
        && let Ok(read) = fs::read_dir(&profiles)
    {
        for profile in read.flatten() {
            let path = profile.path().join("formhistory.sqlite");
            let wal = profile.path().join("formhistory.sqlite-wal");
            if fs::symlink_metadata(&path).is_ok_and(|meta| meta.is_file())
                && fs::symlink_metadata(&wal).is_err()
            {
                found.push(Found {
                    rule: "privacy.firefox".to_string(),
                    path,
                    scope: profiles.clone(),
                    disposal: Disposal::Trash,
                    grant: Grant::Trace,
                    requires_closed: requires_closed.clone(),
                    suggested: false,
                });
            }
        }
    }
    found.sort_by(|left, right| left.path.cmp(&right.path));
    found
}

/// Include large personal files for manual review only. The same candidate
/// checks as the integrated report are applied again after measurement.
pub fn cleaning_plan(
    env: &EnvMap,
    places: &crate::Places,
    stop: &AtomicBool,
) -> Result<Plan, String> {
    let home = env.get("HOME").ok_or("missing home")?;
    let mut large = Vec::new();
    for name in ["Desktop", "Downloads"] {
        let root = Path::new(home).join(name);
        if !root.symlink_metadata().is_ok_and(|m| m.is_dir()) {
            continue;
        }
        let usage = crate::measure_with(
            &root,
            &crate::MeasureOptions {
                largest_files: 100,
                ..Default::default()
            },
            stop,
            |_| {},
        )
        .map_err(|e| format!("{e:?}"))?;
        for file in usage.largest_files {
            let Ok(meta) = file.path.symlink_metadata() else {
                continue;
            };
            if !meta.is_file() || meta.len() < 100 * 1024 * 1024 {
                continue;
            }
            let (Ok(identity), Some(modified)) = (file_identity(&file.path), file.modified) else {
                continue;
            };
            large.push(LargeItem {
                path: file.path,
                scope: root.clone(),
                identity,
                modified,
                bytes: meta.len(),
            });
        }
    }
    storage_plan(env, &places.exclusions_file, &large, &[], &|| {
        stop.load(Ordering::Acquire)
    })
}

/// A regular file observed in a user-selected scan root.
pub struct LargeItem {
    pub path: PathBuf,
    pub scope: PathBuf,
    pub identity: crate::FileIdentity,
    pub modified: SystemTime,
    pub bytes: u64,
}

/// Recheck inventory items and merge them with trash rules only. A matching
/// file, its parent directory and overlapping proposals never enter cleanup.
pub fn storage_plan(
    env: &EnvMap,
    exclusions_file: &Path,
    large: &[LargeItem],
    flagged: &[&Path],
    cancelled: &dyn Fn() -> bool,
) -> Result<Plan, String> {
    let now = SystemTime::now();
    let rules = crate::bundled_rules()?;
    let plan = crate::scan_rules_until(&rules, env, exclusions_file, now, cancelled)
        .map_err(|e| e.to_string())?;
    let exclusions = crate::read_exclusions(exclusions_file).map_err(|e| e.to_string())?;
    let refs = exclusions.iter().map(String::as_str).collect::<Vec<_>>();
    let os = host_os();
    let resolved = user_environment(os, env);
    let home = resolved.get("HOME").ok_or("missing home")?;
    let overlaps = |a: &Path, b: &Path| a.starts_with(b) || b.starts_with(a);
    let mut selected: Vec<_> = plan
        .candidates()
        .iter()
        .filter(|c| {
            c.disposal == Disposal::Trash
                && c.path
                    .as_deref()
                    .is_some_and(|p| !flagged.iter().any(|q| overlaps(Path::new(p), q)))
        })
        .cloned()
        .collect();
    for file in large {
        if cancelled() {
            return Err(ScanError::Cancelled.to_string());
        }
        if crate::applications::inside_bundle(&file.path)
            || flagged.iter().any(|p| overlaps(&file.path, p))
            || selected
                .iter()
                .filter_map(|c| c.path.as_deref())
                .any(|p| overlaps(&file.path, Path::new(p)))
            || !file.path.symlink_metadata().is_ok_and(|m| m.is_file())
        {
            continue;
        }
        let item = Found {
            rule: "large-file".into(),
            path: file.path.clone(),
            scope: file.scope.clone(),
            disposal: Disposal::Trash,
            grant: Grant::Chosen,
            requires_closed: Vec::new(),
            suggested: false,
        };
        if let Some(c) = candidate(&item, home, &refs, os, now)
            && !c.directory
            && c.bytes == file.bytes
            && c.identity == Some(file.identity)
            && c.modified == Some(file.modified)
        {
            selected.push(c);
        }
    }
    Ok(Plan::new(
        now,
        now + crate::plan::PLAN_TTL,
        selected,
        new_plan_key().map_err(|e| e.to_string())?,
    ))
}

/// A plan with one candidate per found path the checks accept. Folders are
/// surveyed whole: anything inside them that a check refuses keeps the folder.
pub fn chosen_plan(
    found: &[Found],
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
    let candidates = found
        .iter()
        .filter_map(|item| candidate(item, home, &exclusion_refs, os, now))
        .collect();
    Ok(Plan::new(
        now,
        now + crate::plan::PLAN_TTL,
        candidates,
        new_plan_key()?,
    ))
}

fn candidate(
    item: &Found,
    home: &str,
    exclusions: &[&str],
    os: OsKind,
    now: SystemTime,
) -> Option<Candidate> {
    let path = item.path.to_str()?;
    let scope = item.scope.to_str()?;
    let meta = fs::symlink_metadata(&item.path).ok()?;
    if meta.file_type().is_symlink()
        || cloud_placeholder(&meta)
        || !path_allowed(path, home, &[scope], exclusions, os, item.grant)
    {
        return None;
    }
    let (bytes, modified, contents) = if meta.is_dir() {
        survey_directory(
            &item.path,
            &Survey {
                scope,
                home,
                exclusions,
                os,
                now,
                min_age_days: 0,
                grant: item.grant,
            },
        )?
    } else if meta.is_file() {
        let contents = if item.disposal == Disposal::Quarantine {
            let bytes = crate::act::quarantine_bytes(&item.path, meta.len())?;
            blake3::hash(&bytes).to_hex().to_string()
        } else {
            String::new()
        };
        (meta.len(), meta.modified().ok()?, contents)
    } else {
        return None;
    };
    let restorable = item.disposal != Disposal::Permanent;
    let risk = if !restorable {
        "permanent"
    } else if item.rule == "large-file"
        || item.rule.starts_with("app.")
        || item.rule.starts_with("startup.")
    {
        "recoverable"
    } else {
        "regenerable"
    };
    Some(Candidate {
        id: candidate_id(&item.rule, path),
        rule: item.rule.clone(),
        risk: risk.to_string(),
        disposal: item.disposal,
        restorable,
        suggested: item.suggested,
        path: Some(path.to_string()),
        tool: None,
        identity: Some(file_identity(&item.path).ok()?),
        bytes,
        modified: Some(modified),
        scope: Some(scope.to_string()),
        requires_closed: item.requires_closed.clone(),
        category: item.rule.split('.').next().unwrap_or("").to_string(),
        directory: meta.is_dir(),
        destination_name: None,
        contents,
        duplicate: None,
        grant: item.grant,
    })
}

/// Folders the system keeps at the top of a volume; their contents are never
/// Finder metadata to clear.
const VOLUME_SYSTEM_FOLDERS: &[&str] = &[
    ".Trashes",
    ".Spotlight-V100",
    ".fseventsd",
    ".TemporaryItems",
    ".DocumentRevisions-V100",
    "Backups.backupdb",
];

/// File systems reached over a network: Finder metadata on them belongs to
/// other computers too, so it is never cleared.
const NETWORK_FILE_SYSTEMS: &[&str] = &["smbfs", "afpfs", "nfs", "webdav", "cifs", "ftp"];

/// `.DS_Store` files, and `._name` files whose `name` is gone, under `root`.
/// Links are not followed and other volumes are not entered. A `._` file
/// whose companion is still there holds that file's tags and attributes and
/// is kept.
pub fn finder_metadata_files(root: &Path, interrupt: &AtomicBool) -> Vec<PathBuf> {
    #[cfg(unix)]
    let device = {
        use std::os::unix::fs::MetadataExt;
        match fs::symlink_metadata(root) {
            Ok(meta) => Some(meta.dev()),
            Err(_) => return Vec::new(),
        }
    };
    let mut found = Vec::new();
    let mut pending = vec![root.to_path_buf()];
    while let Some(folder) = pending.pop() {
        if interrupt.load(Ordering::SeqCst) {
            break;
        }
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = fs::symlink_metadata(entry.path()) else {
                continue;
            };
            let name = entry.file_name();
            let text = name.to_string_lossy();
            let path = entry.path();
            if meta.is_dir() {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    if Some(meta.dev()) != device {
                        continue;
                    }
                }
                if folder == root && VOLUME_SYSTEM_FOLDERS.contains(&text.as_ref()) {
                    continue;
                }
                pending.push(path);
            } else if meta.is_file() {
                let orphan = text.strip_prefix("._").is_some_and(|companion| {
                    !companion.is_empty() && fs::symlink_metadata(folder.join(companion)).is_err()
                });
                if text == ".DS_Store" || orphan {
                    found.push(path);
                }
            }
        }
    }
    found.sort();
    found
}

/// Why a volume's Finder metadata is not offered.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MetadataRefusal {
    NotMacos,
    /// Not a disk mounted directly under `/Volumes`.
    NotExternalVolume,
    /// A network volume.
    Network,
}

/// The Finder metadata of an external disk, for the trash. Only a volume
/// mounted directly under `/Volumes` that the system lists as a disk with a
/// local file system.
pub fn find_finder_metadata(
    volume: &Path,
    interrupt: &AtomicBool,
) -> Result<Vec<Found>, MetadataRefusal> {
    if host_os() != OsKind::Macos {
        return Err(MetadataRefusal::NotMacos);
    }
    if volume.parent() != Some(Path::new("/Volumes")) {
        return Err(MetadataRefusal::NotExternalVolume);
    }
    let disks = sysinfo::Disks::new_with_refreshed_list()
        .map_err(|_| MetadataRefusal::NotExternalVolume)?;
    let disk = (&disks)
        .into_iter()
        .find(|disk| disk.mount_point() == volume)
        .ok_or(MetadataRefusal::NotExternalVolume)?;
    let file_system = disk.file_system().to_string_lossy().to_lowercase();
    if NETWORK_FILE_SYSTEMS.contains(&file_system.as_str()) {
        return Err(MetadataRefusal::Network);
    }
    Ok(finder_metadata_files(volume, interrupt)
        .into_iter()
        .map(|path| Found {
            rule: "finder-metadata".to_string(),
            path,
            scope: volume.to_path_buf(),
            disposal: Disposal::Trash,
            grant: Grant::Chosen,
            requires_closed: Vec::new(),
            suggested: false,
        })
        .collect())
}
