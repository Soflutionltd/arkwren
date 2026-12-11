use crate::safety::logical::{LogicalPath, OsKind, same_component, same_path, strictly_inside};

/// Bare roots and operating-system trees.
/// Sources: Apple's file-system layout, Microsoft's documented system directories
/// and reserved device names, and the Filesystem Hierarchy Standard.
pub fn is_denied(path: &LogicalPath, home: &LogicalPath) -> bool {
    if !path.absolute || path.lexical_fault() {
        return false;
    }
    if path.components.is_empty() || same_path(path, home) {
        return true;
    }
    exact_denied(path)
        || prefix_denied(path)
        || bare_home_child(path, home)
        || is_foreign_profile(path, home)
}

pub fn is_foreign_profile(path: &LogicalPath, home: &LogicalPath) -> bool {
    if !path.absolute || path.lexical_fault() {
        return false;
    }
    let under_profiles =
        has_prefix(path, &["Users"]) || (path.os == OsKind::Linux && has_prefix(path, &["home"]));
    if !under_profiles || path.components.len() < 2 {
        return false;
    }
    !same_path(path, home) && !strictly_inside(home, path)
}

pub fn is_sensitive(path: &LogicalPath, home: &LogicalPath) -> bool {
    if path
        .components
        .iter()
        .any(|component| same_component(path.os, component, b".git"))
    {
        return true;
    }
    if final_name_is_sensitive(path) {
        return true;
    }
    if !strictly_inside(home, path) {
        return false;
    }
    let relative = &path.components[home.components.len()..];
    sensitive_relative(path.os, relative)
}

pub fn scope_can_grant(scope: &LogicalPath, home: &LogicalPath) -> bool {
    scope.absolute
        && !scope.lexical_fault()
        && !scope.components.is_empty()
        && !is_denied(scope, home)
        && !is_sensitive(scope, home)
}

fn exact_denied(path: &LogicalPath) -> bool {
    let names: &[&[&str]] = match path.os {
        OsKind::Macos => &[
            &["Applications"],
            &["Library"],
            &["Users"],
            &["Volumes"],
            &["System"],
            &["private"],
            &["opt"],
            &["cores"],
            &["home"],
            &["tmp"],
            &["var"],
            &["bin"],
            &["sbin"],
            &["usr"],
            &["dev"],
            &["etc"],
            &["boot"],
            &["proc"],
            &["sys"],
            &["run"],
        ],
        OsKind::Linux => &[
            &["bin"],
            &["sbin"],
            &["usr"],
            &["lib"],
            &["lib64"],
            &["boot"],
            &["etc"],
            &["dev"],
            &["proc"],
            &["sys"],
            &["root"],
            &["run"],
            &["home"],
            &["tmp"],
            &["var"],
            &["opt"],
            &["mnt"],
            &["media"],
            &["srv"],
        ],
        OsKind::Windows => &[
            &["Windows"],
            &["Users"],
            &["Program Files"],
            &["Program Files (x86)"],
            &["ProgramData"],
            &["$Recycle.Bin"],
            &["System Volume Information"],
        ],
    };
    names.iter().any(|parts| has_components(path, parts))
}

fn prefix_denied(path: &LogicalPath) -> bool {
    let names: &[&[&str]] = match path.os {
        OsKind::Macos => &[
            &["System"],
            &["bin"],
            &["sbin"],
            &["usr"],
            &["dev"],
            &["etc"],
            &["boot"],
            &["proc"],
            &["sys"],
            &["run"],
            &["cores"],
            &["private", "etc"],
            &["private", "var", "db"],
            &["private", "var", "root"],
            &["var", "db"],
            &["var", "root"],
            &["Volumes"],
            &["Applications"],
            &["Library", "Preferences"],
            &["Library", "Keychains"],
            &["Library", "LaunchDaemons"],
            &["Library", "LaunchAgents"],
            &["Library", "Extensions"],
            &["Library", "Security"],
        ],
        OsKind::Linux => &[
            &["bin"],
            &["sbin"],
            &["usr"],
            &["lib"],
            &["lib64"],
            &["boot"],
            &["etc"],
            &["dev"],
            &["proc"],
            &["sys"],
            &["root"],
            &["run"],
            &["var", "lib"],
            &["var", "log"],
            &["var", "db"],
        ],
        OsKind::Windows => &[
            &["Windows"],
            &["Program Files"],
            &["Program Files (x86)"],
            &["$Recycle.Bin"],
            &["System Volume Information"],
        ],
    };
    names.iter().any(|parts| has_prefix(path, parts))
}

fn bare_home_child(path: &LogicalPath, home: &LogicalPath) -> bool {
    if !strictly_inside(home, path) {
        return false;
    }
    let relative = &path.components[home.components.len()..];
    let names: &[&[&str]] = match path.os {
        OsKind::Macos => &[
            &["Documents"],
            &["Desktop"],
            &["Pictures"],
            &["Movies"],
            &["Music"],
            &["Public"],
            &["Library"],
            &["Library", "Application Support"],
        ],
        OsKind::Linux => &[
            &["Documents"],
            &["Desktop"],
            &["Pictures"],
            &["Videos"],
            &["Music"],
            &["Public"],
            &[".config"],
            &[".cache"],
            &[".local"],
        ],
        OsKind::Windows => &[
            &["Desktop"],
            &["Documents"],
            &["Pictures"],
            &["Videos"],
            &["Music"],
            &["AppData"],
            &["AppData", "Local"],
            &["AppData", "Roaming"],
            &["AppData", "LocalLow"],
        ],
    };
    names
        .iter()
        .any(|parts| relative_exact(path.os, relative, parts))
}

fn sensitive_relative(os: OsKind, relative: &[Vec<u8>]) -> bool {
    let common: &[&[&str]] = &[
        &[".ssh"],
        &[".gnupg"],
        &[".aws"],
        &[".azure"],
        &[".kube"],
        &[".docker"],
        &[".password-store"],
        &[".bitcoin"],
        &[".electrum"],
        &[".thunderbird"],
        &[".mozilla"],
        &[".dropbox"],
        &["Dropbox"],
        &["Nextcloud"],
        &["OneDrive"],
        &[".config", "gcloud"],
        &[".config", "gh"],
        &[".config", "Bitwarden"],
        &[".config", "google-chrome"],
        &[".config", "chromium"],
        &[".config", "microsoft-edge"],
        &[".config", "BraveSoftware"],
        &[".local", "share", "keyrings"],
    ];
    if common
        .iter()
        .any(|parts| relative_prefix(os, relative, parts))
    {
        return true;
    }
    let specific: &[&[&str]] = match os {
        OsKind::Macos => &[
            &["Library", "Keychains"],
            &["Library", "Mail"],
            &["Library", "Messages"],
            &["Library", "Safari"],
            &["Library", "Cookies"],
            &["Library", "Accounts"],
            &["Library", "IdentityServices"],
            &["Library", "HomeKit"],
            &["Library", "Mobile Documents"],
            &["Library", "CloudStorage"],
            &["Library", "Photos"],
            &["Library", "Group Containers"],
            &["Library", "Application Support", "AddressBook"],
            &["Library", "Application Support", "1Password"],
            &["Library", "Application Support", "Bitwarden"],
            &["Library", "Application Support", "MobileSync"],
            &["Library", "Application Support", "Bitcoin"],
            &["Pictures", "Photos Library.photoslibrary"],
        ],
        OsKind::Windows => &[
            &["AppData", "Local", "Microsoft", "Credentials"],
            &["AppData", "Local", "Microsoft", "Vault"],
            &["AppData", "Roaming", "Microsoft", "Credentials"],
            &["AppData", "Roaming", "Microsoft", "Protect"],
            &["AppData", "Roaming", "Microsoft", "Vault"],
            &["AppData", "Local", "Microsoft", "Windows", "FileHistory"],
            &["AppData", "Roaming", "Thunderbird"],
            &["AppData", "Roaming", "Mozilla"],
        ],
        OsKind::Linux => &[],
    };
    specific
        .iter()
        .any(|parts| relative_prefix(os, relative, parts))
}

fn final_name_is_sensitive(path: &LogicalPath) -> bool {
    let Some(last) = path.components.last() else {
        return false;
    };
    const NAMES: &[&[u8]] = &[
        b"id_rsa",
        b"id_ed25519",
        b"id_ecdsa",
        b"id_dsa",
        b".netrc",
        b"cookies.sqlite",
        b"logins.json",
        b"key4.db",
        b"cert9.db",
        b"Login Data",
        b"Cookies",
        b"Web Data",
        b"NTUSER.DAT",
        b"UsrClass.dat",
    ];
    NAMES.iter().any(|name| same_component(path.os, last, name))
}

fn has_components(path: &LogicalPath, parts: &[&str]) -> bool {
    path.components.len() == parts.len() && has_prefix(path, parts)
}

fn has_prefix(path: &LogicalPath, parts: &[&str]) -> bool {
    path.components.len() >= parts.len()
        && path
            .components
            .iter()
            .zip(parts)
            .all(|(component, expected)| same_component(path.os, component, expected.as_bytes()))
}

fn relative_prefix(os: OsKind, relative: &[Vec<u8>], parts: &[&str]) -> bool {
    relative.len() >= parts.len()
        && relative
            .iter()
            .zip(parts)
            .all(|(component, expected)| same_component(os, component, expected.as_bytes()))
}

fn relative_exact(os: OsKind, relative: &[Vec<u8>], parts: &[&str]) -> bool {
    relative.len() == parts.len() && relative_prefix(os, relative, parts)
}
