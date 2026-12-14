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

/// The name and description shown for a rule, in one language.
#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct RuleLabel {
    pub name: String,
    pub description: String,
}

static LABELS_EN: &str = include_str!("../../../../locales/en.json");
static LABELS_FR: &str = include_str!("../../../../locales/fr.json");

/// Labels of the bundled rules, by rule id. `language` is `fr` or `en`;
/// any other value is refused.
pub fn rule_labels(
    language: &str,
) -> Result<std::collections::BTreeMap<String, RuleLabel>, String> {
    let text = match language {
        "en" => LABELS_EN,
        "fr" => LABELS_FR,
        other => return Err(format!("no rule labels for language {other:?}")),
    };
    serde_json::from_str(text).map_err(|error| format!("rule labels ({language}): {error}"))
}

#[cfg(test)]
mod tests {
    use super::{bundled_rules, rule_labels};

    #[test]
    fn every_bundled_rule_has_a_label_in_both_languages() {
        let rules = bundled_rules().expect("bundled rules");
        for language in ["en", "fr"] {
            let labels = rule_labels(language).expect("labels");
            for rule in &rules {
                let label = labels.get(&rule.id).unwrap_or_else(|| {
                    panic!("{} has no {language} label", rule.id);
                });
                assert!(!label.name.is_empty(), "{}", rule.id);
            }
        }
        assert!(rule_labels("de").is_err());
    }

    #[test]
    fn bundled_rules_are_candidates_and_not_preselected() {
        let rules = bundled_rules().expect("bundled rules");
        assert!(rules.len() >= 400, "imported set shrank: {}", rules.len());
        for rule in &rules {
            assert!(!rule.preselected, "{}", rule.id);
            assert_eq!(rule.evidence.status, "candidate");
            assert!(rule.evidence.references.is_empty(), "{}", rule.id);
            // Imported from Kudu at a pinned commit, or written for this
            // project with nothing to pin.
            match rule.origin.as_str() {
                "kudu" => assert!(rule.origin_commit.is_some(), "{}", rule.id),
                "arkwren" => assert!(rule.origin_commit.is_none(), "{}", rule.id),
                other => panic!("{}: unknown origin {other}", rule.id),
            }
        }
    }
}
