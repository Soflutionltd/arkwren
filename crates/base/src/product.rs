/// Display name, bundle identifier, and data-directory name.
///
/// The crate is named `base` in code because the package name `core` clashes
/// with Rust's `core` crate inside Tauri proc macros. `PROMPT.md` still calls
/// this layer `core`; that name refers to the same responsibilities.
///
/// This is the only place those strings are defined. Other files that must
/// repeat them (the Tauri config, the HTML title) are checked against this
/// constant by `xtask`.
pub struct ProductIdentity {
    pub name: &'static str,
    pub identifier: &'static str,
    pub data_dir_name: &'static str,
}

#[cfg(target_os = "macos")]
pub(crate) const RELEASE_REPOSITORY: &str = "Soflutionltd/arkwren";

pub const PRODUCT: ProductIdentity = ProductIdentity {
    name: "Arkwren",
    identifier: "com.soflution.arkwren",
    data_dir_name: "arkwren",
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisional_identity_is_one_segment_and_a_reverse_dns_name() {
        assert!(!PRODUCT.name.is_empty());
        assert!(!PRODUCT.name.contains('/'));
        assert!(PRODUCT.identifier.contains('.'));
        assert!(!PRODUCT.identifier.contains(' '));
        assert!(!PRODUCT.data_dir_name.is_empty());
        assert!(!PRODUCT.data_dir_name.contains('/'));
        assert!(!PRODUCT.data_dir_name.contains('\\'));
    }
}
