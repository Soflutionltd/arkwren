//! The rule pack: licence filter rule by rule, signature, hash and version.

use std::sync::atomic::AtomicBool;

use security::{
    ALLOWED_IN_MAIN_PACK, LicenceOrigin, SourceFile, build_pack, licence_id, open_pack, public_key,
    select_rules,
};

/// A fixed key for tests only; the real key never enters the repository.
const TEST_SECRET: [u8; 32] = [7; 32];

const PER_RULE: &str = r#"
import "math"

rule Kept_CC0 {
    meta:
        author = "Someone"
        license = "CC0 1.0"
    strings:
        $a = "kept-cc0-marker"
    condition:
        $a
}

rule Dropped_NoLicence {
    strings:
        $a = "no-licence-marker"
    condition:
        $a
}

rule Dropped_NonCommercial {
    meta:
        license = "CC BY-NC 4.0"
    strings:
        $a = "nc-marker"
    condition:
        $a
}

rule Kept_Math {
    meta:
        license = "CC-BY-4.0"
    condition:
        math.entropy(0, filesize) >= 0 and filesize == 12345678
}
"#;

const REPOSITORY_WIDE: &str = r#"
rule Repo_Rule {
    meta:
        author = "Repo author"
    strings:
        $a = "repo-marker"
    condition:
        $a
}

rule Repo_Rule_Own_Licence {
    meta:
        license = "GPL-3.0"
    strings:
        $a = "gpl-marker"
    condition:
        $a
}
"#;

fn sources() -> Vec<SourceFile<'static>> {
    vec![
        SourceFile {
            origin: "yaraify",
            file: "per-rule.yar",
            text: PER_RULE,
            licence: LicenceOrigin::PerRule,
            denied: &[],
        },
        SourceFile {
            origin: "reversinglabs",
            file: "repo.yar",
            text: REPOSITORY_WIDE,
            licence: LicenceOrigin::Repository("MIT".to_string()),
            denied: &[],
        },
    ]
}

#[test]
fn licences_are_recognised_strictly() {
    assert_eq!(licence_id("MIT"), Some("MIT"));
    assert_eq!(licence_id("MIT License"), Some("MIT"));
    assert_eq!(licence_id("CC0 1.0"), Some("CC0-1.0"));
    assert_eq!(licence_id("CC BY 4.0"), Some("CC-BY-4.0"));
    assert_eq!(
        licence_id(
            "Detection Rule License 1.1 https://github.com/example/rules/blob/master/LICENSE"
        ),
        Some("DRL-1.1")
    );
    assert_eq!(licence_id("Elastic License v2"), Some("Elastic-2.0"));
    assert_eq!(
        licence_id("Licensed under the Apache License, Version 2.0 (the \"License\");"),
        Some("Apache-2.0")
    );
    for refused in [
        "CC BY-NC 4.0",
        "CC BY-SA 4.0",
        "CC BY-NC-SA 4.0",
        "https://creativecommons.org/licenses/by-nc/4.0/",
        "GPL-3.0",
        "LGPL",
        "unknown",
        "",
        "TLP:WHITE",
        "license as follows:",
    ] {
        assert_eq!(licence_id(refused), None, "{refused}");
    }
}

#[test]
fn each_rule_is_kept_or_left_out_by_its_own_licence() {
    let all = sources();
    let selected = select_rules(&all[0], ALLOWED_IN_MAIN_PACK);
    let kept: Vec<&str> = selected
        .kept
        .iter()
        .map(|rule| rule.name.as_str())
        .collect();
    assert_eq!(kept, ["Kept_CC0", "Kept_Math"]);
    assert_eq!(selected.kept[0].author.as_deref(), Some("Someone"));
    assert_eq!(selected.kept[0].licence, "CC0-1.0");
    let left: Vec<(&str, &str)> = selected
        .excluded
        .iter()
        .map(|rule| (rule.name.as_str(), rule.reason.as_str()))
        .collect();
    assert_eq!(left[0], ("Dropped_NoLicence", "no licence"));
    assert!(left[1].1.starts_with("licence not recognised"), "{left:?}");
    assert!(selected.text.starts_with("import \"math\""));
    let repository = select_rules(&all[1], ALLOWED_IN_MAIN_PACK);
    let kept: Vec<&str> = repository
        .kept
        .iter()
        .map(|rule| rule.name.as_str())
        .collect();
    assert_eq!(
        kept,
        ["Repo_Rule"],
        "a rule's own licence overrides the repository"
    );
    let elastic_only = select_rules(&all[1], &["Elastic-2.0"]);
    assert!(elastic_only.kept.is_empty());
    assert!(
        elastic_only.excluded[0]
            .reason
            .contains("not allowed here: MIT")
    );
}

#[test]
fn a_signed_pack_opens_and_detects() {
    let (bytes, report) =
        build_pack(&sources(), ALLOWED_IN_MAIN_PACK, 3, &TEST_SECRET).expect("build");
    assert_eq!(report.kept.len(), 3);
    assert_eq!(report.excluded.len(), 3);
    let public = public_key(&TEST_SECRET);
    let (manifest, engine) = open_pack(&bytes, &public, Some(2)).expect("open");
    assert_eq!(manifest.version, 3);
    assert_eq!(manifest.rules, report.kept);
    let folder = std::env::temp_dir().join(format!("arkwren-pack-{}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("folder");
    let sample = folder.join("sample.txt");
    std::fs::write(&sample, b"xx kept-cc0-marker xx no-licence-marker").expect("write");
    let results = security::scan_files(
        &engine,
        std::slice::from_ref(&sample),
        security::ScanLimits::default(),
        &AtomicBool::new(false),
    );
    let _ = std::fs::remove_dir_all(&folder);
    let security::Verdict::Detected(found) = &results[0].1 else {
        panic!("{results:?}");
    };
    let names: Vec<&str> = found
        .iter()
        .map(|detection| detection.rule.as_str())
        .collect();
    assert_eq!(names, ["Kept_CC0"], "left-out rules are not in the pack");
    assert_eq!(found[0].namespace, "yaraify");
    assert_eq!(found[0].author.as_deref(), Some("Someone"));
}

#[test]
fn a_changed_wrongly_signed_or_older_pack_is_refused() {
    let public = public_key(&TEST_SECRET);
    let (bytes, _) = build_pack(&sources(), ALLOWED_IN_MAIN_PACK, 5, &TEST_SECRET).expect("build");
    for at in [0, 30, bytes.len() / 2, bytes.len() - 70, bytes.len() - 1] {
        let mut changed = bytes.clone();
        changed[at] ^= 1;
        assert!(open_pack(&changed, &public, None).is_err(), "byte {at}");
    }
    let other = public_key(&[9; 32]);
    let error = open_pack(&bytes, &other, None).expect_err("other key");
    assert!(error.contains("signature"), "{error}");
    let error = open_pack(&bytes, &public, Some(6)).expect_err("older");
    assert!(error.contains("older"), "{error}");
    assert!(
        open_pack(&bytes, &public, Some(5)).is_ok(),
        "the same version reopens"
    );
    assert!(open_pack(&bytes[..40], &public, None).is_err());
    assert!(open_pack(b"", &public, None).is_err());
}

#[test]
fn a_file_broken_by_the_filter_is_left_out_whole() {
    let needs = r#"
private rule Helper {
    strings:
        $a = "helper"
    condition:
        $a
}

rule Uses_Helper {
    meta:
        license = "MIT"
    condition:
        Helper
}
"#;
    let source = SourceFile {
        origin: "test",
        file: "needs.yar",
        text: needs,
        licence: LicenceOrigin::PerRule,
        denied: &[],
    };
    let built = build_pack(&[source], ALLOWED_IN_MAIN_PACK, 1, &TEST_SECRET);
    assert_eq!(
        built.expect_err("nothing left"),
        "no rule can enter the pack"
    );
}

#[test]
fn installing_keeps_the_previous_pack_and_refuses_going_backwards() {
    let folder = std::env::temp_dir().join(format!("arkwren-pack-store-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&folder);
    let public = public_key(&TEST_SECRET);
    let build = |version| {
        build_pack(&sources(), ALLOWED_IN_MAIN_PACK, version, &TEST_SECRET)
            .expect("build")
            .0
    };
    assert!(
        security::load_pack(&folder, &public)
            .expect("empty")
            .is_none()
    );
    assert!(security::roll_back_pack(&folder, &public).is_err());
    assert_eq!(
        security::install_pack(&folder, &build(1), &public)
            .expect("v1")
            .version,
        1
    );
    assert_eq!(
        security::install_pack(&folder, &build(2), &public)
            .expect("v2")
            .version,
        2
    );
    let error = security::install_pack(&folder, &build(1), &public).expect_err("older");
    assert!(error.contains("older"), "{error}");
    let mut forged = build(9);
    let last = forged.len() - 1;
    forged[last] ^= 1;
    assert!(security::install_pack(&folder, &forged, &public).is_err());
    let (manifest, _) = security::load_pack(&folder, &public)
        .expect("load")
        .expect("some");
    assert_eq!(manifest.version, 2, "a refused pack changes nothing");
    assert_eq!(
        security::roll_back_pack(&folder, &public)
            .expect("back")
            .version,
        1
    );
    let (manifest, _) = security::load_pack(&folder, &public)
        .expect("load")
        .expect("some");
    assert_eq!(manifest.version, 1);
    assert_eq!(
        security::roll_back_pack(&folder, &public)
            .expect("forward")
            .version,
        2
    );
    let _ = std::fs::remove_dir_all(&folder);
}

#[test]
fn a_licence_in_the_file_header_or_a_prefixed_key_decides() {
    let apache = r#"
/*
 * Licensed under the Apache License, Version 2.0 (the "License");
 */
rule Header_Apache {
    strings:
        $a = "apache-marker"
    condition:
        $a
}
"#;
    let source = SourceFile {
        origin: "repo",
        file: "apache.yar",
        text: apache,
        licence: LicenceOrigin::Repository("DRL 1.1".to_string()),
        denied: &[],
    };
    let selected = select_rules(&source, ALLOWED_IN_MAIN_PACK);
    assert!(selected.kept.is_empty());
    assert!(
        selected.excluded[0].reason.contains("Apache-2.0"),
        "{:?}",
        selected.excluded
    );
    let unknown =
        "// Use of this file is subject to the license as follows:\nrule Odd { condition: true }\n";
    let source = SourceFile {
        origin: "repo",
        file: "odd.yar",
        text: unknown,
        licence: LicenceOrigin::Repository("DRL 1.1".to_string()),
        denied: &[],
    };
    let selected = select_rules(&source, ALLOWED_IN_MAIN_PACK);
    assert!(selected.kept.is_empty());
    assert!(
        selected.excluded[0].reason.starts_with("the file states"),
        "{:?}",
        selected.excluded
    );
    let prefixed = r#"
rule Hub_Cc0 {
    meta:
        yarahub_license = "CC0 1.0"
    strings:
        $a = "hub-marker"
    condition:
        $a
}
rule Hub_Nc {
    meta:
        yarahub_license = "CC BY-NC 4.0"
    strings:
        $a = "hub-nc-marker"
    condition:
        $a
}
"#;
    let source = SourceFile {
        origin: "yaraify",
        file: "hub.yar",
        text: prefixed,
        licence: LicenceOrigin::PerRule,
        denied: &[],
    };
    let selected = select_rules(&source, ALLOWED_IN_MAIN_PACK);
    let kept: Vec<&str> = selected
        .kept
        .iter()
        .map(|rule| rule.name.as_str())
        .collect();
    assert_eq!(kept, ["Hub_Cc0"]);
}

#[test]
fn a_denied_rule_is_left_out_with_its_reason() {
    let denied = vec!["Repo_Rule".to_string()];
    let source = SourceFile {
        origin: "reversinglabs",
        file: "repo.yar",
        text: REPOSITORY_WIDE,
        licence: LicenceOrigin::Repository("MIT".to_string()),
        denied: &denied,
    };
    let selected = select_rules(&source, ALLOWED_IN_MAIN_PACK);
    assert!(selected.kept.is_empty());
    assert_eq!(selected.excluded[0].name, "Repo_Rule");
    assert!(selected.excluded[0].reason.contains("known-good"));
}
