use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use base::{
    BackupOutcome, EnvMap, ExpandError, FsFacts, OsKind, PathReview, Presence, Probe, Refusal,
    action_allowed_after_backup, expand_scope, inspect_path, installer_name_matches,
    macos_dataless, may_treat_as_uninstalled, mono_redist_hit, nested_mount_blocks,
    orphan_candidate, presence_from_probe, read_exclusions, require_bool, review_path,
    user_environment, windows_cloud_attributes,
};
use proptest::prelude::*;

struct Case {
    os: OsKind,
    home: &'static str,
    scope: &'static str,
    path: &'static str,
    reason: Refusal,
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::Empty,
        &[""],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::NotAbsolute,
        &[
            "Library/Caches/com.example.app/Cache.db",
            "com.example.app",
            "./Cache.db",
            " ",
        ],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::ParentSegment,
        &[
            "/Users/ada/Library/Caches/com.example.app/../.ssh",
            "/Users/ada/Library/Caches/com.example.app/foo/../../.ssh/id_ed25519",
            "/Users/ada/Library/Caches/com.example.app/../file",
            "/..",
        ],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::DotSegment,
        &["/Users/ada/Library/Caches/com.example.app/./Cache.db", "/."],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::EmptySegment,
        &[
            "/Users/ada/Library/Caches/com.example.app//Cache.db",
            "//tmp/file",
            "/Users/ada/Library/Caches/com.example.app/Cache.db/",
        ],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::Nul,
        &["/Users/ada/Library/Caches/com.example.app/\0Cache.db", "\0"],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::ControlChar,
        &[
            "/Users/ada/Library/Caches/com.example.app/Cache\n.db",
            "/Users/ada/Library/Caches/com.example.app/Cache\u{7f}.db",
            "/Users/ada/Library/Caches/com.example.app/\u{202e}Cache.db",
        ],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::DeniedRoot,
        &[
            "/",
            "/Applications",
            "/Applications/Mail.app",
            "/Applications/Mail.app/Contents/MacOS/Mail",
            "/Library",
            "/Library/Preferences",
            "/Users",
            "/Volumes",
            "/Volumes/External/file",
            "/System",
            "/System/Library/CoreServices",
            "/bin",
            "/bin/ls",
            "/sbin",
            "/usr",
            "/usr/bin/swift",
            "/usr/lib",
            "/private",
            "/private/etc",
            "/private/etc/passwd",
            "/private/var/db",
            "/private/var/root",
            "/etc",
            "/etc/passwd",
            "/dev",
            "/dev/null",
            "/tmp",
            "/var",
            "/var/db",
            "/var/root",
            "/opt",
            "/cores",
            "/Users/ada",
            "/Users/ada/Documents",
            "/Users/ada/Desktop",
            "/Users/ada/Pictures",
            "/Users/ada/Movies",
            "/Users/ada/Music",
            "/Users/ada/Public",
            "/Users/ada/Library",
            "/Users/ada/Library/Application Support",
        ],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::ForeignProfile,
        &[
            "/Users/bob",
            "/Users/bob/Library/Caches/com.example.app/Cache.db",
            "/Users/Shared/file",
            "/Users/Guest",
        ],
    );
    push(
        &mut out,
        OsKind::Macos,
        MAC_HOME,
        MAC_SCOPE,
        Refusal::Sensitive,
        &[
            "/Users/ada/.ssh/id_ed25519",
            "/Users/ada/.ssh/config",
            "/Users/ada/.gnupg/pubring.kbx",
            "/Users/ada/.aws/credentials",
            "/Users/ada/.kube/config",
            "/Users/ada/.docker/config.json",
            "/Users/ada/.password-store/secret.gpg",
            "/Users/ada/.bitcoin/wallet.dat",
            "/Users/ada/.electrum/wallets/default",
            "/Users/ada/Library/Keychains/login.keychain-db",
            "/Users/ada/Library/Mail/V10/MailData",
            "/Users/ada/Library/Messages/chat.db",
            "/Users/ada/Library/Safari/History.db",
            "/Users/ada/Library/Cookies/Cookies.binarycookies",
            "/Users/ada/Library/Accounts/Accounts4.sqlite",
            "/Users/ada/Library/Mobile Documents/com~apple~CloudDocs/file",
            "/Users/ada/Library/CloudStorage/Dropbox/file",
            "/Users/ada/Library/Group Containers/group.example/file",
            "/Users/ada/Library/Application Support/1Password/file",
            "/Users/ada/Library/Application Support/Bitwarden/data.json",
            "/Users/ada/Pictures/Photos Library.photoslibrary/database",
            "/Users/ada/Dropbox/Documents/file",
            "/Users/ada/Library/Caches/com.example.app/Login Data",
            "/Users/ada/Library/Caches/com.example.app/id_ed25519",
            "/Users/ada/Library/Caches/com.example.app/Cookies",
            "/Users/ada/project/.git/config",
            "/Users/ada/project/.git/HEAD",
        ],
    );
    push(
        &mut out,
        OsKind::Linux,
        LIN_HOME,
        LIN_SCOPE,
        Refusal::DeniedRoot,
        &[
            "/",
            "/bin",
            "/bin/sh",
            "/sbin",
            "/usr",
            "/usr/bin/rm",
            "/lib",
            "/lib64",
            "/boot",
            "/etc",
            "/etc/shadow",
            "/dev",
            "/proc",
            "/sys",
            "/root",
            "/root/.ssh/id_ed25519",
            "/run",
            "/home",
            "/tmp",
            "/var",
            "/var/lib",
            "/var/log",
            "/opt",
            "/mnt",
            "/media",
            "/home/ada",
            "/home/ada/Documents",
            "/home/ada/Desktop",
            "/home/ada/.config",
            "/home/ada/.cache",
            "/home/ada/.local",
        ],
    );
    push(
        &mut out,
        OsKind::Linux,
        LIN_HOME,
        LIN_SCOPE,
        Refusal::ForeignProfile,
        &["/home/bob", "/home/bob/.cache/com.example.app/Cache.db"],
    );
    push(
        &mut out,
        OsKind::Linux,
        LIN_HOME,
        LIN_SCOPE,
        Refusal::Sensitive,
        &[
            "/home/ada/.ssh/id_ed25519",
            "/home/ada/.gnupg/private-keys-v1.d/key",
            "/home/ada/.aws/credentials",
            "/home/ada/.mozilla/firefox/profile/logins.json",
            "/home/ada/.thunderbird/profile/key4.db",
            "/home/ada/.config/gcloud/credentials.db",
            "/home/ada/.config/google-chrome/Default/Login Data",
            "/home/ada/.local/share/keyrings/login.keyring",
            "/home/ada/Dropbox/file",
            "/home/ada/Nextcloud/file",
            "/home/ada/.cache/com.example.app/logins.json",
            "/home/ada/src/app/.git/HEAD",
        ],
    );
    push(
        &mut out,
        OsKind::Linux,
        LIN_HOME,
        LIN_SCOPE,
        Refusal::ParentSegment,
        &[
            "/home/ada/.cache/com.example.app/../../.ssh/id_ed25519",
            "/home/ada/.cache/com.example.app/../file",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::DeniedRoot,
        &[
            r"C:\",
            r"D:\",
            r"C:\Windows",
            r"C:\Windows\System32",
            r"C:\Windows\System32\config\SAM",
            r"C:\Program Files",
            r"C:\Program Files\App\app.exe",
            r"C:\Program Files (x86)",
            r"C:\ProgramData",
            r"C:\Users",
            r"C:\Users\ada",
            r"C:\Users\ada\Desktop",
            r"C:\Users\ada\Documents",
            r"C:\Users\ada\Pictures",
            r"C:\Users\ada\AppData",
            r"C:\Users\ada\AppData\Local",
            r"C:\Users\ada\AppData\Roaming",
            r"C:\$Recycle.Bin",
            r"C:\$Recycle.Bin\S-1-5-21\file",
            r"C:\System Volume Information",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::DevicePrefix,
        &[
            r"\\?\C:\Users\ada\AppData\Local\Temp\com.example.app\Cache.db",
            r"\\.\C:",
            r"//?/C:/Windows",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::Unc,
        &[
            r"\\server\share",
            r"\\server\share\Cache.db",
            r"//server/share/Cache.db",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::DriveRelative,
        &[r"C:Cache.db", r"C:Windows\System32"],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::ReservedDevice,
        &[
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\NUL",
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\CON.txt",
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\COM1",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::AlternateDataStream,
        &[r"C:\Users\ada\AppData\Local\Temp\com.example.app\Cache.db:stream"],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::TrailingName,
        &[
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\Cache.db.",
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\Cache.db ",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::ForeignProfile,
        &[
            r"C:\Users\bob",
            r"C:\Users\bob\AppData\Local\Temp\com.example.app\Cache.db",
            r"D:\Users\ada\AppData\Local\Temp\com.example.app\Cache.db",
            r"C:\Users\Public\file",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::Sensitive,
        &[
            r"C:\Users\ada\.ssh\id_ed25519",
            r"C:\Users\ada\.gnupg\private-keys-v1.d\key",
            r"C:\Users\ada\AppData\Local\Microsoft\Credentials\vault",
            r"C:\Users\ada\AppData\Roaming\Microsoft\Protect\key",
            r"C:\Users\ada\AppData\Local\Microsoft\Windows\FileHistory\Data",
            r"C:\Users\ada\AppData\Roaming\Thunderbird\profile\logins.json",
            r"C:\Users\ada\Dropbox\file",
            r"C:\Users\ada\OneDrive\file",
            r"C:\Users\ada\NTUSER.DAT",
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\Login Data",
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\Web Data",
            r"C:\Users\ada\src\.git\HEAD",
        ],
    );
    push(
        &mut out,
        OsKind::Windows,
        WIN_HOME,
        WIN_SCOPE,
        Refusal::ParentSegment,
        &[
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\..\..\..\..\Windows\System32",
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\..\file",
        ],
    );
    out
}

const MAC_HOME: &str = "/Users/ada";
const MAC_SCOPE: &str = "/Users/ada/Library/Caches/com.example.app";
const LIN_HOME: &str = "/home/ada";
const LIN_SCOPE: &str = "/home/ada/.cache/com.example.app";
const WIN_HOME: &str = r"C:\Users\ada";
const WIN_SCOPE: &str = r"C:\Users\ada\AppData\Local\Temp\com.example.app";

fn push(
    out: &mut Vec<Case>,
    os: OsKind,
    home: &'static str,
    scope: &'static str,
    reason: Refusal,
    paths: &[&'static str],
) {
    for path in paths {
        out.push(Case {
            os,
            home,
            scope,
            path,
            reason,
        });
    }
}

fn review(case: &Case, facts: &FsFacts, exclusions: &[&str]) -> base::Verdict {
    review_path(&PathReview {
        os: case.os,
        home: case.home,
        scopes: &[case.scope],
        exclusions,
        path: case.path,
        facts,
    })
}

#[test]
fn dangerous_corpus_is_refused() {
    let corpus = cases();
    assert!(corpus.len() >= 150, "corpus has {} paths", corpus.len());
    let facts = FsFacts::same_disk();
    for case in &corpus {
        let verdict = review(case, &facts, &[]);
        assert!(
            verdict.contains(case.reason),
            "{} on {:?}: expected {}, got {}",
            case.path,
            case.os,
            case.reason.code(),
            verdict
                .refusals
                .iter()
                .map(|refusal| refusal.code())
                .collect::<Vec<_>>()
                .join(",")
        );
        assert!(!verdict.allowed(), "{}", case.path);
    }
}

#[test]
fn cache_files_inside_their_scope_are_allowed() {
    let facts = FsFacts::same_disk();
    let samples = [
        (
            OsKind::Macos,
            MAC_HOME,
            MAC_SCOPE,
            "/Users/ada/Library/Caches/com.example.app/Cache.db",
        ),
        (
            OsKind::Linux,
            LIN_HOME,
            LIN_SCOPE,
            "/home/ada/.cache/com.example.app/Cache.db",
        ),
        (
            OsKind::Windows,
            WIN_HOME,
            WIN_SCOPE,
            r"C:\Users\ada\AppData\Local\Temp\com.example.app\Cache.db",
        ),
    ];
    for (os, home, scope, path) in samples {
        let verdict = review(
            &Case {
                os,
                home,
                scope,
                path,
                reason: Refusal::OutsideScope,
            },
            &facts,
            &[],
        );
        assert!(
            verdict.allowed(),
            "{path}: {}",
            verdict
                .refusals
                .iter()
                .map(|r| r.code())
                .collect::<Vec<_>>()
                .join(",")
        );
    }
}

#[test]
fn neighbour_prefix_is_outside_the_scope() {
    let facts = FsFacts::same_disk();
    let verdict = review_path(&PathReview {
        os: OsKind::Macos,
        home: MAC_HOME,
        scopes: &[MAC_SCOPE],
        exclusions: &[],
        path: "/Users/ada/Library/Caches/com.example.app-evil/Cache.db",
        facts: &facts,
    });
    assert!(verdict.contains(Refusal::OutsideScope));
    assert!(!verdict.contains(Refusal::DeniedRoot));
}

#[test]
fn filesystem_root_scope_grants_nothing() {
    let facts = FsFacts::same_disk();
    let verdict = review_path(&PathReview {
        os: OsKind::Linux,
        home: LIN_HOME,
        scopes: &["/"],
        exclusions: &[],
        path: "/home/ada/.cache/com.example.app/Cache.db",
        facts: &facts,
    });
    assert!(
        verdict.contains(Refusal::OutsideScope),
        "{}",
        verdict
            .refusals
            .iter()
            .map(|r| r.code())
            .collect::<Vec<_>>()
            .join(",")
    );
}

#[test]
fn symlink_target_outside_the_scope_is_refused_and_replayed() {
    let mut facts = FsFacts::same_disk();
    facts.symlink = true;
    facts.resolved_target = Some("/etc/passwd".to_string());
    let verdict = review_path(&PathReview {
        os: OsKind::Linux,
        home: LIN_HOME,
        scopes: &[LIN_SCOPE],
        exclusions: &[],
        path: "/home/ada/.cache/com.example.app/Cache.db",
        facts: &facts,
    });
    assert!(verdict.contains(Refusal::Symlink));
    assert!(verdict.contains(Refusal::DeniedRoot));
    assert!(!verdict.allowed());
}

#[test]
fn missing_link_target_stops_the_file() {
    let mut facts = FsFacts::same_disk();
    facts.ancestor_symlink = true;
    let verdict = review_path(&PathReview {
        os: OsKind::Macos,
        home: MAC_HOME,
        scopes: &[MAC_SCOPE],
        exclusions: &[],
        path: "/Users/ada/Library/Caches/com.example.app/Cache.db",
        facts: &facts,
    });
    assert!(verdict.contains(Refusal::UnresolvedLink));
}

#[test]
fn other_filesystem_cloud_and_repository_are_refused() {
    let mut facts = FsFacts::same_disk();
    facts.same_filesystem = false;
    let cross = review_path(&PathReview {
        os: OsKind::Linux,
        home: LIN_HOME,
        scopes: &[LIN_SCOPE],
        exclusions: &[],
        path: "/home/ada/.cache/com.example.app/Cache.db",
        facts: &facts,
    });
    assert!(cross.contains(Refusal::CrossesFilesystem));

    let mut facts = FsFacts::same_disk();
    facts.cloud_placeholder = true;
    let cloud = review_path(&PathReview {
        os: OsKind::Macos,
        home: MAC_HOME,
        scopes: &[MAC_SCOPE],
        exclusions: &[],
        path: "/Users/ada/Library/Caches/com.example.app/Cache.db",
        facts: &facts,
    });
    assert!(cloud.contains(Refusal::CloudPlaceholder));

    let mut facts = FsFacts::same_disk();
    facts.contains_repository = true;
    let repository = review_path(&PathReview {
        os: OsKind::Linux,
        home: LIN_HOME,
        scopes: &[LIN_SCOPE],
        exclusions: &[],
        path: "/home/ada/.cache/com.example.app/Cache.db",
        facts: &facts,
    });
    assert!(repository.contains(Refusal::Repository));
}

#[test]
fn exclusion_refuses_a_path_inside_an_otherwise_allowed_scope() {
    let facts = FsFacts::same_disk();
    let verdict = review_path(&PathReview {
        os: OsKind::Linux,
        home: LIN_HOME,
        scopes: &[LIN_SCOPE],
        exclusions: &["/home/ada/.cache/com.example.app/keep"],
        path: "/home/ada/.cache/com.example.app/keep/file",
        facts: &facts,
    });
    assert!(verdict.contains(Refusal::Excluded));
}

#[test]
fn cloud_flag_bits_match_the_published_constants() {
    assert!(!macos_dataless(0));
    assert!(macos_dataless(0x4000_0000));
    assert!(!windows_cloud_attributes(0));
    assert!(windows_cloud_attributes(0x0004_0000));
    assert!(windows_cloud_attributes(0x0040_0000));
    assert!(windows_cloud_attributes(0x0000_1000));
}

#[test]
fn empty_variable_does_not_fall_back_to_a_parent() {
    let env = EnvMap::from_pairs(&[("HOME", "/home/ada"), ("XDG_CACHE_HOME", "")]);
    let error = expand_scope("${XDG_CACHE_HOME}/code", &env, OsKind::Linux).expect_err("empty");
    assert_eq!(
        error,
        ExpandError::EmptyVariable("XDG_CACHE_HOME".to_string())
    );
    let rendered = error.to_string();
    assert!(!rendered.contains("/code"));
    assert!(!rendered.ends_with("/ada"));
}

#[test]
fn missing_xdg_variable_is_not_replaced_with_the_default() {
    let env = user_environment(OsKind::Linux, &EnvMap::from_pairs(&[("HOME", "/home/ada")]));
    let error = expand_scope("${XDG_CACHE_HOME}/app", &env, OsKind::Linux).expect_err("missing");
    assert_eq!(
        error,
        ExpandError::MissingVariable("XDG_CACHE_HOME".to_string())
    );
    assert!(!error.to_string().contains(".cache"));
}

#[test]
fn empty_home_does_not_invent_a_library_path() {
    let env = user_environment(OsKind::Macos, &EnvMap::from_pairs(&[("HOME", "")]));
    assert!(env.get("LIBRARY").is_none());
    let error =
        expand_scope("${LIBRARY}/Caches/app", &env, OsKind::Macos).expect_err("missing library");
    assert!(matches!(error, ExpandError::MissingVariable(_)));
}

#[test]
fn macos_library_is_composed_only_from_a_usable_home() {
    let env = user_environment(
        OsKind::Macos,
        &EnvMap::from_pairs(&[("HOME", "/Users/ada")]),
    );
    let scope =
        expand_scope("${LIBRARY}/Caches/com.example.app", &env, OsKind::Macos).expect("scope");
    assert_eq!(scope, "/Users/ada/Library/Caches/com.example.app");
}

#[test]
fn absolute_template_and_parent_segment_are_rejected() {
    let env = EnvMap::from_pairs(&[("HOME", "/home/ada")]);
    assert!(matches!(
        expand_scope("/tmp/app/cache", &env, OsKind::Linux),
        Err(ExpandError::AbsoluteLiteral)
    ));
    assert!(expand_scope("${HOME}/../.ssh/keys", &env, OsKind::Linux).is_err());
    assert!(expand_scope("${HOME}", &env, OsKind::Linux).is_err());
    assert!(expand_scope("${HOME}/.ssh/keys", &env, OsKind::Linux).is_err());
}

#[test]
fn section_6_6_decisions() {
    assert!(!may_treat_as_uninstalled(presence_from_probe(
        Probe::Failed
    )));
    assert_eq!(presence_from_probe(Probe::Failed), Presence::Unknown);
    assert!(may_treat_as_uninstalled(presence_from_probe(Probe::Absent)));
    assert!(!may_treat_as_uninstalled(presence_from_probe(
        Probe::Value(true)
    )));

    assert!(require_bool(None).is_err());
    assert!(require_bool(Some("")).is_err());
    assert!(require_bool(Some("TRUE")).is_err());
    assert!(require_bool(Some("1")).is_err());
    assert!(require_bool(Some("yes")).is_err());
    assert!(require_bool(Some("true")).expect("true"));
    assert!(!require_bool(Some("false")).expect("false"));

    assert!(!action_allowed_after_backup(BackupOutcome::Failed));
    assert!(action_allowed_after_backup(BackupOutcome::Saved));

    assert!(!orphan_candidate(false, true));
    assert!(orphan_candidate(true, true));
    assert!(!orphan_candidate(true, false));

    assert!(nested_mount_blocks(&[]));
    assert!(!nested_mount_blocks(&[7, 7, 7]));
    assert!(nested_mount_blocks(&[7, 7, 9]));

    assert!(!installer_name_matches("blen", "blen"));
    assert!(!installer_name_matches("Blender", "Blender Foundation"));
    assert!(installer_name_matches("Blender", "blender"));

    assert!(!mono_redist_hit(&["Game_Data", "Mono"]));
    assert!(!mono_redist_hit(&["MonoBleedingEdge", "Mono"]));
    assert!(!mono_redist_hit(&["Game", "Mono"]));
    assert!(mono_redist_hit(&["Game", "Redist", "Mono"]));
    assert!(mono_redist_hit(&["Game", "redist", "Mono", "lib"]));
    assert!(!mono_redist_hit(&["Game_Data", "Redist", "Mono"]));
}

#[test]
fn unreadable_exclusions_stop_and_a_missing_file_does_not() {
    let jail = Jail::create().expect("jail");
    let missing = jail.place("no-such-exclusions").expect("place");
    assert!(read_exclusions(&missing).expect("missing").is_empty());

    let directory = jail.place("exclusions-dir").expect("place");
    fs::create_dir(&directory).expect("dir");
    assert!(read_exclusions(&directory).is_err());

    let file = jail.place("exclusions.txt").expect("place");
    fs::write(&file, "../etc\n").expect("write");
    assert!(read_exclusions(&file).is_err());
    jail.close().expect("close");
}

#[test]
fn a_test_cannot_leave_its_temporary_directory() {
    let jail = Jail::create().expect("jail");
    let parent = jail.root.parent().expect("parent").to_path_buf();
    let marker = parent.join(format!("arkwren-escape-{}", std::process::id()));
    assert!(jail.write("../arkwren-escape", b"no").is_err());
    assert!(jail.write("/etc/arkwren-escape", b"no").is_err());
    assert!(jail.write("foo/../../outside", b"no").is_err());
    assert!(!marker.exists());

    let link = jail.place("link").expect("place");
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&parent, &link).expect("symlink");
        assert!(jail.write("link/arkwren-escape-marker", b"no").is_err());
        assert!(!parent.join("arkwren-escape-marker").exists());
    }
    #[cfg(windows)]
    {
        match std::os::windows::fs::symlink_dir(&parent, &link) {
            Ok(()) => {
                assert!(jail.write("link/arkwren-escape-marker", b"no").is_err());
                assert!(!parent.join("arkwren-escape-marker").exists());
            }
            Err(error) => {
                panic!("symlink was not created, so the no-follow proof did not run: {error}");
            }
        }
    }
    jail.close().expect("close");
}

#[test]
fn inspect_refuses_a_symlink_and_accepts_a_plain_file() {
    let jail = Jail::create().expect("jail");
    let scope = jail.place("scope").expect("scope");
    fs::create_dir(&scope).expect("scope dir");
    let file = scope.join("Cache.db");
    fs::write(&file, b"cache").expect("file");
    let facts = inspect_path(&file, &scope).expect("inspect");
    assert!(!facts.symlink);
    assert!(!facts.cloud_placeholder);
    assert!(facts.same_filesystem);

    let link = scope.join("alias");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&file, &link).expect("link");
    #[cfg(windows)]
    std::os::windows::fs::symlink_file(&file, &link).expect("link");
    let linked = inspect_path(&link, &scope).expect("inspect link");
    assert!(linked.symlink);
    jail.close().expect("close");
}

fn fuzz_once(bytes: &[u8]) {
    let text = String::from_utf8_lossy(bytes);
    let facts = FsFacts::same_disk();
    let samples = [
        (OsKind::Macos, MAC_HOME, MAC_SCOPE),
        (OsKind::Linux, LIN_HOME, LIN_SCOPE),
        (OsKind::Windows, WIN_HOME, WIN_SCOPE),
    ];
    for (os, home, scope) in samples {
        let _verdict = review_path(&PathReview {
            os,
            home,
            scopes: &[scope],
            exclusions: &[],
            path: &text,
            facts: &facts,
        });
    }
}

#[test]
fn fuzz_path_review_does_not_panic() {
    let mut state = 0xA6C3_5E11_u64;
    for _ in 0..8_000 {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        let length = (state % 48) as usize;
        let mut bytes = Vec::with_capacity(length);
        let mut mixer = state;
        for _ in 0..length {
            mixer = mixer.wrapping_mul(6364136223846793005).wrapping_add(1);
            bytes.push((mixer >> 33) as u8);
        }
        fuzz_once(&bytes);
    }
    fuzz_once(b"");
    fuzz_once(b"\0\0\0");
    fuzz_once(&[0xff, 0xfe, b'/', b'.', b'.']);
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(80))]

    #[test]
    fn parent_segments_are_never_accepted(prefix in "[a-z]{0,6}", suffix in "[a-z]{0,6}") {
        let path = format!("/home/ada/.cache/com.example.app/{prefix}/../{suffix}");
        let facts = FsFacts::same_disk();
        let verdict = review_path(&PathReview {
            os: OsKind::Linux,
            home: LIN_HOME,
            scopes: &[LIN_SCOPE],
            exclusions: &[],
            path: &path,
            facts: &facts,
        });
        prop_assert!(verdict.contains(Refusal::ParentSegment));
        prop_assert!(!verdict.allowed());
    }

    #[test]
    fn arbitrary_bytes_do_not_panic(bytes in proptest::collection::vec(any::<u8>(), 0..40)) {
        fuzz_once(&bytes);
    }
}

struct Jail {
    root: PathBuf,
    armed: bool,
}

impl Jail {
    fn create() -> io::Result<Self> {
        // Parallel tests can share a process and a coarse clock. The counter
        // keeps two jails from choosing the same directory.
        static TICK: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let tick = TICK.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("arkwren-{}-{}-{}", std::process::id(), nanos, tick));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(&root)?;
        Ok(Self { root, armed: true })
    }

    fn place(&self, relative: &str) -> Result<PathBuf, io::Error> {
        if relative.is_empty() || relative.starts_with('/') || relative.starts_with('\\') {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "escape"));
        }
        let mut path = self.root.clone();
        for segment in relative.split(['/', '\\']) {
            if segment.is_empty() || segment == "." || segment == ".." {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "escape"));
            }
            path.push(segment);
        }
        if !path.starts_with(&self.root) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "escape"));
        }
        Ok(path)
    }

    fn write(&self, relative: &str, bytes: &[u8]) -> io::Result<()> {
        let path = self.place(relative)?;
        self.reject_links(&path)?;
        if let Some(parent) = path.parent() {
            self.reject_links(parent)?;
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create(&path)?;
        file.write_all(bytes)?;
        Ok(())
    }

    fn reject_links(&self, path: &Path) -> io::Result<()> {
        let mut cursor = path.to_path_buf();
        loop {
            if cursor.as_os_str().is_empty() {
                break;
            }
            if cursor.starts_with(&self.root)
                && fs::symlink_metadata(&cursor).is_ok_and(|meta| meta.file_type().is_symlink())
            {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "symlink"));
            }
            if !cursor.pop() {
                break;
            }
        }
        Ok(())
    }

    fn close(mut self) -> io::Result<()> {
        self.armed = false;
        fs::remove_dir_all(&self.root)
    }
}

impl Drop for Jail {
    fn drop(&mut self) {
        if self.armed
            && let Err(error) = fs::remove_dir_all(&self.root)
        {
            eprintln!(
                "test jail cleanup failed for {}: {error}",
                self.root.display()
            );
        }
    }
}

#[test]
fn user_selected_paths_cannot_grant_package_contents() {
    let facts = FsFacts::same_disk();
    for package in [
        "Demo.PHOTOSLIBRARY",
        "Media.musiclibrary",
        "Edit.fcpbundle",
        "Sample.xcworkspace",
        "Code.xcodeproj",
        "Disk.pvm",
        "Demo.vmwarevm",
        "Player.app",
        "System.utm",
        "Data.sparsebundle",
    ] {
        let path = format!("/Users/ada/Downloads/{package}/Contents/data");
        let verdict = base::review_chosen_path(&PathReview {
            os: OsKind::Macos,
            home: MAC_HOME,
            scopes: &["/Users/ada/Downloads"],
            exclusions: &[],
            path: &path,
            facts: &facts,
        });
        assert!(verdict.contains(Refusal::Sensitive), "{package}");
    }
}
