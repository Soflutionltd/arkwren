use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &[
    "crates/base/src/act.rs",
    "crates/base/src/internal_files.rs",
];

/// Paths, from the workspace root, that never ship: `xtask` and build scripts
/// write generated files only, `dist` and `gen` are generated. A crate's own
/// `tests` folder (next to its `Cargo.toml`) is skipped as well; a `tests`,
/// `gen` or `dist` folder anywhere else is read.
const SKIP_PATHS: &[&str] = &[
    ".git",
    "target",
    "xtask",
    "crates/app/dist",
    "crates/app/src-tauri/gen",
];
const SKIP_FILES: &[&str] = &["build.rs"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Needle {
    Token(String),
    Prefix(String),
    FsItem(String),
    Command(String),
}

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

pub fn load_needles(root: &Path) -> Result<Vec<Needle>, String> {
    let path = root.join("xtask/deletion-needles.txt");
    let text = fs::read_to_string(&path)
        .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
    let needles = parse_needles(&text)?;
    if needles.is_empty() {
        return Err(format!("{} has no entries", path.display()));
    }
    Ok(needles)
}

pub fn parse_needles(text: &str) -> Result<Vec<Needle>, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .map(|line| {
            let needle = if let Some(name) = line.strip_prefix("fs:") {
                Needle::FsItem(name.to_string())
            } else if let Some(name) = line.strip_prefix("cmd:") {
                Needle::Command(name.to_string())
            } else if let Some(name) = line.strip_suffix('*') {
                Needle::Prefix(name.to_string())
            } else {
                Needle::Token(line.to_string())
            };
            match &needle {
                Needle::Token(name)
                | Needle::Prefix(name)
                | Needle::FsItem(name)
                | Needle::Command(name)
                    if name.is_empty() =>
                {
                    Err(format!("empty needle in line {line:?}"))
                }
                _ => Ok(needle),
            }
        })
        .collect()
}

fn walk(root: &Path, dir: &Path, needles: &[Needle], hits: &mut Vec<String>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry =
            entry.map_err(|error| format!("cannot read an entry of {}: {error}", dir.display()))?;
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if path.is_dir() {
            let relative = relative_to(root, &path);
            let crate_tests = name == "tests" && dir.join("Cargo.toml").is_file();
            if SKIP_PATHS.contains(&relative.as_str()) || name == "node_modules" || crate_tests {
                continue;
            }
            walk(root, &path, needles, hits)?;
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) != Some("rs")
            || SKIP_FILES.contains(&name.as_ref())
        {
            continue;
        }
        let relative = relative_to(root, &path);
        let text = fs::read_to_string(&path)
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        hits.extend(scan_text(&relative, &text, needles));
    }
    Ok(())
}

pub fn scan_text(relative: &str, source: &str, needles: &[Needle]) -> Vec<String> {
    if ALLOWED.contains(&relative) {
        return Vec::new();
    }
    let code = crate::unsafes::strip_comments(source);
    let mut lines = std::collections::BTreeSet::new();
    for (index, line) in code.lines().enumerate() {
        let literals = string_literals(line);
        // Spaces do not separate a call from its arguments: `truncate( true)`.
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if renames_fs(line) {
            lines.insert(index + 1);
        }
        for needle in needles {
            let found = match needle {
                Needle::Token(name) if name.chars().all(is_ident) => {
                    contains_token(line, name, false)
                }
                Needle::Token(name) => {
                    contains_token(line, name, false) || contains_token(&compact, name, false)
                }
                Needle::Prefix(name) => contains_token(line, name, true),
                Needle::Command(name) => literals
                    .iter()
                    .any(|literal| names_program(line, literal, name)),
                Needle::FsItem(_) => false,
            };
            if found {
                lines.insert(index + 1);
            }
        }
    }
    let fs_items: Vec<&str> = needles
        .iter()
        .filter_map(|needle| match needle {
            Needle::FsItem(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    lines.extend(fs_item_lines(&code, &fs_items));
    lines
        .into_iter()
        .map(|line| format!("{relative}:{line}: forbidden filesystem call"))
        .collect()
}

/// Lines where `fs::` reaches a forbidden item, as a path (`fs::rename`) or
/// in an import group that may span lines (`use std::fs::{self, rename}`).
fn fs_item_lines(code: &str, forbidden: &[&str]) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut search = 0;
    while let Some(found) = code[search..].find("fs::") {
        let position = search + found;
        search = position + 4;
        if code[..position].chars().next_back().is_some_and(is_ident) {
            continue;
        }
        let rest = code[search..].trim_start();
        let items: Vec<&str> = if let Some(group) = rest.strip_prefix('{') {
            let Some(end) = group.find('}') else {
                continue;
            };
            group[..end].split(',').collect()
        } else {
            vec![rest]
        };
        let hit = items.iter().any(|item| {
            let name: String = item
                .trim_start()
                .chars()
                .take_while(|c| is_ident(*c))
                .collect();
            forbidden.contains(&name.as_str())
        });
        if hit {
            lines.push(code[..position].matches('\n').count() + 1);
        }
    }
    lines
}

/// `use std::fs as f;` or `use std::fs::{self as f}` would hide every later
/// call behind another name.
fn renames_fs(line: &str) -> bool {
    let words: Vec<&str> = line
        .split(|c: char| !is_ident(c))
        .filter(|word| !word.is_empty())
        .collect();
    words
        .windows(2)
        .any(|pair| matches!(pair[0], "fs" | "self") && pair[1] == "as")
        && words.contains(&"fs")
}

fn string_literals(line: &str) -> Vec<&str> {
    line.split('"').skip(1).step_by(2).collect()
}

/// A program path (`"/bin/rm"`, `r"C:\\Windows\\robocopy.exe"`) or a bare
/// name given straight to `Command::new("rm")`. A bare word elsewhere is a
/// label (`"trash"` names a disposal), not a program.
fn names_program(line: &str, literal: &str, program: &str) -> bool {
    let path = literal.contains(['/', '\\']);
    let launched = line.contains(&format!("Command::new(\"{literal}\")"))
        || line.contains(&format!("Command::new(r\"{literal}\")"));
    if !path && !launched {
        return false;
    }
    let last = literal.rsplit(['/', '\\']).next().unwrap_or(literal);
    let last = last.strip_suffix(".exe").unwrap_or(last);
    last.eq_ignore_ascii_case(program)
}

fn contains_token(line: &str, needle: &str, prefix: bool) -> bool {
    let check_before = needle.chars().next().is_some_and(is_ident);
    let check_after = !prefix && needle.chars().next_back().is_some_and(is_ident);
    let mut rest = line;
    while let Some(position) = rest.find(needle) {
        let before = rest[..position].chars().next_back();
        let after = rest[position + needle.len()..].chars().next();
        if (!check_before || before.is_none_or(|character| !is_ident(character)))
            && (!check_after || after.is_none_or(|character| !is_ident(character)))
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

    fn needles() -> Vec<Needle> {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        load_needles(&root).expect("needles")
    }

    fn flagged(source: &str) -> bool {
        !scan_text("crates/base/src/bad.rs", source, &needles()).is_empty()
    }

    #[test]
    fn detects_a_forbidden_call() {
        assert!(flagged("fn bad() { std::fs::remove_file(path)?; }"));
    }

    #[test]
    fn ignores_a_longer_name() {
        assert!(!flagged("fn keep() { let _ = remove_directory; }"));
    }

    #[test]
    fn allows_the_designated_door() {
        let source = "fn act() { std::fs::remove_file(path)?; }";
        assert!(scan_text("crates/base/src/act.rs", source, &needles()).is_empty());
    }

    #[test]
    fn detects_a_rename_imported_alone() {
        assert!(flagged("use std::fs::rename;\nfn bad() { rename(a, b)?; }"));
        assert!(flagged("use std::fs::{self, rename as r};"));
        assert!(flagged(
            "use std::{\n    fs::{\n        self,\n        rename,\n    },\n};"
        ));
        assert!(flagged("fn bad() { fs::rename(a, b)?; }"));
    }

    #[test]
    fn detects_a_rename_with_flags() {
        assert!(flagged("fn bad() { renameat_with(a, b, c, d, flags)?; }"));
    }

    #[test]
    fn detects_the_trash_crate() {
        assert!(flagged("fn bad() { trash::delete(path)?; }"));
        assert!(flagged("use trash::delete;"));
    }

    #[test]
    fn detects_a_cocoa_selector_with_arguments() {
        assert!(flagged(
            "unsafe { manager.trashItemAtURL_resultingItemURL_error(url, None) }"
        ));
    }

    #[test]
    fn detects_an_external_deletion_command() {
        assert!(flagged("fn bad() { Command::new(\"rm\").arg(path); }"));
        assert!(flagged("fn bad() { Command::new(\"/bin/rm\").arg(path); }"));
        assert!(flagged(
            "fn bad() { Command::new(r\"C:\\Windows\\robocopy.exe\"); }"
        ));
        assert!(flagged(
            "fn bad() { Command::new(\"/bin/sh\").args([\"-c\", line]); }"
        ));
        assert!(!flagged("fn keep() { let label = \"rm-cache\"; }"));
        assert!(!flagged("fn keep() -> &str { \"trash\" }"));
    }

    #[test]
    fn detects_a_write_that_empties_a_file() {
        assert!(flagged("fn bad() { fs::write(path, b\"\")?; }"));
        assert!(flagged("use std::fs::write;"));
        assert!(flagged("fn bad() { File::create(path)?; }"));
        assert!(flagged("fn bad() { file.set_len(0)?; }"));
        assert!(flagged(
            "fn bad() { OpenOptions::new().write(true).truncate(true).open(p)?; }"
        ));
    }

    #[test]
    fn detects_the_bypasses_found_by_the_final_review() {
        assert!(flagged("use std::fs as f;\nfn bad() { f::rename(p, q)?; }"));
        assert!(flagged("use std::fs::{self as f};"));
        assert!(flagged(
            "fn bad() { OpenOptions::new().write(true).open(p)?.write_all(b\"0\")?; }"
        ));
        assert!(flagged(
            "fn bad() { OpenOptions::new().write(true).truncate( true).open(p)?; }"
        ));
        assert!(flagged(
            "fn bad() { Command::new(\"/usr/bin/find\").args([d, \"-delete\"]); }"
        ));
        assert!(flagged(
            "fn bad() { Command::new(\"/bin/cp\").args([a, b]); }"
        ));
        assert!(flagged(
            "fn bad() { let _ = (\"http://x\", std::fs::remove_file(p)); }"
        ));
        assert!(!flagged(
            "fn keep() { let url = \"http://x\"; } // fs::remove_file"
        ));
    }

    #[test]
    fn reads_a_tests_folder_outside_a_crate_root() {
        let root = std::env::temp_dir().join(format!("arkwren-deletions-{}", std::process::id()));
        let crate_root = root.join("crates/demo");
        let inner = crate_root.join("src/tests");
        fs::create_dir_all(&inner).expect("folders");
        fs::create_dir_all(crate_root.join("tests")).expect("crate tests");
        fs::create_dir_all(root.join("xtask")).expect("xtask");
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("deletion-needles.txt"),
            root.join("xtask/deletion-needles.txt"),
        )
        .expect("needles");
        fs::write(crate_root.join("Cargo.toml"), "[package]\n").expect("manifest");
        let call = "pub fn h(p: &std::path::Path) { let _ = std::fs::remove_dir_all(p); }\n";
        fs::write(inner.join("mod.rs"), call).expect("shipped tests module");
        fs::write(crate_root.join("tests/it.rs"), call).expect("integration test");
        let report = scan_workspace(&root).expect_err("the shipped module is read");
        fs::remove_dir_all(&root).expect("cleanup");
        assert!(report.contains("src/tests/mod.rs"), "{report}");
        assert!(!report.contains("tests/it.rs"), "{report}");
    }

    #[test]
    fn ignores_harmless_fs_items() {
        assert!(!flagged("use std::fs::{self, File, OpenOptions};"));
        assert!(!flagged("use std::os::unix::fs::PermissionsExt;"));
        assert!(!flagged(
            "use std::fs;\nfn keep(s: &Self) -> &Self { s as &Self }"
        ));
        assert!(!flagged("fn keep() { fs::read_to_string(path)?; }"));
        assert!(!flagged("#[serde(rename = \"$schema\")]"));
    }

    #[test]
    fn workspace_has_no_forbidden_call() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        scan_workspace(&root).expect("deletion scan");
    }
}
