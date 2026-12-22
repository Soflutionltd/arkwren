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
        let path = relative
            .split('/')
            .fold(self.root.clone(), |path, part| path.join(part));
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
    assert_eq!(
        folders[0].loose_files,
        measure(&scratch.root.join("big/one.bin")).allocated
    );
    assert_eq!(
        usage.children(folders[0].id)[0].loose_files,
        measure(&scratch.root.join("big/deep/two.bin")).allocated
    );
    assert_eq!(
        usage.root_folder().expect("root").loose_files,
        usage.loose_files
    );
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

#[test]
fn the_largest_and_the_old_files_are_kept() {
    let scratch = tree();
    let old = scratch.file("small/old.bin", 150_000);
    let file = fs::File::options().write(true).open(&old).expect("open");
    file.set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(400 * 86_400))
        .expect("date");
    drop(file);
    fs::hard_link(
        scratch.root.join("big/one.bin"),
        scratch.root.join("small/one-again.bin"),
    )
    .expect("hard link");
    let wanted = base::MeasureOptions {
        largest_files: 3,
        old_files: 5,
        old_after: std::time::Duration::from_secs(365 * 86_400),
    };
    let usage = base::measure_with(&scratch.root, &wanted, &AtomicBool::new(false), |_| {})
        .expect("measure");
    let names: Vec<_> = usage
        .largest_files
        .iter()
        .map(|file| file.path.file_name().expect("name").to_owned())
        .collect();
    // The second link of one.bin is not listed again.
    assert_eq!(usage.largest_files.len(), 3);
    assert!(names[0] == "one.bin" || names[0] == "one-again.bin");
    assert_eq!(names[1], "two.bin");
    assert_eq!(names[2], "old.bin");
    assert_eq!(usage.old_files.len(), 1);
    assert_eq!(usage.old_files[0].path, old);
}

#[test]
fn the_map_can_be_walked_down() {
    let scratch = tree();
    let usage = measure(&scratch.root);
    let root = usage.root_folder().expect("root");
    assert_eq!(root.allocated, usage.allocated);
    assert_eq!(root.subfolders, 3);
    let big = usage.children(root.id).into_iter().next().expect("big");
    assert_eq!(big.path, scratch.root.join("big"));
    let deep = usage.children(big.id);
    assert_eq!(deep.len(), 1);
    assert_eq!(deep[0].path, scratch.root.join("big/deep"));
    assert_eq!(deep[0].files, 1);
    assert_eq!(usage.every_folder().count(), 5);
}

#[test]
fn a_saved_index_shows_what_grew() {
    let scratch = tree();
    let indexes = Scratch::new();
    let first = measure(&scratch.root).index(100);
    assert_eq!(first.folders.len(), 5);
    assert!(
        base::save_index(&indexes.root, &first)
            .expect("save")
            .is_none()
    );
    scratch.file("small/grown.bin", 2_000_000);
    fs::remove_dir_all(scratch.root.join("empty")).expect("remove");
    let second = measure(&scratch.root).index(200);
    let previous = base::save_index(&indexes.root, &second)
        .expect("save")
        .expect("previous");
    assert_eq!(previous, first);
    let changes = base::compare(&previous, &second, 10);
    // The root and `small` grew by the new file. Which grew more depends on
    // what the removed empty folder took (0 on APFS, a block on ext4).
    let mut first_two: Vec<&str> = changes[..2]
        .iter()
        .map(|change| change.path.as_str())
        .collect();
    first_two.sort_unstable();
    assert_eq!(first_two, ["", "small"]);
    assert!(
        changes[..2]
            .iter()
            .all(|change| change.growth() >= 1_990_000)
    );
    let small = changes
        .iter()
        .find(|change| change.path == "small")
        .expect("small");
    assert!(small.growth() >= 2_000_000);
    assert!(
        changes
            .iter()
            .any(|change| change.path == "empty" && change.after == 0)
    );
    assert_eq!(
        base::load_index(&indexes.root, &scratch.root).expect("load"),
        Some(second)
    );
}

#[test]
fn filter_before_ranking_without_changing_folder_totals() {
    let scratch = tree();
    let expected = scratch.file("small/Work.MOV", 32768);
    scratch.file("small/Media.photoslibrary/Work.mov", 450_000);
    let total = measure(&scratch.root);
    let query =
        base::FileFilter::parse("work type:video folder:small", std::time::SystemTime::now())
            .expect("valid");
    let usage = base::measure_filtered(
        &scratch.root,
        &base::MeasureOptions {
            largest_files: 1,
            ..Default::default()
        },
        Some(query),
        &AtomicBool::new(false),
        |_| {},
    )
    .expect("filtered");
    assert_eq!(usage.allocated, total.allocated);
    assert_eq!(usage.largest_files.len(), 1);
    assert_eq!(usage.largest_files[0].path, expected);
}

#[test]
fn size_filter_uses_file_length_even_when_a_block_is_larger() {
    let scratch = Scratch::new();
    let expected = scratch.file("short.txt", 10);
    scratch.file("other.txt", 101);
    let query = base::FileFilter::parse("max:100b", std::time::SystemTime::now()).expect("valid");
    let usage = base::measure_filtered(
        &scratch.root,
        &base::MeasureOptions {
            largest_files: 10,
            ..Default::default()
        },
        Some(query),
        &AtomicBool::new(false),
        |_| {},
    )
    .expect("filtered");
    assert_eq!(usage.largest_files.len(), 1);
    assert_eq!(usage.largest_files[0].path, expected);
}
