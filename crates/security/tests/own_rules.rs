//! The project's own rules: each synthetic sample matches, ordinary files
//! do not. The EICAR test file is assembled here, never stored whole.

use std::fs;
use std::io::{Cursor, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use security::{Engine, NotScanned, OWN_RULES, RuleSource, ScanLimits, Verdict, scan_files};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static TICK: AtomicU64 = AtomicU64::new(0);
        let base = std::env::var_os("CARGO_TARGET_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        let path = base.join(format!(
            "arkwren-yara-{}-{}",
            std::process::id(),
            TICK.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).expect("folder");
        Self(path)
    }

    fn write(&self, name: &str, content: &[u8]) -> PathBuf {
        let path = self.0.join(name);
        fs::write(&path, content).expect("write");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The 68-byte EICAR test string, put together from pieces.
fn eicar() -> Vec<u8> {
    let pieces = [
        "X5O!P%@AP[4\\PZX54(P^)7CC)7}",
        "$EICAR-STANDARD-",
        "ANTIVIRUS-TEST-FILE!",
        "$H+H*",
    ];
    let text: String = pieces.concat();
    assert_eq!(text.len(), 68);
    text.into_bytes()
}

fn own() -> Engine {
    Engine::compile(&[RuleSource {
        namespace: "arkwren",
        text: OWN_RULES,
    }])
    .expect("own rules compile")
}

#[test]
fn the_test_file_matches_and_ordinary_files_do_not() {
    let folder = Folder::new();
    let sample = folder.write("sample.com", &eicar());
    let mut padded = eicar();
    padded.extend_from_slice(b"\r\n");
    let with_newline = folder.write("sample-newline.com", &padded);
    let text = folder.write(
        "notes.txt",
        b"EICAR-STANDARD-ANTIVIRUS-TEST-FILE! mentioned in a note",
    );
    let empty = folder.write("empty.bin", b"");
    let mut large = eicar();
    large.extend(std::iter::repeat_n(b'A', 4096));
    let buried = folder.write("large.bin", &large);
    let files = vec![sample, with_newline, text, empty, buried];
    let results = scan_files(
        &own(),
        &files,
        ScanLimits::default(),
        &AtomicBool::new(false),
    );
    let verdicts: Vec<bool> = results
        .iter()
        .map(|(_, verdict)| matches!(verdict, Verdict::Detected(_)))
        .collect();
    assert_eq!(verdicts, [true, true, false, false, false]);
    let Verdict::Detected(found) = &results[0].1 else {
        panic!("{results:?}");
    };
    assert_eq!(found[0].rule, "Arkwren_EICAR_Test_File");
    assert_eq!(found[0].namespace, "arkwren");
    assert_eq!(found[0].author.as_deref(), Some("Soflution"));
}

#[test]
fn a_file_that_is_not_read_whole_is_never_called_clean() {
    let folder = Folder::new();
    let big = folder.write("big.bin", &vec![0u8; 4096]);
    let missing = folder.0.join("missing.bin");
    let limits = ScanLimits {
        threads: 2,
        per_file: Duration::from_secs(5),
        max_bytes: 1024,
        ..ScanLimits::default()
    };
    let results = scan_files(&own(), &[big, missing], limits, &AtomicBool::new(false));
    assert_eq!(results[0].1, Verdict::NotScanned(NotScanned::TooLarge));
    assert!(matches!(
        results[1].1,
        Verdict::NotScanned(NotScanned::Unreadable(_))
    ));
    let stopped = scan_files(
        &own(),
        &[folder.write("a.bin", b"a")],
        ScanLimits::default(),
        &AtomicBool::new(true),
    );
    assert_eq!(stopped[0].1, Verdict::NotScanned(NotScanned::Cancelled));
}

#[test]
fn compiled_rules_survive_a_round_trip_and_a_bad_rule_refuses_the_set() {
    let bytes = own().to_bytes().expect("serialize");
    let back = Engine::from_bytes(&bytes).expect("deserialize");
    let folder = Folder::new();
    let sample = folder.write("sample.com", &eicar());
    let results = scan_files(
        &back,
        &[sample],
        ScanLimits::default(),
        &AtomicBool::new(false),
    );
    assert!(matches!(results[0].1, Verdict::Detected(_)));
    let broken = Engine::compile(&[
        RuleSource {
            namespace: "arkwren",
            text: OWN_RULES,
        },
        RuleSource {
            namespace: "broken",
            text: "rule broken { condition: undefined_identifier }",
        },
    ]);
    assert!(broken.is_err());
    assert!(Engine::from_bytes(b"not rules").is_err());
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

/// Twenty ways the test file reaches a disk: alone with the trailing
/// whitespace the EICAR description allows, and packed in every kind of
/// archive this program opens, nested up to the depth limit.
#[test]
fn twenty_variants_of_the_test_file_are_found() {
    use zip::CompressionMethod::{Deflated, Stored};
    let raw = eicar();
    let with = |tail: &[u8]| [raw.as_slice(), tail].concat();
    let zipped = zip_of(&[("eicar.com", &raw)], Deflated);
    let tarred = tar_of(&[("eicar.com", &raw)]);
    let variants: Vec<(&str, Vec<u8>)> = vec![
        ("plain.com", raw.clone()),
        ("crlf.com", with(b"\r\n")),
        ("lf.com", with(b"\n")),
        ("spaces.com", with(&[b' '; 60])),
        ("tabs.com", with(b"\t\t\t")),
        ("eicar.txt", raw.clone()),
        ("no-extension", raw.clone()),
        ("stored.zip", zip_of(&[("eicar.com", &raw)], Stored)),
        ("deflated.zip", zipped.clone()),
        (
            "among-others.zip",
            zip_of(
                &[
                    ("a.txt", b"a"),
                    ("deep/dir/eicar.com", &raw),
                    ("b.txt", b"b"),
                ],
                Deflated,
            ),
        ),
        (
            "twice.zip",
            zip_of(&[("one.com", &raw), ("two.com", &raw)], Deflated),
        ),
        (
            "zip-in-zip.zip",
            zip_of(&[("inner.zip", &zipped)], Deflated),
        ),
        (
            "three-levels.zip",
            zip_of(
                &[("l2.zip", &zip_of(&[("l3.zip", &zipped)], Stored))],
                Stored,
            ),
        ),
        ("eicar.com.gz", gzip_of(&raw)),
        ("eicar.tar", tarred.clone()),
        ("eicar.tar.gz", gzip_of(&tarred)),
        ("zip-in-tar.tar", tar_of(&[("inner.zip", &zipped)])),
        (
            "gz-in-zip.zip",
            zip_of(&[("eicar.com.gz", &gzip_of(&raw))], Stored),
        ),
        (
            "tar-in-zip.zip",
            zip_of(&[("inner.tar", &tarred)], Deflated),
        ),
        ("misnamed.pdf", zipped.clone()),
    ];
    assert_eq!(variants.len(), 20);
    let folder = Folder::new();
    let files: Vec<PathBuf> = variants
        .iter()
        .map(|(name, content)| folder.write(name, content))
        .collect();
    let results = scan_files(
        &own(),
        &files,
        ScanLimits::default(),
        &AtomicBool::new(false),
    );
    for ((name, _), (_, verdict)) in variants.iter().zip(&results) {
        let Verdict::Detected(found) = verdict else {
            panic!("{name}: {verdict:?}");
        };
        assert!(
            found
                .iter()
                .all(|detection| detection.rule == "Arkwren_EICAR_Test_File"),
            "{name}"
        );
    }
    let Verdict::Detected(found) = &results[11].1 else {
        panic!("{:?}", results[11]);
    };
    assert_eq!(found[0].inner.as_deref(), Some("inner.zip!eicar.com"));
    let Verdict::Detected(found) = &results[0].1 else {
        panic!("{:?}", results[0]);
    };
    assert_eq!(found[0].inner, None);
}

#[test]
fn an_archive_read_in_part_is_not_scanned_and_one_too_big_is_left_whole() {
    let folder = Folder::new();
    let bomb = folder.write(
        "bomb.zip",
        &zip_of(
            &[("zeros.bin", &vec![0u8; 16 * 1024 * 1024])],
            zip::CompressionMethod::Deflated,
        ),
    );
    let past = folder.write("padded.com", &[eicar(), vec![b' '; 100]].concat());
    let results = scan_files(
        &own(),
        &[bomb, past],
        ScanLimits::default(),
        &AtomicBool::new(false),
    );
    assert_eq!(
        results[0].1,
        Verdict::NotScanned(NotScanned::Archive(String::new(), security::Unread::Ratio))
    );
    assert_eq!(results[1].1, Verdict::NoMatch);
}
