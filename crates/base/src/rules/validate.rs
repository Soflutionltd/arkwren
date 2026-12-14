use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::Path;

use crate::rules::model::{Action, Match, Rule};
use crate::safety::rule_root_template;

#[derive(Debug)]
pub struct RuleFailure {
    pub id: String,
    pub detail: String,
}

pub fn load_rules(directory: &Path) -> Result<Vec<Rule>, String> {
    let mut rules = Vec::new();
    let mut files = Vec::new();
    collect_json(directory, &mut files)?;
    for path in files {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let rule: Rule = serde_json::from_str(&text)
            .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
        rules.push(rule);
    }
    rules.sort_by(|left, right| left.id.cmp(&right.id));
    Ok(rules)
}

pub fn validate_rules(rules: &[Rule]) -> Result<(), Vec<RuleFailure>> {
    let mut failures = Vec::new();
    let mut seen = BTreeSet::new();
    for rule in rules {
        if !seen.insert(rule.id.clone()) {
            failures.push(failure(rule, "duplicate id"));
        }
        validate_one(rule, &mut failures);
    }
    reject_overlaps(rules, &mut failures);
    if failures.is_empty() {
        Ok(())
    } else {
        Err(failures)
    }
}

fn validate_one(rule: &Rule, failures: &mut Vec<RuleFailure>) {
    if rule.schema_version != 1 {
        failures.push(failure(rule, "schemaVersion must be 1"));
    }
    if !valid_id(&rule.id) {
        failures.push(failure(rule, "id has an unexpected character"));
    }
    if !matches!(rule.platform.as_str(), "darwin" | "linux" | "win32") {
        failures.push(failure(rule, "unknown platform"));
    }
    if !matches!(
        rule.risk.as_str(),
        "regenerable" | "recoverable" | "userData"
    ) {
        failures.push(failure(rule, "unknown risk"));
    }
    if !matches!(
        rule.evidence.status.as_str(),
        "candidate" | "verified" | "deprecated"
    ) {
        failures.push(failure(rule, "unknown evidence status"));
    }
    if rule.preselected {
        if rule.risk != "regenerable" || rule.evidence.status != "verified" {
            failures.push(failure(
                rule,
                "only a verified regenerable rule may be preselected",
            ));
        }
        if rule.evidence.references.is_empty() {
            failures.push(failure(
                rule,
                "a verified rule needs a reference that was read",
            ));
        }
    }
    if rule.evidence.status == "candidate" && !rule.evidence.references.is_empty() {
        failures.push(failure(
            rule,
            "a candidate rule must not carry an invented reference",
        ));
    }
    if rule.evidence.status == "verified"
        && crate::rules::needs_closed_apps(&rule.category)
        && !matches!(rule.action, Action::Hold | Action::Native { .. })
        && rule.requires_closed.is_empty()
    {
        failures.push(failure(
            rule,
            "a verified app, browser, gaming or steam rule must name the apps to close",
        ));
    }
    if rule.evidence.rationale.trim().is_empty() {
        failures.push(failure(rule, "rationale is empty"));
    }
    if matches!(rule.action, Action::Native { .. }) && (rule.preselected || rule.restorable) {
        failures.push(failure(
            rule,
            "a native tool is not preselected and not restorable",
        ));
    }
    if matches!(rule.action, Action::Hold) && rule.preselected {
        failures.push(failure(rule, "a held rule is not preselected"));
    }
    if rule.roots.is_empty() && !matches!(rule.action, Action::Hold | Action::Native { .. }) {
        failures.push(failure(rule, "a deletion rule needs a root"));
    }
    for root in &rule.roots {
        if let Err(error) = rule_root_template(root) {
            failures.push(failure(rule, &format!("root {root}: {error}")));
        }
    }
    if let Err(detail) = match_is_usable(&rule.match_kind) {
        failures.push(failure(rule, detail));
    }
}

fn match_is_usable(kind: &Match) -> Result<(), &'static str> {
    let min_age = match kind {
        Match::Children { min_age_days }
        | Match::ChildSubdir { min_age_days, .. }
        | Match::NamedChildren { min_age_days, .. }
        | Match::Files { min_age_days, .. }
        | Match::Recursive { min_age_days, .. }
        | Match::Redist { min_age_days, .. } => Some(*min_age_days),
        Match::Hold => None,
    };
    if min_age == Some(0) {
        return Err("minAgeDays must be at least 1");
    }
    match kind {
        Match::ChildSubdir { path, .. } => {
            if path.is_empty() || path.iter().any(|part| !plain_name(part)) {
                return Err("childSubdir path is empty or unsafe");
            }
        }
        Match::NamedChildren { names, .. } => {
            if names.is_empty() || names.iter().any(|name| !relative_name(name)) {
                return Err("match names are empty or unsafe");
            }
        }
        Match::Files {
            names,
            child_dir_suffix,
            skip_if_child_exists,
            ..
        } => {
            if names.is_empty() || names.iter().any(|name| !relative_name(name)) {
                return Err("match names are empty or unsafe");
            }
            if child_dir_suffix
                .as_ref()
                .is_some_and(|suffix| !plain_name(suffix))
            {
                return Err("file suffix is unsafe");
            }
            if skip_if_child_exists.iter().any(|name| !plain_name(name)) {
                return Err("skip names are unsafe");
            }
        }
        Match::Redist { names, .. } => {
            if names.is_empty()
                || names
                    .iter()
                    .any(|name| !plain_name(name) || name.eq_ignore_ascii_case("Mono"))
            {
                return Err("redist names are empty, unsafe, or Mono");
            }
        }
        Match::Recursive {
            anchor,
            targets,
            excluded_ancestors,
            max_depth,
            ..
        } => {
            if !plain_name(anchor) || targets.is_empty() || *max_depth == 0 || *max_depth > 32 {
                return Err("recursive match is unsafe");
            }
            if targets
                .iter()
                .any(|name| !plain_name(name) || name.eq_ignore_ascii_case("Mono"))
                || excluded_ancestors.iter().any(|name| !plain_name(name))
            {
                return Err("recursive names are unsafe");
            }
        }
        Match::Children { .. } | Match::Hold => {}
    }
    Ok(())
}

fn relative_name(name: &str) -> bool {
    !name.is_empty() && name.split('/').all(plain_name)
}

fn plain_name(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('\\')
        && !name.contains(':')
        && !name.contains('\0')
        && !name.chars().any(|character| character.is_control())
}

fn reject_overlaps(rules: &[Rule], failures: &mut Vec<RuleFailure>) {
    let mut by_root: BTreeMap<(String, String), String> = BTreeMap::new();
    for rule in rules {
        if matches!(rule.action, Action::Hold) {
            continue;
        }
        for root in &rule.roots {
            let key = (rule.platform.clone(), root.clone());
            if let Some(previous) = by_root.get(&key) {
                failures.push(RuleFailure {
                    id: rule.id.clone(),
                    detail: format!("root {root} is already used by {previous}"),
                });
            } else {
                by_root.insert(key, rule.id.clone());
            }
        }
    }
}

fn valid_id(id: &str) -> bool {
    let mut chars = id.chars();
    match chars.next() {
        Some(first) if first.is_ascii_lowercase() || first.is_ascii_digit() => {}
        _ => return false,
    }
    chars.all(|character| {
        character.is_ascii_lowercase()
            || character.is_ascii_digit()
            || character == '.'
            || character == '-'
    })
}

fn failure(rule: &Rule, detail: &str) -> RuleFailure {
    RuleFailure {
        id: rule.id.clone(),
        detail: detail.to_string(),
    }
}

fn collect_json(directory: &Path, files: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    if !directory.exists() {
        return Ok(());
    }
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
    for entry in entries {
        let entry = entry
            .map_err(|error| format!("cannot read an entry of {}: {error}", directory.display()))?;
        let path = entry.path();
        if path.is_dir() {
            collect_json(&path, files)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) == Some("json")
            && path.file_name().and_then(|name| name.to_str()) != Some("import-report.json")
            && !path
                .components()
                .any(|component| component.as_os_str() == "schema")
        {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rules::model::{Action, Evidence, Match, Rule};

    fn sample(id: &str, root: &str) -> Rule {
        Rule {
            schema: None,
            schema_version: 1,
            id: id.to_string(),
            revision: 1,
            platform: "linux".to_string(),
            category: "app".to_string(),
            risk: "regenerable".to_string(),
            preselected: false,
            restorable: true,
            roots: vec![root.to_string()],
            match_kind: Match::Children { min_age_days: 7 },
            action: Action::Trash,
            evidence: Evidence {
                status: "candidate".to_string(),
                rationale: "Imported and not verified.".to_string(),
                references: Vec::new(),
            },
            origin: "kudu".to_string(),
            origin_commit: None,
            requires_closed: Vec::new(),
        }
    }

    #[test]
    fn identical_roots_are_rejected() {
        let rules = vec![
            sample("linux.app.one", "${XDG_CACHE_HOME}/one"),
            sample("linux.app.two", "${XDG_CACHE_HOME}/one"),
        ];
        let error = validate_rules(&rules).expect_err("overlap");
        assert!(
            error
                .iter()
                .any(|failure| failure.detail.contains("already used"))
        );
    }

    #[test]
    fn a_verified_app_rule_names_the_apps_to_close() {
        let mut rule = sample("linux.app.one", "${XDG_CACHE_HOME}/one");
        rule.evidence.status = "verified".to_string();
        rule.evidence.references = vec!["https://example.org/doc".to_string()];
        let error = validate_rules(std::slice::from_ref(&rule)).expect_err("no app");
        assert!(
            error
                .iter()
                .any(|failure| failure.detail.contains("apps to close"))
        );
        rule.requires_closed = vec!["One".to_string()];
        assert!(validate_rules(&[rule]).is_ok());
    }

    #[test]
    fn games_and_steam_name_the_apps_to_close_but_gpu_caches_do_not() {
        for (category, needs_apps) in [("gaming", true), ("steam", true), ("gpu", false)] {
            let mut rule = sample(&format!("linux.{category}.one"), "${XDG_CACHE_HOME}/one");
            rule.category = category.to_string();
            rule.evidence.status = "verified".to_string();
            rule.evidence.references = vec!["https://example.org/doc".to_string()];
            let refused = validate_rules(std::slice::from_ref(&rule)).is_err_and(|error| {
                error
                    .iter()
                    .any(|failure| failure.detail.contains("apps to close"))
            });
            assert_eq!(refused, needs_apps, "{category}");
        }
    }

    #[test]
    fn a_candidate_rule_cannot_be_preselected() {
        let mut rule = sample("linux.app.one", "${XDG_CACHE_HOME}/one");
        rule.preselected = true;
        let error = validate_rules(&[rule]).expect_err("candidate");
        assert!(
            error
                .iter()
                .any(|failure| failure.detail.contains("preselected"))
        );
    }

    #[test]
    fn nested_roots_are_not_the_same_overlap() {
        let rules = vec![
            sample("linux.app.parent", "${XDG_CACHE_HOME}/app"),
            sample("linux.app.child", "${XDG_CACHE_HOME}/app/cache"),
        ];
        assert!(validate_rules(&rules).is_ok());
    }
}
