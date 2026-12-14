//! Third-party sources copied unchanged under `vendor/`.
//!
//! Each `vendor/<name>` folder has a `vendor/<name>.blake3` manifest: one
//! `<hash>  <relative path>` line per file, sorted by path. The unsafe and
//! deletion checks skip `vendor/` only while every copy matches its manifest,
//! so a local edit to vendored code can never hide behind that exemption.

use std::fs;
use std::path::Path;

pub const DIRECTORY: &str = "vendor";

/// Writes the manifest of `vendor/<name>` from the files as they are now.
pub fn write_manifest(root: &Path, name: &str) -> Result<usize, String> {
    let folder = root.join(DIRECTORY).join(name);
    let lines = manifest_lines(&folder)?;
    if lines.is_empty() {
        return Err(format!("{} holds no file", folder.display()));
    }
    let path = root.join(DIRECTORY).join(format!("{name}.blake3"));
    fs::write(&path, lines.join("\n") + "\n")
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(lines.len())
}

/// Every vendored folder matches its manifest, file for file.
pub fn check(root: &Path) -> Result<(), String> {
    let vendor = root.join(DIRECTORY);
    let Ok(entries) = fs::read_dir(&vendor) else {
        return Ok(());
    };
    let mut errors = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read {}: {error}", vendor.display()))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        if path.is_dir() {
            let manifest = vendor.join(format!("{name}.blake3"));
            let Ok(expected) = fs::read_to_string(&manifest) else {
                errors.push(format!("{DIRECTORY}/{name} has no manifest {name}.blake3"));
                continue;
            };
            let found = manifest_lines(&path)?;
            let expected: Vec<&str> = expected.lines().collect();
            if found
                .iter()
                .map(String::as_str)
                .ne(expected.iter().copied())
            {
                errors.push(format!(
                    "{DIRECTORY}/{name} differs from its manifest: the copy must stay unchanged"
                ));
            }
        } else if let Some(folder) = name.strip_suffix(".blake3") {
            if !vendor.join(folder).is_dir() {
                errors.push(format!("{DIRECTORY}/{name} has no folder"));
            }
        } else {
            errors.push(format!("{DIRECTORY}/{name} is not a vendored folder"));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(errors.join("\n"))
    }
}

fn manifest_lines(folder: &Path) -> Result<Vec<String>, String> {
    let mut files = Vec::new();
    collect(folder, folder, &mut files)?;
    files.sort();
    files
        .into_iter()
        .map(|relative| {
            let bytes = fs::read(folder.join(&relative))
                .map_err(|error| format!("cannot read {relative}: {error}"))?;
            Ok(format!("{}  {relative}", blake3::hash(&bytes).to_hex()))
        })
        .collect()
}

fn collect(base: &Path, dir: &Path, files: &mut Vec<String>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        let path = entry.path();
        let kind = entry
            .file_type()
            .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
        if kind.is_dir() {
            collect(base, &path, files)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(base)
                .map_err(|error| format!("{}: {error}", path.display()))?;
            let parts: Vec<String> = relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect();
            files.push(parts.join("/"));
        } else {
            return Err(format!("{} is neither a file nor a folder", path.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_root() -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static TICK: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "arkwren-vendor-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(root.join("vendor/lib/src")).expect("dir");
        fs::write(root.join("vendor/lib/src/lib.rs"), "pub fn f() {}\n").expect("write");
        fs::write(root.join("vendor/lib/LICENSE"), "MIT\n").expect("write");
        root
    }

    #[test]
    fn unchanged_copy_passes_and_any_edit_fails() {
        let root = temp_root();
        assert_eq!(write_manifest(&root, "lib").expect("manifest"), 2);
        check(&root).expect("unchanged");

        fs::write(root.join("vendor/lib/src/lib.rs"), "pub fn g() {}\n").expect("edit");
        assert!(check(&root).is_err());
        write_manifest(&root, "lib").expect("manifest");

        fs::write(root.join("vendor/lib/src/extra.rs"), "").expect("add");
        assert!(check(&root).is_err());
        fs::remove_file(root.join("vendor/lib/src/extra.rs")).expect("remove");
        check(&root).expect("back to unchanged");

        fs::remove_file(root.join("vendor/lib.blake3")).expect("remove");
        assert!(check(&root).is_err());
        fs::remove_dir_all(root).expect("cleanup");
    }
}
