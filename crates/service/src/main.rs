//! `arkwren-service serve`: listens on the local socket and answers the app.
//! `arkwren-service scan`: the scheduled scan. It counts what the rules
//! find for the person running it, saves that report, and changes nothing.

use std::io::Write;
use std::process::ExitCode;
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

fn scan() -> Result<(), String> {
    let setup = setup()?;
    let rules = base::bundled_rules()?;
    let now = SystemTime::now();
    let plan = base::scan_rules(&rules, &setup.env, &setup.places.exclusions_file, now)
        .map_err(|error| format!("{error:?}"))?;
    let items = u64::try_from(plan.candidates().len()).map_err(|error| error.to_string())?;
    let bytes = plan
        .candidates()
        .iter()
        .map(|candidate| candidate.bytes)
        .sum();
    base::save_scheduled_report(
        &setup.places,
        &base::ScheduledReport {
            at: now,
            items,
            bytes,
        },
    )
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
