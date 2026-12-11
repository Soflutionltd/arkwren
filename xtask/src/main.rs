fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("check-product") => {
            if let Err(reason) = check_product() {
                eprintln!("product identity: {reason}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("usage: cargo xtask check-product");
            std::process::exit(2);
        }
    }
}

fn check_product() -> Result<(), &'static str> {
    if core::PRODUCT.name.is_empty() {
        return Err("name is empty");
    }
    if core::PRODUCT.identifier.is_empty() || !core::PRODUCT.identifier.contains('.') {
        return Err("identifier must be a reverse-dns name");
    }
    if core::PRODUCT.data_dir_name.is_empty()
        || core::PRODUCT.data_dir_name.contains('/')
        || core::PRODUCT.data_dir_name.contains('\\')
    {
        return Err("data directory name must be a single path segment");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provisional_product_passes() {
        assert!(check_product().is_ok());
    }
}
