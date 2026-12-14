//! The disk measure, on folders made inside a temporary directory only.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

struct Scratch {
    root: PathBuf,
}

impl Scratch {
    fn new() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "arkwren-disk-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).expect("scratch");
        let root = fs::canonicalize(&root).expect("canonical");
        Self { root }
    }

    fn file(&self, relative: &str, bytes: usize) -> PathBuf {
        let path = self.root.join(relative);
        fs::create_dir_all(path.parent().expect("parent")).expect("dirs");
        let content: Vec<u8> = (0..bytes).map(|index| (index % 251) as u8).collect();
        fs::write(&path, content).expect("write");
        path
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn measure(path: &Path) -> base::DiskUsage {
    base::measure(path, &AtomicBool::new(false), |_| {}).expect("measure")
}

fn tree() -> Scratch {
    let scratch = Scratch::new();
    scratch.file("big/one.bin", 300_000);
    scratch.file("big/deep/two.bin", 200_000);
    scratch.file("small/three.bin", 10_000);
    scratch.file("loose.txt", 5_000);
    fs::create_dir_all(scratch.root.join("empty")).expect("empty");
    scratch
}

#[test]
fn totals_add_up_by_folder() {
    let scratch = tree();
    let usage = measure(&scratch.root);
    assert_eq!(usage.files, 4);
    assert_eq!(usage.folders, 5);
    let folders = usage.subfolders();
    let names: Vec<_> = folders
        .iter()
        .map(|folder| folder.path.file_name().expect("name").to_owned())
        .collect();
    assert_eq!(names, ["big", "small", "empty"]);
    assert_eq!(folders[0].files, 2);
    assert!(folders[0].allocated >= 500_000);
    assert!(usage.loose_files >= 5_000);
    let parts: u64 = folders.iter().map(|folder| folder.allocated).sum::<u64>() + usage.loose_files;
    // The rest is the root folder's own entry, which some filesystems size at zero.
    assert!(parts <= usage.allocated);
    assert!(usage.allocated - parts <= 64 * 1024);
}

#[cfg(unix)]
#[test]
fn the_total_is_the_one_du_gives() {
    let scratch = tree();
    std::os::unix::fs::symlink("/usr", scratch.root.join("link")).expect("symlink");
    let usage = measure(&scratch.root);
    let output = std::process::Command::new("/usr/bin/du")
        .arg("-sk")
        .arg(&scratch.root)
        .output()
        .expect("du");
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).expect("utf-8");
    let kibibytes: u64 = text
        .split_whitespace()
        .next()
        .expect("number")
        .parse()
        .expect("number");
    assert_eq!(usage.allocated.div_ceil(1024), kibibytes);
}

#[test]
fn a_file_with_two_links_counts_once() {
    let scratch = Scratch::new();
    let original = scratch.file("a/data.bin", 400_000);
    fs::create_dir_all(scratch.root.join("b")).expect("dir");
    fs::hard_link(&original, scratch.root.join("b/data.bin")).expect("hard link");
    let usage = measure(&scratch.root);
    assert_eq!(usage.files, 1);
    assert_eq!(usage.hard_links, 1);
    assert!(usage.allocated >= 400_000);
    assert!(usage.allocated < 800_000);
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_is_not_followed() {
    let scratch = Scratch::new();
    let outside = Scratch::new();
    outside.file("huge.bin", 2_000_000);
    std::os::unix::fs::symlink(&outside.root, scratch.root.join("elsewhere")).expect("symlink");
    let usage = measure(&scratch.root);
    assert_eq!(usage.files, 1);
    assert!(usage.allocated < 100_000);
}

#[cfg(unix)]
#[test]
fn a_sparse_file_counts_what_it_really_takes() {
    let scratch = Scratch::new();
    let file = fs::File::create(scratch.root.join("sparse.img")).expect("create");
    file.set_len(200_000_000).expect("length");
    drop(file);
    let usage = measure(&scratch.root);
    assert!(usage.allocated < 1_000_000, "{}", usage.allocated);
}

#[test]
fn a_cancelled_measure_says_so() {
    let scratch = tree();
    let stopped = AtomicBool::new(true);
    let result = base::measure(&scratch.root, &stopped, |_| {});
    assert!(matches!(result, Err(base::DiskError::Cancelled)));
}

#[test]
fn a_missing_folder_is_an_error() {
    let scratch = Scratch::new();
    let result = base::measure(
        &scratch.root.join("absent"),
        &AtomicBool::new(false),
        |_| {},
    );
    assert!(matches!(result, Err(base::DiskError::Root(_))));
}

#[test]
fn a_file_can_be_measured_alone() {
    let scratch = Scratch::new();
    let file = scratch.file("alone.bin", 50_000);
    let usage = measure(&file);
    assert_eq!(usage.files, 1);
    assert_eq!(usage.folders, 0);
    assert!(usage.allocated >= 50_000);
}

#[cfg(target_os = "macos")]
#[test]
fn an_apfs_clone_is_counted_and_reported() {
    let scratch = Scratch::new();
    let original = scratch.file("original.bin", 1_000_000);
    let output = std::process::Command::new("/bin/cp")
        .arg("-c")
        .arg(&original)
        .arg(scratch.root.join("clone.bin"))
        .output()
        .expect("cp");
    assert!(output.status.success());
    let usage = measure(&scratch.root);
    assert_eq!(usage.files, 2);
    assert_eq!(usage.clones, 2);
    assert!(usage.clone_bytes >= 2_000_000);
}

#[cfg(target_os = "macos")]
struct Mounted {
    mount: PathBuf,
}

#[cfg(target_os = "macos")]
impl Drop for Mounted {
    fn drop(&mut self) {
        let _ = std::process::Command::new("/usr/bin/hdiutil")
            .arg("detach")
            .arg("-force")
            .arg(&self.mount)
            .output();
    }
}

#[cfg(target_os = "macos")]
fn hdiutil(args: &[&std::ffi::OsStr]) {
    let output = std::process::Command::new("/usr/bin/hdiutil")
        .args(args)
        .output()
        .expect("hdiutil");
    assert!(
        output.status.success(),
        "hdiutil: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[cfg(target_os = "macos")]
#[test]
fn another_disk_inside_the_folder_is_not_entered() {
    use std::ffi::OsStr;
    let scratch = tree();
    let image = scratch.root.join("other.dmg");
    let mount = scratch.root.join("other-disk");
    fs::create_dir(&mount).expect("mount dir");
    let name = format!("arkdisk{}", std::process::id());
    hdiutil(&[
        OsStr::new("create"),
        OsStr::new("-size"),
        OsStr::new("16m"),
        OsStr::new("-fs"),
        OsStr::new("APFS"),
        OsStr::new("-volname"),
        OsStr::new(&name),
        OsStr::new("-nospotlight"),
        image.as_os_str(),
    ]);
    hdiutil(&[
        OsStr::new("attach"),
        OsStr::new("-nobrowse"),
        OsStr::new("-noverify"),
        OsStr::new("-noautoopen"),
        OsStr::new("-mountpoint"),
        mount.as_os_str(),
        image.as_os_str(),
    ]);
    let mounted = Mounted { mount };
    fs::write(mounted.mount.join("inside.bin"), vec![7u8; 3_000_000]).expect("write");
    let usage = measure(&scratch.root);
    assert_eq!(usage.other_devices, vec![mounted.mount.clone()]);
    let inside_counted = usage
        .subfolders()
        .iter()
        .any(|folder| folder.path == mounted.mount && folder.allocated >= 3_000_000);
    assert!(!inside_counted);
    assert_eq!(usage.files, 5);
    drop(mounted);
}
