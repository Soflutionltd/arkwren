/// Product name, reached through this crate so the dependency on `core` is real.
pub fn linked_product_name() -> &'static str {
    core::PRODUCT.name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_core() {
        assert_eq!(linked_product_name(), core::PRODUCT.name);
    }
}
