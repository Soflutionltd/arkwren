/// Product name, reached through `core` and `security`.
pub fn linked_product_name() -> &'static str {
    let _ = security::linked_product_name();
    core::PRODUCT.name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_core_and_security() {
        assert_eq!(linked_product_name(), core::PRODUCT.name);
    }
}
