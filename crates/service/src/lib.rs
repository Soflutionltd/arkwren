/// Product name, reached through `base` and `security`.
pub fn linked_product_name() -> &'static str {
    let _ = security::linked_product_name();
    base::PRODUCT.name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_base_and_security() {
        assert_eq!(linked_product_name(), base::PRODUCT.name);
    }
}
