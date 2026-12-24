use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::plan::identity::file_identity;
use crate::plan::model::{Candidate, Disposal, Plan, candidate_id, tree_digest, tree_entry};
use crate::rules::{Action, Match, Rule};
use crate::safety::logical::{OsKind, host_os, parse, same_path, strictly_inside};
use crate::safety::{
    EnvMap, FsFacts, Grant, PathReview, expand_scope, inspect_path, read_exclusions, review_with,
    user_environment,
};
use crate::{installer_name_matches, mono_redist_hit};

const FRESH: Duration = Duration::from_secs(60 * 60);
const WALK_LIMIT: usize = 100_000;
pub const PLAN_TTL: Duration = Duration::from_secs(15 * 60);

#[derive(Debug)]
pub enum ScanError {
    Cancelled,
    Exclusions(String),
    Random(String),
}

impl std::fmt::Display for ScanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Exclusions(detail) => write!(formatter, "{detail}"),
            Self::Cancelled => write!(formatter, "analysis cancelled"),
            Self::Random(detail) => write!(formatter, "cannot mint a plan key: {detail}"),
        }
    }
}

struct Root {
    rule_index: usize,
    path: String,
}

/// Builds a plan from rules. A rule whose variable is missing or empty is
/// skipped. A path that fails a safety check is kept on disk and left out of
/// the plan. An unreadable exclusions file stops the whole scan.
pub fn scan_rules(
    rules: &[Rule],
    env: &EnvMap,
    exclusions_file: &Path,
    now: SystemTime,
) -> Result<Plan, ScanError> {
    scan_rules_until(rules, env, exclusions_file, now, &|| false)
}

/// Stop at a rule boundary and never return a partial plan.
pub fn scan_rules_until(
    rules: &[Rule],
    env: &EnvMap,
    exclusions_file: &Path,
    now: SystemTime,
    cancelled: &dyn Fn() -> bool,
) -> Result<Plan, ScanError> {
    let os = host_os();
    let platform = platform_name(os);
    let exclusions = read_exclusions(exclusions_file)
        .map_err(|error| ScanError::Exclusions(error.to_string()))?;
    let exclusion_refs: Vec<&str> = exclusions.iter().map(String::as_str).collect();
    let resolved = user_environment(os, env);
    let home = resolved.get("HOME").unwrap_or("");
    let mut roots = Vec::new();
    let mut candidates = Vec::new();
    for (rule_index, rule) in rules.iter().enumerate() {
        if cancelled() {
            return Err(ScanError::Cancelled);
        }
        if rule.platform != platform || rule.evidence.status == "deprecated" {
            continue;
        }
        if let Action::Native { tool } = &rule.action {
            candidates.push(native_candidate(rule, tool));
            continue;
        }
        if matches!(rule.action, Action::Hold) {
            continue;
        }
        for template in &rule.roots {
            let Ok(path) = expand_scope(template, &resolved, os) else {
                continue;
            };
            if !usable_directory(&path) {
                continue;
            }
            roots.push(Root { rule_index, path });
        }
    }
    let ctx = Ctx {
        roots: &roots,
        home,
        exclusions: &exclusion_refs,
        os,
        now,
    };
    for root in &roots {
        if cancelled() {
            return Err(ScanError::Cancelled);
        }
        let rule = &rules[root.rule_index];
        if matches!(rule.action, Action::Trash) {
            collect_files(rule, &root.path, &ctx, &mut candidates, cancelled);
        }
    }
    if cancelled() {
        return Err(ScanError::Cancelled);
    }
    let key = new_plan_key()?;
    Ok(Plan::new(now, now + PLAN_TTL, candidates, key))
}

struct Ctx<'a> {
    roots: &'a [Root],
    home: &'a str,
    exclusions: &'a [&'a str],
    os: OsKind,
    now: SystemTime,
}

fn collect_files(
    rule: &Rule,
    root: &str,
    ctx: &Ctx<'_>,
    candidates: &mut Vec<Candidate>,
    cancelled: &dyn Fn() -> bool,
) {
    if let Match::Children { min_age_days } = &rule.match_kind
        && matches!(rule.id.as_str(), "darwin.app.sccache" | "darwin.system.8")
    {
        collect_build_caches(rule, root, ctx, *min_age_days, candidates, cancelled);
        return;
    }
    let paths = match &rule.match_kind {
        Match::Children { min_age_days } => direct_children(root, *min_age_days),
        Match::ChildSubdir { path, min_age_days } => entries(root)
            .into_iter()
            .filter_map(|child| child.to_str().map(str::to_string))
            .filter(|child| usable_directory(child))
            .map(|child| join_parts(&child, path))
            .filter(|sub| usable_directory(sub))
            .flat_map(|sub| direct_children(&sub, *min_age_days))
            .collect(),
        Match::NamedChildren {
            names,
            min_age_days,
        } => {
            let mut paths = named_children(root, names, *min_age_days);
            // macOS mirrors the profile hierarchy under Library/Caches.
            // Never scan the profile itself or offline site storage.
            if matches!(
                rule.id.as_str(),
                "darwin.browser.chrome"
                    | "darwin.browser.brave"
                    | "darwin.browser.edge"
                    | "darwin.browser.chromium"
            ) && no_repository(Path::new(root))
            {
                for profile in entries(root) {
                    if cancelled() {
                        return;
                    }
                    let Some(path) = profile.to_str() else {
                        continue;
                    };
                    if !profile
                        .file_name()
                        .and_then(|name| name.to_str())
                        .is_some_and(|name| crate::safety::chromium_profile_name(name.as_bytes()))
                        || !usable_directory(path)
                        || !path_allowed(
                            path,
                            ctx.home,
                            &[root],
                            ctx.exclusions,
                            ctx.os,
                            Grant::Rule,
                        )
                    {
                        continue;
                    }
                    for name in names {
                        if matches!(
                            name.as_str(),
                            "Cache"
                                | "Code Cache"
                                | "GPUCache"
                                | "DawnWebGPUCache"
                                | "DawnGraphiteCache"
                        ) && let Some(cache) = profile.join(name).to_str()
                            && usable_directory(cache)
                        {
                            paths.push((cache.to_owned(), *min_age_days));
                        }
                    }
                }
            }
            paths
        }
        Match::Files {
            names,
            child_dir_suffix,
            skip_if_child_exists,
            min_age_days,
        } => named_files(
            root,
            names,
            child_dir_suffix.as_deref(),
            skip_if_child_exists,
            *min_age_days,
        ),
        Match::Recursive {
            anchor,
            targets,
            excluded_ancestors,
            max_depth,
            min_age_days,
        } => recursive_targets(
            root,
            anchor,
            targets,
            excluded_ancestors,
            *max_depth,
            *min_age_days,
        ),
        Match::Redist {
            names,
            min_age_days,
        } => redist_targets(root, names, *min_age_days),
        Match::Hold => Vec::new(),
    };
    for (path, min_age_days) in paths {
        if owned_by_other(&path, root, ctx) {
            continue;
        }
        let Some(candidate) = accept(rule, &path, root, ctx, min_age_days) else {
            continue;
        };
        if candidates
            .iter()
            .any(|existing| existing.rule == candidate.rule && existing.path == candidate.path)
        {
            continue;
        }
        candidates.push(candidate);
    }
}

fn no_repository(directory: &Path) -> bool {
    matches!(fs::symlink_metadata(directory.join(".git")), Err(error) if error.kind()==std::io::ErrorKind::NotFound)
}

/// Keep project roots and dependency checkouts intact. A recent build should
/// not hide older targets, nor should one new object hide a whole cache shard.
fn collect_build_caches(
    rule: &Rule,
    root: &str,
    ctx: &Ctx<'_>,
    age: u32,
    candidates: &mut Vec<Candidate>,
    cancelled: &dyn Fn() -> bool,
) {
    let compiler = rule.id == "darwin.app.sccache";
    // An exclusion inside a directory prevents moving the directory but does
    // not exclude its siblings. Never enter an excluded directory itself.
    let safe_dir = |path: &str| {
        let logical = parse(ctx.os, path);
        usable_directory(path)
            && !ctx.exclusions.iter().any(|blocked| {
                crate::safety::logical::covered_loosely(&parse(ctx.os, blocked), &logical)
            })
            && path_allowed(path, ctx.home, &[root], &[], ctx.os, Grant::Rule)
            && !owned_by_other(path, root, ctx)
    };
    if !no_repository(Path::new(root)) {
        return;
    }
    let mut pending = Vec::new();
    for child in entries(root) {
        if cancelled() {
            return;
        }
        let Some(path) = child.to_str() else { continue };
        if child.symlink_metadata().is_ok_and(|meta| meta.is_file())
            && !owned_by_other(path, root, ctx)
        {
            pending.push((child, 0));
            continue;
        }
        if !safe_dir(path) {
            continue;
        }
        let Some(name) = child.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if compiler {
            if name.len() == 1 && name.as_bytes()[0].is_ascii_hexdigit() {
                // Start with the second-level buckets, not an entire 1/16 of the cache.
                pending.extend(entries(path).into_iter().map(|bucket| (bucket, 2)));
            }
        } else if matches!(
            name,
            "ModuleCache.noindex" | "SDKStatCaches.noindex" | "CompilationCache.noindex"
        ) {
            pending.push((child, 2));
        } else {
            for part in ["Index.noindex", "Logs", "ModuleCache.noindex"] {
                pending.push((child.join(part), 2));
            }
            if child.join("Build").to_str().is_some_and(safe_dir) {
                for part in ["Products", "Intermediates.noindex"] {
                    pending.push((child.join("Build").join(part), 3));
                }
            }
        }
    }
    while let Some((entry, depth)) = pending.pop() {
        if cancelled() {
            return;
        }
        let Some(path) = entry.to_str() else { continue };
        if crate::applications::inside_bundle(&entry) {
            continue;
        }
        if let Some(item) = accept(rule, path, root, ctx, age) {
            candidates.push(item);
        } else if depth > 0 && safe_dir(path) {
            pending.extend(entries(path).into_iter().map(|next| (next, depth - 1)));
        }
    }
}

fn direct_children(root: &str, min_age_days: u32) -> Vec<(String, u32)> {
    entries(root)
        .into_iter()
        .filter_map(|path| path.to_str().map(|text| (text.to_string(), min_age_days)))
        .collect()
}

fn named_children(root: &str, names: &[String], min_age_days: u32) -> Vec<(String, u32)> {
    names
        .iter()
        .map(|name| (join_parts(root, &split_name(name)), min_age_days))
        .filter(|(path, _)| Path::new(path).exists())
        .collect()
}

fn named_files(
    root: &str,
    names: &[String],
    suffix: Option<&str>,
    skip_if_child_exists: &[String],
    min_age_days: u32,
) -> Vec<(String, u32)> {
    let mut parents = Vec::new();
    if let Some(suffix) = suffix {
        for entry in entries(root) {
            let Some(file_name) = entry.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            if name_ends(file_name, suffix) && entry.is_dir() {
                parents.push(entry);
            }
        }
    } else {
        parents.push(PathBuf::from(root));
    }
    let mut found = Vec::new();
    for parent in parents {
        if skip_if_child_exists
            .iter()
            .any(|name| parent.join(name).exists())
        {
            continue;
        }
        for name in names {
            let path = parent.join(name);
            if path.is_file()
                && let Some(text) = path.to_str()
            {
                found.push((text.to_string(), min_age_days));
            }
        }
    }
    found
}

fn recursive_targets(
    root: &str,
    anchor: &str,
    targets: &[String],
    excluded: &[String],
    max_depth: u32,
    min_age_days: u32,
) -> Vec<(String, u32)> {
    let start = PathBuf::from(root);
    let Some(file_name) = start.file_name().and_then(|name| name.to_str()) else {
        return Vec::new();
    };
    if !names_equal(file_name, anchor) {
        return Vec::new();
    }
    let mut found = Vec::new();
    let walk = TargetWalk {
        max_depth,
        targets,
        excluded,
        min_age_days,
    };
    walk_targets(&start, 0, &walk, &mut found, &mut 0);
    found
}

struct TargetWalk<'a> {
    max_depth: u32,
    targets: &'a [String],
    excluded: &'a [String],
    min_age_days: u32,
}

fn walk_targets(
    directory: &Path,
    depth: u32,
    walk: &TargetWalk<'_>,
    found: &mut Vec<(String, u32)>,
    seen: &mut usize,
) {
    if depth >= walk.max_depth || *seen >= WALK_LIMIT {
        return;
    }
    for entry in entries(directory.to_str().unwrap_or("")) {
        *seen += 1;
        if *seen >= WALK_LIMIT {
            return;
        }
        let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if link_or_cloud(&entry) {
            continue;
        }
        if walk.targets.iter().any(|target| names_equal(name, target)) {
            if let Some(text) = entry.to_str() {
                found.push((text.to_string(), walk.min_age_days));
            }
            continue;
        }
        if entry.is_dir()
            && walk
                .excluded
                .iter()
                .all(|blocked| !names_equal(name, blocked))
        {
            walk_targets(&entry, depth + 1, walk, found, seen);
        }
    }
}

fn redist_targets(root: &str, names: &[String], min_age_days: u32) -> Vec<(String, u32)> {
    let mut found = Vec::new();
    walk_redist(
        Path::new(root),
        &[],
        names,
        min_age_days,
        &mut found,
        &mut 0,
    );
    found
}

fn walk_redist(
    directory: &Path,
    prefix: &[&str],
    names: &[String],
    min_age_days: u32,
    found: &mut Vec<(String, u32)>,
    seen: &mut usize,
) {
    if *seen >= WALK_LIMIT {
        return;
    }
    for entry in entries(directory.to_str().unwrap_or("")) {
        *seen += 1;
        if *seen >= WALK_LIMIT {
            return;
        }
        let Some(name) = entry.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if link_or_cloud(&entry) || !entry.is_dir() {
            continue;
        }
        let mut components = prefix.to_vec();
        components.push(name);
        if name_is_redist(&components, names) {
            if let Some(text) = entry.to_str() {
                found.push((text.to_string(), min_age_days));
            }
            continue;
        }
        if name.ends_with("_Data") || name.eq_ignore_ascii_case("MonoBleedingEdge") {
            continue;
        }
        walk_redist(&entry, &components, names, min_age_days, found, seen);
    }
}

fn name_is_redist(components: &[&str], names: &[String]) -> bool {
    let Some(found) = components.last() else {
        return false;
    };
    names.iter().any(|pattern| {
        if pattern.eq_ignore_ascii_case("Mono") {
            mono_redist_hit(components)
        } else {
            !found.ends_with("_Data") && installer_name_matches(pattern, found)
        }
    })
}

fn accept(
    rule: &Rule,
    path: &str,
    scope: &str,
    ctx: &Ctx<'_>,
    min_age_days: u32,
) -> Option<Candidate> {
    let file = Path::new(path);
    if link_or_cloud(file)
        || !path_allowed(
            path,
            ctx.home,
            &[scope],
            ctx.exclusions,
            ctx.os,
            Grant::Rule,
        )
    {
        return None;
    }
    let meta = fs::symlink_metadata(file).ok()?;
    let (bytes, modified, contents) = if meta.is_dir() {
        survey_directory(
            file,
            &Survey {
                scope,
                home: ctx.home,
                exclusions: ctx.exclusions,
                os: ctx.os,
                now: ctx.now,
                min_age_days,
                grant: Grant::Rule,
            },
        )?
    } else if meta.is_file() {
        let modified = meta.modified().ok()?;
        if !old_enough(modified, ctx.now, min_age_days) {
            return None;
        }
        (meta.len(), modified, String::new())
    } else {
        return None;
    };
    let identity = file_identity(file).ok()?;
    Some(Candidate {
        id: candidate_id(&rule.id, path),
        rule: rule.id.clone(),
        risk: rule.risk.clone(),
        disposal: Disposal::Trash,
        restorable: rule.restorable,
        suggested: suggested(rule),
        path: Some(path.to_string()),
        tool: None,
        identity: Some(identity),
        bytes,
        modified: Some(modified),
        scope: Some(scope.to_string()),
        requires_closed: rule.requires_closed.clone(),
        category: rule.category.clone(),
        directory: meta.is_dir(),
        destination_name: None,
        contents,
        duplicate: None,
        grant: Grant::Rule,
    })
}

/// Where a folder is surveyed from, and which checks every entry passes.
pub(crate) struct Survey<'a> {
    pub(crate) scope: &'a str,
    pub(crate) home: &'a str,
    pub(crate) exclusions: &'a [&'a str],
    pub(crate) os: OsKind,
    pub(crate) now: SystemTime,
    pub(crate) min_age_days: u32,
    /// A folder the person chose, rather than a rule's root.
    pub(crate) grant: Grant,
}

pub(crate) fn survey_directory(
    directory: &Path,
    survey: &Survey<'_>,
) -> Option<(u64, SystemTime, String)> {
    let Survey {
        scope,
        home,
        exclusions,
        os,
        now,
        min_age_days,
        grant,
    } = *survey;
    let mut bytes = 0u64;
    let mut tree = Vec::new();
    let mut newest = None;
    let mut files = 0usize;
    let mut pending = vec![directory.to_path_buf()];
    let mut seen = 0usize;
    while let Some(current) = pending.pop() {
        for child in fs::read_dir(&current).ok()? {
            let entry = child.ok()?.path();
            seen += 1;
            if seen > WALK_LIMIT {
                return None;
            }
            let text = entry.to_str()?;
            let meta = fs::symlink_metadata(&entry).ok()?;
            // A link inside the folder moves with it, unfollowed. Only a
            // rename may carry it: a copy or a deletion refuses it later.
            // Windows links and junctions, and cloud files, stay refused.
            let carried_link = meta.file_type().is_symlink() && cfg!(unix);
            if carried_link {
                // Like a folder, a link is structure: its size and date do
                // not count toward the totals.
                if !link_entry_allowed(text, home, scope, exclusions, os, grant) {
                    return None;
                }
                tree.push(tree_entry(directory, &entry, &meta)?);
                continue;
            }
            if link_or_cloud(&entry) || !path_allowed(text, home, &[scope], exclusions, os, grant) {
                return None;
            }
            tree.push(tree_entry(directory, &entry, &meta)?);
            if meta.is_dir() {
                pending.push(entry);
                continue;
            }
            if !meta.is_file()
                || (grant == Grant::Rule && crate::act::extra_link(&entry, &meta).ok()?)
            {
                return None;
            }
            let modified = meta.modified().ok()?;
            bytes = bytes.saturating_add(meta.len());
            files += 1;
            newest = Some(match newest {
                Some(previous) if previous > modified => previous,
                _ => modified,
            });
        }
    }
    let modified = newest?;
    if files == 0 || !old_enough(modified, now, min_age_days) {
        return None;
    }
    Some((bytes, modified, tree_digest(tree)))
}

fn usable_directory(path: &str) -> bool {
    let file = Path::new(path);
    fs::symlink_metadata(file).is_ok_and(|meta| meta.is_dir()) && !link_or_cloud(file)
}

fn owned_by_other(path: &str, our_root: &str, ctx: &Ctx<'_>) -> bool {
    let path = parse(ctx.os, path);
    let ours = parse(ctx.os, our_root);
    ctx.roots.iter().any(|other| {
        let other_path = parse(ctx.os, &other.path);
        if same_path(&ours, &other_path) {
            return false;
        }
        same_path(&path, &other_path)
            || strictly_inside(&path, &other_path)
            || (strictly_inside(&other_path, &path) && strictly_inside(&ours, &other_path))
    })
}

pub(crate) fn path_allowed(
    path: &str,
    home: &str,
    scopes: &[&str],
    exclusions: &[&str],
    os: OsKind,
    grant: Grant,
) -> bool {
    let facts = inspect_path(
        Path::new(path),
        Path::new(scopes.first().copied().unwrap_or(path)),
    )
    .unwrap_or_else(|_| {
        let mut blocked = FsFacts::same_disk();
        blocked.same_filesystem = false;
        blocked
    });
    let review = PathReview {
        os,
        home,
        scopes,
        exclusions,
        path,
        facts: &facts,
    };
    review_with(&review, grant).allowed()
}

/// The link itself is checked by name (scope, exclusions, protected places).
/// Its target is not: it is never opened.
fn link_entry_allowed(
    path: &str,
    home: &str,
    scope: &str,
    exclusions: &[&str],
    os: OsKind,
    grant: Grant,
) -> bool {
    let facts = FsFacts::same_disk();
    let review = PathReview {
        os,
        home,
        scopes: &[scope],
        exclusions,
        path,
        facts: &facts,
    };
    review_with(&review, grant).allowed()
}

/// A fresh random key: only this plan can mint tokens for its list.
pub(crate) fn new_plan_key() -> Result<[u8; 32], ScanError> {
    let mut key = [0u8; 32];
    getrandom::fill(&mut key).map_err(|error| ScanError::Random(error.to_string()))?;
    Ok(key)
}

fn native_candidate(rule: &Rule, tool: &str) -> Candidate {
    Candidate {
        id: candidate_id(&rule.id, tool),
        rule: rule.id.clone(),
        risk: rule.risk.clone(),
        disposal: Disposal::Native,
        restorable: false,
        suggested: false,
        path: None,
        tool: Some(tool.to_string()),
        identity: None,
        bytes: 0,
        modified: None,
        scope: None,
        requires_closed: Vec::new(),
        category: rule.category.clone(),
        directory: false,
        destination_name: None,
        contents: String::new(),
        duplicate: None,
        grant: Grant::Rule,
    }
}

fn suggested(rule: &Rule) -> bool {
    rule.preselected
        && rule.risk == "regenerable"
        && rule.evidence.status == "verified"
        && matches!(rule.action, Action::Trash)
}

fn old_enough(modified: SystemTime, now: SystemTime, min_age_days: u32) -> bool {
    let age = Duration::from_secs(u64::from(min_age_days).saturating_mul(24 * 60 * 60));
    let need = if age > FRESH { age } else { FRESH };
    now.duration_since(modified)
        .is_ok_and(|elapsed| elapsed >= need)
}

fn entries(directory: &str) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(directory) else {
        return Vec::new();
    };
    read.filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .collect()
}

fn link_or_cloud(path: &Path) -> bool {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return true;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    crate::safety::inspect_path(path, path)
        .is_ok_and(|facts| facts.cloud_placeholder || facts.symlink)
}

fn join_parts(root: &str, parts: &[String]) -> String {
    let mut path = PathBuf::from(root);
    for part in parts {
        path.push(part);
    }
    path.to_string_lossy().into_owned()
}

fn split_name(name: &str) -> Vec<String> {
    name.split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn names_equal(left: &str, right: &str) -> bool {
    match host_os() {
        OsKind::Linux => left == right,
        OsKind::Macos | OsKind::Windows => left.eq_ignore_ascii_case(right),
    }
}

fn name_ends(name: &str, suffix: &str) -> bool {
    match host_os() {
        OsKind::Linux => name.ends_with(suffix),
        OsKind::Macos | OsKind::Windows => {
            name.len() >= suffix.len()
                && name.as_bytes()[name.len() - suffix.len()..]
                    .eq_ignore_ascii_case(suffix.as_bytes())
        }
    }
}

fn platform_name(os: OsKind) -> &'static str {
    match os {
        OsKind::Macos => "darwin",
        OsKind::Linux => "linux",
        OsKind::Windows => "win32",
    }
}
