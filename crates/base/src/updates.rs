//! macOS application updates. Network access is opt-in. The channel,
//! platform and verification keys cannot be supplied by a remote manifest.
use crate::{PRODUCT, Places, command, internal_files, product::RELEASE_REPOSITORY};
use ed25519_dalek::{Signature, VerifyingKey};
use semver::Version;
use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

const MAX_PACKAGE: usize = 160 * 1024 * 1024;
const MAX_MANIFEST: usize = 8192;
const ARCH: &str = std::env::consts::ARCH;
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const OPTIONS: &[&str] = &[
    "--disable",
    "--fail",
    "--silent",
    "--location",
    "--max-redirs",
    "3",
    "--proto",
    "=https",
    "--proto-redir",
    "=https",
    "--connect-timeout",
    "10",
    "--max-time",
    "120",
    "--max-filesize",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    Configuration,
    Network,
    Invalid,
    Installation,
    Restart,
    Recovery,
}

fn decode<const N: usize>(text: &str) -> Result<[u8; N], Error> {
    if text.len() != N * 2 || !text.is_ascii() {
        return Err(Error::Invalid);
    }
    let mut result = [0; N];
    for (i, pair) in text.as_bytes().as_chunks::<2>().0.iter().enumerate() {
        result[i] = u8::from_str_radix(std::str::from_utf8(pair).map_err(|_| Error::Invalid)?, 16)
            .map_err(|_| Error::Invalid)?;
    }
    Ok(result)
}
fn config() -> Option<(VerifyingKey, &'static str)> {
    let key =
        VerifyingKey::from_bytes(&decode(option_env!("ARKWREN_UPDATE_PUBLIC_KEY")?).ok()?).ok()?;
    let team = option_env!("ARKWREN_APPLE_TEAM")?;
    (!key.is_weak()
        && team.len() == 10
        && team
            .bytes()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit()))
    .then_some((key, team))
}
pub fn configured() -> bool {
    config().is_some()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: String,
    bytes: usize,
    blake3: String,
    signature: String,
}
impl Manifest {
    fn payload(&self) -> String {
        format!(
            "{}\nmacos-{ARCH}\n{}\n{}\n{}\n",
            PRODUCT.identifier, self.version, self.bytes, self.blake3
        )
    }
    fn read(data: &[u8], key: &VerifyingKey) -> Result<Option<Self>, Error> {
        if data.len() > MAX_MANIFEST {
            return Err(Error::Invalid);
        }
        let item: Self = serde_json::from_slice(data).map_err(|_| Error::Invalid)?;
        let version = Version::parse(&item.version).map_err(|_| Error::Invalid)?;
        if !version.pre.is_empty()
            || !version.build.is_empty()
            || !(1..=MAX_PACKAGE).contains(&item.bytes)
            || blake3::Hash::from_hex(&item.blake3).is_err()
        {
            return Err(Error::Invalid);
        }
        key.verify_strict(
            item.payload().as_bytes(),
            &Signature::from_bytes(&decode(&item.signature)?),
        )
        .map_err(|_| Error::Invalid)?;
        Ok((version > Version::parse(CURRENT).map_err(|_| Error::Configuration)?).then_some(item))
    }
    fn verify(&self, bytes: &[u8]) -> Result<(), Error> {
        if bytes.len() != self.bytes || blake3::hash(bytes).to_hex().as_str() != self.blake3 {
            return Err(Error::Invalid);
        }
        Ok(())
    }
}
fn prefix() -> String {
    format!("https://github.com/{RELEASE_REPOSITORY}/releases/")
}
fn manifest_url() -> String {
    format!("{}latest/download/latest-macos-{ARCH}.json", prefix())
}
fn asset_url(version: &str) -> String {
    format!("{}download/v{version}/macos-{ARCH}.tar.gz", prefix())
}

pub(crate) fn download_arguments(args: &[&str]) -> bool {
    let Some([max, url]) = args.strip_prefix(OPTIONS) else {
        return false;
    };
    if *url == manifest_url() {
        return *max == MAX_MANIFEST.to_string();
    }
    let Some(v) = url
        .strip_prefix(&format!("{}download/v", prefix()))
        .and_then(|u| u.split_once('/'))
        .map(|(v, _)| v)
    else {
        return false;
    };
    Version::parse(v).is_ok_and(|v| v.pre.is_empty() && v.build.is_empty())
        && *url == asset_url(v)
        && max
            .parse::<usize>()
            .is_ok_and(|n| (1..=MAX_PACKAGE).contains(&n))
}
fn get(url: &str, max: usize) -> Result<Vec<u8>, Error> {
    let limit = max.to_string();
    let mut args = OPTIONS.to_vec();
    args.extend([&limit, url]);
    let response = command::run("/usr/bin/curl", &args, Duration::from_secs(125), max)
        .map_err(|_| Error::Network)?;
    if !response.success || response.cut {
        return Err(Error::Network);
    }
    Ok(response.stdout)
}

pub struct Ready {
    pub(crate) staged: PathBuf,
    pub(crate) installed: PathBuf,
    version: String,
    scratch: PathBuf,
    pub(crate) preserve: bool,
}
impl Drop for Ready {
    fn drop(&mut self) {
        if !self.preserve
            && let Some(parent) = self.scratch.parent()
        {
            let _ = internal_files::remove_own(&self.scratch, parent);
        }
    }
}

fn signed_bundle(path: &Path, version: &str, team: &str) -> Result<(), Error> {
    let info =
        plist::Value::from_file(path.join("Contents/Info.plist")).map_err(|_| Error::Invalid)?;
    let dict = info.as_dictionary().ok_or(Error::Invalid)?;
    let value = |k: &str| dict.get(k).and_then(plist::Value::as_string);
    if value("CFBundleIdentifier") != Some(PRODUCT.identifier)
        || value("CFBundleShortVersionString") != Some(version)
        || value("CFBundleExecutable") != Some("arkwren-app")
        || !path.join("Contents/MacOS/arkwren-app").is_file()
    {
        return Err(Error::Invalid);
    }
    let requirement = format!(
        "=anchor apple generic and identifier \"{}\" and certificate leaf[subject.OU] = \"{team}\" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists",
        PRODUCT.identifier
    );
    let result = command::run(
        "/usr/bin/codesign",
        &[
            "--verify",
            "--strict",
            "--deep",
            "-R",
            &requirement,
            path.to_str().ok_or(Error::Invalid)?,
        ],
        Duration::from_secs(25),
        8192,
    )
    .map_err(|_| Error::Invalid)?;
    if !result.success || result.cut {
        return Err(Error::Invalid);
    }
    Ok(())
}
impl Ready {
    pub fn version(&self) -> &str {
        &self.version
    }
    pub(crate) fn recheck(&self) -> Result<(), Error> {
        let (_, team) = config().ok_or(Error::Configuration)?;
        signed_bundle(&self.staged, &self.version, team)?;
        signed_bundle(&self.installed, CURRENT, team)
    }
}

pub fn check(places: &Places) -> Result<Option<Ready>, Error> {
    let (key, team) = config().ok_or(Error::Configuration)?;
    let current = std::env::current_exe()
        .and_then(fs::canonicalize)
        .map_err(|_| Error::Installation)?;
    let installed = current.ancestors().nth(3).ok_or(Error::Installation)?;
    if !installed.extension().is_some_and(|s| s == "app")
        || installed.join("Contents/MacOS/arkwren-app") != current
    {
        return Err(Error::Installation);
    }
    signed_bundle(installed, CURRENT, team)?;
    let Some(item) = Manifest::read(&get(&manifest_url(), MAX_MANIFEST)?, &key)? else {
        return Ok(None);
    };
    let bytes = get(&asset_url(&item.version), item.bytes)?;
    item.verify(&bytes)?;
    let scratch = internal_files::update_scratch(places).map_err(|_| Error::Installation)?;
    let ready = Ready {
        staged: scratch.join("update.app"),
        installed: installed.to_owned(),
        version: item.version,
        scratch,
        preserve: false,
    };
    internal_files::extract_update(&bytes, &ready.staged).map_err(|_| Error::Invalid)?;
    ready.recheck()?;
    Ok(Some(ready))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};
    use std::io::{self, Read};
    fn signing() -> SigningKey {
        SigningKey::from_bytes(&[0x35; 32])
    }
    fn signed(version: &str, data: &[u8]) -> Vec<u8> {
        let mut item = Manifest {
            version: version.into(),
            bytes: data.len(),
            blake3: blake3::hash(data).to_string(),
            signature: String::new(),
        };
        use std::fmt::Write;
        for byte in signing().sign(item.payload().as_bytes()).to_bytes() {
            write!(&mut item.signature, "{byte:02x}").expect("hex");
        }
        serde_json::to_vec(&serde_json::json!({"version":item.version,"bytes":item.bytes,"signature":item.signature,"blake3":item.blake3})).expect("json")
    }
    #[test]
    fn signed_manifest_binds_payload_version_and_target() {
        let key = signing().verifying_key();
        let data = b"fixture";
        let raw = signed("999.0.0", data);
        let release = Manifest::read(&raw, &key)
            .expect("signature")
            .expect("newer");
        release.verify(data).expect("verified");
        assert_eq!(release.verify(b"changed"), Err(Error::Invalid));
        let altered = String::from_utf8(raw)
            .expect("ascii")
            .replace("999.0.0", "999.1.0");
        assert!(Manifest::read(altered.as_bytes(), &key).is_err());
        assert!(
            Manifest::read(&signed(CURRENT, data), &key)
                .expect("current")
                .is_none()
        );
        assert!(
            Manifest::read(&signed("0.0.0", data), &key)
                .expect("older")
                .is_none()
        );
        assert!(Manifest::read(&signed("999.0.0-beta", data), &key).is_err());
    }
    #[test]
    fn transport_rejects_other_repositories_options_and_urls() {
        let mut args = OPTIONS.to_vec();
        let url = asset_url("1.2.3");
        args.extend(["1024", &url]);
        assert!(download_arguments(&args));
        for other in [
            "http://localhost",
            "file:///tmp/file",
            "--output",
            "https://github.com/other/project/releases/latest",
        ] {
            *args.last_mut().expect("url") = other;
            assert!(!download_arguments(&args));
        }
    }
    #[test]
    fn bad_relaunch_rolls_back_both_bundles() {
        let root = std::env::temp_dir().join(format!("update-test-{}", std::process::id()));
        internal_files::create_test_dir(&root).expect("private folder");
        let old = root.join("old.app");
        let new = root.join("new.app");
        internal_files::create_test_dir(&old).expect("old");
        internal_files::create_test_dir(&new).expect("new");
        let mut archive = tar::Builder::new(Vec::new());
        let mut header = tar::Header::new_ustar();
        header.set_mode(0o755);
        header.set_size(3);
        archive
            .append_data(&mut header, "Contents/MacOS/sample", &b"new"[..])
            .expect("archive");
        let mut gzip = flate2::read::GzEncoder::new(
            io::Cursor::new(archive.into_inner().expect("tar")),
            flate2::Compression::fast(),
        );
        let mut bytes = Vec::new();
        gzip.read_to_end(&mut bytes).expect("gzip");
        let manifest = Manifest::read(&signed("999.0.0", &bytes), &signing().verifying_key())
            .expect("signed")
            .expect("upgrade");
        manifest.verify(&bytes).expect("payload");
        internal_files::extract_update(&bytes, &new).expect("extract");
        assert!(internal_files::extract_update(&bytes, &new).is_err());
        assert_eq!(
            crate::act::replace_application(&new, &old, || {
                assert_eq!(
                    fs::read(old.join("Contents/MacOS/sample")).expect("new version"),
                    b"new"
                );
                io::ErrorKind::PermissionDenied.into()
            }),
            Err(Error::Restart)
        );
        assert!(new.join("Contents/MacOS/sample").is_file());
        assert!(!old.join("Contents").exists());
    }
}
