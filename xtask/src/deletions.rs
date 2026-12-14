use std::fs;
use std::path::{Path, PathBuf};

const ALLOWED: &[&str] = &[
    "crates/base/src/act.rs",
    "crates/base/src/internal_files.rs",
];

/// May start a program, and nothing else of the door: it starts only the
/// read-only programs it names in a closed list, which its own test checks.
/// Program names that change files are still refused there.
const LAUNCHER: &str = "crates/base/src/command.rs";

/// Paths, from the workspace root, that never ship: `xtask` and build scripts
/// write generated files only, `dist` and `gen` are generated. `vendor` holds
/// unchanged third-party copies, checked against their manifests instead. A crate's own
/// `tests` folder (next to its `Cargo.toml`) is skipped as well; a `tests`,
/// `gen` or `dist` folder anywhere else is read.
const SKIP_PATHS: &[&str] = &[
    ".git",
    "target",
    "xtask",
    "vendor",
    "crates/app/dist",
    "crates/app/src-tauri/gen",
];
const SKIP_FILES: &[&str] = &["build.rs"];

/// Outside the door, only these items of a `fs` module may be named: they
/// read, or describe a file. Anything else (`fs::rename`, `fs::*`,
/// `std::os::unix::fs::symlink`, `tokio::fs::remove_file`) is refused.
const FS_READ_ONLY: &[&str] = &[
    "self",
    "File",
    "Metadata",
    "MetadataExt",
    "Permissions",
    "PermissionsExt",
    "FileType",
    "FileTypeExt",
    "DirEntry",
    "DirEntryExt",
    "ReadDir",
    "OpenOptions",
    "OpenOptionsExt",
    "read",
    "read_dir",
    "read_link",
    "read_to_string",
    "metadata",
    "symlink_metadata",
    "canonicalize",
    "exists",
];

/// Outside the door, a `File` is only opened for reading.
const FILE_READ_ONLY: &[&str] = &["open", "options"];

/// Methods that let an open file be written, emptied or created.
const WRITE_METHODS: &[&str] = &[
    ".write(",
    ".append(",
    ".truncate(",
    ".create(",
    ".create_new(",
];

/// The one rename the platform crate offers is for the door alone.
const PLATFORM_ONLY: &[&str] = &[
    "rename_opened_no_replace",
    "FileRenameInfo",
    "FileDispositionInfo",
    "SetFileInformationByHandle",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Needle {
    Token(String),
    Prefix(String),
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
            let needle = if let Some(name) = line.strip_prefix("cmd:") {
                Needle::Command(name.to_string())
            } else if let Some(name) = line.strip_suffix('*') {
                Needle::Prefix(name.to_string())
            } else {
                Needle::Token(line.to_string())
            };
            match &needle {
                Needle::Token(name) | Needle::Prefix(name) | Needle::Command(name)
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
            };
            if found {
                lines.insert(index + 1);
            }
        }
    }
    lines.extend(path_item_lines(&code, "fs::", |name| {
        !FS_READ_ONLY.contains(&name)
    }));
    lines.extend(path_item_lines(&code, "File::", |name| {
        !FILE_READ_ONLY.contains(&name)
    }));
    // No program is started outside the door, whatever its name, except
    // by the launcher of read-only programs.
    if relative != LAUNCHER {
        lines.extend(path_item_lines(&code, "process::", |name| {
            name.is_empty() || name.starts_with("Command")
        }));
        lines.extend(path_item_lines(&code, "Command::", |_| true));
    }
    lines.extend(custom_flag_lines(&code));
    for (index, line) in code.lines().enumerate() {
        let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
        if WRITE_METHODS.iter().any(|method| compact.contains(method))
            || contains_token(line, "CommandExt", false)
            || (!relative.starts_with("crates/platform/")
                && PLATFORM_ONLY
                    .iter()
                    .any(|name| contains_token(line, name, true)))
        {
            lines.insert(index + 1);
        }
    }
    lines
        .into_iter()
        .map(|line| format!("{relative}:{line}: forbidden filesystem call"))
        .collect()
}

/// Lines where `prefix` reaches an item that `refused` rejects, as a path
/// (`fs::rename`) or in an import group that may span lines
/// (`use std::fs::{self, rename}`). A glob (`fs::*`) gives an empty name.
fn path_item_lines(code: &str, prefix: &str, refused: impl Fn(&str) -> bool) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut search = 0;
    while let Some(found) = code[search..].find(prefix) {
        let position = search + found;
        search = position + prefix.len();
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
            refused(&name)
        });
        if hit {
            lines.push(code[..position].matches('\n').count() + 1);
        }
    }
    lines
}

/// `custom_flags` may only add the named Windows `FILE_FLAG_*` constants: a
/// number or a variable could ask the system to empty the file (`O_TRUNC`).
fn custom_flag_lines(code: &str) -> Vec<usize> {
    let mut lines = Vec::new();
    let mut search = 0;
    while let Some(found) = code[search..].find("custom_flags") {
        let position = search + found;
        search = position + "custom_flags".len();
        let rest = code[search..].trim_start();
        let arguments = rest
            .strip_prefix('(')
            .and_then(|inner| inner.find(')').map(|end| &inner[..end]));
        let named_only = arguments.is_some_and(|arguments| {
            let words: Vec<&str> = arguments
                .split(|c: char| !is_ident(c))
                .filter(|word| !word.is_empty())
                .collect();
            !words.is_empty() && words.iter().all(|word| word.starts_with("FILE_FLAG_"))
        });
        if !named_only {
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
    fn refuses_everything_outside_the_allow_list() {
        // The bypasses found by the second independent review.
        assert!(flagged(
            "use std::fs::*;\nfn b(a: &Path, b: &Path) { let _ = rename(a, b); }"
        ));
        assert!(flagged("use std::fs::{*};"));
        assert!(flagged(
            "fn b(p: &Path, w: bool) { let _ = OpenOptions::new().write(w).open(p); }"
        ));
        assert!(flagged(
            "fn b(p: &Path) { let _ = OpenOptions::new().read(true).custom_flags(0x400).open(p); }"
        ));
        assert!(flagged(
            "fn b(p: &Path) { let _ = OpenOptions::new().append(true).open(p); }"
        ));
        for program in [
            "/usr/bin/gzip",
            "/usr/bin/zip",
            "/usr/bin/git",
            "/usr/sbin/diskutil",
            "/bin/ln",
            "/usr/bin/sed",
        ] {
            assert!(flagged(&format!(
                "fn b(p: &Path) {{ let _ = Command::new(\"{program}\").arg(p).status(); }}"
            )));
        }
        assert!(flagged(
            "fn b(p: &Path) { let _ = Command::new(\"rm\".to_string()).arg(p).status(); }"
        ));
        assert!(flagged(
            "fn b() { let _ = Command::new(r\"C:\\Windows\\System32\\vssadmin.exe\"); }"
        ));
        assert!(flagged(
            "fn b(s: &File, d: &File, n: &OsStr) { let _ = platform::rename_opened_no_replace(s, d, n); }"
        ));
        // Other shapes of the same families.
        assert!(flagged("use std::process::Command;"));
        assert!(flagged("use std::process::{self, Command as C};"));
        assert!(flagged("use std::process::*;"));
        assert!(flagged("use std::os::unix::process::CommandExt;"));
        assert!(flagged(
            "fn b(program: &str) { std::process::Command::new(program); }"
        ));
        assert!(flagged("fn b(p: &Path) { let _ = File::create_new(p); }"));
        assert!(flagged(
            "fn b(p: &Path) { std::os::unix::fs::symlink(p, q)?; }"
        ));
        assert!(flagged("fn b(p: &Path) { tokio::fs::copy(p, q).await?; }"));
        assert!(flagged(
            "fn b(p: &Path) { fs::set_permissions(p, perms)?; }"
        ));
        assert!(flagged("fn b(f: u32) { options.custom_flags(f); }"));
        assert!(flagged(
            "fn b() { options.custom_flags(FILE_FLAG_X | 0x400); }"
        ));
    }

    #[test]
    fn keeps_what_only_reads() {
        assert!(!flagged(
            "use std::fs::{self, File};\nfn k(p: &Path) { File::open(p)?; }"
        ));
        assert!(!flagged("use std::os::windows::fs::OpenOptionsExt;"));
        assert!(!flagged(
            "fn k(p: &Path) { File::options().read(true).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).open(p)?; }"
        ));
        assert!(!flagged("fn k() { std::process::exit(1); }"));
        assert!(!flagged("fn k() -> u32 { std::process::id() }"));
        assert!(!flagged(
            "fn k(p: &Path) { fs::symlink_metadata(p)?; fs::read_dir(p)?; }"
        ));
        assert!(!flagged("fn k() { let label = \"Command line\"; }"));
    }

    #[test]
    fn lets_the_platform_crate_define_its_rename() {
        let source = "pub fn rename_opened_no_replace(s: &File) { FileRenameInfo; }";
        assert!(scan_text("crates/platform/src/windows.rs", source, &needles()).is_empty());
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
