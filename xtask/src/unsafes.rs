use std::fs;
use std::path::{Path, PathBuf};

const SKIP_DIRECTORIES: &[&str] = &[".git", "target", "node_modules", "dist", "gen"];

pub fn scan_workspace(root: &Path) -> Result<(), String> {
    let keyword = load_keyword(root)?;
    let mut outside = Vec::new();
    let mut inside = 0usize;
    walk(root, root, &keyword, &mut outside, &mut inside)?;
    let mut errors = Vec::new();
    if inside != 2 {
        errors.push(format!(
            "crates/platform must contain exactly two {keyword} blocks, found {inside}"
        ));
    }
    errors.extend(outside);
    let manifest = fs::read_to_string(root.join("crates/platform/Cargo.toml"))
        .map_err(|error| format!("cannot read platform manifest: {error}"))?;
    if inherits_workspace_lints(&manifest) {
        errors.push("crates/platform must not inherit the workspace lints".to_string());
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn inherits_workspace_lints(manifest: &str) -> bool {
    manifest.lines().any(|line| {
        let code = line.split('#').next().unwrap_or("").trim();
        code == "workspace = true" || code.contains("[lints] workspace = true")
    })
}

fn load_keyword(root: &Path) -> Result<String, String> {
    let path = root.join("xtask/unsafe-needle.txt");
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let keyword = text.lines().find(|line| !line.trim().is_empty());
    keyword
        .map(str::trim)
        .filter(|word| !word.is_empty())
        .map(str::to_string)
        .ok_or_else(|| format!("{} is empty", path.display()))
}

fn walk(
    root: &Path,
    dir: &Path,
    keyword: &str,
    outside: &mut Vec<String>,
    inside: &mut usize,
) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read an entry of {}: {error}", dir.display()))?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            if SKIP_DIRECTORIES.contains(&name.as_ref()) {
                continue;
            }
            walk(root, &path, keyword, outside, inside)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let relative = relative_to(root, &path);
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        let count = count_keyword(&strip_non_code(&text), keyword);
        if relative.starts_with("crates/platform/") {
            *inside += count;
        } else if count > 0 {
            outside.push(format!(
                "{relative}: {keyword} is only allowed in crates/platform"
            ));
        }
    }
    Ok(())
}

fn strip_non_code(source: &str) -> String {
    let mut output = String::new();
    let mut characters = source.chars().peekable();
    while let Some(character) = characters.next() {
        if character == '/' && characters.peek() == Some(&'/') {
            characters.next();
            for next in characters.by_ref() {
                if next == '\n' {
                    output.push('\n');
                    break;
                }
            }
            continue;
        }
        if character == '/' && characters.peek() == Some(&'*') {
            characters.next();
            while let Some(next) = characters.next() {
                if next == '*' && characters.peek() == Some(&'/') {
                    characters.next();
                    break;
                }
            }
            output.push(' ');
            continue;
        }
        if character == '"' {
            output.push(' ');
            while let Some(next) = characters.next() {
                if next == '\\' {
                    characters.next();
                    continue;
                }
                if next == '"' {
                    break;
                }
            }
            continue;
        }
        output.push(character);
    }
    output
}

fn count_keyword(code: &str, keyword: &str) -> usize {
    let mut count = 0usize;
    let mut rest = code;
    while let Some(position) = rest.find(keyword) {
        let before = if position == 0 {
            None
        } else {
            rest[..position].chars().next_back()
        };
        let after = rest[position + keyword.len()..].chars().next();
        if before.is_none_or(|character| !is_ident(character))
            && after.is_none_or(|character| !is_ident(character))
        {
            count += 1;
        }
        rest = &rest[position + keyword.len()..];
    }
    count
}

fn is_ident(character: char) -> bool {
    character.is_ascii_alphanumeric() || character == '_'
}

fn relative_to(root: &Path, path: &Path) -> String {
    let root = normalize(root);
    let path = normalize(path);
    path.strip_prefix(&root)
        .map(PathBuf::from)
        .unwrap_or(path)
        .components()
        .map(|component| component.as_os_str().to_string_lossy().to_string())
        .collect::<Vec<_>>()
        .join("/")
}

fn normalize(path: &Path) -> PathBuf {
    PathBuf::from(path.to_string_lossy().replace('\\', "/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_block_is_rejected() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let keyword = load_keyword(&root).expect("keyword");
        let sample = format!("fn a() {{ {keyword} {{}} {keyword} {{}} }}\n");
        assert_eq!(count_keyword(&strip_non_code(&sample), &keyword), 2);
        let commented = format!("// {keyword} only in a comment\nfn a() {{}}\n");
        assert_eq!(count_keyword(&strip_non_code(&commented), &keyword), 0);
        let quoted = format!("const LABEL: &str = \"{keyword}\";\nfn a() {{}}\n");
        assert_eq!(count_keyword(&strip_non_code(&quoted), &keyword), 0);
    }

    #[test]
    fn the_workspace_has_two_blocks_in_platform() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        scan_workspace(&root).expect("unsafe scan");
    }
}
