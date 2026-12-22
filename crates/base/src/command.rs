//! Runs a system program: absolute path, separate arguments, no shell, a
//! time limit and a cap on what is kept of its output. Both output pipes are
//! drained while the program runs, so a talkative program never blocks.

use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// What a finished program printed, cut at the cap.
#[derive(Debug)]
pub(crate) struct Ran {
    pub success: bool,
    /// The exit code, when the program ended on its own.
    pub code: Option<i32>,
    pub stdout: Vec<u8>,
    /// What it printed on its error output, cut at the same cap.
    pub stderr: Vec<u8>,
    /// The program printed more than the cap.
    pub cut: bool,
}

/// The only programs this module starts. Each one only reads (`sqlite3`
/// is always given `-readonly`); Defender is
/// always started with `-DisableRemediation`, so it acts on nothing.
#[cfg(not(test))]
const PROGRAMS: &[&str] = &[
    "/usr/sbin/spctl",
    "/usr/libexec/ApplicationFirewall/socketfilterfw",
    "/usr/bin/csrutil",
    "/usr/bin/mdfind",
    "/usr/bin/mdls",
    "/usr/bin/codesign",
    "/usr/bin/sqlite3",
    "/usr/bin/mdutil",
    "/usr/bin/tmutil",
    "/usr/bin/xcrun",
    "/opt/homebrew/bin/brew",
    "/usr/local/bin/brew",
    "/usr/sbin/diskutil",
    DEFENDER,
    #[cfg(target_os = "macos")]
    "/usr/bin/curl",
];
#[cfg(test)]
const PROGRAMS: &[&str] = &[
    "/usr/sbin/spctl",
    "/usr/libexec/ApplicationFirewall/socketfilterfw",
    "/usr/bin/csrutil",
    "/usr/bin/mdfind",
    "/usr/bin/mdls",
    "/usr/bin/codesign",
    "/usr/bin/sqlite3",
    "/usr/bin/mdutil",
    "/usr/bin/tmutil",
    "/usr/bin/xcrun",
    "/opt/homebrew/bin/brew",
    "/usr/local/bin/brew",
    "/usr/sbin/diskutil",
    DEFENDER,
    "/bin/cat",
    "/bin/sleep",
    #[cfg(target_os = "macos")]
    "/usr/bin/curl",
];

/// Programs that can also change things are held to their reading use:
/// `sqlite3 -readonly`, `mdutil -s` (indexing status) and `diskutil
/// verifyVolume` (a check that repairs nothing).
fn read_only_use(program: &str, args: &[&str]) -> bool {
    let first = args.first().copied();
    match program {
        "/usr/sbin/spctl" => args == ["--status"],
        "/usr/libexec/ApplicationFirewall/socketfilterfw" => args == ["--getglobalstate"],
        "/usr/bin/csrutil" => args == ["status"],
        #[cfg(target_os = "macos")]
        "/usr/bin/curl" => crate::updates::download_arguments(args),
        "/usr/bin/sqlite3" => first == Some("-readonly"),
        "/usr/bin/mdutil" => first == Some("-s"),
        "/usr/sbin/diskutil" => first == Some("verifyVolume"),
        "/usr/bin/tmutil" => matches!(first, Some("status" | "listlocalsnapshots")),
        "/usr/bin/xcrun" => args == ["simctl", "list", "devices", "unavailable"],
        "/opt/homebrew/bin/brew" | "/usr/local/bin/brew" => args == ["cleanup", "--dry-run"],
        _ => true,
    }
}

/// Microsoft Defender's command-line tool, at the place every Windows 10
/// and 11 has it.
pub(crate) const DEFENDER: &str = r"C:\Program Files\Windows Defender\MpCmdRun.exe";

pub(crate) fn run(
    program: &str,
    args: &[&str],
    limit: Duration,
    max_bytes: usize,
) -> io::Result<Ran> {
    if !read_only_use(program, args) {
        return Err(io::Error::other(format!(
            "{program} is only started here to read"
        )));
    }
    if !PROGRAMS.contains(&program) || !Path::new(program).is_absolute() {
        return Err(io::Error::other(format!(
            "{program} is not a program this module starts"
        )));
    }
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| io::Error::other("no output pipe"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| io::Error::other("no error pipe"))?;
    let out_reader = thread::spawn(move || drain(stdout, max_bytes));
    let err_reader = thread::spawn(move || drain(stderr, max_bytes));
    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if started.elapsed() > limit {
            child.kill()?;
            child.wait()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                format!("{program} took longer than {} s", limit.as_secs()),
            ));
        }
        thread::sleep(Duration::from_millis(10));
    };
    let (stdout, cut) = out_reader
        .join()
        .map_err(|_| io::Error::other("output reader stopped"))??;
    let (stderr, err_cut) = err_reader
        .join()
        .map_err(|_| io::Error::other("error reader stopped"))??;
    Ok(Ran {
        success: status.success(),
        code: status.code(),
        stdout,
        stderr,
        cut: cut || err_cut,
    })
}

/// Keeps the first `max_bytes` and reads the rest away.
fn drain(mut pipe: impl Read, max_bytes: usize) -> io::Result<(Vec<u8>, bool)> {
    let mut kept = Vec::new();
    let mut cut = false;
    let mut buffer = [0u8; 8192];
    loop {
        let read = pipe.read(&mut buffer)?;
        if read == 0 {
            return Ok((kept, cut));
        }
        let room = max_bytes.saturating_sub(kept.len());
        if read > room {
            cut = true;
        }
        kept.extend_from_slice(&buffer[..read.min(room)]);
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn output_is_capped_and_a_slow_program_is_stopped() {
        let lock = concat!(env!("CARGO_MANIFEST_DIR"), "/../../Cargo.lock");
        let ran = run("/bin/cat", &[lock], Duration::from_secs(10), 10).expect("run");
        assert!(ran.success && ran.cut);
        assert_eq!(ran.stdout.len(), 10);
        let slow = run("/bin/sleep", &["5"], Duration::from_millis(200), 10);
        assert_eq!(slow.expect_err("stopped").kind(), io::ErrorKind::TimedOut);
        assert!(run("sleep", &["1"], Duration::from_secs(1), 10).is_err());
        assert!(run("/bin/ls", &["/"], Duration::from_secs(1), 10).is_err());
    }

    #[test]
    fn a_program_that_can_change_things_is_held_to_reading() {
        for (program, args) in [
            ("/usr/bin/sqlite3", &["db", "VACUUM;"][..]),
            ("/usr/bin/mdutil", &["-E", "/"][..]),
            ("/usr/sbin/diskutil", &["repairVolume", "/"][..]),
            ("/usr/sbin/diskutil", &[][..]),
        ] {
            let refused = run(program, args, Duration::from_secs(1), 10).expect_err("refused");
            assert!(refused.to_string().contains("only started here to read"));
        }
        for (program, args) in [
            ("/usr/bin/tmutil", &["delete"][..]),
            ("/usr/bin/xcrun", &["simctl", "delete", "unavailable"][..]),
            ("/opt/homebrew/bin/brew", &["cleanup"][..]),
        ] {
            assert!(
                run(program, args, Duration::from_secs(1), 1024).is_err(),
                "{program} {args:?}"
            );
        }
    }
}
