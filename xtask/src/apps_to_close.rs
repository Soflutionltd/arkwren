//! The programs that must be closed before an app rule runs.
//!
//! Kudu's rules do not name them, so they live in `xtask/apps-to-close.json`,
//! one entry per app, with the sources that show each name. `apply` writes
//! them into the rule files (`import-kudu` calls it after an import), and
//! `check` fails when a rule file and that list disagree.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use serde::Deserialize;
use serde_json::Value;

const FILE: &str = "xtask/apps-to-close.json";
const PLATFORMS: [&str; 3] = ["darwin", "linux", "win32"];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppsFile {
    apps: Vec<AppEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AppEntry {
    app: String,
    /// Process or executable names, by platform.
    processes: BTreeMap<String, Vec<String>>,
    /// Where each platform's names come from, by platform.
    sources: BTreeMap<String, Vec<String>>,
    rules: Vec<String>,
}

/// The names each listed rule must carry, by rule id.
fn expected(root: &Path) -> Result<BTreeMap<String, Vec<String>>, String> {
    let path = root.join(FILE);
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let file: AppsFile = serde_json::from_str(&text)
        .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
    let mut by_rule = BTreeMap::new();
    let mut apps = BTreeSet::new();
    for entry in &file.apps {
        if entry.app.trim().is_empty() || !apps.insert(entry.app.clone()) {
            return Err(format!(
                "{FILE}: app name empty or repeated: {:?}",
                entry.app
            ));
        }
        for (platform, names) in &entry.processes {
            if !PLATFORMS.contains(&platform.as_str()) {
                return Err(format!("{}: unknown platform {platform}", entry.app));
            }
            if names.is_empty()
                || names
                    .iter()
                    .any(|name| name.trim() != name || name.is_empty())
            {
                return Err(format!(
                    "{} on {platform}: a name is empty or padded",
                    entry.app
                ));
            }
            if platform == "win32"
                && names
                    .iter()
                    .any(|name| !name.to_lowercase().ends_with(".exe"))
            {
                return Err(format!("{} on win32: names end with .exe", entry.app));
            }
            let sourced = entry.sources.get(platform).is_some_and(|sources| {
                !sources.is_empty() && sources.iter().all(|source| source.starts_with("https://"))
            });
            if !sourced {
                return Err(format!("{} on {platform}: no https source", entry.app));
            }
        }
        for id in &entry.rules {
            let platform = id.split('.').next().unwrap_or_default();
            let Some(names) = entry.processes.get(platform) else {
                return Err(format!(
                    "{}: rule {id} has no names for {platform}",
                    entry.app
                ));
            };
            if by_rule.insert(id.clone(), names.clone()).is_some() {
                return Err(format!("{FILE}: rule {id} is listed twice"));
            }
        }
    }
    Ok(by_rule)
}

/// Write the names into the rule files. A rule that is not listed loses
/// any names it had.
pub fn apply(root: &Path, rules_directory: &Path) -> Result<usize, String> {
    let expected = expected(root)?;
    let mut changed = 0;
    for platform in PLATFORMS {
        let directory = rules_directory.join(platform);
        let entries = fs::read_dir(&directory)
            .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
        for entry in entries {
            let path = entry
                .map_err(|error| format!("cannot list {}: {error}", directory.display()))?
                .path();
            if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
                continue;
            }
            let text = fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            let mut rule: Value = serde_json::from_str(&text)
                .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
            let Some(object) = rule.as_object_mut() else {
                return Err(format!("{} is not an object", path.display()));
            };
            let id = object
                .get("id")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("{} has no id", path.display()))?
                .to_string();
            let before = object.get("requiresClosed").cloned();
            match expected.get(&id) {
                Some(names) => {
                    object.insert("requiresClosed".to_string(), Value::from(names.clone()));
                }
                None => {
                    object.remove("requiresClosed");
                }
            }
            if object.get("requiresClosed").cloned() != before {
                let text =
                    serde_json::to_string_pretty(&rule).map_err(|error| error.to_string())?;
                fs::write(&path, format!("{text}\n"))
                    .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
                changed += 1;
            }
        }
    }
    Ok(changed)
}

/// Every listed rule exists, is an app rule, and carries exactly the listed
/// names; no other rule carries names.
pub fn check(root: &Path, rules: &[base::Rule]) -> Result<(), String> {
    let expected = expected(root)?;
    let mut errors = Vec::new();
    for id in expected.keys() {
        match rules.iter().find(|rule| rule.id == *id) {
            None => errors.push(format!("{FILE}: no rule {id}")),
            Some(rule)
                if !matches!(
                    rule.category.as_str(),
                    "app" | "browser" | "gaming" | "steam"
                ) =>
            {
                errors.push(format!("{FILE}: {id} is not an app rule"));
            }
            Some(_) => {}
        }
    }
    for rule in rules {
        let wanted = expected.get(&rule.id).cloned().unwrap_or_default();
        if rule.requires_closed != wanted {
            errors.push(format!(
                "{}: requiresClosed differs from {FILE}; run cargo xtask apply-apps-to-close",
                rule.id
            ));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn root_with(text: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TICK: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "arkwren-apps-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("xtask")).expect("dir");
        fs::write(root.join(FILE), text).expect("write");
        root
    }

    fn entry(processes: &str, sources: &str, rules: &str) -> String {
        format!(
            r#"{{"apps":[{{"app":"Example","processes":{processes},"sources":{sources},"rules":{rules}}}]}}"#
        )
    }

    #[test]
    fn names_are_given_by_rule() {
        let root = root_with(&entry(
            r#"{"win32":["example.exe"],"darwin":["Example"]}"#,
            r#"{"win32":["https://a"],"darwin":["https://b"]}"#,
            r#"["win32.app.example","darwin.app.example"]"#,
        ));
        let names = expected(&root).expect("valid");
        assert_eq!(names["win32.app.example"], vec!["example.exe".to_string()]);
        assert_eq!(names["darwin.app.example"], vec!["Example".to_string()]);
        fs::remove_dir_all(root).expect("cleanup");
    }

    #[test]
    fn bad_lists_are_refused() {
        let cases = [
            entry(
                r#"{"win32":["example"]}"#,
                r#"{"win32":["https://a"]}"#,
                r#"["win32.app.example"]"#,
            ),
            entry(
                r#"{"linux":["example"]}"#,
                r#"{}"#,
                r#"["linux.app.example"]"#,
            ),
            entry(
                r#"{"linux":["example"]}"#,
                r#"{"linux":["http://a"]}"#,
                r#"["linux.app.example"]"#,
            ),
            entry(
                r#"{"linux":["example"]}"#,
                r#"{"linux":["https://a"]}"#,
                r#"["darwin.app.example"]"#,
            ),
            entry(
                r#"{"linux":["example"]}"#,
                r#"{"linux":["https://a"]}"#,
                r#"["linux.app.example","linux.app.example"]"#,
            ),
            entry(
                r#"{"linux":[" example"]}"#,
                r#"{"linux":["https://a"]}"#,
                r#"["linux.app.example"]"#,
            ),
        ];
        for case in cases {
            let root = root_with(&case);
            assert!(expected(&root).is_err(), "{case}");
            fs::remove_dir_all(root).expect("cleanup");
        }
    }
}
