//! The persistence inventory, read from a pretend system in a test folder.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use base::{OsKind, PersistenceItem, Reach, load_seen, persistence_items, save_seen};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = base.join(format!(
            "arkwren-persistence-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("folder");
        Self(path)
    }

    fn file(&self, relative: &str, content: &str) -> PathBuf {
        let path = relative
            .split('/')
            .fold(self.0.clone(), |path, part| path.join(part));
        fs::create_dir_all(path.parent().expect("parent")).expect("parents");
        fs::write(&path, content).expect("write");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn agent(program: &str, injected: Option<&str>) -> String {
    let environment = injected.map_or_else(String::new, |libraries| {
        format!(
            "<key>EnvironmentVariables</key><dict><key>DYLD_INSERT_LIBRARIES</key><string>{libraries}</string></dict>"
        )
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>Label</key><string>com.example.agent</string>
<key>ProgramArguments</key><array><string>{program}</string><string>--run</string></array>
{environment}
</dict></plist>"#
    )
}

fn kinds(items: &[PersistenceItem]) -> Vec<(&'static str, Reach)> {
    items.iter().map(|item| (item.kind, item.reach)).collect()
}

#[test]
fn every_macos_kind_is_found_with_its_program() {
    let root = Folder::new();
    let home = Folder::new();
    home.file(
        "Library/LaunchAgents/com.example.user.plist",
        &agent("/Users/x/bin/tool", None),
    );
    root.file(
        "Library/LaunchDaemons/com.example.daemon.plist",
        &agent("/Library/Helper/daemon", Some("/tmp/a.dylib:/tmp/b.dylib")),
    );
    root.file("Library/LaunchAgents/broken.plist", "not a plist");
    root.file(
        "Applications/Tool.app/Contents/Library/LoginItems/Helper.app/Contents/Info.plist",
        "x",
    );
    root.file(
        "Applications/Tool.app/Contents/PlugIns/Tile.docktileplugin/Contents/Info.plist",
        "x",
    );
    root.file("Library/Extensions/Driver.kext/Contents/Info.plist", "x");
    root.file(
        "Library/Security/SecurityAgentPlugins/Auth.bundle/Contents/Info.plist",
        "x",
    );
    root.file(
        "Library/QuickLook/Preview.qlgenerator/Contents/Info.plist",
        "x",
    );
    root.file("etc/periodic/daily/500.example", "#!/bin/sh");
    root.file("etc/emond.d/rules/rule.plist", "x");
    root.file("etc/zshrc", "export X=1");
    home.file(".zshrc", "alias l=ls");
    home.file(
        "Library/Preferences/com.apple.loginwindow.plist",
        r#"<?xml version="1.0" encoding="UTF-8"?><plist version="1.0"><dict><key>LoginHook</key><string>/usr/local/hook.sh</string></dict></plist>"#,
    );
    let items = persistence_items(OsKind::Macos, &root.0, &home.0);
    let found = kinds(&items);
    for expected in [
        ("launch-agent", Reach::User),
        ("launch-agent", Reach::AllUsers),
        ("launch-daemon", Reach::AllUsers),
        ("login-item", Reach::AllUsers),
        ("dock-tile-plugin", Reach::AllUsers),
        ("kernel-extension", Reach::AllUsers),
        ("authorization-plugin", Reach::AllUsers),
        ("quicklook-generator", Reach::AllUsers),
        ("periodic", Reach::System),
        ("event-rule", Reach::System),
        ("shell-profile", Reach::AllUsers),
        ("shell-profile", Reach::User),
        ("login-hook", Reach::User),
    ] {
        assert!(
            found.contains(&expected),
            "{expected:?} missing from {found:?}"
        );
    }
    let daemon = items
        .iter()
        .find(|item| item.kind == "launch-daemon")
        .expect("daemon");
    assert_eq!(
        daemon.target.as_deref(),
        Some(Path::new("/Library/Helper/daemon"))
    );
    assert_eq!(daemon.injected, ["/tmp/a.dylib", "/tmp/b.dylib"]);
    let broken = items
        .iter()
        .find(|item| item.path.ends_with("broken.plist"))
        .expect("an unreadable plist is still listed");
    assert_eq!(broken.target, None);
    let hook = items
        .iter()
        .find(|item| item.kind == "login-hook")
        .expect("hook");
    assert_eq!(
        hook.target.as_deref(),
        Some(Path::new("/usr/local/hook.sh"))
    );
}

#[test]
fn linux_and_windows_places_are_read() {
    let root = Folder::new();
    let home = Folder::new();
    root.file("etc/systemd/system/example.service", "[Service]");
    root.file("etc/crontab", "* * * * * root true");
    root.file("etc/cron.d/example", "x");
    home.file(".config/autostart/app.desktop", "[Desktop Entry]");
    home.file(".bashrc", "x");
    let linux = kinds(&persistence_items(OsKind::Linux, &root.0, &home.0));
    for expected in [
        ("systemd", Reach::AllUsers),
        ("cron", Reach::System),
        ("autostart", Reach::User),
        ("shell-profile", Reach::User),
    ] {
        assert!(
            linux.contains(&expected),
            "{expected:?} missing from {linux:?}"
        );
    }
    root.file("Windows/System32/Tasks/Vendor/Updater", "<Task/>");
    root.file(
        "ProgramData/Microsoft/Windows/Start Menu/Programs/Startup/All.lnk",
        "x",
    );
    home.file(
        "AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup/Mine.lnk",
        "x",
    );
    let windows = kinds(&persistence_items(OsKind::Windows, &root.0, &home.0));
    for expected in [
        ("scheduled-task", Reach::System),
        ("startup-folder", Reach::AllUsers),
        ("startup-folder", Reach::User),
    ] {
        assert!(
            windows.contains(&expected),
            "{expected:?} missing from {windows:?}"
        );
    }
}

#[test]
fn what_is_new_since_the_last_inventory_shows() {
    let root = Folder::new();
    let home = Folder::new();
    let state = Folder::new();
    home.file(
        "Library/LaunchAgents/first.plist",
        &agent("/bin/first", None),
    );
    let place = state.0.join("persistence-seen.txt");
    assert!(load_seen(&place).expect("empty").is_empty());
    let before = persistence_items(OsKind::Macos, &root.0, &home.0);
    save_seen(&place, &before).expect("save");
    home.file(
        "Library/LaunchAgents/second.plist",
        &agent("/bin/second", None),
    );
    let seen = load_seen(&place).expect("load");
    let after = persistence_items(OsKind::Macos, &root.0, &home.0);
    let new: Vec<&PersistenceItem> = after
        .iter()
        .filter(|item| !seen.contains(&item.key()))
        .collect();
    assert_eq!(new.len(), 1);
    assert!(new[0].path.ends_with("second.plist"));
}

#[cfg(target_os = "macos")]
#[test]
fn an_unsigned_file_is_reported_unsigned() {
    let folder = Folder::new();
    let path = folder.file("plain.bin", "not a program");
    assert_eq!(base::signing_of(&path), base::Signing::Unsigned);
    let missing = folder.0.join("missing");
    assert!(matches!(
        base::signing_of(&missing),
        base::Signing::Unknown(_)
    ));
}
