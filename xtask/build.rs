use std::path::Path;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    println!("cargo:rerun-if-changed=../rules");
    let rules = base::load_rules(&root.join("rules"))?;
    if rules.is_empty() {
        return Err("no cleaning rules to validate".into());
    }
    if let Err(failures) = base::validate_rules(&rules) {
        let text = failures
            .into_iter()
            .map(|failure| format!("{}: {}", failure.id, failure.detail))
            .collect::<Vec<_>>()
            .join("\n");
        return Err(text.into());
    }
    Ok(())
}
