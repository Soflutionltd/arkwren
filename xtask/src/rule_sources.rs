//! Downloads the outside rule sources listed in
//! `crates/security/rule-sources.json`, checks each pinned SHA-256 and
//! unpacks them. A source without a pin (a rolling feed) has its SHA-256
//! printed, for the report. Development and CI tool only: the product
//! itself never downloads anything unless the person asks it to.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Sources {
    sources: Vec<Source>,
}

#[derive(Deserialize)]
struct Source {
    name: String,
    url: String,
    sha256: Option<String>,
}

/// No source is near this size; a larger answer is refused.
const DOWNLOAD_LIMIT: u64 = 512 * 1024 * 1024;

fn download(url: &str) -> Result<Vec<u8>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent("arkwren-rule-build")
        .build()
        .into();
    agent
        .get(url)
        .call()
        .map_err(|error| format!("{url}: {error}"))?
        .body_mut()
        .with_config()
        .limit(DOWNLOAD_LIMIT)
        .read_to_vec()
        .map_err(|error| format!("{url}: {error}"))
}

/// A path inside an archive, kept only when it stays inside the target.
fn inside(target: &Path, name: &Path) -> Option<PathBuf> {
    let mut path = target.to_path_buf();
    for part in name.components() {
        match part {
            Component::Normal(part) => path.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }
    Some(path)
}

fn write_entry(path: &Path, reader: &mut dyn Read) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|error| format!("{}: {error}", parent.display()))?;
    }
    let mut bytes = Vec::new();
    reader
        .read_to_end(&mut bytes)
        .map_err(|error| format!("{}: {error}", path.display()))?;
    fs::write(path, bytes).map_err(|error| format!("{}: {error}", path.display()))
}

fn unpack_tar_gz(bytes: &[u8], target: &Path) -> Result<(), String> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(bytes));
    for entry in archive.entries().map_err(|error| error.to_string())? {
        let mut entry = entry.map_err(|error| error.to_string())?;
        // Only plain files: links and special entries are skipped.
        if !entry.header().entry_type().is_file() {
            continue;
        }
        let name = entry
            .path()
            .map_err(|error| error.to_string())?
            .into_owned();
        let Some(path) = inside(target, &name) else {
            return Err(format!("{}: leaves the target folder", name.display()));
        };
        write_entry(&path, &mut entry)?;
    }
    Ok(())
}

fn unpack_zip(bytes: &[u8], target: &Path) -> Result<(), String> {
    let mut archive =
        zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|error| error.to_string())?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index).map_err(|error| error.to_string())?;
        if !entry.is_file() {
            continue;
        }
        let Some(name) = entry.enclosed_name() else {
            return Err(format!("entry {index}: leaves the target folder"));
        };
        let Some(path) = inside(target, &name) else {
            return Err(format!("{}: leaves the target folder", name.display()));
        };
        write_entry(&path, &mut entry)?;
    }
    Ok(())
}

pub fn fetch(list: &Path, target: &Path) -> Result<Vec<String>, String> {
    let text = fs::read_to_string(list).map_err(|error| format!("{}: {error}", list.display()))?;
    let sources: Sources = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    // TLS in pure Rust (RustCrypto), no C. The pinned SHA-256 still decides
    // whether a pinned download is used.
    rustls::crypto::CryptoProvider::install_default(rustls_rustcrypto::provider())
        .map_err(|_| "a TLS provider was already installed".to_string())?;
    let unpacked = target.join("unpacked");
    let mut lines = Vec::new();
    for source in &sources.sources {
        let bytes = download(&source.url)?;
        let actual = Sha256::digest(&bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        match &source.sha256 {
            None => lines.push(format!("{}: rolling source, sha256 {actual}", source.name)),
            Some(pin) if *pin == actual => {
                lines.push(format!("{}: sha256 matches the pin", source.name));
            }
            Some(pin) => {
                return Err(format!(
                    "{}: sha256 {actual} does not match the pin {pin}",
                    source.name
                ));
            }
        }
        if source.url.ends_with(".zip") {
            unpack_zip(&bytes, &unpacked.join(&source.name))?;
        } else {
            unpack_tar_gz(&bytes, &unpacked)?;
        }
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_never_leaves_the_target() {
        let target = Path::new("/out");
        assert_eq!(
            inside(target, Path::new("a/b.yar")),
            Some(PathBuf::from("/out/a/b.yar"))
        );
        assert_eq!(inside(target, Path::new("../x")), None);
        assert_eq!(inside(target, Path::new("/etc/x")), None);
    }
}
