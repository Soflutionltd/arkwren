fn about() -> &'static str {
    let _ = security::linked_product_name();
    base::PRODUCT.name
}

fn main( ) {
    println!("{}", about());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn about_matches_the_product_name() {
        assert_eq!(about(), base::PRODUCT.name);
    }
}
