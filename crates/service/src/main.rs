//! `arkwren-service serve`: listens on the local socket and answers the app.
//! `arkwren-service scan`: the scheduled scan. It counts what the inventory can
//! find for the person running it, saves that report, and changes nothing.

use std::io::Write;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

struct Setup {
    env: base::EnvMap,
    home: String,
    places: base::Places,
    settings: base::Settings,
}

fn setup() -> Result<Setup, String> {
    let os = base::host_os();
    let variables = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)));
    let env = base::process_environment(os, variables);
    let places = base::places(os, &env).map_err(|error| error.to_string())?;
    let settings = base::load_settings(&places.settings_file).map_err(|error| error.to_string())?;
    let home = env
        .get("HOME")
        .ok_or_else(|| "HOME is missing".to_string())?
        .to_string();
    Ok(Setup {
        env,
        home,
        places,
        settings,
    })
}

/// Every file under `folder`, without following links.
fn files_under(folder: &std::path::Path, stop: &AtomicBool) -> Vec<std::path::PathBuf> {
    let mut files = Vec::new();
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        // A folder that cannot be read is not scanned; nothing is assumed.
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            if stop.load(Ordering::Acquire) {
                return Vec::new();
            }
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => pending.push(entry.path()),
                Ok(kind) if kind.is_file() => files.push(entry.path()),
                _ => {}
            }
        }
    }
    files.sort();
    files
}

/// The scheduled scan: what could be cleaned, and malware in the folders
/// where new files arrive (Downloads and Desktop). It saves a report and
/// changes nothing. Without an installed rule pack the malware part is
/// skipped and the report says so.
fn scan() -> Result<(), String> {
    let setup = setup()?;
    let Some(_gate) = base::desktop::acquire(&setup.places).map_err(|e| e.to_string())? else {
        return Ok(());
    };
    let paused = || base::desktop::paused(&setup.places);
    if paused().map_err(|e| e.to_string())? {
        return Ok(());
    }
    let stop = AtomicBool::new(false);
    let done = AtomicBool::new(false);
    std::thread::scope(|scope| {
        scope.spawn(|| {
            while !done.load(Ordering::Acquire) {
                if !matches!(paused(), Ok(false)) {
                    stop.store(true, Ordering::Release);
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(150));
            }
        });
        let result = run_scan(&setup, &stop);
        done.store(true, Ordering::Release);
        if stop.load(Ordering::Acquire) {
            Ok(())
        } else {
            result
        }
    })
}

fn scan_counts<'a>(verdicts: impl Iterator<Item = &'a security::Verdict>) -> (u64, Option<u64>) {
    let (mut scanned, mut threats) = (0, 0);
    for verdict in verdicts {
        match verdict {
            security::Verdict::NotScanned(_) => continue,
            security::Verdict::Detected(_) => threats += 1,
            security::Verdict::NoMatch => {}
        }
        scanned += 1;
    }
    (scanned, (scanned > 0).then_some(threats))
}

fn run_scan(setup: &Setup, stop: &AtomicBool) -> Result<(), String> {
    let mut withheld = Vec::new();
    let mut counts = (0, None);
    if let Some((_, engine)) = security::desktop_pack(&setup.places.rule_packs)? {
        let home = std::path::Path::new(&setup.home);
        let mut files = files_under(&home.join("Downloads"), stop);
        files.extend(files_under(&home.join("Desktop"), stop));
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        let results = security::scan_files(&engine, &files, security::ScanLimits::default(), stop);
        if stop.load(Ordering::Acquire) {
            return Ok(());
        }
        counts = scan_counts(results.iter().map(|(_, v)| v));
        withheld.extend(
            results
                .into_iter()
                .filter_map(|(path, verdict)| match verdict {
                    security::Verdict::NoMatch
                    | security::Verdict::NotScanned(security::NotScanned::TooLarge) => None,
                    _ => Some(path),
                }),
        );
    }
    let paths = withheld
        .iter()
        .map(|path| path.as_path())
        .collect::<Vec<_>>();
    let plan = base::inventory_plan(
        &setup.env,
        &setup.places,
        &paths,
        SystemTime::now(),
        &|| stop.load(Ordering::Acquire),
    )?;
    let mut report = base::ScheduledReport::from_plan(&plan);
    (report.scanned, report.threats) = counts;
    if !stop.load(Ordering::Acquire)
        && !base::desktop::paused(&setup.places).map_err(|e| e.to_string())?
    {
        base::save_scheduled_report(&setup.places, &report)?;
    }
    Ok(())
}

#[cfg(feature = "dev")]
fn policy(setup: &Setup) -> Result<service::Policy, String> {
    use std::os::unix::fs::MetadataExt;
    // The development service accepts its own user only: the owner of the
    // home folder it was started in.
    let uid = std::fs::metadata(&setup.home)
        .map_err(|error| error.to_string())?
        .uid();
    Ok(service::Policy::SameUser { uid })
}

#[cfg(all(unix, not(feature = "dev")))]
fn policy(_setup: &Setup) -> Result<service::Policy, String> {
    Ok(service::Policy::Signed {
        team: service::APPLE_TEAM.to_string(),
        identifiers: vec![base::PRODUCT.identifier.to_string()],
    })
}

#[cfg(unix)]
fn serve() -> Result<(), String> {
    let setup = setup()?;
    let policy = policy(&setup)?;
    let socket = service::socket_path(&setup.places);
    let service = service::Service {
        // No cleaning rule needs elevated rights today: the service's rule
        // scope is empty and it only runs its closed list of tasks.
        rules: Vec::new(),
        env: setup.env,
        home: setup.home,
        places: setup.places,
        settings: setup.settings,
        policy,
        tasks: vec!["dns-flush".to_string()],
    };
    let listener = service::listen(&socket, !cfg!(feature = "dev"))
        .map_err(|error| format!("{}: {error}", socket.display()))?;
    service::run(&listener, &service).map_err(|error| error.to_string())
}

#[cfg(not(unix))]
fn serve() -> Result<(), String> {
    Err("the service does not listen on this system yet".to_string())
}

fn main() -> ExitCode {
    let result = match std::env::args().nth(1).as_deref() {
        Some("serve") => serve(),
        Some("scan") => scan(),
        _ => Err("usage: arkwren-service serve | scan".to_string()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            // Nothing can be done when the error output is closed.
            let _ = writeln!(std::io::stderr(), "{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod count_tests {
    #[test]
    fn skipped_files_never_make_a_clean_report() {
        use security::{NotScanned, Verdict};
        let skipped = Verdict::NotScanned(NotScanned::TooLarge);
        assert_eq!(super::scan_counts([&skipped].into_iter()), (0, None));
        assert_eq!(
            super::scan_counts(
                [&skipped, &Verdict::NoMatch, &Verdict::Detected(vec![])].into_iter()
            ),
            (2, Some(1))
        );
    }
}
