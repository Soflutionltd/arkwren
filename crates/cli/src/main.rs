fn about() -> &'static str {
    let _ = security::linked_product_name();
    core::PRODUCT.name
}

fn main() {
    println!("{}", about());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_matches_the_product_name() {
        assert_eq!(about(), core::PRODUCT.name);
    }
}
