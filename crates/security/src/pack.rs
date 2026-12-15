//! The rule pack: rules from outside sources, kept one by one only when
//! their licence is known and allowed, compiled, versioned and signed.
//!
//! A pack is one file: a header line, the length of the manifest, the
//! manifest (JSON), the compiled rules, then an Ed25519 signature of
//! everything before it. Opening a pack checks the signature first, then the
//! hash of the compiled rules, then refuses a version older than the one in
//! use. Nothing is read from a pack that fails a check.

use ed25519_dalek::{Signature, Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::engine::{Engine, RuleSource, hex};

const MAGIC: &[u8] = b"ARKWREN-RULE-PACK\n";
pub const PACK_FORMAT: u32 = 1;

/// How the licence of the rules in one source file is known.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LicenceOrigin {
    /// The whole repository is under one licence. A rule's own `license`
    /// metadata, when present, still decides for that rule.
    Repository(String),
    /// Each rule must say its licence in its `license` metadata.
    PerRule,
}

/// One file of rules from an outside source.
pub struct SourceFile<'a> {
    /// Short name of the source, used as the rules' namespace.
    pub origin: &'a str,
    /// Path of the file inside its source, for the report.
    pub file: &'a str,
    pub text: &'a str,
    pub licence: LicenceOrigin,
    /// Rules of this source left out on purpose, such as rules that fired
    /// on known-good files.
    pub denied: &'a [String],
}

/// One rule kept in the pack.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackedRule {
    pub origin: String,
    pub file: String,
    pub name: String,
    pub licence: String,
    pub author: Option<String>,
}

/// One rule, or one whole file, left out, and why.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Excluded {
    pub origin: String,
    pub file: String,
    /// The rule's name; empty when the whole file is left out.
    pub name: String,
    pub reason: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PackManifest {
    pub format: u32,
    /// Grows with every pack; an older one is refused.
    pub version: u64,
    /// SHA-256 of the compiled rules, in hex.
    pub compiled: String,
    pub rules: Vec<PackedRule>,
}

/// Licences a rule may have to enter a pack.
pub const ALLOWED_IN_MAIN_PACK: &[&str] = &["MIT", "CC0-1.0", "CC-BY-4.0", "DRL-1.1"];

/// The licence identifier for a licence as written in a rule or a
/// repository, or `None` when it is not one this project recognises.
pub fn licence_id(text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    let squeezed: String = lower
        .chars()
        .filter(|character| character.is_ascii_alphanumeric() || *character == '.')
        .collect();
    let refused = [
        "gpl",
        "noncommercial",
        "bync",
        "bysa",
        "bynd",
        "sharealike",
        "noderiv",
        "proprietary",
    ];
    if refused.iter().any(|word| squeezed.contains(word)) {
        return None;
    }
    let known: &[(&[&str], &'static str)] = &[
        (&["detectionrulelicense1.1", "drl1.1"], "DRL-1.1"),
        (
            &["elasticlicense2.0", "elasticlicensev2", "elastic2.0"],
            "Elastic-2.0",
        ),
        (&["cc01.0", "cc0"], "CC0-1.0"),
        (&["ccby4.0", "creativecommonsattribution4.0"], "CC-BY-4.0"),
        (
            &["apache2.0", "apachelicense2.0", "apachelicenseversion2.0"],
            "Apache-2.0",
        ),
        (&["bsd3clause"], "BSD-3-Clause"),
        (&["mit", "mitlicense"], "MIT"),
    ];
    for (spellings, id) in known {
        // Short spellings must start the text; long ones may sit inside a
        // sentence ("Licensed under the Apache License, Version 2.0").
        if spellings.iter().any(|spelling| {
            squeezed == *spelling
                || (spelling.len() > 3 && squeezed.starts_with(spelling))
                || (spelling.len() >= 10 && squeezed.contains(spelling))
        }) {
            return Some(id);
        }
    }
    None
}

/// What one source file gives to the pack.
#[derive(Debug, Default)]
pub struct Selected {
    /// The imports and the kept rules, ready to compile.
    pub text: String,
    pub kept: Vec<PackedRule>,
    pub excluded: Vec<Excluded>,
}

/// Keeps the rules of `source` whose licence is in `allowed`.
pub fn select_rules(source: &SourceFile<'_>, allowed: &[&str]) -> Selected {
    use yara_x_parser::cst::{CST, SyntaxKind};
    let mut selected = Selected::default();
    let exclude = |name: &str, reason: String| Excluded {
        origin: source.origin.to_string(),
        file: source.file.to_string(),
        name: name.to_string(),
        reason,
    };
    let stated = stated_in_comments(source.text);
    let file_licence = match &stated {
        Some(text) => LicenceOrigin::Repository(text.clone()),
        None => source.licence.clone(),
    };
    let tree = CST::from(source.text);
    let mut imports = String::new();
    let mut rules = Vec::new();
    for node in tree.root().children() {
        match node.kind() {
            SyntaxKind::IMPORT_STMT => {
                imports.push_str(&node.text().to_string());
                imports.push('\n');
            }
            SyntaxKind::RULE_DECL => rules.push(node.text().to_string()),
            SyntaxKind::INCLUDE_STMT => {
                selected.excluded.push(exclude(
                    "",
                    "the file includes another file; only self-contained files are packed"
                        .to_string(),
                ));
                return selected;
            }
            _ => {}
        }
    }
    let mut kept_text = String::new();
    for rule_text in rules {
        let ast = yara_x_parser::ast::AST::from(rule_text.as_str());
        let Some(rule) = ast.rules().next() else {
            selected
                .excluded
                .push(exclude("", "a rule could not be read".to_string()));
            continue;
        };
        let name = rule.identifier.name.to_string();
        if source.denied.contains(&name) {
            selected.excluded.push(exclude(
                &name,
                "left out on purpose: it fired on known-good files".to_string(),
            ));
            continue;
        }
        let meta = |key: &str| -> Option<String> {
            rule.meta.as_ref()?.iter().find_map(|entry| {
                if !entry.identifier.name.eq_ignore_ascii_case(key) {
                    return None;
                }
                match &entry.value {
                    yara_x_parser::ast::MetaValue::String((text, _)) => Some(text.to_string()),
                    _ => None,
                }
            })
        };
        let written = meta("license")
            .or_else(|| meta("licence"))
            .or_else(|| licence_meta(rule));
        let licence = match (&written, &file_licence) {
            (Some(text), _) => licence_id(text),
            (None, LicenceOrigin::Repository(text)) => licence_id(text),
            (None, LicenceOrigin::PerRule) => None,
        };
        let Some(licence) = licence else {
            let reason = match (written, &stated) {
                (Some(text), _) => format!("licence not recognised: {text}"),
                (None, Some(text)) => format!("the file states a licence not recognised: {text}"),
                (None, None) => "no licence".to_string(),
            };
            selected.excluded.push(exclude(&name, reason));
            continue;
        };
        if !allowed.contains(&licence) {
            selected.excluded.push(exclude(
                &name,
                format!("licence not allowed here: {licence}"),
            ));
            continue;
        }
        kept_text.push_str(&rule_text);
        kept_text.push('\n');
        selected.kept.push(PackedRule {
            origin: source.origin.to_string(),
            file: source.file.to_string(),
            name,
            licence: licence.to_string(),
            author: meta("author"),
        });
    }
    if !selected.kept.is_empty() {
        selected.text = format!("{imports}{kept_text}");
    }
    selected
}

/// A metadata entry whose name ends in "license" or "licence", such as
/// `yarahub_license`.
fn licence_meta(rule: &yara_x_parser::ast::Rule<'_>) -> Option<String> {
    rule.meta.as_ref()?.iter().find_map(|entry| {
        let key = entry.identifier.name.to_ascii_lowercase();
        if !(key.ends_with("license") || key.ends_with("licence")) {
            return None;
        }
        match &entry.value {
            yara_x_parser::ast::MetaValue::String((text, _)) => Some(text.to_string()),
            _ => None,
        }
    })
}

/// A licence stated in the file's comments, outside any rule's metadata:
/// the first recognised one, or else the first line that mentions one.
fn stated_in_comments(text: &str) -> Option<String> {
    let mut first = None;
    for line in text.lines() {
        let trimmed = line.trim_start();
        let Some(comment) = ["//", "/*", "*"]
            .iter()
            .find_map(|marker| trimmed.strip_prefix(marker))
        else {
            continue;
        };
        let lower = comment.to_ascii_lowercase();
        if !lower.contains("licen") || lower.trim_start().starts_with("license =") {
            continue;
        }
        let comment = comment.trim().to_string();
        if licence_id(&comment).is_some() {
            return Some(comment);
        }
        first.get_or_insert(comment);
    }
    first
}

/// The report of one build: what entered the pack and what did not.
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackReport {
    pub kept: Vec<PackedRule>,
    pub excluded: Vec<Excluded>,
}

/// Selects, compiles and signs. A file whose kept rules do not compile
/// alone (a rule it needs was left out, say) is left out whole.
pub fn build_pack(
    sources: &[SourceFile<'_>],
    allowed: &[&str],
    version: u64,
    secret: &[u8; 32],
) -> Result<(Vec<u8>, PackReport), String> {
    let mut report = PackReport::default();
    let mut texts = Vec::new();
    for source in sources {
        let selected = select_rules(source, allowed);
        report.excluded.extend(selected.excluded);
        if selected.kept.is_empty() {
            continue;
        }
        let alone = Engine::compile(&[RuleSource {
            namespace: source.origin,
            text: &selected.text,
        }]);
        if let Err(error) = alone {
            for rule in selected.kept {
                report.excluded.push(Excluded {
                    origin: rule.origin,
                    file: rule.file,
                    name: rule.name,
                    reason: format!("its file does not compile once filtered: {error}"),
                });
            }
            continue;
        }
        texts.push((source.origin, selected.text));
        report.kept.extend(selected.kept);
    }
    if report.kept.is_empty() {
        return Err("no rule can enter the pack".to_string());
    }
    let engine = Engine::compile(
        &texts
            .iter()
            .map(|(origin, text)| RuleSource {
                namespace: origin,
                text,
            })
            .collect::<Vec<_>>(),
    )?;
    let compiled = engine.to_bytes()?;
    let manifest = PackManifest {
        format: PACK_FORMAT,
        version,
        compiled: hex(&sha2::Sha256::digest(&compiled)),
        rules: report.kept.clone(),
    };
    let manifest = serde_json::to_vec(&manifest).map_err(|error| error.to_string())?;
    let length = u32::try_from(manifest.len()).map_err(|_| "manifest too large".to_string())?;
    let mut bytes = MAGIC.to_vec();
    bytes.extend_from_slice(&length.to_le_bytes());
    bytes.extend_from_slice(&manifest);
    bytes.extend_from_slice(&compiled);
    let signature = SigningKey::from_bytes(secret).sign(&bytes);
    bytes.extend_from_slice(&signature.to_bytes());
    Ok((bytes, report))
}

/// The public key matching a secret, to embed in the program.
/// The key the product checks rule packs against. This is the development
/// key, whose secret is in `xtask`: anyone can sign with it. It is replaced
/// by the release key before any release (step 8); a test in `xtask` fails
/// until then if they ever differ unnoticed.
pub const PACK_PUBLIC_KEY: [u8; 32] = [
    0xdb, 0x99, 0x5f, 0xe2, 0x51, 0x69, 0xd1, 0x41, 0xca, 0xb9, 0xbb, 0xba, 0x92, 0xba, 0xa0, 0x1f,
    0x9f, 0x2e, 0x1e, 0xce, 0x7d, 0xf4, 0xcb, 0x2a, 0xc0, 0x51, 0x90, 0xf3, 0x7f, 0xcc, 0x1f, 0x9d,
];

pub fn public_key(secret: &[u8; 32]) -> [u8; 32] {
    SigningKey::from_bytes(secret).verifying_key().to_bytes()
}

/// Opens a pack: signature, hash, then version, in that order.
pub fn open_pack(
    bytes: &[u8],
    public: &[u8; 32],
    in_use: Option<u64>,
) -> Result<(PackManifest, Engine), String> {
    let key = VerifyingKey::from_bytes(public).map_err(|error| error.to_string())?;
    let split = bytes
        .len()
        .checked_sub(64)
        .ok_or_else(|| "too short to be a pack".to_string())?;
    let (signed, signature) = bytes.split_at(split);
    let signature = Signature::from_slice(signature).map_err(|error| error.to_string())?;
    key.verify_strict(signed, &signature)
        .map_err(|_| "the signature does not match: the pack is refused".to_string())?;
    let rest = signed
        .strip_prefix(MAGIC)
        .ok_or_else(|| "not a rule pack".to_string())?;
    let (length, rest) = rest
        .split_first_chunk::<4>()
        .ok_or_else(|| "truncated pack".to_string())?;
    let length = u32::from_le_bytes(*length) as usize;
    if rest.len() < length {
        return Err("truncated pack".to_string());
    }
    let (manifest, compiled) = rest.split_at(length);
    let manifest: PackManifest =
        serde_json::from_slice(manifest).map_err(|error| error.to_string())?;
    if manifest.format != PACK_FORMAT {
        return Err(format!(
            "pack format {} is not {PACK_FORMAT}",
            manifest.format
        ));
    }
    if hex(&sha2::Sha256::digest(compiled)) != manifest.compiled {
        return Err("the compiled rules do not match the manifest".to_string());
    }
    if let Some(in_use) = in_use
        && manifest.version < in_use
    {
        return Err(format!(
            "pack version {} is older than the one in use ({in_use}): refused",
            manifest.version
        ));
    }
    let engine = Engine::from_bytes(compiled)?;
    Ok((manifest, engine))
}

/// Checks `pack` against the pack in use, then puts it in use; the old one
/// is kept to go back to. Returns the new manifest.
pub fn install_pack(
    folder: &std::path::Path,
    pack: &[u8],
    public: &[u8; 32],
) -> Result<PackManifest, String> {
    let in_use = match base::stored_packs(folder)?.current {
        Some(current) => Some(open_pack(&current, public, None)?.0.version),
        None => None,
    };
    let (manifest, _) = open_pack(pack, public, in_use)?;
    base::store_pack(folder, pack)?;
    Ok(manifest)
}

/// Goes back to the previous pack, which must still carry a valid
/// signature. Going back is the one time an older version is accepted.
pub fn roll_back_pack(folder: &std::path::Path, public: &[u8; 32]) -> Result<PackManifest, String> {
    let previous = base::stored_packs(folder)?.previous;
    let previous =
        previous.ok_or_else(|| "there is no previous rule pack to go back to".to_string())?;
    let (manifest, _) = open_pack(&previous, public, None)?;
    base::swap_packs(folder)?;
    Ok(manifest)
}

/// The pack in use, checked.
pub fn load_pack(
    folder: &std::path::Path,
    public: &[u8; 32],
) -> Result<Option<(PackManifest, Engine)>, String> {
    match base::stored_packs(folder)?.current {
        Some(current) => open_pack(&current, public, None).map(Some),
        None => Ok(None),
    }
}

/// A network channel never trusts a writable pack signed by the development key.
/// The bundle remains pinned and is never modified by a download.
pub fn desktop_pack(folder: &std::path::Path) -> Result<Option<(PackManifest, Engine)>, String> {
    let baseline = bundled_pack()?;
    if let Some(key) = crate::updates::public_key() {
        return crate::updates::active(folder, &key, baseline);
    }
    if baseline.is_some() || option_env!("ARKWREN_RULES_PUBLIC_KEY").is_some() {
        return Ok(baseline);
    }
    load_pack(folder, &PACK_PUBLIC_KEY)
}

pub(crate) fn bundled_pack() -> Result<Option<(PackManifest, Engine)>, String> {
    let Some(pin) = option_env!("ARKWREN_PACK_SHA256") else {
        return Ok(None);
    };
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let resources = exe
        .parent()
        .and_then(std::path::Path::parent)
        .ok_or("missing bundle")?
        .join("Resources");
    let path = resources.join("main.pack");
    let meta = std::fs::symlink_metadata(&path).map_err(|e| e.to_string())?;
    if !meta.is_file() || meta.len() > 128 * 1024 * 1024 {
        return Err("invalid rule resource".into());
    }
    let bytes = std::fs::read(path).map_err(|e| e.to_string())?;
    open_pinned(&bytes, pin).map(Some)
}
fn open_pinned(bytes: &[u8], pin: &str) -> Result<(PackManifest, Engine), String> {
    if hex(&sha2::Sha256::digest(bytes)) != pin {
        return Err("rule resource changed".into());
    }
    let (manifest, engine) = open_pack(bytes, &PACK_PUBLIC_KEY, None)?;
    if manifest.rules.is_empty() {
        return Err("empty rule pack".into());
    }
    Ok((manifest, engine))
}

#[cfg(test)]
mod resource_tests {
    #[test]
    fn mismatched_resource_fails_before_deserialization() {
        let bytes = b"not a trusted pack";
        assert!(matches!(super::open_pinned(bytes,""),Err(s) if s=="rule resource changed"));
    }
}
