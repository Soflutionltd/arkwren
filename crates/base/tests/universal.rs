//! Reading universal file headers, on files written in a test folder.

use std::fs;
use std::path::PathBuf;

use base::fat_slices;

fn file(name: &str, bytes: &[u8]) -> PathBuf {
    let base = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let path = base.join(format!("arkwren-universal-{name}-{}", std::process::id()));
    fs::write(&path, bytes).expect("write");
    path
}

fn fat(slices: &[(u32, u32, u32)], length: usize) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend(0xcafe_babe_u32.to_be_bytes());
    bytes.extend(u32::try_from(slices.len()).expect("count").to_be_bytes());
    for (cpu, offset, size) in slices {
        bytes.extend(cpu.to_be_bytes());
        bytes.extend(0u32.to_be_bytes());
        bytes.extend(offset.to_be_bytes());
        bytes.extend(size.to_be_bytes());
        bytes.extend(14u32.to_be_bytes());
    }
    bytes.resize(length, 0);
    bytes
}

#[test]
fn a_universal_header_gives_each_slice() {
    let path = file(
        "fat",
        &fat(
            &[(0x0100_0007, 4096, 1000), (0x0100_000c, 8192, 2000)],
            10_240,
        ),
    );
    let slices = fat_slices(&path).expect("fat");
    assert_eq!(slices.len(), 2);
    assert_eq!((slices[0].cpu, slices[0].size), (0x0100_0007, 1000));
    assert_eq!((slices[1].cpu, slices[1].size), (0x0100_000c, 2000));
}

#[test]
fn a_java_class_or_a_short_file_is_not_universal() {
    let mut java = 0xcafe_babe_u32.to_be_bytes().to_vec();
    java.extend([0, 0, 0, 65]);
    java.resize(200, 0);
    assert!(fat_slices(&file("java", &java)).is_none());
    let beyond = fat(&[(0x0100_000c, 4096, 99_999)], 5000);
    assert!(fat_slices(&file("beyond", &beyond)).is_none());
    assert!(fat_slices(&file("short", b"\xca\xfe")).is_none());
}
