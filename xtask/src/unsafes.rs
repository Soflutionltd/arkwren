use std::fs;
use std::path::{Path, PathBuf};

const SKIP_DIRECTORIES: &[&str] = &[".git", "target", "node_modules", "dist", "gen"];

pub fn scan_workspace(root: &Path) -> Result<(), String> {
    let keyword = load_keyword(root)?;
    let mut outside = Vec::new();
    let mut inside = 0usize;
    walk(root, root, &keyword, &mut outside, &mut inside)?;
    let mut errors = Vec::new();
    if inside != 3 {
        errors.push(format!(
            "crates/platform/src/windows.rs must contain exactly three {keyword} blocks, found {inside}"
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
            // `vendor` holds unchanged third-party copies, checked against their manifests.
            let vendored = relative_to(root, &path) == crate::vendor::DIRECTORY;
            if SKIP_DIRECTORIES.contains(&name.as_ref()) || vendored {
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
        if relative == "crates/platform/src/windows.rs" {
            *inside += count;
        } else if relative == "crates/platform/src/termination.rs" {
            if count != 1 {
                outside.push(format!(
                    "{relative}: expected exactly one audited {keyword} block, found {count}"
                ));
            }
        } else if count > 0 {
            outside.push(format!(
                "{relative}: {keyword} is only allowed in crates/platform"
            ));
        }
    }
    Ok(())
}

fn strip_non_code(source: &str) -> String {
    strip(source, false)
}

/// Comments removed, string and character literals kept as written, so a
/// `//` inside a string does not hide the code after it.
pub(crate) fn strip_comments(source: &str) -> String {
    strip(source, true)
}

fn strip(source: &str, keep_literals: bool) -> String {
    let characters: Vec<char> = source.chars().collect();
    let mut output = String::new();
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == '/' && characters.get(index + 1) == Some(&'/') {
            index += 2;
            while index < characters.len() && characters[index] != '\n' {
                index += 1;
            }
            if index < characters.len() {
                output.push('\n');
                index += 1;
            }
            continue;
        }
        if characters[index] == '/' && characters.get(index + 1) == Some(&'*') {
            index += 2;
            while index < characters.len() {
                if characters[index] == '*' && characters.get(index + 1) == Some(&'/') {
                    index += 2;
                    break;
                }
                index += 1;
            }
            output.push(' ');
            continue;
        }
        if let Some(end) =
            skip_character(&characters, index).or_else(|| skip_string(&characters, index))
        {
            if keep_literals {
                output.extend(&characters[index..end.min(characters.len())]);
            } else {
                output.push(' ');
            }
            index = end;
            continue;
        }
        output.push(characters[index]);
        index += 1;
    }
    output
}

fn skip_character(characters: &[char], index: usize) -> Option<usize> {
    if characters.get(index) != Some(&'\'') {
        return None;
    }
    let next = *characters.get(index + 1)?;
    if next == '\\' {
        let after = skip_char_escape(characters, index + 2)?;
        return (characters.get(after) == Some(&'\'')).then_some(after + 1);
    }
    if next == '\'' || next == '\n' || next == '\r' {
        return None;
    }
    (characters.get(index + 2) == Some(&'\'')).then_some(index + 3)
}

fn skip_char_escape(characters: &[char], index: usize) -> Option<usize> {
    let kind = *characters.get(index)?;
    if kind == 'u' {
        if characters.get(index + 1) != Some(&'{') {
            return None;
        }
        let mut cursor = index + 2;
        let mut digits = 0usize;
        while characters
            .get(cursor)
            .is_some_and(|character| character.is_ascii_hexdigit())
        {
            digits += 1;
            cursor += 1;
            if digits > 6 {
                return None;
            }
        }
        if digits == 0 || characters.get(cursor) != Some(&'}') {
            return None;
        }
        return Some(cursor + 1);
    }
    if kind == 'x' {
        if characters
            .get(index + 1)
            .is_some_and(|character| character.is_ascii_hexdigit())
            && characters
                .get(index + 2)
                .is_some_and(|character| character.is_ascii_hexdigit())
        {
            return Some(index + 3);
        }
        return None;
    }
    Some(index + 1)
}

fn skip_string(characters: &[char], index: usize) -> Option<usize> {
    if index > 0 && is_ident(characters[index - 1]) {
        return (characters.get(index) == Some(&'"'))
            .then(|| skip_cooked_string(characters, index + 1));
    }
    let mut cursor = index;
    if matches!(characters.get(cursor), Some('b' | 'c')) {
        cursor += 1;
    }
    let raw = if characters.get(cursor) == Some(&'r') {
        cursor += 1;
        true
    } else {
        false
    };
    let mut hashes = 0usize;
    if raw {
        while characters.get(cursor) == Some(&'#') {
            hashes += 1;
            cursor += 1;
        }
    }
    if characters.get(cursor) != Some(&'"') {
        return None;
    }
    cursor += 1;
    if raw {
        Some(skip_raw_string(characters, cursor, hashes))
    } else {
        Some(skip_cooked_string(characters, cursor))
    }
}

fn skip_cooked_string(characters: &[char], mut index: usize) -> usize {
    while index < characters.len() {
        if characters[index] == '\\' {
            index += 2;
            continue;
        }
        if characters[index] == '"' {
            return index + 1;
        }
        index += 1;
    }
    characters.len()
}

fn skip_raw_string(characters: &[char], mut index: usize, hashes: usize) -> usize {
    while index < characters.len() {
        if characters[index] == '"' && has_hashes(characters, index + 1, hashes) {
            return index + 1 + hashes;
        }
        index += 1;
    }
    characters.len()
}

fn has_hashes(characters: &[char], mut index: usize, hashes: usize) -> bool {
    for _ in 0..hashes {
        if characters.get(index) != Some(&'#') {
            return false;
        }
        index += 1;
    }
    true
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
    fn a_block_after_a_quote_character_is_seen() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let keyword = load_keyword(&root).expect("keyword");
        let sample = format!("const MARK: char = '\"';\nfn a() {{ {keyword} {{}} }}\n");
        assert_eq!(count_keyword(&strip_non_code(&sample), &keyword), 1);
        let lifetime = format!("fn f<'a>() {{ {keyword} {{}} }}\n");
        assert_eq!(count_keyword(&strip_non_code(&lifetime), &keyword), 1);
    }

    #[test]
    fn a_raw_string_does_not_hide_or_invent_a_block() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let keyword = load_keyword(&root).expect("keyword");
        let sample = format!(
            "const TEXT: &str = r#\" he said \" {keyword} \"#;\nfn a() {{ {keyword} {{}} }}\n"
        );
        assert_eq!(count_keyword(&strip_non_code(&sample), &keyword), 1);
        let hidden = format!("const TEXT: &str = r\"{keyword}\";\nfn a() {{}}\n");
        assert_eq!(count_keyword(&strip_non_code(&hidden), &keyword), 0);
        let hashed =
            format!("const TEXT: &str = r##\" \"# {keyword} \"##;\nfn a() {{ {keyword} {{}} }}\n");
        assert_eq!(count_keyword(&strip_non_code(&hashed), &keyword), 1);
    }

    #[test]
    fn the_workspace_has_three_blocks_in_platform() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        scan_workspace(&root).expect("unsafe scan");
    }
}
