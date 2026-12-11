#![cfg(windows)]

use std::fs::{self, File};
use std::io::Write;
use std::os::windows::fs::{OpenOptionsExt, symlink_file};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use platform::rename_opened_no_replace;

const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
const DELETE: u32 = 0x0001_0000;
const FILE_READ_ATTRIBUTES: u32 = 0x0080;
const GENERIC_READ: u32 = 0x8000_0000;
const SYNCHRONIZE: u32 = 0x0010_0000;
const FILE_TRAVERSE: u32 = 0x20;
const FILE_SHARE_READ: u32 = 0x1;
const FILE_SHARE_WRITE: u32 = 0x2;
const FILE_SHARE_DELETE: u32 = 0x4;

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        // Windows often reports the same clock value for tests that start
        // together. A counter keeps each scratch directory distinct.
        static TICK: AtomicU64 = AtomicU64::new(0);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let tick = TICK.fetch_add(1, Ordering::Relaxed);
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        fs::create_dir_all(&base).expect("temp");
        let root = base.join(format!(
            "arkwren-platform-{}-{}-{}",
            std::process::id(),
            nanos,
            tick
        ));
        fs::create_dir(&root).expect("scratch");
        Self {
            root: fs::canonicalize(&root).expect("canonical"),
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn open_object(path: &Path, share_delete: bool) -> File {
    let share = if share_delete {
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
    } else {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    };
    File::options()
        .access_mode(DELETE | FILE_READ_ATTRIBUTES | GENERIC_READ | SYNCHRONIZE)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .expect("open")
}

fn open_dir(path: &Path) -> File {
    open_dir_shared(path, false)
}

fn open_dir_shared(path: &Path, share_delete: bool) -> File {
    let share = if share_delete {
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE
    } else {
        FILE_SHARE_READ | FILE_SHARE_WRITE
    };
    File::options()
        .access_mode(0x0001 | 0x0002 | 0x0004 | FILE_TRAVERSE | SYNCHRONIZE)
        .share_mode(share)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .expect("open dir")
}

#[test]
fn a_symlink_is_renamed_and_its_target_stays() {
    let scratch = Scratch::new();
    let target = scratch.root.join("target.txt");
    fs::write(&target, b"kept").expect("target");
    let link = scratch.root.join("link.txt");
    symlink_file(&target, &link).expect("symlink");
    let source = open_object(&link, false);
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    rename_opened_no_replace(&source, &open_dir(&dest), "moved.txt".as_ref()).expect("rename");
    drop(source);
    assert_eq!(fs::read(&target).expect("target remains"), b"kept");
    assert!(!link.exists());
    assert_eq!(fs::read(dest.join("moved.txt")).expect("moved"), b"kept");
}

#[test]
fn a_junction_is_renamed_and_its_target_stays() {
    let scratch = Scratch::new();
    let target = scratch.root.join("folder");
    fs::create_dir(&target).expect("folder");
    fs::write(target.join("inside.txt"), b"inside").expect("inside");
    let junction = scratch.root.join("junction");
    junction::create(&target, &junction).expect("junction");
    let source = open_object(&junction, false);
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    rename_opened_no_replace(&source, &open_dir(&dest), "moved".as_ref()).expect("rename");
    drop(source);
    assert_eq!(
        fs::read(target.join("inside.txt")).expect("target"),
        b"inside"
    );
    assert!(!junction.exists());
    assert!(dest.join("moved").exists());
}

#[test]
fn the_opened_object_is_renamed_when_the_path_is_replaced() {
    let scratch = Scratch::new();
    let path = scratch.root.join("item.txt");
    fs::write(&path, b"original").expect("original");
    let source = open_object(&path, true);
    fs::rename(&path, scratch.root.join("aside.txt")).expect("aside");
    fs::write(&path, b"replacement").expect("replacement");
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    rename_opened_no_replace(&source, &open_dir(&dest), "moved.txt".as_ref()).expect("rename");
    drop(source);
    assert_eq!(fs::read(&path).expect("replacement stays"), b"replacement");
    assert_eq!(
        fs::read(dest.join("moved.txt")).expect("original moved"),
        b"original"
    );
}

#[test]
fn an_existing_destination_is_left_in_place() {
    let scratch = Scratch::new();
    let path = scratch.root.join("item.txt");
    fs::write(&path, b"source").expect("source");
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    fs::write(dest.join("moved.txt"), b"already").expect("exists");
    let source = open_object(&path, false);
    let failed = rename_opened_no_replace(&source, &open_dir(&dest), "moved.txt".as_ref()).is_err();
    drop(source);
    assert!(failed);
    assert_eq!(fs::read(&path).expect("source stays"), b"source");
    assert_eq!(
        fs::read(dest.join("moved.txt")).expect("dest stays"),
        b"already"
    );
}

#[test]
fn a_long_name_and_a_non_ascii_name_are_renamed() {
    let scratch = Scratch::new();
    let path = scratch.root.join("item.txt");
    fs::write(&path, b"body").expect("body");
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    let directory = open_dir(&dest);
    let long_name = format!("{}.txt", "n".repeat(200));
    let source = open_object(&path, false);
    rename_opened_no_replace(&source, &directory, long_name.as_ref()).expect("long");
    drop(source);
    assert_eq!(fs::read(dest.join(&long_name)).expect("long file"), b"body");

    let path = dest.join(&long_name);
    let source = open_object(&path, false);
    rename_opened_no_replace(&source, &directory, "données.txt".as_ref()).expect("unicode");
    drop(source);
    assert_eq!(
        fs::read(dest.join("données.txt")).expect("unicode file"),
        b"body"
    );
    let _ = Write::flush(&mut std::io::stdout());
}

#[test]
fn a_destination_replaced_by_a_junction_does_not_receive_the_file() {
    let scratch = Scratch::new();
    let path = scratch.root.join("item.txt");
    fs::write(&path, b"body").expect("body");
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    let directory = open_dir_shared(&dest, true);
    let aside = scratch.root.join("dest-aside");
    let bait = scratch.root.join("bait");
    fs::create_dir(&bait).expect("bait");
    if let Err(error) = fs::rename(&dest, &aside) {
        eprintln!("windows kept the open directory in place: {error}");
        drop(directory);
        assert_eq!(fs::read(&path).expect("source stays"), b"body");
        assert!(!bait.join("moved.txt").exists());
        return;
    }
    junction::create(&bait, &dest).expect("junction");
    let source = open_object(&path, false);
    rename_opened_no_replace(&source, &directory, "moved.txt".as_ref()).expect("rename");
    drop(source);
    drop(directory);
    assert!(
        !bait.join("moved.txt").exists(),
        "file followed the junction into {}",
        bait.display()
    );
    assert_eq!(
        fs::read(aside.join("moved.txt")).expect("original directory"),
        b"body"
    );
}

#[test]
fn a_name_with_a_separator_is_rejected() {
    let scratch = Scratch::new();
    let path = scratch.root.join("item.txt");
    fs::write(&path, b"body").expect("body");
    let dest = scratch.root.join("dest");
    fs::create_dir(&dest).expect("dest");
    let source = open_object(&path, false);
    assert!(
        rename_opened_no_replace(&source, &open_dir(&dest), r"nested\name.txt".as_ref()).is_err()
    );
    assert_eq!(fs::read(&path).expect("stays"), b"body");
}
