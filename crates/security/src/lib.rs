//! Malware detection: the YARA-X engine and the rules it runs.

mod archives;
mod behaviour;
mod cache;
mod engine;
mod pack;
pub mod review;
pub mod updates;

pub use archives::{ArchiveLimits, Inside, Kind, Unread, kind_of, scan_archive};
pub use behaviour::{Clue, REPORT_FROM, Suspicion, assess};
pub use cache::{Checked, KnownGood, scan_with_cache, sha256_of};

pub use engine::{Detection, Engine, NotScanned, RuleSource, ScanLimits, Verdict, scan_files};
pub use pack::{
    ALLOWED_IN_MAIN_PACK, Excluded, LicenceOrigin, PACK_FORMAT, PACK_PUBLIC_KEY, PackManifest,
    PackReport, PackedRule, Selected, SourceFile, build_pack, desktop_pack, install_pack,
    licence_id, load_pack, open_pack, public_key, roll_back_pack, select_rules,
};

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
