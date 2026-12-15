//! One opt-in, fixed public GET. The transport has no access to the scan session.
use crate::{Engine, PACK_PUBLIC_KEY, PackManifest, open_pack};
use ed25519_dalek::VerifyingKey;
use std::path::Path;
use std::time::Duration;

const LIMIT: usize = 128 * 1024 * 1024;
type Pack = (PackManifest, Engine);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Unconfigured,
    Disabled,
    Checking,
    Offline,
    Rejected,
    Storage,
    Current(u64),
    Installed(u64),
}

fn parse_key(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.is_ascii() {
        return None;
    }
    let mut key = [0; 32];
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    let verifier = VerifyingKey::from_bytes(&key).ok()?;
    (key != PACK_PUBLIC_KEY && !verifier.is_weak()).then_some(key)
}

pub(crate) fn public_key() -> Option<[u8; 32]> {
    parse_key(option_env!("ARKWREN_RULES_PUBLIC_KEY")?)
}

pub fn configured() -> bool {
    public_key().is_some()
}

fn download() -> Result<Vec<u8>, Status> {
    let tls = ureq::tls::TlsConfig::builder()
        .unversioned_rustls_crypto_provider(rustls_rustcrypto::provider().into())
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .https_only(true)
        .max_redirects(3)
        .proxy(None)
        .timeout_global(Some(Duration::from_secs(90)))
        .user_agent("Arkwren-rules")
        .build()
        .into();
    let url = format!(
        "https://github.com/{}/releases/download/rules/main.pack",
        base::RELEASE_REPOSITORY
    );
    agent
        .get(&url)
        .call()
        .map_err(|_| Status::Offline)?
        .body_mut()
        .with_config()
        .limit(LIMIT as u64)
        .read_to_vec()
        .map_err(|_| Status::Offline)
}

fn verified(bytes: &[u8], key: &[u8; 32]) -> Result<Pack, Status> {
    if bytes.len() > LIMIT {
        return Err(Status::Rejected);
    }
    let pack = open_pack(bytes, key, None).map_err(|_| Status::Rejected)?;
    if pack.0.rules.is_empty() || pack.0.version == 0 {
        return Err(Status::Rejected);
    }
    Ok(pack)
}

// Both slots are independently verified, including on offline launches. Replace
// the older slot so a torn or corrupt download cannot displace the good copy.
fn select(
    folder: &Path,
    key: &[u8; 32],
    mut best: Option<Pack>,
    repairing: bool,
) -> Result<(Option<Pack>, usize), String> {
    let mut replace = 0;
    let mut damaged = false;
    for slot in 0..2 {
        let bytes = match base::read_rule_slot(folder, slot, LIMIT) {
            Ok(Some(bytes)) => bytes,
            Ok(None) => continue,
            Err(_) => {
                damaged = true;
                continue;
            }
        };
        match verified(&bytes, key) {
            Ok(pack)
                if best
                    .as_ref()
                    .is_none_or(|old| pack.0.version > old.0.version) =>
            {
                best = Some(pack);
                replace = 1 - slot;
            }
            Ok(_) => {}
            Err(_) => damaged = true,
        }
    }
    if damaged && best.is_none() && !repairing {
        return Err("no valid cached rule pack".into());
    }
    Ok((best, replace))
}

pub(crate) fn active(
    folder: &Path,
    key: &[u8; 32],
    baseline: Option<Pack>,
) -> Result<Option<Pack>, String> {
    select(&folder.join("signed"), key, baseline, false).map(|(pack, _)| pack)
}

fn refresh(
    folder: &Path,
    key: &[u8; 32],
    baseline: Option<Pack>,
    fetch: impl FnOnce() -> Result<Vec<u8>, Status>,
    enabled: impl Fn() -> bool,
) -> Result<Status, Status> {
    if !enabled() {
        return Ok(Status::Disabled);
    }
    let bytes = fetch()?;
    let (incoming, _) = verified(&bytes, key)?;
    let folder = folder.join("signed");
    let _guard = base::lock_packs(&folder)
        .map_err(|_| Status::Storage)?
        .ok_or(Status::Storage)?;
    let (current, slot) = select(&folder, key, baseline, true).map_err(|_| Status::Storage)?;
    if incoming.version < base::rule_floor(&folder).map_err(|_| Status::Storage)? {
        return Err(Status::Rejected);
    }
    if let Some((old, _)) = current {
        if incoming.version < old.version
            || (incoming.version == old.version && incoming.compiled != old.compiled)
        {
            return Err(Status::Rejected);
        }
        if incoming.version == old.version {
            return Ok(Status::Current(old.version));
        }
    }
    if !enabled() {
        return Ok(Status::Disabled);
    }
    base::record_rule_floor(&folder, incoming.version).map_err(|_| Status::Storage)?;
    base::write_rule_slot(&folder, slot, &bytes).map_err(|_| Status::Storage)?;
    Ok(Status::Installed(incoming.version))
}

pub fn check(places: &base::Places) -> Status {
    let Some(key) = public_key() else {
        return Status::Unconfigured;
    };
    let Ok(baseline) = crate::pack::bundled_pack() else {
        return Status::Rejected;
    };
    let enabled = || base::load_settings(&places.settings_file).is_ok_and(|s| s.desktop.auto_rules);
    match refresh(&places.rule_packs, &key, baseline, download, enabled) {
        Ok(status) | Err(status) => status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{LicenceOrigin, SourceFile};

    #[test]
    fn rejects_development_weak_and_malformed_public_keys() {
        let hex = |bytes: [u8; 32]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert!(parse_key(&hex(PACK_PUBLIC_KEY)).is_none());
        assert!(parse_key(&hex([0; 32])).is_none());
        assert!(parse_key("invalid").is_none());
        let key = crate::public_key(&[42; 32]);
        assert_eq!(parse_key(&hex(key)), Some(key));
    }

    fn sample(v: u64) -> Vec<u8> {
        let source = SourceFile {
            origin: "fixture",
            file: "fixture.yar",
            text: "rule Fixture { condition: filesize == 123456 }",
            licence: LicenceOrigin::Repository("MIT".into()),
            denied: &[],
        };
        let (bytes, report) =
            crate::build_pack(&[source], &["MIT"], v, &[42; 32]).expect("test pack");
        assert_eq!(report.kept.len(), 1);
        bytes
    }

    #[test]
    fn signed_refresh_is_opt_in_atomic_and_usable_offline() {
        let folder = std::env::temp_dir().join(format!(
            "rule-refresh-{}-{:?}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("time")
                .as_nanos()
        ));
        let key = crate::public_key(&[42; 32]);
        assert_eq!(
            refresh(&folder, &key, None, || panic!("no network"), || false),
            Ok(Status::Disabled)
        );
        let one = sample(1);
        let two = sample(2);
        let three = sample(3);
        let submit = |data: &[u8]| refresh(&folder, &key, None, || Ok(data.to_vec()), || true);
        assert_eq!(
            refresh(
                &folder,
                &key,
                Some(verified(&two, &key).expect("baseline")),
                || Ok(one.clone()),
                || true
            ),
            Err(Status::Rejected)
        );
        let enabled = std::cell::Cell::new(true);
        assert_eq!(
            refresh(
                &folder,
                &key,
                None,
                || {
                    enabled.set(false);
                    Ok(one.clone())
                },
                || enabled.get()
            ),
            Ok(Status::Disabled)
        );
        assert!(active(&folder, &key, None).expect("nothing yet").is_none());
        assert_eq!(submit(&two), Ok(Status::Installed(2)));
        assert_eq!(submit(&two), Ok(Status::Current(2)));
        base::write_rule_slot(&folder.join("signed"), 0, b"corrupt").expect("damage only copy");
        assert!(active(&folder, &key, None).is_err());
        assert_eq!(submit(&one), Err(Status::Rejected));
        assert_eq!(submit(&two), Ok(Status::Installed(2)));
        assert_eq!(submit(&one), Err(Status::Rejected));
        let mut bad = three.clone();
        bad[0] ^= 1;
        assert_eq!(submit(&bad), Err(Status::Rejected));
        assert_eq!(
            refresh(&folder, &key, None, || Err(Status::Offline), || true),
            Err(Status::Offline)
        );
        let current = || {
            active(&folder, &key, None)
                .expect("cache")
                .expect("pack")
                .0
                .version
        };
        assert_eq!(current(), 2);
        assert_eq!(submit(&three), Ok(Status::Installed(3)));
        assert_eq!(current(), 3);
        base::write_rule_slot(&folder.join("signed"), 1, &bad).expect("simulate corruption");
        assert_eq!(current(), 2);
        assert_eq!(submit(&three), Ok(Status::Installed(3)));
        assert_eq!(current(), 3);
    }
}
