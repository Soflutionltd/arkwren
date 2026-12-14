//! Uninstalling in a pretend home inside a test folder.

use std::fs;
use std::path::PathBuf;

use base::{EnvMap, Kept, OsKind, places, uninstall, uninstall_plan};

fn home(name: &str) -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let path = base.join(format!("arkwren-uninstall-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).expect("home");
    path
}

#[test]
fn settings_and_caches_go_and_the_journal_and_restorable_files_stay() {
    let home = home("keeps");
    let mut env = EnvMap::new();
    env.set("HOME", home.display().to_string());
    let places = places(OsKind::Linux, &env).expect("places");
    let settings_dir = places.settings_file.parent().expect("settings folder");
    fs::create_dir_all(settings_dir).expect("settings folder");
    fs::write(&places.settings_file, "{}").expect("settings");
    fs::write(&places.exclusions_file, "").expect("exclusions");
    fs::create_dir_all(places.indexes.join("one")).expect("indexes");
    fs::create_dir_all(&places.rule_packs).expect("packs");
    fs::write(&places.journal, "line\n").expect("journal");
    fs::create_dir_all(&places.vault).expect("vault");
    fs::write(places.vault.join("kept-file"), "restorable").expect("vault file");
    fs::create_dir_all(&places.quarantine).expect("empty quarantine");

    let plan = uninstall_plan(&places);
    assert_eq!(plan.remove.len(), 4, "{plan:?}");
    assert_eq!(
        plan.kept,
        vec![
            (places.journal.clone(), Kept::Journal),
            (places.vault.clone(), Kept::Restorable),
        ]
    );
    assert!(places.settings_file.is_file(), "a plan removes nothing");

    let removed = uninstall(&places, &plan).expect("uninstall");
    assert_eq!(removed, plan.remove);
    assert!(!places.settings_file.exists() && !places.indexes.exists());
    assert!(!settings_dir.exists(), "the empty settings folder goes");
    assert!(
        !places.quarantine.exists(),
        "an empty quarantine folder goes"
    );
    assert_eq!(
        fs::read_to_string(&places.journal).expect("journal"),
        "line\n"
    );
    assert_eq!(
        fs::read_to_string(places.vault.join("kept-file")).expect("vault file"),
        "restorable"
    );
    assert!(uninstall_plan(&places).remove.is_empty());
}

#[test]
fn a_path_outside_the_tools_folders_is_never_removed() {
    let home = home("outside");
    let mut env = EnvMap::new();
    env.set("HOME", home.display().to_string());
    let places = places(OsKind::Linux, &env).expect("places");
    let stranger = home.join("Documents").join("report.txt");
    fs::create_dir_all(stranger.parent().expect("parent")).expect("folder");
    fs::write(&stranger, "mine").expect("file");
    let mut plan = uninstall_plan(&places);
    plan.remove.push(stranger.clone());
    plan.remove.push(places.data_dir.clone());
    assert!(uninstall(&places, &plan).is_err());
    assert_eq!(fs::read_to_string(&stranger).expect("kept"), "mine");
}
