use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &[
    "crates/base/src/act.rs",
    "crates/base/src/internal_files.rs",
];

const SKIP_DIRECTORIES: &[&str] = &[".git", "target", "node_modules", "dist", "gen", "tests"];

pub fn scan_workspace(root: &Path) -> Result<(), String> {
    let needles = load_needles(root)?;
    let mut hits = Vec::new();
    walk(root, root, &needles, &mut hits)?;
    if hits.is_empty() {
        Ok(())
    } else {
        Err(hits.join("\n"))
    }
}

pub fn load_needles(root: &Path) -> Result<Vec<String>, String> {
    let path = root.join("xtask/deletion-needles.txt");
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let needles: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(str::to_string)
        .collect();
    if needles.is_empty() {
        return Err(format!("{} has no entries", path.display()));
    }
    Ok(needles)
}

fn walk(root: &Path, dir: &Path, needles: &[String], hits: &mut Vec<String>) -> Result<(), String> {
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
            walk(root, &path, needles, hits)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs") {
            continue;
        }
        let relative = relative_to(root, &path);
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        hits.extend(scan_text(&relative, &text, needles));
    }
    Ok(())
}

pub fn scan_text(relative: &str, source: &str, needles: &[String]) -> Vec<String> {
    if ALLOWED.contains(&relative) {
        return Vec::new();
    }
    let mut hits = Vec::new();
    for (index, line) in source.lines().enumerate() {
        let code = match line.find("//") {
            Some(position) => &line[..position],
            None => line,
        };
        for needle in needles {
            if contains_token(code, needle) {
                hits.push(format!(
                    "{relative}:{}: forbidden filesystem call",
                    index + 1
                ));
            }
        }
    }
    hits
}

fn contains_token(line: &str, needle: &str) -> bool {
    let mut rest = line;
    while let Some(position) = rest.find(needle) {
        let before = if position == 0 {
            None
        } else {
            rest[..position].chars().next_back()
        };
        let after_index = position + needle.len();
        let after = rest[after_index..].chars().next();
        if before.is_none_or(|character| !is_ident(character))
            && after.is_none_or(|character| !is_ident(character))
        {
            return true;
        }
        rest = &rest[position + 1..];
    }
    false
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
    let text = path.to_string_lossy().replace('\\', "/");
    PathBuf::from(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file_token() -> String {
        concat!("remove", "_file").to_string()
    }

    #[test]
    fn detects_a_forbidden_call() {
        let token = file_token();
        let source = format!("fn bad() {{ std::fs::{token}(path)?; }}\n");
        let hits = scan_text("crates/base/src/bad.rs", &source, &[token]);
        assert_eq!(hits.len(), 1, "{hits:?}");
    }

    #[test]
    fn ignores_a_longer_name() {
        let needle = concat!("remove", "_dir").to_string();
        let source = format!(
            "fn keep() {{ let _ = {}; }}\n",
            concat!("remove", "_directory")
        );
        let hits = scan_text("crates/base/src/keep.rs", &source, &[needle]);
        assert!(hits.is_empty(), "{hits:?}");
    }

    #[test]
    fn allows_the_designated_door() {
        let token = file_token();
        let source = format!("fn act() {{ std::fs::{token}(path)?; }}\n");
        let hits = scan_text("crates/base/src/act.rs", &source, &[token]);
        assert!(hits.is_empty(), "{hits:?}");
    }

    #[test]
    fn workspace_has_no_forbidden_call() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        scan_workspace(&root).expect("deletion scan");
    }
}
