//! Browser extensions read from a pretend home folder.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use base::{OsKind, browser_extensions};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let path = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!(
            "arkwren-extensions-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("folder");
        Self(path)
    }

    fn file(&self, relative: &str, content: &str) {
        let path = relative
            .split('/')
            .fold(self.0.clone(), |path, part| path.join(part));
        fs::create_dir_all(path.parent().expect("parent")).expect("parents");
        fs::write(&path, content).expect("write");
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn chromium_and_firefox_extensions_show_their_reach() {
    let home = Folder::new();
    let chrome = "Library/Application Support/Google/Chrome/Default/Extensions/abcdef";
    home.file(
        &format!("{chrome}/1.9.0_0/manifest.json"),
        r#"{"name":"Old","version":"1.9.0"}"#,
    );
    home.file(
        &format!("{chrome}/1.10.0_0/manifest.json"),
        r#"{"name":"__MSG_appName__","default_locale":"en","version":"1.10.0",
            "permissions":["storage","cookies"],"host_permissions":["<all_urls>"],
            "content_scripts":[{"matches":["https://example.com/*"]}]}"#,
    );
    home.file(
        &format!("{chrome}/1.10.0_0/_locales/en/messages.json"),
        r#"{"appname":{"message":"Page Helper"}}"#,
    );
    home.file(
        "Library/Application Support/BraveSoftware/Brave-Browser/Profile 1/Extensions/quiet/2.0_0/manifest.json",
        r#"{"name":"Quiet","version":"2.0","permissions":["storage"]}"#,
    );
    home.file(
        "Library/Application Support/Firefox/Profiles/x.default/extensions.json",
        r#"{"addons":[
            {"id":"reader@example","type":"extension","version":"3","active":false,
             "location":"app-profile","defaultLocale":{"name":"Reader"},
             "userPermissions":{"permissions":["tabs","nativeMessaging"],"origins":["*://*/*"]}},
            {"id":"builtin@mozilla","type":"extension","location":"app-builtin"},
            {"id":"theme@example","type":"theme","location":"app-profile"}
        ]}"#,
    );
    let found = browser_extensions(OsKind::Macos, &home.0);
    assert_eq!(found.len(), 3, "{found:#?}");
    let helper = found
        .iter()
        .find(|item| item.browser == "chrome")
        .expect("chrome");
    assert_eq!(helper.name, "Page Helper");
    assert_eq!(helper.version, "1.10.0");
    assert_eq!(helper.profile, "Default");
    assert_eq!(helper.far_reaching, ["<all_urls>", "cookies"]);
    assert!(
        helper
            .permissions
            .contains(&"https://example.com/*".to_string())
    );
    let quiet = found
        .iter()
        .find(|item| item.browser == "brave")
        .expect("brave");
    assert!(quiet.far_reaching.is_empty());
    let reader = found
        .iter()
        .find(|item| item.browser == "firefox")
        .expect("firefox");
    assert_eq!(reader.name, "Reader");
    assert!(!reader.enabled);
    assert_eq!(reader.far_reaching, ["*://*/*", "nativeMessaging"]);
}

#[test]
fn linux_and_windows_places_are_read() {
    let home = Folder::new();
    home.file(
        ".config/chromium/Default/Extensions/one/1.0_0/manifest.json",
        r#"{"name":"One","version":"1.0"}"#,
    );
    let linux = browser_extensions(OsKind::Linux, &home.0);
    assert_eq!(linux.len(), 1);
    home.file(
        "AppData/Local/Microsoft/Edge/User Data/Default/Extensions/two/1.0_0/manifest.json",
        r#"{"name":"Two","version":"1.0","permissions":["debugger"]}"#,
    );
    let windows = browser_extensions(OsKind::Windows, &home.0);
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0].far_reaching, ["debugger"]);
}
