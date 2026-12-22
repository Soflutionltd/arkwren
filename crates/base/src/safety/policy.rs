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

// Packages are single documents even when the file system exposes their contents.
pub(crate) fn document_package(name: &[u8]) -> bool {
    let Some(dot) = name.iter().rposition(|&byte| byte == b'.') else {
        return false;
    };
    [
        "photoslibrary",
        "photolibrary",
        "musiclibrary",
        "imovielibrary",
        "fcpbundle",
        "xcodeproj",
        "xcworkspace",
        "vmwarevm",
        "pvm",
        "utm",
        "sparsebundle",
        "logicx",
        "band",
    ]
    .iter()
    .any(|suffix| name[dot + 1..].eq_ignore_ascii_case(suffix.as_bytes()))
}

pub fn is_sensitive(path: &LogicalPath, home: &LogicalPath) -> bool {
    if path
        .components
        .iter()
        .any(|component| same_component(path.os, component, b".git"))
    {
        return true;
    }
    if path.components.iter().any(|name| document_package(name)) || final_name_is_sensitive(path) {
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
        && !personal_home_folder(scope, home)
}

/// Browser history files that may be proposed, deselected, as privacy
/// traces. Cookies, saved passwords, form data with cards (`Web Data`),
/// bookmarks and sessions are never among them.
pub(crate) const CHROMIUM_TRACES: &[&str] = &[
    "History",
    "History-journal",
    "Visited Links",
    "Top Sites",
    "Top Sites-journal",
    "Shortcuts",
    "Shortcuts-journal",
    "Network Action Predictor",
    "Network Action Predictor-journal",
];
const FIREFOX_TRACES: &[&str] = &["formhistory.sqlite"];

/// Where each browser keeps its profiles, from the home folder.
pub(crate) fn chromium_data_roots(os: OsKind) -> &'static [&'static [&'static str]] {
    match os {
        OsKind::Macos => &[
            &["Library", "Application Support", "Google", "Chrome"],
            &["Library", "Application Support", "Chromium"],
            &["Library", "Application Support", "Microsoft Edge"],
            &[
                "Library",
                "Application Support",
                "BraveSoftware",
                "Brave-Browser",
            ],
            &["Library", "Application Support", "Vivaldi"],
        ],
        OsKind::Linux => &[
            &[".config", "google-chrome"],
            &[".config", "chromium"],
            &[".config", "microsoft-edge"],
            &[".config", "BraveSoftware", "Brave-Browser"],
            &[".config", "vivaldi"],
        ],
        OsKind::Windows => &[
            &["AppData", "Local", "Google", "Chrome", "User Data"],
            &["AppData", "Local", "Chromium", "User Data"],
            &["AppData", "Local", "Microsoft", "Edge", "User Data"],
            &[
                "AppData",
                "Local",
                "BraveSoftware",
                "Brave-Browser",
                "User Data",
            ],
            &["AppData", "Local", "Vivaldi", "User Data"],
        ],
    }
}

pub(crate) fn firefox_profiles_root(os: OsKind) -> &'static [&'static str] {
    match os {
        OsKind::Macos => &["Library", "Application Support", "Firefox", "Profiles"],
        OsKind::Linux => &[".mozilla", "firefox"],
        OsKind::Windows => &["AppData", "Roaming", "Mozilla", "Firefox", "Profiles"],
    }
}

/// True only for a history file directly in a browser profile: a Chromium
/// profile (`Default`, `Profile N`, `Guest Profile`) under a known data
/// folder, or a Firefox profile folder.
pub fn trace_file(path: &LogicalPath, home: &LogicalPath) -> bool {
    if !path.absolute || path.lexical_fault() || !strictly_inside(home, path) {
        return false;
    }
    let relative = &path.components[home.components.len()..];
    let Some((name, folders)) = relative.split_last() else {
        return false;
    };
    let named = |list: &[&str]| {
        list.iter()
            .any(|item| same_component(path.os, name, item.as_bytes()))
    };
    let chromium = named(CHROMIUM_TRACES)
        && chromium_data_roots(path.os).iter().any(|root| {
            folders.len() == root.len() + 1
                && relative_prefix(path.os, folders, root)
                && chromium_profile_name(&folders[root.len()])
        });
    let firefox = named(FIREFOX_TRACES) && {
        let root = firefox_profiles_root(path.os);
        folders.len() == root.len() + 1 && relative_prefix(path.os, folders, root)
    };
    chromium || firefox
}

pub(crate) fn chromium_profile_name(name: &[u8]) -> bool {
    name == b"Default"
        || name == b"Guest Profile"
        || name
            .strip_prefix(b"Profile ")
            .is_some_and(|number| !number.is_empty() && number.iter().all(u8::is_ascii_digit))
}

/// `path` is a `.app` bundle directly in `scope`, or inside one, and
/// `scope` is `/Applications` or the home's `Applications` folder, on macOS.
/// The inside counts so that the whole bundle is surveyed before it moves.
pub(crate) fn app_bundle_place(
    path: &LogicalPath,
    scope: &LogicalPath,
    home: &LogicalPath,
) -> bool {
    if path.os != OsKind::Macos
        || !path.absolute
        || path.lexical_fault()
        || !scope.absolute
        || scope.lexical_fault()
    {
        return false;
    }
    let system = has_components(scope, &["Applications"]);
    let own = scope.components.len() == home.components.len() + 1
        && strictly_inside(home, scope)
        && scope
            .components
            .last()
            .is_some_and(|last| same_component(OsKind::Macos, last, b"Applications"));
    let inside = path.components.len() > scope.components.len() && strictly_inside(scope, path);
    let bundle = path
        .components
        .get(scope.components.len())
        .is_some_and(|name| name.len() > 4 && name[name.len() - 4..].eq_ignore_ascii_case(b".app"));
    (system || own) && inside && bundle
}

/// A folder the person chose: the home or anything under it that is not
/// sensitive, or a folder elsewhere that is neither a system place nor
/// another profile.
pub fn chosen_scope_can_grant(scope: &LogicalPath, home: &LogicalPath) -> bool {
    if !scope.absolute || scope.lexical_fault() || scope.components.is_empty() {
        return false;
    }
    if is_sensitive(scope, home) || is_foreign_profile(scope, home) {
        return false;
    }
    same_path(scope, home) || strictly_inside(home, scope) || !is_denied(scope, home)
}

/// Visible folders at the top of the profile belong to the person: Desktop,
/// Downloads, their translated names on Linux (`Bureau`, `Images`), synced
/// drives, projects. A rule may only reach into hidden folders or into the
/// few visible ones that tools create for themselves.
fn personal_home_folder(scope: &LogicalPath, home: &LogicalPath) -> bool {
    if !strictly_inside(home, scope) {
        return false;
    }
    let first = &scope.components[home.components.len()];
    if first.first() == Some(&b'.') {
        return false;
    }
    let tool_folders: &[&str] = match scope.os {
        OsKind::Macos => &["Library", "go", "miniconda3", "anaconda3"],
        OsKind::Linux => &["go", "snap", "miniconda3", "anaconda3"],
        OsKind::Windows => &["AppData", "go", "scoop", "miniconda3", "anaconda3"],
    };
    !tool_folders
        .iter()
        .any(|name| same_component(scope.os, first, name.as_bytes()))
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
            &["Downloads"],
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
            &["Downloads"],
            &["Templates"],
            &[".local", "share"],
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
            &["Downloads"],
            &["Saved Games"],
            &["Contacts"],
            &["Favorites"],
            &["Links"],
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
    if os == OsKind::Linux && sandboxed_home_is_sensitive(relative) {
        return true;
    }
    if os == OsKind::Macos && container_home_is_sensitive(relative) {
        return true;
    }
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
        &["Google Drive"],
        &[".ethereum"],
        &[".config", "gcloud"],
        &[".config", "gh"],
        &[".config", "Bitwarden"],
        &[".config", "google-chrome"],
        &[".config", "chromium"],
        &[".config", "microsoft-edge"],
        &[".config", "BraveSoftware"],
        &[".config", "vivaldi"],
        // Linux profiles of other Chromium and Firefox forks. Their caches
        // sit in `~/.cache`; a path here is refused even when a source for
        // it is weak, since refusing only keeps more.
        &[".config", "opera"],
        &[".config", "opera-gx"],
        &[".config", "thorium"],
        &[".config", "net.imput.helium"],
        &[".config", "yandex-browser"],
        &[".config", "yandex-browser-beta"],
        &[".config", "librewolf"],
        &[".librewolf"],
        &[".config", "zen"],
        &[".zen"],
        &[".config", "floorp"],
        &[".floorp"],
        &[".config", "waterfox"],
        &[".waterfox"],
        &[".config", "evolution"],
        &[".local", "share", "evolution"],
        &[".config", "Exodus"],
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
            &["Library", "Application Support", "Exodus"],
            &["Library", "Ethereum"],
            &["Library", "Thunderbird"],
            &["Library", "Application Support", "Thunderbird"],
            &["Library", "Application Support", "Firefox"],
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
            &["AppData", "Roaming", "Exodus"],
            &["AppData", "Roaming", "Ethereum"],
            &["AppData", "Local", "Ethereum"],
            &["AppData", "Roaming", "Bitcoin"],
            &["AppData", "Local", "Bitcoin"],
            &["AppData", "Roaming", "Electrum"],
            &["AppData", "Local", "Microsoft", "Outlook"],
        ],
        OsKind::Linux => &[],
    };
    if specific
        .iter()
        .any(|parts| relative_prefix(os, relative, parts))
    {
        return true;
    }
    chromium_profile_outside_cache(os, relative)
}

/// A Snap or a Flatpak keeps its own copy of the home folder: a Snap in
/// `~/snap/<app>/<revision or common>/`, a Flatpak in `~/.var/app/<app>/`
/// with `config` for `~/.config` and `data` for `~/.local/share`. The same
/// protected places apply inside them (Firefox is a Snap on Ubuntu).
fn sandboxed_home_is_sensitive(relative: &[Vec<u8>]) -> bool {
    let inner: &[Vec<u8>] = match relative {
        [snap, _app, _revision, rest @ ..] if snap.as_slice() == b"snap" => rest,
        [var, app, _id, rest @ ..] if var.as_slice() == b".var" && app.as_slice() == b"app" => rest,
        _ => return false,
    };
    if inner.is_empty() {
        return false;
    }
    let mut mapped: Vec<Vec<u8>> = match inner[0].as_slice() {
        b"config" => vec![b".config".to_vec()],
        b"data" => vec![b".local".to_vec(), b"share".to_vec()],
        _ => vec![inner[0].clone()],
    };
    mapped.extend(inner[1..].iter().cloned());
    // Some Snaps point their configuration folder at the Snap folder itself:
    // Chromium keeps its profile in `~/snap/chromium/common/chromium`.
    let as_config: Vec<Vec<u8>> = std::iter::once(b".config".to_vec())
        .chain(inner.iter().cloned())
        .collect();
    sensitive_relative(OsKind::Linux, inner)
        || sensitive_relative(OsKind::Linux, &mapped)
        || sensitive_relative(OsKind::Linux, &as_config)
}

/// A sandboxed macOS app keeps its own home in
/// `~/Library/Containers/<id>/Data/`. Its personal folders hold what the
/// person saved from the app, and the protected places apply inside it too.
fn container_home_is_sensitive(relative: &[Vec<u8>]) -> bool {
    let [library, containers, _id, data, rest @ ..] = relative else {
        return false;
    };
    let same =
        |component: &Vec<u8>, name: &str| same_component(OsKind::Macos, component, name.as_bytes());
    if !same(library, "Library") || !same(containers, "Containers") || !same(data, "Data") {
        return false;
    }
    let personal: &[&[&str]] = &[
        &["Documents"],
        &["Desktop"],
        &["Downloads"],
        &["Pictures"],
        &["Movies"],
        &["Music"],
    ];
    personal
        .iter()
        .any(|parts| relative_prefix(OsKind::Macos, rest, parts))
        || sensitive_relative(OsKind::Macos, rest)
}

/// Chromium user data directories hold cookies, passwords and history.
/// Locations: chromium.googlesource.com, `docs/user_data_dir.md`.
/// Only the folders Chromium names as caches may be cleaned inside them:
/// `Cache` (`content/browser/network_sandbox.cc`), `Code Cache`
/// (`content/browser/storage_partition_impl.cc`), `GPUCache`,
/// `DawnWebGPUCache` and `DawnGraphiteCache` (`gpu/ipc/common/gpu_disk_cache_type.cc`).
fn chromium_profile_outside_cache(os: OsKind, relative: &[Vec<u8>]) -> bool {
    let profiles: &[&[&str]] = match os {
        OsKind::Macos => &[
            &["Library", "Application Support", "Google", "Chrome"],
            &["Library", "Application Support", "Google", "Chrome Beta"],
            &["Library", "Application Support", "Google", "Chrome Dev"],
            &["Library", "Application Support", "Google", "Chrome Canary"],
            &["Library", "Application Support", "Chromium"],
            &["Library", "Application Support", "Microsoft Edge"],
            &[
                "Library",
                "Application Support",
                "BraveSoftware",
                "Brave-Browser",
            ],
            &["Library", "Application Support", "Vivaldi"],
            &["Library", "Application Support", "Arc", "User Data"],
            // Signal Desktop is built on Chromium: messages and keys sit next
            // to the same cache folders.
            &["Library", "Application Support", "Signal"],
        ],
        OsKind::Windows => &[
            &["AppData", "Local", "Google", "Chrome", "User Data"],
            &["AppData", "Local", "Google", "Chrome Beta", "User Data"],
            &["AppData", "Local", "Google", "Chrome Dev", "User Data"],
            &["AppData", "Local", "Google", "Chrome SxS", "User Data"],
            &["AppData", "Local", "Chromium", "User Data"],
            &["AppData", "Local", "Microsoft", "Edge", "User Data"],
            &[
                "AppData",
                "Local",
                "BraveSoftware",
                "Brave-Browser",
                "User Data",
            ],
            &["AppData", "Local", "Vivaldi", "User Data"],
            &["AppData", "Local", "Arc", "User Data"],
            // Chromium forks whose locations come from the imported rules.
            &["AppData", "Local", "Cromite", "User Data"],
            &["AppData", "Local", "imput", "Helium", "User Data"],
            &["AppData", "Local", "Supermium", "User Data"],
            &["AppData", "Local", "Thorium", "User Data"],
            &["AppData", "Roaming", "Signal"],
        ],
        // `~/.config/<browser>` is already refused as a whole above. Linux
        // keeps Chromium caches in `~/.cache`, Signal Desktop excepted.
        OsKind::Linux => &[&[".config", "Signal"]],
    };
    const CACHES: &[&str] = &[
        "Cache",
        "Code Cache",
        "GPUCache",
        "DawnWebGPUCache",
        "DawnGraphiteCache",
    ];
    profiles.iter().any(|parts| {
        relative_prefix(os, relative, parts)
            && !relative[parts.len()..].iter().any(|component| {
                CACHES
                    .iter()
                    .any(|cache| same_component(os, component, cache.as_bytes()))
            })
    })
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
