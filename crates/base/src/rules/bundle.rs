include!(concat!(env!("OUT_DIR"), "/bundled_rules.rs"));

use crate::rules::model::Rule;
use crate::rules::validate::validate_rules;

/// Rules compiled into the binary. An invalid rule fails `cargo test` and
/// `cargo build -p xtask`, which the CI runs on every change.
pub fn bundled_rules() -> Result<Vec<Rule>, String> {
    if RULE_FILES.is_empty() {
        return Err("no bundled rules".to_string());
    }
    let mut rules = Vec::with_capacity(RULE_FILES.len());
    for text in RULE_FILES {
        let rule: Rule =
            serde_json::from_str(text).map_err(|error| format!("bundled rule: {error}"))?;
        rules.push(rule);
    }
    rules.sort_by(|left, right| left.id.cmp(&right.id));
    validate_rules(&rules).map_err(|failures| {
        failures
            .into_iter()
            .map(|failure| format!("{}: {}", failure.id, failure.detail))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    Ok(rules)
}

#[cfg(test)]
mod tests {
    use super::bundled_rules;

    #[test]
    fn bundled_rules_are_candidates_and_not_preselected() {
        let rules = bundled_rules().expect("bundled rules");
        assert!(rules.len() >= 400, "imported set shrank: {}", rules.len());
        for rule in &rules {
            assert!(!rule.preselected, "{}", rule.id);
            assert_eq!(rule.evidence.status, "candidate");
            assert!(rule.evidence.references.is_empty(), "{}", rule.id);
            assert_eq!(rule.origin, "kudu");
        }
    }
}
