//! Malware detection: the YARA-X engine and the rules it runs.

mod archives;
mod cache;
mod engine;

pub use archives::{ArchiveLimits, Inside, Kind, Unread, kind_of, scan_archive};
pub use cache::{Checked, KnownGood, scan_with_cache, sha256_of};

pub use engine::{Detection, Engine, NotScanned, RuleSource, ScanLimits, Verdict, scan_files};

/// Product name, reached through this crate so the dependency on `base` is real.
pub fn linked_product_name() -> &'static str {
    base::PRODUCT.name
}

/// This project's own rules, few and documented: see `rules/security`.
pub const OWN_RULES: &str = include_str!("../../../rules/security/arkwren.yar");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_base() {
        assert_eq!(linked_product_name(), base::PRODUCT.name);
    }
}
