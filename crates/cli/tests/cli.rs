//! End-to-end runs of the `arkwren` program. Every run gets a cleared
//! environment whose home, data and settings folders are inside a temporary
//! jail, and the trash is set to the program's own folder first: the real
//! home and the system trash are never touched.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

struct Jail {
    root: PathBuf,
    armed: bool,
}

impl Jail {
    fn create() -> io::Result<Self> {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let tick = TICK.fetch_add(1, Ordering::Relaxed);
        let root = std::env::temp_dir().join(format!(
            "arkwren-cli-{}-{}-{}",
            std::process::id(),
            nanos,
            tick
        ));
        fs::create_dir(&root)?;
        let root = fs::canonicalize(&root)?;
        let text = root.to_str().ok_or_else(|| io::Error::other("utf-8"))?;
        let root = PathBuf::from(text.strip_prefix(r"\\?\").unwrap_or(text));
        Ok(Self { root, armed: true })
    }

    fn path(&self, relative: &str) -> PathBuf {
        let mut path = self.root.clone();
        for segment in relative.split('/') {
            assert!(!segment.is_empty() && segment != "." && segment != "..");
            path.push(segment);
        }
        path
    }

    fn write_old(&self, relative: &str, bytes: &[u8]) -> io::Result<PathBuf> {
        let path = self.path(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = File::create(&path)?;
        file.write_all(bytes)?;
        file.set_modified(SystemTime::now() - Duration::from_secs(10 * 24 * 60 * 60))?;
        Ok(path)
    }

    fn run(&self, words: &[&str], lang: &str) -> Output {
        self.command(words, lang).output().expect("run arkwren")
    }

    fn command(&self, words: &[&str], lang: &str) -> Command {
        let home = self.root.to_str().expect("utf-8 jail");
        let mut command = Command::new(env!("CARGO_BIN_EXE_arkwren"));
        command
            .args(words)
            .env_clear()
            .env("HOME", home)
            .env("LANG", lang)
            .stdin(Stdio::null());
        if cfg!(target_os = "windows") {
            command
                .env("USERPROFILE", home)
                .env("LOCALAPPDATA", format!(r"{home}\AppData\Local"))
                .env("APPDATA", format!(r"{home}\AppData\Roaming"));
            // System tools started by the program (PowerShell for the key
            // file permissions) need these to start. None of them names a
            // folder the rules clean; the temporary folder stays in the jail.
            for name in [
                "SystemRoot",
                "SystemDrive",
                "ComSpec",
                "PATHEXT",
                "Path",
                "OS",
                "PROCESSOR_ARCHITECTURE",
                "NUMBER_OF_PROCESSORS",
            ] {
                if let Some(value) = std::env::var_os(name) {
                    command.env(name, value);
                }
            }
            let temporary = format!(r"{home}\AppData\Local\Temp");
            fs::create_dir_all(&temporary).expect("jail temporary folder");
            command.env("TEMP", &temporary).env("TMP", &temporary);
        }
        if cfg!(target_os = "linux") {
            command
                .env("XDG_DATA_HOME", format!("{home}/.local/share"))
                .env("XDG_CONFIG_HOME", format!("{home}/.config"))
                .env("XDG_CACHE_HOME", format!("{home}/.cache"));
        }
        command
    }

    fn json(&self, words: &[&str]) -> (i32, Value) {
        let mut all = words.to_vec();
        all.push("--json");
        let output = self.run(&all, "en_US.UTF-8");
        let text = String::from_utf8(output.stdout).expect("utf-8 output");
        let value: Value = serde_json::from_str(text.trim()).expect("one JSON object");
        assert_eq!(value["formatVersion"], 1);
        (output.status.code().expect("exit code"), value)
    }

    /// The program's own trash folder, inside the jail.
    fn folder_trash(&self) -> PathBuf {
        let (code, value) = self.json(&["config", "show"]);
        assert_eq!(code, 0);
        let data = value["dataDir"].as_str().expect("data dir");
        assert!(Path::new(data).starts_with(&self.root), "{data}");
        Path::new(data).join("trash")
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

/// A bundled rule outside the app categories (those stay kept until the
/// program can tell whether the app is open), and the folder it cleans.
fn rule() -> &'static str {
    if cfg!(target_os = "macos") {
        "darwin.gpu.metal-cache"
    } else if cfg!(target_os = "windows") {
        "win32.gpu.intel"
    } else {
        "linux.gpu.cuda-compute-cache"
    }
}

fn cache(name: &str) -> String {
    let folder = if cfg!(target_os = "macos") {
        "Library/Caches/com.apple.metal"
    } else if cfg!(target_os = "windows") {
        "AppData/Local/Intel/ShaderCache"
    } else {
        ".nv/ComputeCache"
    };
    format!("{folder}/{name}")
}

/// A jail whose settings send items to the program's own trash folder.
fn prepared() -> Jail {
    let jail = Jail::create().expect("jail");
    let (code, _) = jail.json(&["config", "set", "trash", "folder"]);
    assert_eq!(code, 0, "the folder trash must be set before any clean");
    jail
}

#[test]
fn help_follows_the_locale_and_usage_errors_exit_with_2() {
    let jail = Jail::create().expect("jail");
    let french = jail.run(&["--help"], "fr_FR.UTF-8");
    assert_eq!(french.status.code(), Some(0));
    let text = String::from_utf8(french.stdout).expect("utf-8");
    assert!(text.contains("Utilisation :"), "{text}");
    assert!(text.contains("Commandes"), "{text}");
    let english = jail.run(&["--help", "--lang", "en"], "fr_FR.UTF-8");
    let text = String::from_utf8(english.stdout).expect("utf-8");
    assert!(text.contains("Usage:"), "{text}");
    assert_eq!(jail.run(&["polish"], "en_US.UTF-8").status.code(), Some(2));
    assert_eq!(
        jail.run(&["clean", "--apply", "--yes"], "en_US.UTF-8")
            .status
            .code(),
        Some(2)
    );
    jail.close().expect("close");
}

#[test]
fn settings_and_rules_refuse_what_they_do_not_know() {
    let jail = Jail::create().expect("jail");
    assert_eq!(jail.json(&["config", "set", "colour", "blue"]).0, 2);
    assert_eq!(jail.json(&["config", "set", "retention-days", "0"]).0, 2);
    let (code, value) = jail.json(&["config", "set", "retention-days", "7"]);
    assert_eq!(code, 0);
    assert_eq!(value["value"], "7");
    let (_, shown) = jail.json(&["config", "show"]);
    assert_eq!(shown["settings"]["retention-days"], "7");
    assert_eq!(jail.json(&["rules", "show", "no.such.rule"]).0, 2);
    let (code, listed) = jail.json(&["rules", "list"]);
    assert_eq!(code, 0);
    let rules = listed["rules"].as_array().expect("rules");
    assert!(rules.iter().any(|entry| entry["id"] == rule()));
    jail.close().expect("close");
}

#[test]
fn clean_simulates_refuses_then_moves_and_restore_puts_back() {
    let jail = prepared();
    let first = jail
        .write_old(&cache("first.bin"), b"first")
        .expect("first");
    let second = jail
        .write_old(&cache("second.bin"), b"second-file")
        .expect("second");

    let (code, scan) = jail.json(&["scan", "--rule", rule()]);
    assert_eq!(code, 0);
    assert_eq!(scan["candidates"].as_array().expect("candidates").len(), 2);
    let plan = scan["planId"].as_str().expect("plan id")[..12].to_string();

    let (code, simulated) = jail.json(&["clean", "--rule", rule()]);
    assert_eq!(code, 0);
    let entries = simulated["entries"].as_array().expect("entries");
    assert!(entries.iter().all(|entry| entry["result"] == "simulated"));
    assert!(first.exists() && second.exists());
    let (_, history) = jail.json(&["history"]);
    assert_eq!(history["entries"], serde_json::json!([]));

    // Switching to the system trash makes the plan shown stale. Only scans
    // run while it is set.
    assert_eq!(jail.json(&["config", "set", "trash", "system"]).0, 0);
    let (_, system) = jail.json(&["scan", "--rule", rule()]);
    assert_eq!(jail.json(&["config", "set", "trash", "folder"]).0, 0);
    assert_ne!(system["planId"], scan["planId"]);

    // No terminal, no --plan: refused before anything moves.
    assert_eq!(jail.json(&["clean", "--rule", rule(), "--apply"]).0, 3);
    let wrong = [
        "clean",
        "--rule",
        rule(),
        "--apply",
        "--plan",
        "000000000000",
        "--yes",
    ];
    assert_eq!(jail.json(&wrong).0, 3);
    assert!(first.exists() && second.exists());

    // A file that changes after the scan changes the plan.
    jail.write_old(&cache("second.bin"), b"second-file-grown")
        .expect("grow");
    let stale = [
        "clean",
        "--rule",
        rule(),
        "--apply",
        "--plan",
        &plan,
        "--yes",
    ];
    assert_eq!(jail.json(&stale).0, 3);
    assert!(first.exists() && second.exists());

    let (_, rescan) = jail.json(&["scan", "--rule", rule()]);
    let plan = rescan["planId"].as_str().expect("plan id")[..12].to_string();
    let apply = [
        "clean",
        "--rule",
        rule(),
        "--apply",
        "--plan",
        &plan,
        "--yes",
    ];
    let (code, cleaned) = jail.json(&apply);
    assert_eq!(code, 0, "{cleaned}");
    assert!(!first.exists() && !second.exists());
    let trash = jail.folder_trash();
    let moved = cleaned["entries"].as_array().expect("entries");
    assert_eq!(moved.len(), 2);
    for entry in moved {
        assert_eq!(entry["result"], "moved");
        let destination = entry["destination"].as_str().expect("destination");
        assert!(Path::new(destination).starts_with(&trash), "{destination}");
    }

    let (code, history) = jail.json(&["history"]);
    assert_eq!(code, 0);
    let past = history["entries"].as_array().expect("entries");
    let receipt = past
        .iter()
        .find(|entry| entry["path"] == first.to_str().expect("utf-8"))
        .and_then(|entry| entry["id"].as_str())
        .expect("receipt of the first file");
    let (code, restored) = jail.json(&["restore", &receipt[..10]]);
    assert_eq!(code, 0, "{restored}");
    assert_eq!(fs::read(&first).expect("restored"), b"first");
    assert!(!second.exists());
    // The file is back at its place: a second restore would overwrite it.
    assert_eq!(jail.json(&["restore", &receipt[..10]]).0, 3);
    let (_, history) = jail.json(&["history"]);
    let results: Vec<&str> = history["entries"]
        .as_array()
        .expect("entries")
        .iter()
        .filter_map(|entry| entry["result"].as_str())
        .collect();
    assert_eq!(
        results.iter().filter(|result| **result == "moved").count(),
        2
    );
    assert_eq!(
        results
            .iter()
            .filter(|result| **result == "restored")
            .count(),
        1
    );
    jail.close().expect("close");
}

#[test]
fn chosen_items_are_the_only_ones_moved() {
    let jail = prepared();
    let keep = jail.write_old(&cache("keep.bin"), b"keep").expect("keep");
    let take = jail.write_old(&cache("take.bin"), b"take").expect("take");
    let (_, scan) = jail.json(&["scan", "--rule", rule()]);
    let item = scan["candidates"]
        .as_array()
        .expect("candidates")
        .iter()
        .find(|candidate| candidate["path"] == take.to_str().expect("utf-8"))
        .and_then(|candidate| candidate["item"].as_str())
        .expect("item code")
        .to_string();
    let plan = scan["planId"].as_str().expect("plan id")[..12].to_string();
    assert_eq!(jail.json(&["clean", "--item", "abc"]).0, 2);
    let words = [
        "clean",
        "--rule",
        rule(),
        "--item",
        &item[..8],
        "--apply",
        "--plan",
        &plan,
        "--yes",
    ];
    let (code, cleaned) = jail.json(&words);
    assert_eq!(code, 0, "{cleaned}");
    assert!(keep.exists());
    assert!(!take.exists());
    jail.close().expect("close");
}

/// Ctrl+C during a clean: the item in progress is finished and recorded, the
/// rest is not touched, and the program exits with 130. Sending Ctrl+C to a
/// child console process has no plain equivalent on Windows; the stop
/// between items is covered there by the `base` tests.
#[cfg(unix)]
#[test]
fn ctrl_c_stops_between_items() {
    const COUNT: usize = 3000;
    let jail = prepared();
    let mut files = Vec::with_capacity(COUNT);
    for index in 0..COUNT {
        files.push(
            jail.write_old(&cache(&format!("item-{index}.bin")), b"x")
                .expect("write"),
        );
    }
    let (_, scan) = jail.json(&["scan", "--rule", rule()]);
    let plan = scan["planId"].as_str().expect("plan id")[..12].to_string();
    let trash = jail.folder_trash();
    let words = [
        "clean",
        "--rule",
        rule(),
        "--apply",
        "--plan",
        &plan,
        "--yes",
        "--json",
    ];
    let child = jail
        .command(&words, "en_US.UTF-8")
        .stdout(Stdio::piped())
        .spawn()
        .expect("spawn");
    let started = SystemTime::now();
    while fs::read_dir(&trash).map_or(0, Iterator::count) == 0 {
        assert!(
            started.elapsed().expect("clock") < Duration::from_secs(60),
            "the clean never started"
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    let signal = Command::new("/bin/kill")
        .args(["-INT", &child.id().to_string()])
        .status()
        .expect("kill");
    assert!(signal.success());
    let output = child.wait_with_output().expect("wait");
    assert_eq!(output.status.code(), Some(130));
    let report: Value = serde_json::from_slice(&output.stdout).expect("json");
    assert_eq!(report["interrupted"], true);
    let moved = report["entries"].as_array().expect("entries").len();
    assert!(moved > 0 && moved < COUNT, "{moved}");
    let left = files.iter().filter(|file| file.exists()).count();
    assert_eq!(left, COUNT - moved);
    let (_, history) = jail.json(&["history"]);
    assert_eq!(history["entries"].as_array().expect("entries").len(), moved);
    jail.close().expect("close");
}

#[test]
fn size_measures_a_folder_and_touches_nothing() {
    let jail = Jail::create().expect("jail");
    jail.write_old("measured/big/data.bin", &vec![1u8; 300_000])
        .expect("big");
    jail.write_old("measured/small/note.txt", b"note")
        .expect("small");
    let measured = jail.path("measured");
    let measured_text = measured.to_str().expect("utf-8");
    let (code, value) = jail.json(&["size", measured_text]);
    assert_eq!(code, 0);
    assert_eq!(value["ok"], true);
    assert_eq!(value["files"], 2);
    assert!(value["allocated"].as_u64().expect("bytes") >= 300_000);
    let first = &value["subfolders"][0];
    assert_eq!(
        first["path"],
        jail.path("measured/big").to_str().expect("utf-8")
    );
    let (filtered, report) = jail.json(&[
        "size",
        measured_text,
        "--top",
        "1",
        "--search",
        "note ext:txt folder:small",
    ]);
    assert_eq!(filtered, 0);
    assert_eq!(report["files"], 2);
    assert_eq!(
        report["largestFiles"][0]["path"],
        jail.path("measured/small/note.txt").to_str().expect("text")
    );
    let text = jail.run(&["size", measured_text, "--top", "1"], "fr_FR.UTF-8");
    assert_eq!(text.status.code(), Some(0));
    let shown = String::from_utf8(text.stdout).expect("utf-8");
    assert!(shown.contains("2 fichiers"), "{shown}");
    assert!(shown.contains("et 1 dossier de plus"), "{shown}");
    let (missing, _) = jail.json(&["size", jail.path("absent").to_str().expect("utf-8")]);
    assert_eq!(missing, 1);
    assert!(fs::metadata(jail.path("measured/big/data.bin")).is_ok());

    let (code, value) = jail.json(&[
        "size",
        measured_text,
        "--files",
        "1",
        "--old",
        "5",
        "--save",
    ]);
    assert_eq!(code, 0);
    assert_eq!(value["largestFiles"].as_array().expect("files").len(), 1);
    assert_eq!(value["oldFiles"].as_array().expect("old").len(), 2);
    assert!(value["changes"].is_null());
    jail.write_old("measured/small/more.bin", &vec![2u8; 200_000])
        .expect("more");
    let (code, value) = jail.json(&["size", measured_text, "--save"]);
    assert_eq!(code, 0);
    let grown = value["changes"]["folders"].as_array().expect("changes");
    assert!(
        grown.iter().any(|change| change["path"] == "small"),
        "{value}"
    );
}

#[test]
fn duplicates_list_then_move_every_copy_but_one() {
    let jail = Jail::create().expect("jail");
    let content = vec![7u8; 120_000];
    let older = jail
        .write_old("Documents/older.bin", &content)
        .expect("older");
    let newer = jail.path("Documents/later/newer.bin");
    fs::create_dir_all(newer.parent().expect("parent")).expect("dirs");
    fs::write(&newer, &content).expect("newer");
    let folder = jail.path("Documents");
    let folder = folder.to_str().expect("utf-8");

    let (code, listed) = jail.json(&["duplicates", folder]);
    assert_eq!(code, 0, "{listed}");
    assert_eq!(listed["groups"].as_array().expect("groups").len(), 1);
    assert_eq!(listed["reclaimable"], 120_000);
    assert!(listed["action"].is_null());

    let (code, simulated) = jail.json(&["duplicates", folder, "--keep", "oldest"]);
    assert_eq!(code, 0, "{simulated}");
    let entries = simulated["action"]["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["result"], "simulated");
    assert_eq!(entries[0]["path"], newer.to_str().expect("utf-8"));
    let plan = simulated["action"]["planId"].as_str().expect("plan")[..12].to_string();

    let apply = [
        "duplicates",
        folder,
        "--keep",
        "oldest",
        "--apply",
        "--plan",
        &plan,
        "--yes",
    ];
    let (code, moved) = jail.json(&apply);
    assert_eq!(code, 0, "{moved}");
    assert_eq!(moved["action"]["entries"][0]["result"], "moved");
    assert!(!newer.exists());
    assert_eq!(fs::read(&older).expect("older"), content);

    // A single copy left: nothing to select, nothing moves.
    let (code, after) = jail.json(&["duplicates", folder, "--keep", "newest"]);
    assert_eq!(code, 0);
    assert_eq!(after["groups"], serde_json::json!([]));
    assert!(older.exists());
}

#[test]
fn sweep_lists_build_folders_and_moves_only_what_is_picked() {
    let jail = Jail::create().expect("jail");
    jail.write_old("Projects/rusty/Cargo.toml", b"[package]")
        .expect("marker");
    let target = jail
        .write_old("Projects/rusty/target/debug/app", &[3u8; 4_000])
        .expect("artifact");
    let folder = jail.path("Projects");
    let folder = folder.to_str().expect("utf-8");

    let (code, listed) = jail.json(&["sweep", "artifacts", folder]);
    assert_eq!(code, 0, "{listed}");
    let candidates = listed["candidates"].as_array().expect("candidates");
    assert_eq!(candidates.len(), 1);
    assert!(listed["action"].is_null());
    let item = candidates[0]["item"].as_str().expect("item")[..12].to_string();
    assert_eq!(jail.json(&["sweep", "artifacts"]).0, 2);

    let plan = listed["planId"].as_str().expect("plan")[..12].to_string();
    let apply = [
        "sweep",
        "artifacts",
        folder,
        "--item",
        &item,
        "--apply",
        "--plan",
        &plan,
        "--yes",
    ];
    let (code, moved) = jail.json(&apply);
    assert_eq!(code, 0, "{moved}");
    assert_eq!(moved["action"]["entries"][0]["result"], "moved");
    assert!(!target.exists());
    assert!(jail.path("Projects/rusty/Cargo.toml").exists());
}

#[test]
fn apps_refuse_what_cannot_be_proven() {
    let jail = Jail::create().expect("jail");
    let (code, _) = jail.json(&["apps", "leftovers", "not-an-identifier"]);
    // macOS: the identifier is refused before any lookup; elsewhere apps
    // are left to the system's own uninstaller.
    assert_eq!(code, 3);
}

#[test]
fn startup_and_processes_answer_and_refuse_a_stale_process() {
    let jail = Jail::create().expect("jail");
    let (code, listed) = jail.json(&["startup", "list"]);
    assert_eq!(code, 0, "{listed}");
    assert!(listed["items"].is_array());
    let (code, shown) = jail.json(&["processes", "list", "--limit", "3"]);
    assert_eq!(code, 0, "{shown}");
    assert!(
        shown["processes"]
            .as_array()
            .is_some_and(|rows| rows.len() <= 3)
    );
    // A start time no process has: never acted on.
    let (code, _) = jail.json(&["processes", "end", "1", "--started", "1", "--yes"]);
    assert_eq!(code, 3);
}

/// The 68-byte EICAR test string, put together from pieces.
fn eicar() -> Vec<u8> {
    let pieces = [
        "X5O!P%@AP[4\\PZX54(P^)7CC)7}",
        "$EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!",
        "$H+H*",
    ];
    pieces.concat().into_bytes()
}

/// A pack of Arkwren's own rules, signed with the development key the
/// program checks packs against.
fn own_pack(jail: &Jail, version: u64, name: &str) -> PathBuf {
    let (bytes, _) = security::build_pack(
        &[security::SourceFile {
            origin: "arkwren",
            file: "arkwren.yar",
            text: security::OWN_RULES,
            licence: security::LicenceOrigin::Repository("MIT".to_string()),
            denied: &[],
        }],
        security::ALLOWED_IN_MAIN_PACK,
        version,
        &[0x41; 32],
    )
    .expect("pack");
    let path = jail.path(name);
    fs::write(&path, bytes).expect("write pack");
    path
}

#[test]
fn security_scan_flags_a_threat_and_only_simulates_its_quarantine() {
    let jail = Jail::create().expect("jail");
    let (code, _) = jail.json(&["security", "scan", jail.root.to_str().expect("utf-8")]);
    assert_eq!(code, 3, "no pack installed: refused");
    let pack = own_pack(&jail, 2, "pack-2.bin");
    let (code, value) = jail.json(&["security", "pack", "install", pack.to_str().expect("utf-8")]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["version"], 2);
    let older = own_pack(&jail, 1, "pack-1.bin");
    let (code, _) = jail.json(&[
        "security",
        "pack",
        "install",
        older.to_str().expect("utf-8"),
    ]);
    assert_eq!(code, 3, "an older pack is refused");
    let threat = jail
        .write_old("Downloads/sample.com", &eicar())
        .expect("threat");
    jail.write_old("Downloads/notes.txt", b"ordinary text")
        .expect("plain");
    let folder = jail.path("Downloads");
    let (code, value) = jail.json(&["security", "scan", folder.to_str().expect("utf-8"), "--all"]);
    assert_eq!(code, 0, "{value}");
    let result = &value;
    assert_eq!(result["filesRead"], 2);
    assert_eq!(result["detections"].as_array().expect("list").len(), 1);
    let candidates = result["candidates"].as_array().expect("candidates");
    assert_eq!(candidates.len(), 1);
    assert_eq!(candidates[0]["disposal"], "quarantine");
    assert_eq!(result["action"]["entries"][0]["result"], "simulated");
    assert!(threat.is_file(), "a simulation moves nothing");
    jail.close().expect("close");
}

#[test]
fn security_extensions_reads_the_browser_folders_of_the_home_only() {
    let jail = Jail::create().expect("jail");
    let relative = if cfg!(target_os = "macos") {
        "Library/Application Support/Google/Chrome/Default/Extensions/abc/1.0_0/manifest.json"
    } else if cfg!(target_os = "windows") {
        "AppData/Local/Google/Chrome/User Data/Default/Extensions/abc/1.0_0/manifest.json"
    } else {
        ".config/google-chrome/Default/Extensions/abc/1.0_0/manifest.json"
    };
    jail.write_old(
        relative,
        br#"{"name":"Helper","version":"1.0","permissions":["cookies"]}"#,
    )
    .expect("manifest");
    let (code, value) = jail.json(&["security", "extensions"]);
    assert_eq!(code, 0, "{value}");
    let list = value["extensions"].as_array().expect("list");
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["farReaching"][0], "cookies");
    jail.close().expect("close");
}

#[test]
fn security_permissions_reads_the_consent_database_of_the_home() {
    let jail = Jail::create().expect("jail");
    if cfg!(target_os = "macos") {
        let database = jail.path("Library/Application Support/com.apple.TCC/TCC.db");
        std::fs::create_dir_all(database.parent().expect("parent")).expect("folder");
        let made = Command::new("/usr/bin/sqlite3")
            .arg(&database)
            .arg(
                "CREATE TABLE access (service TEXT, client TEXT, client_type INTEGER, \
                 auth_value INTEGER, last_modified INTEGER); \
                 INSERT INTO access VALUES ('kTCCServiceScreenCapture', 'com.example.share', 0, 2, 1);",
            )
            .status()
            .expect("sqlite3");
        assert!(made.success());
        let (code, value) = jail.json(&["security", "permissions"]);
        assert_eq!(code, 0, "{value}");
        let list = value["permissions"].as_array().expect("list");
        let item = list
            .iter()
            .find(|item| item["client"] == "com.example.share")
            .expect("the pretend decision");
        assert_eq!(item["kind"], "screen-recording");
        assert_eq!(item["decision"], "allowed");
        assert_eq!(item["sensitive"], true);
    } else {
        let (code, value) = jail.json(&["security", "permissions"]);
        assert_eq!(code, 3, "refused off macOS: {value}");
    }
    jail.close().expect("close");
}

#[test]
fn security_privacy_is_offered_on_linux_only_and_its_history_starts_empty() {
    let jail = Jail::create().expect("jail");
    let (code, value) = jail.json(&["security", "privacy", "history"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["changes"].as_array().map(Vec::len), Some(0));
    let (code, value) = jail.json(&["security", "privacy", "list"]);
    if cfg!(target_os = "linux") {
        assert_eq!(code, 0, "{value}");
        assert_eq!(value["settings"].as_array().map(Vec::len), Some(4));
    } else {
        assert_eq!(code, 3, "refused: {value}");
    }
    jail.close().expect("close");
}

#[test]
fn status_reads_the_machine_and_scores_it() {
    let jail = Jail::create().expect("jail");
    let (code, value) = jail.json(&["status"]);
    assert_eq!(code, 0, "{value}");
    let score = value["score"].as_u64().expect("score");
    assert!(score <= 100);
    assert!(value["memory"]["total"].as_u64().expect("memory") > 0);
    assert!(!value["cpu"]["cores"].as_array().expect("cores").is_empty());
    jail.close().expect("close");
}

#[test]
fn maintenance_lists_its_tasks_and_only_simulates_without_apply() {
    let jail = Jail::create().expect("jail");
    let (code, value) = jail.json(&["maintenance", "list"]);
    assert_eq!(code, 0, "{value}");
    let ids: Vec<&str> = value["tasks"]
        .as_array()
        .expect("tasks")
        .iter()
        .filter_map(|task| task["id"].as_str())
        .collect();
    assert!(ids.contains(&"dns-flush") && ids.contains(&"login-items-check"));
    let (code, _) = jail.json(&["maintenance", "run", "no-such-task"]);
    assert_eq!(code, 3);
    let (code, value) = jail.json(&["maintenance", "run", "login-items-check"]);
    assert_eq!(code, 0, "{value}");
    if cfg!(target_os = "macos") {
        jail.write_old("Library/Preferences/com.example.bad.plist", b"\x00 broken")
            .expect("bad plist");
        let (code, value) = jail.json(&["maintenance", "run", "preferences-check"]);
        assert_eq!(code, 0, "{value}");
        assert_eq!(value["unreadable"].as_array().map(Vec::len), Some(1));
        assert!(
            jail.path("Library/Preferences/com.example.bad.plist")
                .is_file()
        );
        let (code, value) = jail.json(&["maintenance", "run", "quicklook-cache"]);
        assert_eq!(code, 0, "{value}");
        assert_eq!(value["simulated"], true);
        let (code, _) = jail.json(&["maintenance", "run", "dns-flush"]);
        assert_eq!(code, 3, "needs administrator rights on macOS");
        let (code, _) = jail.json(&["maintenance", "run", "compact-safari"]);
        assert_eq!(code, 3, "no database in the pretend home");
    } else {
        let (code, value) = jail.json(&["maintenance", "run", "dns-flush"]);
        assert_eq!(code, 0, "{value}");
        assert_eq!(value["simulated"], true);
    }
    jail.close().expect("close");
}

#[test]
fn apps_intel_only_reads_without_an_app_and_refuses_an_unknown_one() {
    let jail = Jail::create().expect("jail");
    let (code, value) = jail.json(&["apps", "intel"]);
    if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        assert_eq!(code, 0, "{value}");
        assert!(value["total"].is_u64());
        let (code, _) = jail.json(&["apps", "intel", "No Such App Here"]);
        assert_eq!(code, 2, "an unknown app is a usage error");
    } else {
        assert_eq!(code, 3, "{value}");
    }
    jail.close().expect("close");
}

#[test]
fn finder_metadata_needs_one_external_volume() {
    let jail = Jail::create().expect("jail");
    let (code, _) = jail.json(&["sweep", "finder-metadata"]);
    assert_eq!(code, 2, "a volume is required");
    let home = jail.path("Documents").display().to_string();
    let (code, value) = jail.json(&["sweep", "finder-metadata", &home]);
    assert_eq!(code, 3, "{value}");
    jail.close().expect("close");
}

#[test]
fn uninstall_simulates_by_default_and_completions_name_every_command() {
    let jail = Jail::create().expect("jail");
    let (code, value) = jail.json(&["config", "set", "language", "en"]);
    assert_eq!(code, 0, "{value}");
    let (code, value) = jail.json(&["uninstall"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["simulated"], true);
    let listed = value["remove"].as_array().expect("remove").len();
    assert!(listed >= 1, "{value}");
    let (code, value) = jail.json(&["uninstall", "--apply", "--yes"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["removed"].as_array().map(Vec::len), Some(listed));
    let (code, value) = jail.json(&["uninstall"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["remove"].as_array().map(Vec::len), Some(0));
    for shell in ["bash", "zsh", "fish", "powershell"] {
        let (code, value) = jail.json(&["completions", shell]);
        assert_eq!(code, 0, "{value}");
        let script = value["script"].as_str().expect("script");
        assert!(
            script.contains("maintenance") && script.contains("uninstall"),
            "{shell}"
        );
    }
    jail.close().expect("close");
}

#[test]
fn without_the_service_the_program_says_what_is_missing() {
    let jail = Jail::create().expect("jail");
    let (code, value) = jail.json(&["service", "status"]);
    assert_eq!(code, 0, "{value}");
    assert_eq!(value["service"]["running"], false, "{value}");
    assert_eq!(value["lastScan"], serde_json::Value::Null);
    jail.close().expect("close");
}
