use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use base::{
    Action, EnvMap, Evidence, Match as RuleMatch, OsKind, Rule, expand_scope, rule_root_template,
    user_environment,
};
use serde_json::{Map, Value, json};

const COMMIT: &str = "4fb0dbdc51f65362b966d327c781dd2a874e0f00";

pub fn import(source: &Path, destination: &Path) -> Result<(), String> {
    if destination.exists() {
        return Err(format!("{} already exists", destination.display()));
    }
    let mut rules = Vec::new();
    let mut skipped = Vec::new();
    let mut names = BTreeMap::new();
    for platform in ["darwin", "linux", "win32"] {
        let dir = source.join("rules").join(platform);
        convert_apps(
            &dir.join("apps.json"),
            platform,
            "app",
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        convert_apps(
            &dir.join("gaming.json"),
            platform,
            "gaming",
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        convert_apps(
            &dir.join("gpu-cache.json"),
            platform,
            "gpu",
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        convert_system(
            &dir.join("system.json"),
            platform,
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        convert_browsers(
            &dir.join("browsers.json"),
            platform,
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        convert_databases(
            &dir.join("databases.json"),
            platform,
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        convert_steam(
            &dir.join("steam.json"),
            platform,
            &mut rules,
            &mut skipped,
            &mut names,
        )?;
        if dir.join("misc.json").exists() {
            skipped.push(skip(
                platform,
                "trash path and event-log names are not deletion rules",
            ));
        }
    }
    rules.sort_by(|left, right| left.id.cmp(&right.id));
    dedupe_roots(&mut rules, &mut skipped);
    for rule in &rules {
        write_json(
            &destination
                .join(&rule.platform)
                .join(format!("{}.json", rule.id)),
            rule,
        )?;
    }
    write_json(
        &destination.join("import-report.json"),
        &json!({ "commit": COMMIT, "kept": rules.len(), "skipped": skipped }),
    )?;
    let locales = destination
        .parent()
        .ok_or_else(|| "rules directory has no parent".to_string())?;
    write_locales(locales, &rules, &names)?;
    println!("imported {} rules, skipped {}", rules.len(), skipped.len());
    Ok(())
}

fn convert_apps(
    path: &Path,
    platform: &str,
    category: &str,
    rules: &mut Vec<Rule>,
    skipped: &mut Vec<Value>,
    names: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let Some(value) = read_optional(path)? else {
        return Ok(());
    };
    for app in array(value.get("apps")) {
        let id = app.get("id").and_then(Value::as_str).unwrap_or("unknown");
        let rule_id = format!("{platform}.{category}.{id}");
        remember(names, &rule_id, &text(app, "name"));
        if let Some(tool) = app.get("cleanupAction").and_then(Value::as_str) {
            rules.push(native_rule(
                rule_id,
                platform,
                category,
                tool,
                text(app, "description"),
            ));
            continue;
        }
        let (roots, root_skips) = keep_roots(&rule_id, platform, &strings(app.get("paths")));
        skipped.extend(root_skips);
        if roots.is_empty() {
            skipped.push(skip(&rule_id, "no usable root"));
            continue;
        }
        let min_age = age(app.get("minAgeDays"));
        let match_kind = if let Some(subdir) = app.get("childSubdir").and_then(Value::as_str) {
            RuleMatch::ChildSubdir {
                path: split_relative(subdir),
                min_age_days: min_age,
            }
        } else if let Some(recursive) = app.get("recursiveMatch") {
            match recursive_match(recursive, min_age) {
                Ok(kind) => kind,
                Err(detail) => {
                    skipped.push(skip(&rule_id, detail));
                    continue;
                }
            }
        } else if let Some(files) = app.get("fileMatch") {
            RuleMatch::Files {
                names: strings(files.get("names")),
                child_dir_suffix: files
                    .get("childDirSuffix")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                skip_if_child_exists: strings(files.get("skipIfChildExists")),
                min_age_days: age(files.get("minAgeDays")).max(min_age),
            }
        } else {
            RuleMatch::Children {
                min_age_days: min_age,
            }
        };
        rules.push(trash_rule(
            rule_id,
            platform,
            category,
            roots,
            match_kind,
            text(app, "description"),
        ));
    }
    Ok(())
}

fn convert_system(
    path: &Path,
    platform: &str,
    rules: &mut Vec<Rule>,
    skipped: &mut Vec<Value>,
    labels: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let Some(value) = read_optional(path)? else {
        return Ok(());
    };
    for (index, target) in array(value.get("cleanTargets")).into_iter().enumerate() {
        let rule_id = format!("{platform}.system.{index}");
        if target.get("needsAdmin").and_then(Value::as_bool) == Some(true) {
            skipped.push(skip(&rule_id, "needs admin rights"));
            continue;
        }
        remember(labels, &rule_id, &text(target, "subcategory"));
        if let Some(tool) = target.get("cleanupAction").and_then(Value::as_str) {
            rules.push(native_rule(
                rule_id,
                platform,
                "system",
                tool,
                text(target, "description"),
            ));
            continue;
        }
        let raw = target.get("path").and_then(Value::as_str).unwrap_or("");
        let (roots, root_skips) = keep_roots(&rule_id, platform, &[raw.to_string()]);
        skipped.extend(root_skips);
        if roots.is_empty() {
            skipped.push(skip(&rule_id, "no usable root"));
            continue;
        }
        // Each child of a `childSubdir` root is one application (a sandbox
        // container, a Snap or a Flatpak), which may run while it is cleaned.
        let (match_kind, category) =
            if let Some(subdir) = target.get("childSubdir").and_then(Value::as_str) {
                let kind = RuleMatch::ChildSubdir {
                    path: split_relative(subdir),
                    min_age_days: 1,
                };
                (kind, "app")
            } else if roots
                .iter()
                .any(|root| APP_OWNED_ROOTS.contains(&root.as_str()))
            {
                (RuleMatch::Children { min_age_days: 1 }, "app")
            } else {
                (RuleMatch::Children { min_age_days: 1 }, "system")
            };
        rules.push(trash_rule(
            rule_id,
            platform,
            category,
            roots,
            match_kind,
            text(target, "description"),
        ));
    }
    Ok(())
}

/// System targets that belong to running applications: the saved windows of
/// every app, and Xcode's build, simulator and package caches. They wait for
/// the apps to close like any app rule.
const APP_OWNED_ROOTS: &[&str] = &[
    "${LIBRARY}/Saved Application State",
    "${LIBRARY}/Developer/Xcode/DerivedData",
    "${LIBRARY}/Developer/CoreSimulator/Caches",
    "${CACHES}/com.apple.dt.Xcode",
    "${CACHES}/com.apple.DeveloperTools",
    "${CACHES}/org.swift.swiftpm",
];

fn convert_browsers(
    path: &Path,
    platform: &str,
    rules: &mut Vec<Rule>,
    skipped: &mut Vec<Value>,
    labels: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let Some(value) = read_optional(path)? else {
        return Ok(());
    };
    let names = cache_names(value.get("chromiumCacheDirs"));
    for browser in array(value.get("chromium")) {
        push_browser(platform, browser, &names, rules, skipped, labels);
    }
    if let Some(firefox) = value.get("firefox").filter(|item| !item.is_null()) {
        push_browser(platform, firefox, &[], rules, skipped, labels);
    }
    for browser in array(value.get("firefoxForks")) {
        push_browser(platform, browser, &[], rules, skipped, labels);
    }
    if let Some(cache) = value.pointer("/safari/cache").and_then(Value::as_str) {
        let rule_id = format!("{platform}.browser.safari");
        remember(labels, &rule_id, "Safari");
        let (roots, root_skips) = keep_roots(&rule_id, platform, &[cache.to_string()]);
        skipped.extend(root_skips);
        if !roots.is_empty() {
            rules.push(trash_rule(
                rule_id,
                platform,
                "browser",
                roots,
                RuleMatch::Children { min_age_days: 1 },
                "Safari cache".to_string(),
            ));
        }
    }
    Ok(())
}

fn convert_databases(
    path: &Path,
    platform: &str,
    rules: &mut Vec<Rule>,
    skipped: &mut Vec<Value>,
    labels: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let Some(value) = read_optional(path)? else {
        return Ok(());
    };
    for target in array(value.get("targets")) {
        let label = target
            .get("label")
            .and_then(Value::as_str)
            .unwrap_or("database");
        let rule_id = format!("{platform}.database.{}", slug(label));
        remember(labels, &rule_id, label);
        let root = target.get("basePath").and_then(Value::as_str).unwrap_or("");
        let (roots, root_skips) = keep_roots(&rule_id, platform, &[root.to_string()]);
        skipped.extend(root_skips);
        if roots.is_empty() {
            skipped.push(skip(&rule_id, "no usable root"));
            continue;
        }
        rules.push(Rule {
            schema: Some("../schema/rule.schema.json".to_string()),
            schema_version: 1,
            id: rule_id,
            revision: 1,
            platform: platform.to_string(),
            category: "database".to_string(),
            risk: "userData".to_string(),
            preselected: false,
            restorable: true,
            roots,
            match_kind: RuleMatch::Hold,
            action: Action::Hold,
            evidence: evidence(&text(target, "description")),
            origin: "kudu".to_string(),
            origin_commit: Some(COMMIT.to_string()),
            requires_closed: Vec::new(),
        });
    }
    Ok(())
}

fn convert_steam(
    path: &Path,
    platform: &str,
    rules: &mut Vec<Rule>,
    skipped: &mut Vec<Value>,
    labels: &mut BTreeMap<String, String>,
) -> Result<(), String> {
    let Some(value) = read_optional(path)? else {
        return Ok(());
    };
    let rule_id = format!("{platform}.steam.redist");
    remember(labels, &rule_id, "Steam redistributables");
    let (roots, root_skips) = keep_roots(&rule_id, platform, &strings(value.get("libraries")));
    skipped.extend(root_skips);
    let patterns = strings(value.get("redistPatterns"));
    if patterns
        .iter()
        .any(|name| name.eq_ignore_ascii_case("Mono"))
    {
        skipped.push(skip(&rule_id, "Mono pattern dropped"));
    }
    let names: Vec<String> = patterns
        .into_iter()
        .filter(|name| !name.eq_ignore_ascii_case("Mono") && !name.ends_with("_Data"))
        .collect();
    if roots.is_empty() || names.is_empty() {
        skipped.push(skip(&rule_id, "no usable library or pattern"));
        return Ok(());
    }
    rules.push(trash_rule(
        rule_id,
        platform,
        "steam",
        roots,
        RuleMatch::Redist {
            names,
            min_age_days: 1,
        },
        "Steam redistributables. Mono and Unity engine folders are not included.".to_string(),
    ));
    Ok(())
}

fn push_browser(
    platform: &str,
    browser: &Value,
    names: &[String],
    rules: &mut Vec<Rule>,
    skipped: &mut Vec<Value>,
    labels: &mut BTreeMap<String, String>,
) {
    let raw_key = browser
        .get("key")
        .and_then(Value::as_str)
        .unwrap_or("firefox");
    let mut key = slug(raw_key);
    if key.is_empty() {
        key = "browser".to_string();
    }
    let rule_id = format!("{platform}.browser.{key}");
    remember(labels, &rule_id, raw_key);
    let Some(cache) = browser.get("cache").and_then(Value::as_str) else {
        skipped.push(skip(&rule_id, "no cache root"));
        return;
    };
    let (roots, root_skips) = keep_roots(&rule_id, platform, &[cache.to_string()]);
    skipped.extend(root_skips);
    if roots.is_empty() {
        return;
    }
    let match_kind = if names.is_empty() {
        RuleMatch::Children { min_age_days: 1 }
    } else {
        RuleMatch::NamedChildren {
            names: names.to_vec(),
            min_age_days: 1,
        }
    };
    rules.push(trash_rule(
        rule_id,
        platform,
        "browser",
        roots,
        match_kind,
        format!("{key} cache"),
    ));
}

fn keep_roots(id: &str, platform: &str, roots: &[String]) -> (Vec<String>, Vec<Value>) {
    let os = os_of(platform);
    let env = sample_env(os);
    let mut kept = Vec::new();
    let mut skipped = Vec::new();
    for root in roots {
        if root.starts_with('/') || looks_like_drive(root) {
            skipped.push(skip(id, &format!("absolute path not imported: {root}")));
            continue;
        }
        if root.contains("SYSTEMDRIVE") {
            skipped.push(skip(id, "SYSTEMDRIVE is not a controlled variable"));
            continue;
        }
        if let Some(reason) = not_a_cache(root) {
            skipped.push(skip(id, &format!("{root}: {reason}")));
            continue;
        }
        if let Err(error) = rule_root_template(root) {
            skipped.push(skip(id, &format!("{root}: {error}")));
            continue;
        }
        if let Err(error) = expand_scope(root, &env, os) {
            skipped.push(skip(id, &format!("{root}: {error}")));
            continue;
        }
        kept.push(root.clone());
    }
    (kept, skipped)
}

/// Roots that Kudu files as caches but that hold installed software.
fn not_a_cache(root: &str) -> Option<&'static str> {
    // Claude Code's `installed_plugins.json` gives each installed plugin an
    // `installPath` inside this folder.
    if root.ends_with("/.claude/plugins/cache") {
        return Some("holds the installed Claude Code plugins, not a cache");
    }
    None
}

fn dedupe_roots(rules: &mut Vec<Rule>, skipped: &mut Vec<Value>) {
    let mut seen = std::collections::BTreeSet::new();
    rules.retain(|rule| {
        if matches!(rule.action, Action::Hold) {
            return true;
        }
        let clash = rule
            .roots
            .iter()
            .any(|root| seen.contains(&(rule.platform.clone(), root.clone())));
        if clash {
            skipped.push(skip(&rule.id, "root already claimed by an earlier rule"));
            return false;
        }
        for root in &rule.roots {
            seen.insert((rule.platform.clone(), root.clone()));
        }
        true
    });
}

fn cache_names(value: Option<&Value>) -> Vec<String> {
    let mut names = Vec::new();
    for key in ["profile", "shared"] {
        for entry in array(value.and_then(|item| item.get(key))) {
            if let Some(dir) = entry.get("dir").and_then(Value::as_str) {
                names.push(dir.to_string());
            }
        }
    }
    names
}

fn trash_rule(
    id: String,
    platform: &str,
    category: &str,
    roots: Vec<String>,
    match_kind: RuleMatch,
    rationale: String,
) -> Rule {
    Rule {
        schema: Some("../schema/rule.schema.json".to_string()),
        schema_version: 1,
        id,
        revision: 1,
        platform: platform.to_string(),
        category: category.to_string(),
        risk: "regenerable".to_string(),
        preselected: false,
        restorable: true,
        roots,
        match_kind,
        action: Action::Trash,
        evidence: evidence(&rationale),
        origin: "kudu".to_string(),
        origin_commit: Some(COMMIT.to_string()),
        requires_closed: Vec::new(),
    }
}

fn native_rule(id: String, platform: &str, category: &str, tool: &str, rationale: String) -> Rule {
    Rule {
        schema: Some("../schema/rule.schema.json".to_string()),
        schema_version: 1,
        id,
        revision: 1,
        platform: platform.to_string(),
        category: category.to_string(),
        risk: "recoverable".to_string(),
        preselected: false,
        restorable: false,
        roots: Vec::new(),
        match_kind: RuleMatch::Hold,
        action: Action::Native {
            tool: tool.to_string(),
        },
        evidence: evidence(&rationale),
        origin: "kudu".to_string(),
        origin_commit: Some(COMMIT.to_string()),
        requires_closed: Vec::new(),
    }
}

fn evidence(rationale: &str) -> Evidence {
    let rationale = if rationale.trim().is_empty() {
        "Imported from Kudu and not verified.".to_string()
    } else {
        format!("Imported from Kudu and not verified. {rationale}")
    };
    Evidence {
        status: "candidate".to_string(),
        rationale,
        references: Vec::new(),
    }
}

fn recursive_match(value: &Value, min_age: u32) -> Result<RuleMatch, &'static str> {
    let targets = strings(value.get("targets"));
    if targets.iter().any(|name| name.eq_ignore_ascii_case("Mono")) {
        return Err("recursive Mono target dropped");
    }
    Ok(RuleMatch::Recursive {
        anchor: value
            .get("anchor")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        targets,
        excluded_ancestors: strings(value.get("excludedAncestors")),
        max_depth: value.get("maxDepth").and_then(Value::as_u64).unwrap_or(8) as u32,
        min_age_days: min_age,
    })
}

fn split_relative(value: &str) -> Vec<String> {
    value
        .split(['/', '\\'])
        .filter(|part| !part.is_empty())
        .map(str::to_string)
        .collect()
}

fn age(value: Option<&Value>) -> u32 {
    value
        .and_then(Value::as_u64)
        .map(|age| age as u32)
        .unwrap_or(1)
        .max(1)
}

fn strings(value: Option<&Value>) -> Vec<String> {
    array(value)
        .into_iter()
        .filter_map(|item| item.as_str().map(str::to_string))
        .collect()
}

fn array(value: Option<&Value>) -> Vec<&Value> {
    value
        .and_then(Value::as_array)
        .map(|items| items.iter().collect())
        .unwrap_or_default()
}

fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn slug(value: &str) -> String {
    let mut out = String::new();
    for character in value.chars() {
        if character.is_ascii_alphanumeric() {
            out.push(character.to_ascii_lowercase());
        } else if matches!(character, ' ' | '_' | '-') && !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_matches('-').to_string()
}

fn looks_like_drive(value: &str) -> bool {
    let bytes = value.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

fn skip(id: &str, detail: &str) -> Value {
    json!({ "id": id, "detail": detail })
}

fn os_of(platform: &str) -> OsKind {
    match platform {
        "darwin" => OsKind::Macos,
        "win32" => OsKind::Windows,
        _ => OsKind::Linux,
    }
}

fn sample_env(os: OsKind) -> EnvMap {
    let mut raw = EnvMap::new();
    match os {
        OsKind::Macos => {
            raw.set("HOME", "/Users/example");
            raw.set("TMPDIR", "/private/tmp/example");
        }
        OsKind::Linux => {
            raw.set("HOME", "/home/example");
            raw.set("XDG_CACHE_HOME", "/home/example/.cache");
            raw.set("XDG_CONFIG_HOME", "/home/example/.config");
            raw.set("XDG_DATA_HOME", "/home/example/.local/share");
            raw.set("TMPDIR", "/tmp/example");
        }
        OsKind::Windows => {
            raw.set("HOME", r"C:\Users\example");
            raw.set("LOCALAPPDATA", r"C:\Users\example\AppData\Local");
            raw.set("APPDATA", r"C:\Users\example\AppData\Roaming");
            raw.set("TEMP", r"C:\Users\example\AppData\Local\Temp");
            raw.set("WINDIR", r"C:\Windows");
            raw.set("PROGRAMDATA", r"C:\ProgramData");
            raw.set("PROGRAMFILES", r"C:\Program Files");
            raw.set("PROGRAMFILES_X86", r"C:\Program Files (x86)");
        }
    }
    user_environment(os, &raw)
}

fn read_optional(path: &Path) -> Result<Option<Value>, String> {
    if !path.exists() {
        return Ok(None);
    }
    let text = fs::read_to_string(path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|error| format!("cannot parse {}: {error}", path.display()))
}

fn write_json(path: &Path, value: &impl serde::Serialize) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .map_err(|error| format!("cannot create {}: {error}", parent.display()))?;
    }
    let text = serde_json::to_string_pretty(value).map_err(|error| error.to_string())?;
    fs::write(path, format!("{text}\n"))
        .map_err(|error| format!("cannot write {}: {error}", path.display()))
}

fn remember(labels: &mut BTreeMap<String, String>, id: &str, name: &str) {
    let cleaned: String = name
        .chars()
        .filter(|character| !character.is_control())
        .collect();
    let cleaned = cleaned.trim();
    labels.insert(
        id.to_string(),
        if cleaned.is_empty() {
            id.to_string()
        } else {
            cleaned.to_string()
        },
    );
}

fn write_locales(
    root: &Path,
    rules: &[Rule],
    labels: &BTreeMap<String, String>,
) -> Result<(), String> {
    let mut english = Map::new();
    let mut french = Map::new();
    for rule in rules {
        let name = labels.get(&rule.id).unwrap_or(&rule.id);
        english.insert(rule.id.clone(), json!({ "name": name, "description": "Imported, not verified. Nothing is preselected." }));
        french.insert(rule.id.clone(), json!({ "name": name, "description": "Importée, non vérifiée. Rien n'est présélectionné." }));
    }
    write_json(&root.join("locales/en.json"), &Value::Object(english))?;
    write_json(&root.join("locales/fr.json"), &Value::Object(french))?;
    Ok(())
}
