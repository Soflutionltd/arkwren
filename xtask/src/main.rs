mod deletions;

use std::fs;
use std::path::Path;

fn main() {
    let mut args = std::env::args().skip(1);
    match args.next().as_deref() {
        Some("check-product") => {
            if let Err(reason) = check_product() {
                eprintln!("product identity: {reason}");
                std::process::exit(1);
            }
        }
        Some("check-deletions") => {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            if let Err(reason) = deletions::scan_workspace(&root) {
                eprintln!("deletion check failed:\n{reason}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!("usage: cargo xtask <check-product|check-deletions>");
            std::process::exit(2);
        }
    }
}

fn check_product() -> Result<(), String> {
    if base::PRODUCT.name.is_empty() {
        return Err("name is empty".to_string());
    }
    if base::PRODUCT.identifier.is_empty() || !base::PRODUCT.identifier.contains('.') {
        return Err("identifier must be a reverse-dns name".to_string());
    }
    if base::PRODUCT.data_dir_name.is_empty()
        || base::PRODUCT.data_dir_name.contains('/')
        || base::PRODUCT.data_dir_name.contains('\\')
    {
        return Err("data directory name must be a single path segment".to_string());
    }

    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let config_path = root.join("crates/app/src-tauri/tauri.conf.json");
    let config_text = fs::read_to_string(&config_path)
        .map_err(|error| format!("cannot read {}: {error}", config_path.display()))?;
    let config: serde_json::Value = serde_json::from_str(&config_text)
        .map_err(|error| format!("cannot parse {}: {error}", config_path.display()))?;

    expect_string(&config, &config_path, "productName", base::PRODUCT.name)?;
    expect_string(
        &config,
        &config_path,
        "identifier",
        base::PRODUCT.identifier,
    )?;
    let title = config
        .get("app")
        .and_then(|app| app.get("windows"))
        .and_then(|windows| windows.get(0))
        .and_then(|window| window.get("title"))
        .and_then(|title| title.as_str())
        .ok_or_else(|| format!("{} has no window title", config_path.display()))?;
    if title != base::PRODUCT.name {
        return Err(format!(
            "window title is {title}, expected {}",
            base::PRODUCT.name
        ));
    }

    let html_path = root.join("crates/app/index.html");
    let html = fs::read_to_string(&html_path)
        .map_err(|error| format!("cannot read {}: {error}", html_path.display()))?;
    let expected_title = format!("<title>{}</title>", base::PRODUCT.name);
    if !html.contains(&expected_title) {
        return Err(format!(
            "{} must contain {expected_title}",
            html_path.display()
        ));
    }
    Ok(())
}

fn expect_string(
    config: &serde_json::Value,
    path: &Path,
    key: &str,
    expected: &str,
) -> Result<(), String> {
    let actual = config
        .get(key)
        .and_then(|value| value.as_str())
        .ok_or_else(|| format!("{} has no {key}", path.display()))?;
    if actual != expected {
        return Err(format!("{key} is {actual}, expected {expected}"));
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
