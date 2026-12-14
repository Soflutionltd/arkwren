mod apps_to_close;
mod deletions;
mod import_kudu;
mod rule_pack;
mod rule_sources;
mod unsafes;
mod vendor;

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
        Some("check-unsafe") => {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            check_vendor_or_exit(&root);
            if let Err(reason) = unsafes::scan_workspace(&root) {
                eprintln!("unsafe check failed:\n{reason}");
                std::process::exit(1);
            }
        }
        Some("check-deletions") => {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            check_vendor_or_exit(&root);
            if let Err(reason) = deletions::scan_workspace(&root) {
                eprintln!("deletion check failed:\n{reason}");
                std::process::exit(1);
            }
        }
        Some("import-kudu") => {
            let mut rest = args;
            let source = rest.next();
            let Some(source) = source else {
                eprintln!("usage: cargo xtask import-kudu <kudu-checkout>");
                std::process::exit(2);
            };
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            if let Err(reason) = import_kudu::import(Path::new(&source), &root.join("rules")) {
                eprintln!("import failed: {reason}");
                std::process::exit(1);
            }
            match apps_to_close::apply(&root, &root.join("rules")) {
                Ok(count) => println!("apps to close written into {count} rules"),
                Err(reason) => {
                    eprintln!("apps to close failed: {reason}");
                    std::process::exit(1);
                }
            }
        }
        Some("apply-apps-to-close") => {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            match apps_to_close::apply(&root, &root.join("rules")) {
                Ok(count) => println!("apps to close written into {count} rules"),
                Err(reason) => {
                    eprintln!("apps to close failed: {reason}");
                    std::process::exit(1);
                }
            }
        }
        Some("check-vendor") => {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            check_vendor_or_exit(&root);
        }
        Some("vendor-hashes") => {
            let Some(name) = args.next() else {
                eprintln!("usage: cargo xtask vendor-hashes <vendored-folder>");
                std::process::exit(2);
            };
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            match vendor::write_manifest(&root, &name) {
                Ok(count) => println!("{count} files hashed into vendor/{name}.blake3"),
                Err(reason) => {
                    eprintln!("vendor manifest failed: {reason}");
                    std::process::exit(1);
                }
            }
        }
        Some("rule-pack") => {
            let (Some(downloaded), Some(out)) = (args.next(), args.next()) else {
                eprintln!(
                    "usage: cargo xtask rule-pack <downloaded-sources> <out-folder> [version]"
                );
                std::process::exit(2);
            };
            let version = match args.next().map(|text| text.parse::<u64>()) {
                None => 1,
                Some(Ok(version)) => version,
                Some(Err(error)) => {
                    eprintln!("version: {error}");
                    std::process::exit(2);
                }
            };
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            match rule_pack::build(&root, Path::new(&downloaded), Path::new(&out), version) {
                Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
                Err(reason) => {
                    eprintln!("rule pack failed:\n{reason}");
                    std::process::exit(1);
                }
            }
        }
        Some("fetch-rule-sources") => {
            let Some(target) = args.next() else {
                eprintln!("usage: cargo xtask fetch-rule-sources <folder>");
                std::process::exit(2);
            };
            let list = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("crates")
                .join("security")
                .join("rule-sources.json");
            match rule_sources::fetch(&list, Path::new(&target)) {
                Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
                Err(reason) => {
                    eprintln!("fetch failed: {reason}");
                    std::process::exit(1);
                }
            }
        }
        Some("measure-pack") => {
            let (Some(pack), Some(folder)) = (args.next(), args.next()) else {
                eprintln!("usage: cargo xtask measure-pack <pack> <folder>");
                std::process::exit(2);
            };
            match rule_pack::measure(Path::new(&pack), Path::new(&folder)) {
                Ok(lines) => lines.iter().for_each(|line| println!("{line}")),
                Err(reason) => {
                    eprintln!("measure failed: {reason}");
                    std::process::exit(1);
                }
            }
        }
        Some("check-rules") => {
            let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
            if let Err(reason) = check_rules(&root) {
                eprintln!("rule check failed:\n{reason}");
                std::process::exit(1);
            }
        }
        _ => {
            eprintln!(
                "usage: cargo xtask <check-product|check-deletions|check-unsafe|check-rules|check-vendor|vendor-hashes|import-kudu|apply-apps-to-close|rule-pack|measure-pack>"
            );
            std::process::exit(2);
        }
    }
}

/// The unsafe and deletion checks skip `vendor/`: valid only for unchanged copies.
fn check_vendor_or_exit(root: &Path) {
    if let Err(reason) = vendor::check(root) {
        eprintln!("vendor check failed:\n{reason}");
        std::process::exit(1);
    }
}

fn check_rules(root: &Path) -> Result<(), String> {
    let rules = base::load_rules(&root.join("rules"))?;
    if rules.is_empty() {
        return Err("no rules".to_string());
    }
    if let Err(failures) = base::validate_rules(&rules) {
        return Err(failures
            .into_iter()
            .map(|failure| format!("{}: {}", failure.id, failure.detail))
            .collect::<Vec<_>>()
            .join("\n"));
    }
    check_schema(root)?;
    apps_to_close::check(root, &rules)?;
    for locale in ["locales/en.json", "locales/fr.json"] {
        let path = root.join(locale);
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
        for rule in &rules {
            let entry = value
                .get(&rule.id)
                .ok_or_else(|| format!("{locale} is missing {}", rule.id))?;
            let name = entry
                .get("name")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            let description = entry
                .get("description")
                .and_then(|item| item.as_str())
                .unwrap_or("");
            if name.is_empty() || description.is_empty() {
                return Err(format!(
                    "{locale} {} has an empty name or description",
                    rule.id
                ));
            }
        }
    }
    Ok(())
}

fn check_schema(root: &Path) -> Result<(), String> {
    let schema_path = root.join("rules/schema/rule.schema.json");
    let schema_text = fs::read_to_string(&schema_path)
        .map_err(|error| format!("cannot read {}: {error}", schema_path.display()))?;
    let schema: serde_json::Value = serde_json::from_str(&schema_text)
        .map_err(|error| format!("cannot parse {}: {error}", schema_path.display()))?;
    let validator = jsonschema::draft202012::options()
        .offline()
        .build(&schema)
        .map_err(|error| format!("cannot compile the rule schema: {error}"))?;
    let mut files = Vec::new();
    collect_rule_files(&root.join("rules"), &mut files)?;
    if files.is_empty() {
        return Err("no rule files".to_string());
    }
    let mut errors = Vec::new();
    for path in files {
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let value: serde_json::Value = serde_json::from_str(&text)
            .map_err(|error| format!("cannot parse {}: {error}", path.display()))?;
        if let Err(error) = validator.validate(&value) {
            errors.push(format!("{}: {error}", path.display()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn collect_rule_files(directory: &Path, files: &mut Vec<std::path::PathBuf>) -> Result<(), String> {
    let entries = fs::read_dir(directory)
        .map_err(|error| format!("cannot read {}: {error}", directory.display()))?;
    for entry in entries {
        let path = entry
            .map_err(|error| format!("cannot read an entry of {}: {error}", directory.display()))?
            .path();
        if path.is_dir() {
            if path.file_name().and_then(|name| name.to_str()) == Some("schema") {
                continue;
            }
            collect_rule_files(&path, files)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) == Some("json")
            && path.file_name().and_then(|name| name.to_str()) != Some("import-report.json")
        {
            files.push(path);
        }
    }
    Ok(())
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
