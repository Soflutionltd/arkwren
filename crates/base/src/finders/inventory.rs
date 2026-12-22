//! One cleanup inventory for interactive and scheduled analyses. A personal
//! file is always opt-in, even when several independent filters match it.
use super::{Found, LargeItem, candidate, installer_path};
use crate::duplicates::{self, DuplicateOptions};
use crate::plan::{
    Disposal, DuplicateGuard, Plan, ScanError, file_identity, new_plan_key, path_allowed,
};
use crate::safety::{EnvMap, Grant, host_os, read_exclusions, user_environment};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

pub const LARGE_BYTES: u64 = 50_000_000;
const DUPLICATE_BYTES: u64 = 100_000;
const OLD_DOWNLOAD: Duration = Duration::from_secs(90 * 86400);

pub fn cleaning_plan(
    env: &EnvMap,
    places: &crate::Places,
    stop: &AtomicBool,
) -> Result<Plan, String> {
    inventory_plan(env, places, &[], SystemTime::now(), &|| {
        stop.load(Ordering::Acquire)
    })
}

pub fn inventory_plan(
    env: &EnvMap,
    places: &crate::Places,
    flagged: &[&Path],
    now: SystemTime,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Plan, String> {
    inventory(env, &places.exclusions_file, None, flagged, now, cancelled)
}

/// Restricted to observations supplied by the caller. Never expand their scope.
pub fn storage_plan(
    env: &EnvMap,
    exclusions_file: &Path,
    large: &[LargeItem],
    flagged: &[&Path],
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Plan, String> {
    inventory(
        env,
        exclusions_file,
        Some(large),
        flagged,
        SystemTime::now(),
        cancelled,
    )
}

fn overlaps(paths: &BTreeSet<PathBuf>, path: &Path) -> bool {
    path.ancestors().any(|parent| paths.contains(parent))
        || paths
            .range(path.to_owned()..)
            .next()
            .is_some_and(|next| next.starts_with(path))
}

impl Plan {
    /// A later security finding may cover a folder or the retained copy.
    pub fn conflicts_with(&self, withheld: &[PathBuf]) -> bool {
        if withheld.is_empty() {
            return false;
        }
        let reserved = withheld.iter().cloned().collect();
        self.candidates().iter().any(|item| {
            item.path
                .as_deref()
                .is_some_and(|path| overlaps(&reserved, Path::new(path)))
                || item.duplicate.as_ref().is_some_and(|guard| {
                    guard
                        .copies
                        .iter()
                        .any(|path| overlaps(&reserved, Path::new(path)))
                })
        })
    }
}

fn inventory(
    env: &EnvMap,
    exclusions_file: &Path,
    observations: Option<&[LargeItem]>,
    flagged: &[&Path],
    now: SystemTime,
    cancelled: &(dyn Fn() -> bool + Sync),
) -> Result<Plan, String> {
    let started = std::time::Instant::now();
    let rules = crate::bundled_rules()?;
    let exclusions = read_exclusions(exclusions_file).map_err(|e| e.to_string())?;
    let plan = crate::scan_rules_until(&rules, env, exclusions_file, now, cancelled)
        .map_err(|e| e.to_string())?;
    let os = host_os();
    let resolved = user_environment(os, env);
    let home = resolved
        .get("HOME")
        .filter(|p| Path::new(p).is_absolute())
        .ok_or("missing home")?;
    let refs = exclusions.iter().map(String::as_str).collect::<Vec<_>>();
    let mut reserved: BTreeSet<_> = flagged.iter().map(|p| p.to_path_buf()).collect();
    let mut identities = HashSet::new();
    let mut selected = Vec::new();
    // Prefer a complete surveyed folder to its descendants. If rules disagree
    // about the permissions required for the same item, do not offer it.
    let mut by_path = BTreeMap::new();
    for item in plan.candidates() {
        if item.disposal == Disposal::Trash
            && let Some(path) = item.path.as_deref()
        {
            by_path
                .entry(Path::new(path))
                .or_insert_with(Vec::new)
                .push(item);
        }
    }
    for (path, matches) in by_path {
        let Some(&first) = matches.first() else {
            continue;
        };
        let Some(identity) = first.identity else {
            continue;
        };
        if overlaps(&reserved, path) {
            continue;
        }
        reserved.insert(path.to_owned());
        if !first.directory
            && !path.symlink_metadata().is_ok_and(|meta| {
                meta.is_file() && matches!(crate::act::extra_link(path, &meta), Ok(false))
            })
        {
            continue;
        }
        if matches.iter().all(|other| {
            other.requires_closed == first.requires_closed
                && other.category == first.category
                && other.identity == first.identity
                && other.modified == first.modified
                && other.bytes == first.bytes
        }) && identities.insert((identity.device, identity.index))
        {
            let mut item = first.clone();
            item.suggested = matches.iter().all(|c| c.suggested);
            selected.push(item);
        }
    }

    let mut manual = BTreeMap::new();
    let mut add = |file: &LargeItem, rule: &str, guard: Option<DuplicateGuard>| {
        if overlaps(&reserved, &file.path)
            || crate::applications::inside_bundle(&file.path)
            || !file.path.symlink_metadata().is_ok_and(|m| {
                m.is_file() && matches!(crate::act::extra_link(&file.path, &m), Ok(false))
            })
        {
            return;
        }
        let found = Found {
            rule: rule.into(),
            path: file.path.clone(),
            scope: file.scope.clone(),
            disposal: Disposal::Trash,
            grant: Grant::Chosen,
            requires_closed: Vec::new(),
            suggested: false,
        };
        if let Some(mut item) = candidate(&found, home, &refs, os, now)
            && !item.directory
            && item.bytes == file.bytes
            && item.identity == Some(file.identity)
            && item.modified == Some(file.modified)
            && identities.insert((file.identity.device, file.identity.index))
        {
            item.duplicate = guard;
            selected.push(item);
        }
    };
    if let Some(files) = observations {
        for file in files {
            if cancelled() {
                return Err(ScanError::Cancelled.to_string());
            }
            add(file, "large-file", None);
        }
    } else {
        discover(home, &refs, &reserved, now, cancelled, &mut manual)?;
        for (file, rule, guard) in manual.into_values() {
            if cancelled() {
                return Err(ScanError::Cancelled.to_string());
            }
            add(&file, rule, guard);
        }
    }
    if read_exclusions(exclusions_file).map_err(|e| e.to_string())? != exclusions {
        return Err("exclusions changed during analysis".into());
    }
    if cancelled() {
        return Err(ScanError::Cancelled.to_string());
    }
    Ok(Plan::new(
        now,
        now + started.elapsed() + crate::plan::PLAN_TTL,
        selected,
        new_plan_key().map_err(|e| e.to_string())?,
    ))
}

type Findings = BTreeMap<PathBuf, (LargeItem, &'static str, Option<DuplicateGuard>)>;

fn visible(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|name| !name.as_encoded_bytes().starts_with(b"."))
}

fn discover(
    home: &str,
    exclusions: &[&str],
    reserved: &BTreeSet<PathBuf>,
    now: SystemTime,
    cancelled: &(dyn Fn() -> bool + Sync),
    manual: &mut Findings,
) -> Result<(), String> {
    let roots: Vec<_> = [
        "Downloads",
        "Desktop",
        "Documents",
        "Movies",
        "Music",
        "Pictures",
        "Videos",
    ]
    .into_iter()
    .map(|name| Path::new(home).join(name))
    .filter(|root| root.symlink_metadata().is_ok_and(|m| m.is_dir()))
    .collect();
    if roots.is_empty() {
        return Ok(());
    }
    let blocked: Vec<PathBuf> = exclusions.iter().map(PathBuf::from).collect();
    let base = PathBuf::from(home);
    let mut files = duplicates::walk(
        &roots,
        &DuplicateOptions::default(),
        cancelled,
        &mut |_| {},
        move |_, path| {
            visible(path)
                && !blocked.iter().any(|p| path.starts_with(p))
                && crate::safety::inspect_path(path, &base).is_ok_and(|facts| {
                    facts.same_filesystem
                        && !facts.symlink
                        && !facts.ancestor_symlink
                        && !facts.contains_repository
                        && !facts.cloud_placeholder
                })
        },
    )
    .map_err(|e| format!("{e:?}"))?;
    files.retain(|file| {
        let path = file.path.as_ref();
        let root = &roots[file.root];
        let (Some(text), Some(scope), Some(modified)) =
            (path.to_str(), root.to_str(), file.modified)
        else {
            return false;
        };
        let downloads = root.ends_with("Downloads");
        let rule = if (downloads || root.ends_with("Desktop")) && installer_path(path) {
            Some("installer")
        } else if downloads
            && now
                .duration_since(modified)
                .is_ok_and(|age| age >= OLD_DOWNLOAD)
        {
            Some("old-download")
        } else if file.size >= LARGE_BYTES {
            Some("large-file")
        } else {
            None
        };
        if cancelled()
            || file.link.is_some()
            || !visible(path)
            || (file.size < DUPLICATE_BYTES && rule.is_none())
            || overlaps(reserved, path)
            || !path_allowed(text, home, &[scope], exclusions, host_os(), Grant::Chosen)
            || !path.symlink_metadata().is_ok_and(|m| {
                m.is_file()
                    && m.len() == file.size
                    && m.modified().ok() == file.modified
                    && matches!(crate::act::extra_link(path, &m), Ok(false))
            })
        {
            return false;
        }
        if let Some(rule) = rule {
            let Ok(identity) = file_identity(path) else {
                return false;
            };
            manual.insert(
                path.to_owned(),
                (
                    LargeItem {
                        path: path.to_owned(),
                        scope: root.clone(),
                        identity,
                        modified,
                        bytes: file.size,
                    },
                    rule,
                    None,
                ),
            );
        }
        file.size >= DUPLICATE_BYTES
    });
    if cancelled() {
        return Err(ScanError::Cancelled.to_string());
    }
    let report = duplicates::compare(
        &roots,
        files,
        cancelled,
        |_| {},
        |path| {
            manual.remove(path);
        },
    )
    .map_err(|e| format!("{e:?}"))?;
    for group in report.groups {
        // Reserve the newest copy even if it is also a large or old installer.
        let Some(keeper) = group.files.iter().max_by_key(|file| file.modified) else {
            continue;
        };
        let Some(keep) = keeper.path.to_str() else {
            continue;
        };
        manual.remove(&keeper.path);
        for file in &group.files {
            if file.path == keeper.path {
                continue;
            }
            let Some(modified) = file.modified else {
                continue;
            };
            let guard = DuplicateGuard {
                hash: group.hash.clone(),
                copies: vec![keep.to_owned()],
            };
            manual.insert(
                file.path.clone(),
                (
                    LargeItem {
                        path: file.path.clone(),
                        scope: file.root.clone(),
                        identity: file.identity,
                        modified,
                        bytes: group.size,
                    },
                    crate::DUPLICATE_RULE,
                    Some(guard),
                ),
            );
        }
    }
    Ok(())
}
