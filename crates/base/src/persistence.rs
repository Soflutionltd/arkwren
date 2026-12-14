//! Everything that starts again on its own: launch agents and daemons,
//! login items, extensions and plugins loaded by the system, scheduled
//! scripts, shell profiles. Read only. Each item says where it is declared,
//! what it runs, who signed it, and whether it is new since the last
//! inventory.
//!
//! Paths are read under `root` (`/` in use, a test folder in tests) and the
//! person's folder under `home`, so tests never read the real system.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::internal_files;
use crate::safety::OsKind;

/// Who an item applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Reach {
    System,
    AllUsers,
    User,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct PersistenceItem {
    /// A stable kind name: `launch-agent`, `launch-daemon`, `login-item`,
    /// `kernel-extension`, `system-extension`, `periodic`, `startup-script`,
    /// `login-hook`, `shell-profile`, `event-rule`, `authorization-plugin`,
    /// `directory-plugin`, `spotlight-importer`, `quicklook-generator`,
    /// `dock-tile-plugin`, `cron`, `systemd`, `autostart`, `scheduled-task`,
    /// `startup-folder`.
    pub kind: &'static str,
    pub reach: Reach,
    /// Where it is declared.
    pub path: PathBuf,
    /// The program it runs, when the declaration names one.
    pub target: Option<PathBuf>,
    /// Libraries it asks to be injected into the program it starts.
    pub injected: Vec<String>,
}

impl PersistenceItem {
    /// The key that says whether an item was already seen.
    pub fn key(&self) -> String {
        format!(
            "{}|{}|{}",
            self.kind,
            self.path.display(),
            self.target
                .as_ref()
                .map_or_else(String::new, |target| target.display().to_string())
        )
    }
}

fn under(root: &Path, absolute: &str) -> PathBuf {
    absolute
        .trim_start_matches('/')
        .split('/')
        .filter(|part| !part.is_empty())
        .fold(root.to_path_buf(), |path, part| path.join(part))
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    let Ok(read) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = read.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    paths
}

fn with_extension(folder: &Path, extension: &str) -> Vec<PathBuf> {
    entries(folder)
        .into_iter()
        .filter(|path| path.extension().is_some_and(|found| found == extension))
        .collect()
}

fn item(
    kind: &'static str,
    reach: Reach,
    path: PathBuf,
    target: Option<PathBuf>,
) -> PersistenceItem {
    PersistenceItem {
        kind,
        reach,
        path,
        target,
        injected: Vec::new(),
    }
}

/// A launchd property list: the program it runs and injected libraries.
fn launchd_item(kind: &'static str, reach: Reach, path: PathBuf) -> PersistenceItem {
    let dictionary = plist::Value::from_file(&path)
        .ok()
        .and_then(plist::Value::into_dictionary);
    let Some(dictionary) = dictionary else {
        return item(kind, reach, path, None);
    };
    let target = dictionary
        .get("Program")
        .and_then(plist::Value::as_string)
        .or_else(|| {
            dictionary
                .get("ProgramArguments")
                .and_then(plist::Value::as_array)
                .and_then(|arguments| arguments.first())
                .and_then(plist::Value::as_string)
        })
        .map(PathBuf::from);
    let injected = dictionary
        .get("EnvironmentVariables")
        .and_then(plist::Value::as_dictionary)
        .and_then(|variables| variables.get("DYLD_INSERT_LIBRARIES"))
        .and_then(plist::Value::as_string)
        .map(|libraries| libraries.split(':').map(str::to_string).collect())
        .unwrap_or_default();
    PersistenceItem {
        kind,
        reach,
        path,
        target,
        injected,
    }
}

fn macos(root: &Path, home: &Path, items: &mut Vec<PersistenceItem>) {
    let launchd = [
        (
            "/System/Library/LaunchAgents",
            "launch-agent",
            Reach::System,
        ),
        (
            "/System/Library/LaunchDaemons",
            "launch-daemon",
            Reach::System,
        ),
        ("/Library/LaunchAgents", "launch-agent", Reach::AllUsers),
        ("/Library/LaunchDaemons", "launch-daemon", Reach::AllUsers),
    ];
    for (folder, kind, reach) in launchd {
        for path in with_extension(&under(root, folder), "plist") {
            items.push(launchd_item(kind, reach, path));
        }
    }
    for path in with_extension(&home.join("Library/LaunchAgents"), "plist") {
        items.push(launchd_item("launch-agent", Reach::User, path));
    }
    // Login items carried inside apps, and Dock tile plugins.
    for folder in [under(root, "/Applications"), home.join("Applications")] {
        for app in with_extension(&folder, "app") {
            for helper in with_extension(&app.join("Contents/Library/LoginItems"), "app") {
                items.push(item(
                    "login-item",
                    Reach::AllUsers,
                    helper.clone(),
                    Some(helper),
                ));
            }
            for plugin in with_extension(&app.join("Contents/PlugIns"), "docktileplugin") {
                items.push(item("dock-tile-plugin", Reach::AllUsers, plugin, None));
            }
        }
    }
    let bundles = [
        ("/Library/Extensions", "kext", "kernel-extension"),
        (
            "/Library/Security/SecurityAgentPlugins",
            "bundle",
            "authorization-plugin",
        ),
        (
            "/Library/DirectoryServices/PlugIns",
            "dsplug",
            "directory-plugin",
        ),
        ("/Library/Spotlight", "mdimporter", "spotlight-importer"),
        ("/Library/QuickLook", "qlgenerator", "quicklook-generator"),
    ];
    for (folder, extension, kind) in bundles {
        for path in with_extension(&under(root, folder), extension) {
            items.push(item(kind, Reach::AllUsers, path, None));
        }
    }
    for (folder, extension, kind) in [
        ("Library/Spotlight", "mdimporter", "spotlight-importer"),
        ("Library/QuickLook", "qlgenerator", "quicklook-generator"),
    ] {
        for path in with_extension(&home.join(folder), extension) {
            items.push(item(kind, Reach::User, path, None));
        }
    }
    let extensions = under(root, "/Library/SystemExtensions/db.plist");
    if extensions.is_file() {
        items.push(item("system-extension", Reach::System, extensions, None));
    }
    for period in ["daily", "weekly", "monthly"] {
        for path in entries(&under(root, &format!("/etc/periodic/{period}"))) {
            items.push(item("periodic", Reach::System, path.clone(), Some(path)));
        }
    }
    for script in ["/etc/rc.common", "/etc/rc.local", "/etc/launchd.conf"] {
        let path = under(root, script);
        if path.is_file() {
            items.push(item("startup-script", Reach::System, path, None));
        }
    }
    for path in entries(&under(root, "/etc/emond.d/rules")) {
        items.push(item("event-rule", Reach::System, path, None));
    }
    let hooks = [
        (
            under(root, "/Library/Preferences/com.apple.loginwindow.plist"),
            Reach::AllUsers,
        ),
        (
            home.join("Library/Preferences/com.apple.loginwindow.plist"),
            Reach::User,
        ),
    ];
    for (path, reach) in hooks {
        let Some(dictionary) = plist::Value::from_file(&path)
            .ok()
            .and_then(plist::Value::into_dictionary)
        else {
            continue;
        };
        for key in ["LoginHook", "LogoutHook"] {
            if let Some(script) = dictionary.get(key).and_then(plist::Value::as_string) {
                items.push(item(
                    "login-hook",
                    reach,
                    path.clone(),
                    Some(PathBuf::from(script)),
                ));
            }
        }
    }
    shell_profiles(
        root,
        home,
        &["/etc/zshrc", "/etc/zprofile", "/etc/profile", "/etc/bashrc"],
        items,
    );
}

fn shell_profiles(root: &Path, home: &Path, system: &[&str], items: &mut Vec<PersistenceItem>) {
    for file in system {
        let path = under(root, file);
        if path.is_file() {
            items.push(item("shell-profile", Reach::AllUsers, path, None));
        }
    }
    for name in [
        ".zshrc",
        ".zprofile",
        ".zshenv",
        ".zlogin",
        ".bashrc",
        ".bash_profile",
        ".profile",
    ] {
        let path = home.join(name);
        if path.is_file() {
            items.push(item("shell-profile", Reach::User, path, None));
        }
    }
}

fn linux(root: &Path, home: &Path, items: &mut Vec<PersistenceItem>) {
    for (folder, reach) in [
        ("/etc/systemd/system", Reach::AllUsers),
        ("/etc/systemd/user", Reach::AllUsers),
    ] {
        for path in with_extension(&under(root, folder), "service") {
            items.push(item("systemd", reach, path, None));
        }
    }
    for path in with_extension(&home.join(".config/systemd/user"), "service") {
        items.push(item("systemd", Reach::User, path, None));
    }
    let crontab = under(root, "/etc/crontab");
    if crontab.is_file() {
        items.push(item("cron", Reach::System, crontab, None));
    }
    for folder in [
        "/etc/cron.d",
        "/etc/cron.hourly",
        "/etc/cron.daily",
        "/etc/cron.weekly",
        "/etc/cron.monthly",
    ] {
        for path in entries(&under(root, folder)) {
            items.push(item("cron", Reach::System, path, None));
        }
    }
    for path in with_extension(&under(root, "/etc/xdg/autostart"), "desktop") {
        items.push(item("autostart", Reach::AllUsers, path, None));
    }
    for path in with_extension(&home.join(".config/autostart"), "desktop") {
        items.push(item("autostart", Reach::User, path, None));
    }
    shell_profiles(
        root,
        home,
        &["/etc/profile", "/etc/bash.bashrc", "/etc/zsh/zshrc"],
        items,
    );
}

fn windows(root: &Path, home: &Path, items: &mut Vec<PersistenceItem>) {
    let startup = ["Microsoft", "Windows", "Start Menu", "Programs", "Startup"];
    let user = startup
        .iter()
        .fold(home.join("AppData").join("Roaming"), |path, part| {
            path.join(part)
        });
    for path in entries(&user) {
        items.push(item("startup-folder", Reach::User, path, None));
    }
    let common = startup
        .iter()
        .fold(root.join("ProgramData"), |path, part| path.join(part));
    for path in entries(&common) {
        items.push(item("startup-folder", Reach::AllUsers, path, None));
    }
    let mut pending = vec![root.join("Windows").join("System32").join("Tasks")];
    while let Some(folder) = pending.pop() {
        for path in entries(&folder) {
            if path.is_dir() {
                pending.push(path);
            } else {
                items.push(item("scheduled-task", Reach::System, path, None));
            }
        }
    }
}

/// Every item found, in a stable order.
pub fn persistence_items(os: OsKind, root: &Path, home: &Path) -> Vec<PersistenceItem> {
    let mut items = Vec::new();
    match os {
        OsKind::Macos => macos(root, home, &mut items),
        OsKind::Linux => linux(root, home, &mut items),
        OsKind::Windows => windows(root, home, &mut items),
    }
    items.sort();
    items.dedup();
    items
}

/// Who signed a program, as macOS reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Signing {
    Apple,
    /// Signed with a Developer ID: the authority and the team.
    Developer {
        authority: String,
        team: String,
    },
    /// Signed without an identity (ad hoc).
    AdHoc,
    Unsigned,
    /// A signature is present but does not verify.
    Broken(String),
    /// The check could not be made; never read as signed.
    Unknown(String),
}

/// The signature of `path`, checked with `codesign` (macOS only). A
/// failure to check gives `Unknown`, never a good signature.
pub fn signing_of(path: &Path) -> Signing {
    if !cfg!(target_os = "macos") {
        return Signing::Unknown("signatures are read on macOS only".to_string());
    }
    let Some(text) = path.to_str() else {
        return Signing::Unknown("the path is not valid text".to_string());
    };
    let limit = Duration::from_secs(20);
    let described = match crate::command::run(
        "/usr/bin/codesign",
        &["-dv", "--verbose=2", text],
        limit,
        64 * 1024,
    ) {
        Ok(ran) => ran,
        Err(error) => return Signing::Unknown(error.to_string()),
    };
    let details = String::from_utf8_lossy(&described.stderr).into_owned();
    if !described.success {
        return if details.contains("not signed at all") {
            Signing::Unsigned
        } else {
            Signing::Unknown(details.trim().to_string())
        };
    }
    let verified = match crate::command::run(
        "/usr/bin/codesign",
        &["--verify", "--strict", text],
        limit,
        64 * 1024,
    ) {
        Ok(ran) => ran,
        Err(error) => return Signing::Unknown(error.to_string()),
    };
    if !verified.success {
        return Signing::Broken(String::from_utf8_lossy(&verified.stderr).trim().to_string());
    }
    let field = |name: &str| {
        details
            .lines()
            .find_map(|line| line.strip_prefix(name))
            .map(str::to_string)
    };
    if details.contains("Signature=adhoc") {
        return Signing::AdHoc;
    }
    match field("Authority=") {
        Some(authority) if authority == "Software Signing" => Signing::Apple,
        Some(authority) => Signing::Developer {
            authority,
            team: field("TeamIdentifier=").unwrap_or_default(),
        },
        None => Signing::Unknown("no signing authority reported".to_string()),
    }
}

/// The keys of the last inventory, saved to tell what is new.
pub fn load_seen(path: &Path) -> Result<BTreeSet<String>, String> {
    let text =
        internal_files::read_text(path).map_err(|error| format!("{}: {error}", path.display()))?;
    Ok(text
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect())
}

pub fn save_seen(path: &Path, items: &[PersistenceItem]) -> Result<(), String> {
    let mut keys: Vec<String> = items.iter().map(PersistenceItem::key).collect();
    keys.sort();
    keys.dedup();
    internal_files::rewrite_atomically(path, &(keys.join("\n") + "\n"))
        .map_err(|error| format!("{}: {error}", path.display()))
}
