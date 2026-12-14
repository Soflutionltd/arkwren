mod bundle;
mod model;
mod validate;

pub use bundle::bundled_rules;
pub use model::{Action, Evidence, Match, Rule};
pub use validate::{RuleFailure, load_rules, validate_rules};

/// An application or a browser may hold its files open while it runs. Such a
/// rule acts only when it names the programs that must be closed first.
pub(crate) fn needs_closed_apps(category: &str) -> bool {
    matches!(category, "app" | "browser")
}
