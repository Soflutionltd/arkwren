/// Product name, reached through this crate so the dependency on `base` is real.
pub fn linked_product_name() -> &'static str {
    base::PRODUCT.name
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn links_base() {
        assert_eq!(linked_product_name(), base::PRODUCT.name);
    }
}
