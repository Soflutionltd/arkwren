//! Archives: what is inside is scanned, in memory, and every limit holds.
//! The EICAR test file is assembled here, never stored whole.

use std::io::{Cursor, Write};
use std::time::Duration;

use proptest::prelude::*;
use security::{ArchiveLimits, Engine, OWN_RULES, RuleSource, Unread, scan_archive};

fn eicar() -> Vec<u8> {
    [
        "X5O!P%@AP[4\\PZX54(P^)7CC)7}",
        "$EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!",
        "$H+H*",
    ]
    .concat()
    .into_bytes()
}

fn own() -> Engine {
    Engine::compile(&[RuleSource {
        namespace: "arkwren",
        text: OWN_RULES,
    }])
    .expect("own rules compile")
}

fn zip_of(entries: &[(&str, &[u8])], method: zip::CompressionMethod) -> Vec<u8> {
    let mut writer = zip::ZipWriter::new(Cursor::new(Vec::new()));
    let options = zip::write::SimpleFileOptions::default().compression_method(method);
    for (name, content) in entries {
        writer.start_file(*name, options).expect("start");
        writer.write_all(content).expect("write");
    }
    writer.finish().expect("finish").into_inner()
}

fn gzip_of(content: &[u8]) -> Vec<u8> {
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    encoder.write_all(content).expect("write");
    encoder.finish().expect("finish")
}

fn tar_of(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut builder = tar::Builder::new(Vec::new());
    for (name, content) in entries {
        let mut header = tar::Header::new_ustar();
        header.set_size(content.len() as u64);
        header.set_mode(0o644);
        header.set_cksum();
        builder
            .append_data(&mut header, name, *content)
            .expect("append");
    }
    builder.into_inner().expect("finish")
}

fn scan(bytes: &[u8], limits: ArchiveLimits) -> security::Inside {
    let engine = own();
    engine.with_scanner(|scanner| scan_archive(scanner, bytes, limits))
}

fn found(inside: &security::Inside) -> Vec<String> {
    inside
        .detections
        .iter()
        .map(|(path, _)| path.clone())
        .collect()
}

#[test]
fn the_test_file_is_found_inside_every_kind_and_through_nesting() {
    let sample = eicar();
    let deflated = zip_of(
        &[("readme.txt", b"hello"), ("bin/sample.com", &sample)],
        zip::CompressionMethod::Deflated,
    );
    assert_eq!(
        found(&scan(&deflated, ArchiveLimits::default())),
        ["bin/sample.com"]
    );
    let stored = zip_of(&[("sample.com", &sample)], zip::CompressionMethod::Stored);
    assert_eq!(
        found(&scan(&stored, ArchiveLimits::default())),
        ["sample.com"]
    );
    assert_eq!(
        found(&scan(&gzip_of(&sample), ArchiveLimits::default())),
        ["(gzip)"]
    );
    let tarred = tar_of(&[("a.txt", b"a"), ("dir/sample.com", &sample)]);
    assert_eq!(
        found(&scan(&tarred, ArchiveLimits::default())),
        ["dir/sample.com"]
    );
    assert_eq!(
        found(&scan(&gzip_of(&tarred), ArchiveLimits::default())),
        ["(gzip)!dir/sample.com"]
    );
    let nested = zip_of(
        &[("inner.zip", &deflated)],
        zip::CompressionMethod::Deflated,
    );
    let inside = scan(&nested, ArchiveLimits::default());
    assert_eq!(found(&inside), ["inner.zip!bin/sample.com"]);
    assert!(inside.unread.is_empty(), "{:?}", inside.unread);
    let clean = zip_of(
        &[("a.txt", b"nothing here")],
        zip::CompressionMethod::Deflated,
    );
    let inside = scan(&clean, ArchiveLimits::default());
    assert!(inside.detections.is_empty() && inside.unread.is_empty());
}

#[test]
fn a_decompression_bomb_stops_at_the_ratio_or_the_size() {
    let zeros = vec![0u8; 16 * 1024 * 1024];
    let bomb = zip_of(&[("zeros.bin", &zeros)], zip::CompressionMethod::Deflated);
    assert!(bomb.len() < 100 * 1024, "{}", bomb.len());
    let inside = scan(&bomb, ArchiveLimits::default());
    assert_eq!(inside.unread, [(String::new(), Unread::Ratio)]);
    let small = ArchiveLimits {
        entry_bytes: 1024,
        ratio: u64::MAX,
        ..ArchiveLimits::default()
    };
    assert_eq!(
        scan(&bomb, small).unread,
        [(String::new(), Unread::TooLarge)]
    );
    let gz = gzip_of(&zeros);
    assert_eq!(
        scan(&gz, ArchiveLimits::default()).unread,
        [(String::new(), Unread::Ratio)]
    );
}

#[test]
fn depth_entries_and_time_are_bounded() {
    let mut nested = zip_of(&[("sample.com", &eicar())], zip::CompressionMethod::Stored);
    for level in 0..6 {
        nested = zip_of(
            &[(&format!("level{level}.zip"), &nested)],
            zip::CompressionMethod::Stored,
        );
    }
    let inside = scan(&nested, ArchiveLimits::default());
    assert!(inside.detections.is_empty());
    assert!(
        inside.unread.iter().any(|(_, why)| *why == Unread::TooDeep),
        "{:?}",
        inside.unread
    );
    let names: Vec<String> = (0..10).map(|index| format!("f{index}.txt")).collect();
    let many: Vec<(&str, &[u8])> = names
        .iter()
        .map(|name| (name.as_str(), &b"x"[..]))
        .collect();
    let wide = zip_of(&many, zip::CompressionMethod::Stored);
    let few = ArchiveLimits {
        entries: 5,
        ..ArchiveLimits::default()
    };
    assert_eq!(
        scan(&wide, few).unread,
        [(String::new(), Unread::TooManyEntries)]
    );
    let no_time = ArchiveLimits {
        time: Duration::ZERO,
        ..ArchiveLimits::default()
    };
    std::thread::sleep(Duration::from_millis(2));
    assert_eq!(
        scan(&wide, no_time).unread,
        [(String::new(), Unread::Timeout)]
    );
}

#[test]
fn an_encrypted_entry_is_unread_never_clean() {
    let mut bytes = zip_of(&[("secret.com", &eicar())], zip::CompressionMethod::Stored);
    // Set the "encrypted" flag in the local header (offset 6) and in the
    // central directory header (offset 8), as an encrypting tool would.
    bytes[6] |= 1;
    let central = bytes
        .windows(4)
        .position(|window| window == b"PK\x01\x02")
        .expect("central directory");
    bytes[central + 8] |= 1;
    let inside = scan(&bytes, ArchiveLimits::default());
    assert_eq!(
        inside.unread,
        [("secret.com".to_string(), Unread::Encrypted)]
    );
    assert!(inside.detections.is_empty());
}

#[test]
fn damaged_archives_are_reported_not_trusted() {
    let mut bytes = zip_of(&[("a.txt", b"hello")], zip::CompressionMethod::Deflated);
    let length = bytes.len();
    bytes.truncate(length - 10);
    let inside = scan(&bytes, ArchiveLimits::default());
    assert!(
        matches!(inside.unread[..], [(_, Unread::Unreadable(_))]),
        "{inside:?}"
    );
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Any bytes, and any change to a real archive, end without a panic
    /// and within the limits.
    #[test]
    fn any_input_ends_safely(
        noise in proptest::collection::vec(any::<u8>(), 0..4096),
        changes in proptest::collection::vec((any::<usize>(), any::<u8>()), 0..16),
        kind in 0u8..3,
    ) {
        let engine = own();
        let limits = ArchiveLimits {
            total_bytes: 8 * 1024 * 1024,
            time: Duration::from_secs(5),
            ..ArchiveLimits::default()
        };
        engine.with_scanner(|scanner| scan_archive(scanner, &noise, limits));
        let mut real = match kind {
            0 => zip_of(&[("a.txt", &noise), ("b.com", &eicar())], zip::CompressionMethod::Deflated),
            1 => gzip_of(&noise),
            _ => tar_of(&[("a.txt", &noise)]),
        };
        let length = real.len();
        for (at, value) in changes {
            real[at % length] = value;
        }
        let started = std::time::Instant::now();
        let inside = engine.with_scanner(|scanner| scan_archive(scanner, &real, limits));
        prop_assert!(started.elapsed() < Duration::from_secs(10));
        prop_assert!(inside.entries <= limits.entries);
    }
}
