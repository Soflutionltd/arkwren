mod bundle;
mod model;
mod validate;

pub use bundle::{RuleLabel, bundled_rules, rule_labels};
pub use model::{Action, Evidence, Match, Rule};
pub use validate::{RuleFailure, load_rules, validate_rules};

/// An application, a browser, a game launcher or Steam may hold its files
/// open while it runs. Such a rule acts only when it names the programs that
/// must be closed first. GPU shader caches are left out: every program that
/// draws on screen uses them, and the driver rebuilds a missing entry.
pub(crate) fn needs_closed_apps(category: &str) -> bool {
    matches!(category, "app" | "browser" | "gaming" | "steam" | "privacy")
}
