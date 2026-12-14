//! Builds the rule packs from the pinned sources in
//! `crates/security/rule-sources.json`, already downloaded and unpacked into one
//! folder (see `cargo xtask fetch-rule-sources`). Writes each pack, its
//! licence report, and fails when a kept rule has a licence its pack does
//! not allow.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::json;

#[derive(Deserialize)]
struct Sources {
    sources: Vec<Source>,
}

#[derive(Deserialize)]
struct Source {
    name: String,
    pack: String,
    folder: String,
    licence: Option<String>,
    /// Rules left out on purpose, by name.
    #[serde(default)]
    denied: Vec<String>,
}

/// A key for development builds only. The key that signs published packs
/// is created by the owner and never enters the repository.
const DEVELOPMENT_SECRET: [u8; 32] = [0x41; 32];

fn allowed(pack: &str) -> Result<&'static [&'static str], String> {
    match pack {
        "main" | "community" => Ok(security::ALLOWED_IN_MAIN_PACK),
        "elastic" => Ok(&["Elastic-2.0"]),
        other => Err(format!("unknown pack {other}")),
    }
}

fn rule_files(folder: &Path) -> Result<Vec<PathBuf>, String> {
    let mut files = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        let entries =
            fs::read_dir(&next).map_err(|error| format!("{}: {error}", next.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("{}: {error}", next.display()))?
                .path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "yar" || extension == "yara")
            {
                files.push(path);
            }
        }
    }
    files.sort();
    Ok(files)
}

/// Returns a summary line per pack.
pub fn build(
    root: &Path,
    downloaded: &Path,
    out: &Path,
    version: u64,
) -> Result<Vec<String>, String> {
    let list = root.join("crates/security/rule-sources.json");
    let text = fs::read_to_string(&list).map_err(|error| format!("{}: {error}", list.display()))?;
    let sources: Sources =
        serde_json::from_str(&text).map_err(|error| format!("{}: {error}", list.display()))?;
    fs::create_dir_all(out).map_err(|error| format!("{}: {error}", out.display()))?;
    let mut packs: Vec<&str> = sources
        .sources
        .iter()
        .map(|source| source.pack.as_str())
        .collect();
    packs.sort_unstable();
    packs.dedup();
    let mut summary = Vec::new();
    for pack in packs {
        let allowed = allowed(pack)?;
        let mut texts = Vec::new();
        for source in sources.sources.iter().filter(|source| source.pack == pack) {
            let folder = downloaded.join(&source.folder);
            for path in rule_files(&folder)? {
                let bytes =
                    fs::read(&path).map_err(|error| format!("{}: {error}", path.display()))?;
                let relative = path
                    .strip_prefix(&folder)
                    .map_err(|error| error.to_string())?
                    .to_string_lossy()
                    .replace('\\', "/");
                texts.push((
                    source,
                    relative,
                    String::from_utf8_lossy(&bytes).into_owned(),
                ));
            }
        }
        let files: Vec<security::SourceFile<'_>> = texts
            .iter()
            .map(|(source, relative, text)| security::SourceFile {
                origin: &source.name,
                file: relative,
                text,
                licence: match &source.licence {
                    Some(licence) => security::LicenceOrigin::Repository(licence.clone()),
                    None => security::LicenceOrigin::PerRule,
                },
                denied: &source.denied,
            })
            .collect();
        let (bytes, report) = security::build_pack(&files, allowed, version, &DEVELOPMENT_SECRET)?;
        let refused: Vec<String> = report
            .kept
            .iter()
            .filter(|rule| !allowed.contains(&rule.licence.as_str()))
            .map(|rule| format!("{}/{}: {}", rule.origin, rule.name, rule.licence))
            .collect();
        if !refused.is_empty() {
            return Err(format!(
                "licences not allowed in pack {pack}:\n{}",
                refused.join("\n")
            ));
        }
        let mut by_licence = std::collections::BTreeMap::<&str, usize>::new();
        for rule in &report.kept {
            *by_licence.entry(rule.licence.as_str()).or_default() += 1;
        }
        let pack_path = out.join(format!("{pack}.pack"));
        fs::write(&pack_path, &bytes)
            .map_err(|error| format!("{}: {error}", pack_path.display()))?;
        let report_path = out.join(format!("{pack}.licences.json"));
        let report_text = serde_json::to_string_pretty(&json!({
            "pack": pack,
            "version": version,
            "kept": report.kept.len(),
            "excluded": report.excluded.len(),
            "byLicence": by_licence,
            "rules": report.kept,
            "left": report.excluded,
        }))
        .map_err(|error| error.to_string())?;
        fs::write(&report_path, report_text)
            .map_err(|error| format!("{}: {error}", report_path.display()))?;
        summary.push(format!(
            "{pack}: {} rules kept, {} left out, {by_licence:?}, {} bytes",
            report.kept.len(),
            report.excluded.len(),
            bytes.len()
        ));
    }
    Ok(summary)
}

/// Scans `folder` read-only with a pack signed by the development key and
/// counts the files each rule matches. Run on folders of known-good apps,
/// every match is a false alert. Nothing is written or moved.
pub fn measure(pack: &Path, folder: &Path) -> Result<Vec<String>, String> {
    let bytes = fs::read(pack).map_err(|error| format!("{}: {error}", pack.display()))?;
    let public = security::public_key(&DEVELOPMENT_SECRET);
    let (manifest, engine) = security::open_pack(&bytes, &public, None)?;
    let mut files = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    let started = std::time::Instant::now();
    let results = security::scan_files(
        &engine,
        &files,
        security::ScanLimits::default(),
        &std::sync::atomic::AtomicBool::new(false),
    );
    let mut by_rule = std::collections::BTreeMap::<String, Vec<String>>::new();
    let mut not_scanned = 0usize;
    for (path, verdict) in &results {
        match verdict {
            security::Verdict::Detected(found) => {
                for detection in found {
                    by_rule
                        .entry(format!("{}/{}", detection.namespace, detection.rule))
                        .or_default()
                        .push(path.display().to_string());
                }
            }
            security::Verdict::NotScanned(_) => not_scanned += 1,
            security::Verdict::NoMatch => {}
        }
    }
    let flagged = results
        .iter()
        .filter(|(_, verdict)| matches!(verdict, security::Verdict::Detected(_)))
        .count();
    let mut lines = vec![format!(
        "{} rules, {} files scanned in {:.0} s, {flagged} files flagged, {not_scanned} not scanned, {} rules matched",
        manifest.rules.len(),
        results.len(),
        started.elapsed().as_secs_f64(),
        by_rule.len()
    )];
    for (rule, paths) in by_rule {
        lines.push(format!("{} {rule} (e.g. {})", paths.len(), paths[0]));
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_product_checks_packs_against_the_development_key_until_release() {
        assert_eq!(
            security::PACK_PUBLIC_KEY,
            security::public_key(&DEVELOPMENT_SECRET)
        );
    }
}
