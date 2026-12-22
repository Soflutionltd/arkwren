//! What each command does. The cleaning logic lives in `base`: this module
//! chooses, asks, calls and prints.

use std::io::{BufRead, IsTerminal, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use base::{
    AppState, Candidate, DefaultDisposal, Disposal, EnvMap, ExecuteOptions, OsKind, Places, Plan,
    Report, Rule, Settings,
};
use serde_json::{Value, json};

use crate::args::{
    AppsAction, CleanArgs, ConfigAction, DuplicatesArgs, HistoryArgs, KeepArg, ProcessesAction,
    Request, RestoreArgs, RulesAction, ScanArgs, Selection, SizeArgs, StartupAction, SweepArgs,
    SweepKind,
};
use crate::text::Lang;

mod intel;
mod maintenance;
mod security;
mod service_link;
mod status;
mod uninstall;

pub const OK: u8 = 0;
pub const ERROR: u8 = 1;
pub const USAGE: u8 = 2;
pub const REFUSED: u8 = 3;
pub const PARTIAL: u8 = 4;
pub const INTERRUPTED: u8 = 130;

/// The version of the JSON printed with `--json`. It changes only when a
/// field is removed or changes meaning.
pub const FORMAT_VERSION: u32 = 1;

const SHORT_ID: usize = 12;
const MIN_ITEM_PREFIX: usize = 8;
const CONFIRM_CODE: usize = 6;

pub enum Failure {
    Error(String),
    Usage(String),
    Refused(String),
}

impl Failure {
    fn code(&self) -> u8 {
        match self {
            Self::Error(_) => ERROR,
            Self::Usage(_) => USAGE,
            Self::Refused(_) => REFUSED,
        }
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Error(_) => "error",
            Self::Usage(_) => "usage",
            Self::Refused(_) => "refused",
        }
    }

    fn message(&self) -> &str {
        match self {
            Self::Error(text) | Self::Usage(text) | Self::Refused(text) => text,
        }
    }
}

/// What a command printed, and the exit code it ends with.
pub struct Done {
    pub code: u8,
    pub json: Value,
    pub text: Vec<String>,
}

pub struct Context {
    pub lang: Lang,
    pub os: OsKind,
    pub env: EnvMap,
}

pub fn command_name(command: &Request) -> &'static str {
    match command {
        Request::Scan(_) => "scan",
        Request::Clean(_) => "clean",
        Request::Restore(_) => "restore",
        Request::History(_) => "history",
        Request::Size(_) => "size",
        Request::Duplicates(_) => "duplicates",
        Request::Sweep(_) => "sweep",
        Request::Apps { .. } => "apps",
        Request::Startup { .. } => "startup",
        Request::Processes { .. } => "processes",
        Request::Rules { .. } => "rules",
        Request::Security { .. } => "security",
        Request::Status(_) => "status",
        Request::Maintenance { .. } => "maintenance",
        Request::Uninstall { .. } => "uninstall",
        Request::Service { .. } => "service",
        Request::Completions { .. } => "completions",
        Request::Config { .. } => "config",
    }
}

/// Run one command and print its result. Returns the exit code.
pub fn run(command: &Request, context: &Context, json: bool) -> u8 {
    let name = command_name(command);
    let outcome = match command {
        Request::Scan(args) => scan(context, args),
        Request::Clean(args) => clean(context, args, json),
        Request::Restore(args) => restore(context, args),
        Request::History(args) => history(context, args),
        Request::Size(args) => size(context, args, json),
        Request::Duplicates(args) => duplicates(context, args, json),
        Request::Sweep(args) => sweep(context, args, json),
        Request::Apps { action } => apps(context, action, json),
        Request::Startup { action } => startup(context, action, json),
        Request::Processes { action } => processes(context, action),
        Request::Rules { action } => rules(context, action),
        Request::Security { action } => security::security(context, action, json),
        Request::Status(args) => status::status(context, args, json),
        Request::Maintenance { action } => maintenance::maintenance(context, action, json),
        Request::Service { .. } => service_link::status(context),
        Request::Uninstall { apply, yes } => uninstall::uninstall(context, *apply, *yes, json),
        Request::Completions { shell } => completions(context, *shell),
        Request::Config { action } => config(context, action),
    };
    match outcome {
        Ok(done) => {
            if json {
                print_json(name, true, done.json);
            } else {
                let mut out = std::io::stdout().lock();
                for line in &done.text {
                    // A closed output (`| head`) is not a failure of the command.
                    if writeln!(out, "{line}").is_err() {
                        break;
                    }
                }
            }
            done.code
        }
        Err(failure) => {
            if json {
                print_json(
                    name,
                    false,
                    json!({"error": {"kind": failure.kind(), "message": failure.message()}}),
                );
            } else {
                eprintln!("{}: {}", context.lang.error_prefix(), failure.message());
            }
            failure.code()
        }
    }
}

fn print_json(command: &str, ok: bool, body: Value) {
    let mut object = json!({"formatVersion": FORMAT_VERSION, "command": command, "ok": ok});
    if let (Some(target), Value::Object(fields)) = (object.as_object_mut(), body) {
        target.extend(fields);
    }
    println!("{object}");
}

struct Loaded {
    places: Places,
    settings: Settings,
    home: String,
}

fn load(context: &Context) -> Result<Loaded, Failure> {
    let places = base::places(context.os, &context.env)
        .map_err(|error| Failure::Error(error.to_string()))?;
    let settings = base::load_settings(&places.settings_file)
        .map_err(|error| Failure::Error(error.to_string()))?;
    let home = context
        .env
        .get("HOME")
        .ok_or_else(|| Failure::Error("HOME is missing".to_string()))?
        .to_string();
    Ok(Loaded {
        places,
        settings,
        home,
    })
}

fn platform(os: OsKind) -> &'static str {
    match os {
        OsKind::Macos => "darwin",
        OsKind::Linux => "linux",
        OsKind::Windows => "win32",
    }
}

fn bundled() -> Result<Vec<Rule>, Failure> {
    base::bundled_rules().map_err(Failure::Error)
}

fn labels(lang: Lang) -> Result<std::collections::BTreeMap<String, base::RuleLabel>, Failure> {
    base::rule_labels(lang.code()).map_err(Failure::Error)
}

fn rule_name(labels: &std::collections::BTreeMap<String, base::RuleLabel>, id: &str) -> String {
    labels
        .get(id)
        .map_or_else(|| id.to_string(), |label| label.name.clone())
}

fn short(id: &str) -> &str {
    &id[..id.len().min(SHORT_ID)]
}

/// Scan with the bundled rules, or only the named ones, then set the vault
/// as destination when asked or when the settings say so.
fn build_plan(
    context: &Context,
    loaded: &Loaded,
    args: &ScanArgs,
) -> Result<(Plan, bool), Failure> {
    let mut rules = bundled()?;
    if !args.rules.is_empty() {
        for wanted in &args.rules {
            if !rules.iter().any(|rule| rule.id == *wanted) {
                return Err(Failure::Usage(context.lang.unknown_rule(wanted)));
            }
        }
        rules.retain(|rule| args.rules.contains(&rule.id));
    }
    let mut plan = base::scan_rules(
        &rules,
        &context.env,
        &loaded.places.exclusions_file,
        SystemTime::now(),
    )
    .map_err(|error| Failure::Error(error.to_string()))?;
    let vault = args.vault || loaded.settings.disposal == DefaultDisposal::Vault;
    if vault {
        let ids: Vec<String> = plan
            .candidates()
            .iter()
            .filter(|candidate| candidate.disposal != Disposal::Native)
            .map(|candidate| candidate.id.clone())
            .collect();
        for id in ids {
            plan.set_disposal(&id, Disposal::Vault)
                .map_err(|error| Failure::Error(format!("{error:?}")))?;
        }
    }
    Ok((plan, vault))
}

fn candidate_json(
    candidate: &Candidate,
    labels: &std::collections::BTreeMap<String, base::RuleLabel>,
) -> Value {
    json!({
        "item": candidate.code(),
        "rule": candidate.rule,
        "ruleName": rule_name(labels, &candidate.rule),
        "path": candidate.path,
        "tool": candidate.tool,
        "bytes": candidate.bytes,
        "directory": candidate.directory,
        "suggested": candidate.suggested,
        "risk": candidate.risk,
        "category": candidate.category,
        "disposal": disposal_name(candidate.disposal),
        "requiresClosed": candidate.requires_closed,
    })
}

/// The plan fingerprint, bound to the trash setting: changing between the
/// system trash and the program's folder makes a shown plan stale.
fn plan_fingerprint(plan: &Plan, settings: &Settings) -> String {
    plan.fingerprint_with(if settings.system_trash {
        "trash=system"
    } else {
        "trash=folder"
    })
}

fn disposal_name(disposal: Disposal) -> &'static str {
    match disposal {
        Disposal::Trash => "trash",
        Disposal::Vault => "vault",
        Disposal::Permanent => "permanent",
        Disposal::Native => "native",
        Disposal::Quarantine => "quarantine",
    }
}

fn scan(context: &Context, args: &ScanArgs) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let (plan, _) = build_plan(context, &loaded, args)?;
    let fingerprint = plan_fingerprint(&plan, &loaded.settings);
    let labels = labels(lang)?;
    let total: u64 = plan
        .candidates()
        .iter()
        .map(|candidate| candidate.bytes)
        .sum();
    let mut text = Vec::new();
    if plan.candidates().is_empty() {
        text.push(lang.nothing_found().to_string());
    } else {
        text.push(lang.plan_line(
            short(&fingerprint),
            plan.candidates().len(),
            &lang.size(total),
        ));
        text.extend(table(lang, plan.candidates(), &labels));
        text.push(lang.suggested_mark().to_string());
    }
    Ok(Done {
        code: OK,
        json: json!({
            "planId": fingerprint,
            "expiresAt": unix_seconds(plan.expires_at),
            "totalBytes": total,
            "candidates": plan
                .candidates()
                .iter()
                .map(|candidate| candidate_json(candidate, &labels))
                .collect::<Vec<_>>(),
        }),
        text,
    })
}

fn table(
    lang: Lang,
    candidates: &[Candidate],
    labels: &std::collections::BTreeMap<String, base::RuleLabel>,
) -> Vec<String> {
    let [item, size, rule, path] = lang.columns();
    let mut lines = vec![format!("  {item:<13} {size:>10}  {rule:<28} {path}")];
    for candidate in candidates {
        let mark = if candidate.suggested { '*' } else { ' ' };
        let place = match (&candidate.path, &candidate.tool) {
            (Some(path), _) => path.clone(),
            (None, Some(tool)) => lang.separate_tool(tool),
            (None, None) => String::new(),
        };
        let mut name = rule_name(labels, &candidate.rule);
        if name.chars().count() > 28 {
            name = name.chars().take(27).collect::<String>() + "…";
        }
        lines.push(format!(
            "{mark} {:<13} {:>10}  {name:<28} {place}",
            short(&candidate.code()),
            lang.size(candidate.bytes),
        ));
    }
    lines
}

fn select(context: &Context, plan: &Plan, args: &CleanArgs) -> Result<Vec<String>, Failure> {
    pick(context, plan, &args.items, |candidate| {
        args.all || !args.scan.rules.is_empty() || candidate.suggested
    })
}

/// The items named by the start of their code, or else every item `default` keeps.
fn pick(
    context: &Context,
    plan: &Plan,
    items: &[String],
    default: impl Fn(&Candidate) -> bool,
) -> Result<Vec<String>, Failure> {
    let eligible: Vec<&Candidate> = plan
        .candidates()
        .iter()
        .filter(|candidate| candidate.disposal != Disposal::Native)
        .collect();
    if !items.is_empty() {
        let mut chosen: Vec<String> = Vec::new();
        for given in items {
            if given.len() < MIN_ITEM_PREFIX {
                return Err(Failure::Usage(context.lang.unknown_item(given)));
            }
            let found: Vec<&&Candidate> = eligible
                .iter()
                .filter(|candidate| candidate.code().starts_with(given.as_str()))
                .collect();
            match found.as_slice() {
                [] => return Err(Failure::Usage(context.lang.unknown_item(given))),
                [one] => {
                    if !chosen.contains(&one.id) {
                        chosen.push(one.id.clone());
                    }
                }
                _ => return Err(Failure::Usage(context.lang.ambiguous_item(given))),
            }
        }
        return Ok(chosen);
    }
    Ok(eligible
        .into_iter()
        .filter(|candidate| default(candidate))
        .map(|candidate| candidate.id.clone())
        .collect())
}

fn clean(context: &Context, args: &CleanArgs, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let (mut plan, vault) = build_plan(context, &loaded, &args.scan)?;
    let fingerprint = plan_fingerprint(&plan, &loaded.settings);
    let selection = select(context, &plan, args)?;
    if selection.is_empty() {
        return Ok(Done {
            code: OK,
            json: json!({
                "planId": fingerprint,
                "destination": if vault { "vault" } else { "trash" },
                "interrupted": false,
                "stopped": false,
                "entries": [],
            }),
            text: vec![lang.nothing_selected().to_string()],
        });
    }
    let interrupt = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&interrupt);
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|error| Failure::Error(error.to_string()))?;
    run_selection(
        context,
        &loaded,
        &mut plan,
        &selection,
        &Confirmation {
            interrupt,
            apply: args.apply,
            permanent: false,
            plan: args.plan.as_deref(),
            yes: args.yes,
            json,
            vault,
        },
    )
}

/// How the person confirmed a selection on the command line.
struct Confirmation<'a> {
    /// Set by Ctrl+C: the item in progress ends, the rest is not touched.
    interrupt: Arc<AtomicBool>,
    apply: bool,
    /// The person asked for permanent deletion in so many words.
    permanent: bool,
    plan: Option<&'a str>,
    yes: bool,
    json: bool,
    vault: bool,
}

/// Simulates the selection, or applies it once the plan id or the typed code
/// matches. Shared by `clean` and `duplicates`.
fn run_selection(
    context: &Context,
    loaded: &Loaded,
    plan: &mut Plan,
    selection: &[String],
    confirmation: &Confirmation<'_>,
) -> Result<Done, Failure> {
    let lang = context.lang;
    let labels = labels(lang)?;
    let fingerprint = plan_fingerprint(plan, &loaded.settings);
    let vault = confirmation.vault;
    let json = confirmation.json;
    let size: u64 = plan
        .candidates()
        .iter()
        .filter(|candidate| selection.contains(&candidate.id))
        .map(|candidate| candidate.bytes)
        .sum();
    if let Some(given) = confirmation.plan {
        if given.len() < SHORT_ID {
            return Err(Failure::Usage(lang.plan_id_too_short().to_string()));
        }
        if !fingerprint.starts_with(given) {
            return Err(Failure::Refused(
                lang.plan_changed(given, short(&fingerprint)),
            ));
        }
    }
    let exclusions = base::read_exclusions(&loaded.places.exclusions_file)
        .map_err(|error| Failure::Error(error.to_string()))?;
    let exclusion_refs: Vec<&str> = exclusions.iter().map(String::as_str).collect();
    let trash_dir = if loaded.settings.system_trash {
        &loaded.places.system_trash
    } else {
        &loaded.places.folder_trash
    };
    // A list that cannot be read leaves every app "unknown": items that need
    // an app closed are then kept.
    let running = base::running_apps();
    let app_state = |name: &str| match &running {
        Ok(running) => running.state(name),
        Err(_) => AppState::Unknown,
    };
    // A threat is sealed with the quarantine key, made on first real use.
    let sealing = confirmation.apply
        && plan.candidates().iter().any(|candidate| {
            selection.contains(&candidate.id) && candidate.disposal == Disposal::Quarantine
        });
    let quarantine_key = if sealing {
        Some(security::quarantine_key()?)
    } else {
        None
    };
    let mut options = ExecuteOptions {
        simulate: !confirmation.apply,
        now: SystemTime::now(),
        home: &loaded.home,
        exclusions: &exclusion_refs,
        trash_dir,
        system_trash: loaded.settings.system_trash,
        vault_dir: &loaded.places.vault,
        journal_path: &loaded.places.journal,
        permanent_confirmed: confirmation.permanent,
        retention: Duration::from_secs(u64::from(loaded.settings.retention_days) * 86_400),
        app_state: &app_state,
        quarantine: quarantine_key.as_ref().map(|key| base::Quarantine {
            dir: &loaded.places.quarantine,
            key,
        }),
    };
    let token = plan
        .issue_token(selection)
        .map_err(|error| Failure::Error(format!("{error:?}")))?;
    if !confirmation.apply {
        let report = base::execute(plan, &token, selection, &options)
            .map_err(|error| Failure::Error(error.to_string()))?;
        let mut done = report_done(lang, &fingerprint, &report, &labels, vault);
        done.text.push(lang.simulation_done(short(&fingerprint)));
        return Ok(done);
    }
    if !confirmation.yes {
        if !std::io::stdin().is_terminal() {
            return Err(Failure::Refused(lang.needs_plan_and_yes().to_string()));
        }
        let code = &fingerprint[..CONFIRM_CODE];
        let chosen: Vec<Candidate> = plan
            .candidates()
            .iter()
            .filter(|candidate| selection.contains(&candidate.id))
            .cloned()
            .collect();
        let mut preview = table(lang, &chosen, &labels);
        preview.push(lang.confirm_summary(selection.len(), &lang.size(size), vault));
        if !confirmed(lang, &preview, code, json) {
            return Err(Failure::Refused(lang.cancelled().to_string()));
        }
    }
    let interrupt = &confirmation.interrupt;
    options.now = SystemTime::now();
    let report = base::execute_until(plan, &token, selection, &options, &|| {
        interrupt.load(Ordering::SeqCst)
    })
    .map_err(|error| Failure::Error(error.to_string()))?;
    let mut done = report_done(lang, &fingerprint, &report, &labels, vault);
    if report.interrupted {
        done.text.push(lang.interrupted().to_string());
    }
    if report.entries.iter().any(|entry| entry.result == "moved") {
        done.text.push(lang.restore_hint().to_string());
    }
    Ok(done)
}

/// Ask for the code on the terminal. An empty answer, an error or any other
/// text is a no.
fn confirmed(lang: Lang, preview: &[String], code: &str, json: bool) -> bool {
    let mut prompt_out: Box<dyn Write> = if json {
        Box::new(std::io::stderr())
    } else {
        Box::new(std::io::stdout())
    };
    if preview
        .iter()
        .any(|line| writeln!(prompt_out, "{line}").is_err())
        || write!(prompt_out, "{}", lang.confirm_prompt(code)).is_err()
        || prompt_out.flush().is_err()
    {
        return false;
    }
    let mut answer = String::new();
    match std::io::stdin().lock().read_line(&mut answer) {
        Ok(0) | Err(_) => false,
        Ok(_) => answer.trim().eq_ignore_ascii_case(code),
    }
}

fn report_done(
    lang: Lang,
    plan_id: &str,
    report: &Report,
    labels: &std::collections::BTreeMap<String, base::RuleLabel>,
    vault: bool,
) -> Done {
    let mut text = Vec::new();
    let mut moved = 0;
    let mut kept = 0;
    let mut moved_bytes = 0;
    for entry in &report.entries {
        match entry.result.as_str() {
            "moved" | "deleted" => {
                moved += 1;
                moved_bytes += entry.bytes;
            }
            "simulated" => {}
            _ => kept += 1,
        }
        let reason = entry
            .reason
            .as_deref()
            .map(|reason| format!(" ({})", lang.reason(reason)))
            .unwrap_or_default();
        text.push(format!(
            "  {:<13} {:<16} {}{reason}",
            short(&entry.id),
            lang.result(&entry.result),
            entry.path,
        ));
    }
    if report
        .entries
        .iter()
        .any(|entry| entry.result != "simulated")
    {
        text.push(lang.clean_summary(moved, kept, &lang.size(moved_bytes)));
    }
    let code = if report.interrupted {
        INTERRUPTED
    } else if report.stopped {
        ERROR
    } else if kept > 0 {
        PARTIAL
    } else {
        OK
    };
    Done {
        code,
        json: json!({
            "planId": plan_id,
            "destination": if vault { "vault" } else { "trash" },
            "interrupted": report.interrupted,
            "stopped": report.stopped,
            "entries": report
                .entries
                .iter()
                .map(|entry| json!({
                    "id": entry.id,
                    "rule": entry.rule,
                    "ruleName": rule_name(labels, &entry.rule),
                    "path": entry.path,
                    "bytes": entry.bytes,
                    "result": entry.result,
                    "reason": entry.reason,
                    "destination": entry.destination,
                }))
                .collect::<Vec<_>>(),
        }),
        text,
    }
}

fn restore(context: &Context, args: &RestoreArgs) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    if args.item.len() < MIN_ITEM_PREFIX {
        return Err(Failure::Usage(lang.unknown_item(&args.item)));
    }
    let past =
        base::history(&loaded.places.journal).map_err(|error| Failure::Error(error.to_string()))?;
    let mut ids: Vec<&str> = past
        .iter()
        .filter(|item| item.entry.destination.is_some())
        .filter(|item| matches!(item.entry.result.as_str(), "moved" | "aborted"))
        .map(|item| item.entry.id.as_str())
        .filter(|id| id.starts_with(args.item.as_str()))
        .collect();
    ids.sort_unstable();
    ids.dedup();
    let id = match ids.as_slice() {
        [] => return Err(Failure::Usage(lang.unknown_item(&args.item))),
        [one] => (*one).to_string(),
        _ => return Err(Failure::Usage(lang.ambiguous_item(&args.item))),
    };
    let result = match (&args.origin, &args.destination) {
        (Some(origin), Some(destination)) => base::restore_acknowledged(
            &loaded.places.journal,
            &id,
            origin,
            destination,
            &loaded.home,
        ),
        _ => match base::restore(&loaded.places.journal, &id, &loaded.home) {
            // A quarantined item opens with the key in the system keychain.
            Err(base::RestoreError::NeedsKey) => {
                match base::quarantine_key(&base::SystemKeychain, false) {
                    Ok(Some(key)) => {
                        base::restore_quarantined(&loaded.places.journal, &id, &loaded.home, &key)
                    }
                    Ok(None) => Err(base::RestoreError::NeedsKey),
                    Err(error) => Err(base::RestoreError::Io(error)),
                }
            }
            other => other,
        },
    };
    match result {
        Ok(entry) => {
            let mut text = vec![lang.restored(&entry.path)];
            if let Some(reason) = &entry.reason {
                text.push(lang.reason(reason));
            }
            Ok(Done {
                code: OK,
                json: json!({
                    "id": entry.id,
                    "path": entry.path,
                    "result": entry.result,
                    "reason": entry.reason,
                }),
                text,
            })
        }
        Err(error) => {
            let message = lang.restore_error(&error);
            Err(match error {
                base::RestoreError::Io(_)
                | base::RestoreError::Missing
                | base::RestoreError::Unconfirmed
                | base::RestoreError::NotIdentical => Failure::Error(message),
                base::RestoreError::WouldOverwrite
                | base::RestoreError::Altered
                | base::RestoreError::Unsealed
                | base::RestoreError::NeedsKey
                | base::RestoreError::Refused => Failure::Refused(message),
            })
        }
    }
}

/// Measures a folder. Reads only: no settings, no journal, nothing written.
fn size(context: &Context, args: &SizeArgs, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let interrupt = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&interrupt);
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|error| Failure::Error(error.to_string()))?;
    let show_progress = !json && std::io::stderr().is_terminal();
    let wanted = base::MeasureOptions {
        largest_files: args
            .files
            .unwrap_or(if args.search.is_some() { args.top } else { 0 }),
        old_files: if args.old.is_some() { args.top } else { 0 },
        old_after: Duration::from_secs(u64::from(args.old.unwrap_or(365)) * 24 * 60 * 60),
    };
    let filter = match args.search.as_deref() {
        Some(query) => Some(
            base::FileFilter::parse(query, SystemTime::now()).ok_or_else(|| {
                Failure::Refused(
                    match lang {
                        Lang::En => "Invalid file filter",
                        Lang::Fr => "Filtre de fichiers incorrect",
                    }
                    .into(),
                )
            })?,
        ),
        None => None,
    };
    let measured = base::measure_filtered(&args.path, &wanted, filter, &interrupt, |progress| {
        if show_progress {
            eprint!(
                "\r{}",
                lang.size_progress(progress.entries, &lang.size(progress.allocated))
            );
        }
    });
    if show_progress {
        eprint!("\r\x1b[2K");
    }
    let usage = match measured {
        Ok(usage) => usage,
        Err(base::DiskError::Cancelled) => {
            return Ok(Done {
                code: INTERRUPTED,
                json: json!({"interrupted": true}),
                text: vec![lang.size_interrupted().to_string()],
            });
        }
        Err(base::DiskError::ProtectedPackage) => {
            return Err(Failure::Refused(
                match lang {
                    Lang::En => "Choose a folder outside the protected package.",
                    Lang::Fr => "Choisissez un dossier en dehors du paquet protégé.",
                }
                .into(),
            ));
        }
        Err(base::DiskError::Root(reason)) => return Err(Failure::Error(reason)),
    };
    let subfolders = usage.subfolders();
    let shown = subfolders.len().min(args.top);
    let mut text = vec![lang.size_summary(
        &usage.root.display().to_string(),
        &lang.size(usage.allocated),
        usage.files,
        usage.folders,
    )];
    for folder in &subfolders[..shown] {
        text.push(format!(
            "  {:>10}  {}",
            lang.size(folder.allocated),
            folder.path.display()
        ));
    }
    if shown < subfolders.len() {
        text.push(format!(
            "  {}",
            lang.size_more_folders(subfolders.len() - shown)
        ));
    }
    if usage.loose_files > 0 {
        text.push(format!(
            "  {:>10}  {}",
            lang.size(usage.loose_files),
            lang.size_loose_files()
        ));
    }
    if usage.hard_links > 0 {
        text.push(lang.size_hard_links(usage.hard_links));
    }
    if usage.clones > 0 {
        text.push(lang.size_clones(usage.clones, &lang.size(usage.clone_bytes)));
    }
    for path in &usage.other_devices {
        text.push(lang.size_other_device(&path.display().to_string()));
    }
    if usage.unreadable > 0 {
        text.push(lang.size_unreadable(usage.unreadable));
    }
    if args.files.is_some() || args.search.is_some() {
        text.push(lang.size_largest_files().to_string());
        text.extend(file_lines(lang, &usage.largest_files));
    }
    if let Some(days) = args.old {
        text.push(lang.size_old_files(days));
        text.extend(file_lines(lang, &usage.old_files));
    }
    let mut changes_json = Value::Null;
    if args.save {
        let now = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_err(|error| Failure::Error(error.to_string()))?
            .as_secs();
        let places = base::places(context.os, &context.env)
            .map_err(|error| Failure::Error(error.to_string()))?;
        let index = usage.index(now);
        let previous = base::save_index(&places.indexes, &index).map_err(Failure::Error)?;
        match previous {
            None => text.push(lang.size_no_previous().to_string()),
            Some(previous) => {
                let changes = base::compare(&previous, &index, args.top);
                text.push(lang.size_changes(&utc_minute(previous.taken_at)));
                if changes.is_empty() {
                    text.push(format!("  {}", lang.size_no_change()));
                }
                for change in &changes {
                    let sign = if change.growth() >= 0 { "+" } else { "-" };
                    let amount = u64::try_from(change.growth().unsigned_abs()).unwrap_or(u64::MAX);
                    let path = if change.path.is_empty() {
                        lang.size_root_label().to_string()
                    } else {
                        change.path.clone()
                    };
                    text.push(format!("  {sign}{:>10}  {path}", lang.size(amount)));
                }
                changes_json = json!({
                    "since": previous.taken_at,
                    "folders": changes
                        .iter()
                        .map(|change| json!({
                            "path": change.path,
                            "before": change.before,
                            "after": change.after,
                        }))
                        .collect::<Vec<_>>(),
                });
            }
        }
    }
    Ok(Done {
        code: OK,
        json: json!({
            "interrupted": false,
            "path": usage.root,
            "allocated": usage.allocated,
            "files": usage.files,
            "folders": usage.folders,
            "looseFiles": usage.loose_files,
            "hardLinks": usage.hard_links,
            "clones": usage.clones,
            "cloneBytes": usage.clone_bytes,
            "unreadable": usage.unreadable,
            "otherDevices": usage.other_devices,
            "subfolders": subfolders
                .iter()
                .map(|folder| json!({
                    "path": folder.path,
                    "allocated": folder.allocated,
                    "files": folder.files,
                }))
                .collect::<Vec<_>>(),
            "largestFiles": files_json(&usage.largest_files),
            "oldFiles": files_json(&usage.old_files),
            "changes": changes_json,
        }),
        text,
    })
}

fn duplicates(context: &Context, args: &DuplicatesArgs, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let interrupt = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&interrupt);
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|error| Failure::Error(error.to_string()))?;
    let show_progress = !json && std::io::stderr().is_terminal();
    let options = base::DuplicateOptions {
        min_size: args.min_size,
    };
    let found = base::find_duplicates(&args.paths, &options, &interrupt, |progress| {
        if show_progress {
            eprint!(
                "\r\x1b[2K{}",
                lang.duplicates_progress(progress.stage, progress.done, progress.total)
            );
        }
    });
    if show_progress {
        eprint!("\r\x1b[2K");
    }
    let report = match found {
        Ok(report) => report,
        Err(base::DiskError::Cancelled) => {
            return Ok(Done {
                code: INTERRUPTED,
                json: json!({"interrupted": true}),
                text: vec![lang.size_interrupted().to_string()],
            });
        }
        Err(base::DiskError::ProtectedPackage) => {
            return Err(Failure::Refused(
                match lang {
                    Lang::En => "Choose a folder outside the protected package.",
                    Lang::Fr => "Choisissez un dossier en dehors du paquet protégé.",
                }
                .into(),
            ));
        }
        Err(base::DiskError::Root(reason)) => return Err(Failure::Error(reason)),
    };
    let keepers: Vec<Option<&std::path::Path>> = report
        .groups
        .iter()
        .map(|group| keeper(group, args.keep.unwrap_or(KeepArg::Oldest)))
        .collect();
    let loaded = load(context)?;
    let mut plan = base::duplicate_plan(
        &report,
        &context.env,
        &loaded.places.exclusions_file,
        SystemTime::now(),
    )
    .map_err(|error| Failure::Error(error.to_string()))?;
    let codes: std::collections::HashMap<String, String> = plan
        .candidates()
        .iter()
        .filter_map(|candidate| Some((candidate.path.clone()?, candidate.code())))
        .collect();
    let copies: usize = report
        .groups
        .iter()
        .map(|group| group.files.len() - 1)
        .sum();
    let reclaimable: u64 = report
        .groups
        .iter()
        .map(base::DuplicateGroup::reclaimable)
        .sum();
    let mut text = Vec::new();
    if report.groups.is_empty() {
        text.push(lang.duplicates_none().to_string());
    } else {
        text.push(lang.duplicates_summary(report.groups.len(), copies, &lang.size(reclaimable)));
    }
    let shown = report.groups.len().min(args.groups);
    for (group, keep) in report.groups[..shown].iter().zip(&keepers) {
        text.push(lang.duplicates_group(&lang.size(group.size), group.files.len()));
        for file in &group.files {
            let item = file
                .path
                .to_str()
                .and_then(|path| codes.get(path))
                .map_or_else(|| "-".to_string(), |code| short(code).to_string());
            let mut line = format!("  {item:<13} {}", file.path.display());
            if args.keep.is_some() && Some(file.path.as_path()) == *keep {
                line.push_str(&format!("  [{}]", lang.duplicates_kept_mark()));
            }
            if !file.links.is_empty() {
                line.push_str(&format!("  {}", lang.duplicates_links(file.links.len())));
            }
            text.push(line);
        }
    }
    if shown < report.groups.len() {
        text.push(lang.duplicates_more(report.groups.len() - shown));
    }
    if report.unreadable > 0 || report.cloud_only > 0 {
        text.push(lang.duplicates_skipped(report.unreadable, report.cloud_only));
    }
    let groups_json: Vec<Value> = report
        .groups
        .iter()
        .zip(&keepers)
        .map(|(group, keep)| {
            json!({
                "hash": group.hash,
                "size": group.size,
                "reclaimable": group.reclaimable(),
                "files": group.files.iter().map(|file| json!({
                    "path": file.path,
                    "item": file.path.to_str().and_then(|path| codes.get(path)),
                    "modified": file
                        .modified
                        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map(|at| at.as_secs()),
                    "links": file.links,
                    "keep": args.keep.is_some() && Some(file.path.as_path()) == *keep,
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    let mut value = json!({
        "interrupted": false,
        "filesSeen": report.files_seen,
        "unreadable": report.unreadable,
        "cloudOnly": report.cloud_only,
        "reclaimable": reclaimable,
        "groups": groups_json,
        "action": Value::Null,
    });
    let Some(_) = args.keep else {
        return Ok(Done {
            code: OK,
            json: value,
            text,
        });
    };
    let keep_paths: std::collections::HashSet<&std::path::Path> =
        keepers.iter().copied().flatten().collect();
    let selection: Vec<String> = plan
        .candidates()
        .iter()
        .filter(|candidate| {
            candidate
                .path
                .as_deref()
                .is_some_and(|path| !keep_paths.contains(std::path::Path::new(path)))
        })
        .map(|candidate| candidate.id.clone())
        .collect();
    if selection.is_empty() {
        text.push(lang.nothing_selected().to_string());
        return Ok(Done {
            code: OK,
            json: value,
            text,
        });
    }
    let vault = loaded.settings.disposal == DefaultDisposal::Vault;
    if vault {
        for id in &selection {
            plan.set_disposal(id, Disposal::Vault)
                .map_err(|error| Failure::Error(format!("{error:?}")))?;
        }
    }
    let done = run_selection(
        context,
        &loaded,
        &mut plan,
        &selection,
        &Confirmation {
            interrupt: Arc::clone(&interrupt),
            apply: args.apply,
            permanent: false,
            plan: args.plan.as_deref(),
            yes: args.yes,
            json,
            vault,
        },
    )?;
    text.extend(done.text);
    value["action"] = done.json;
    Ok(Done {
        code: done.code,
        json: value,
        text,
    })
}

fn completions(context: &Context, shell: clap_complete::Shell) -> Result<Done, Failure> {
    let mut script = Vec::new();
    clap_complete::generate(
        shell,
        &mut crate::args::localized(context.lang),
        "arkwren",
        &mut script,
    );
    let script = String::from_utf8(script).map_err(|error| Failure::Error(error.to_string()))?;
    Ok(Done {
        code: OK,
        json: json!({ "shell": shell.to_string(), "script": script }),
        text: vec![script.trim_end().to_string()],
    })
}

fn sweep(context: &Context, args: &SweepArgs, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let interrupt = interrupt_flag()?;
    let found = match args.kind {
        SweepKind::Artifacts => {
            if args.paths.is_empty() {
                return Err(Failure::Usage(lang.sweep_needs_paths().to_string()));
            }
            base::find_artifacts(&args.paths, &interrupt)
        }
        SweepKind::Installers => {
            let folders = if args.paths.is_empty() {
                let home = std::path::PathBuf::from(&loaded.home);
                vec![home.join("Downloads"), home.join("Desktop")]
            } else {
                args.paths.clone()
            };
            base::find_installers(&folders)
        }
        SweepKind::Trash => base::find_trash(&context.env),
        SweepKind::Traces => base::find_traces(&context.env, &bundled()?),
        SweepKind::FinderMetadata => {
            let [volume] = args.paths.as_slice() else {
                return Err(Failure::Usage(lang.sweep_needs_volume().to_string()));
            };
            base::find_finder_metadata(volume, &interrupt)
                .map_err(|refusal| Failure::Refused(lang.metadata_refused(refusal).to_string()))?
        }
    };
    if interrupt.load(Ordering::SeqCst) {
        return Ok(Done {
            code: INTERRUPTED,
            json: json!({"interrupted": true}),
            text: vec![lang.size_interrupted().to_string()],
        });
    }
    offer(
        context,
        &loaded,
        json,
        interrupt,
        Offer {
            found: &found,
            run: &args.run,
            for_good: args.for_good,
        },
        |_| args.run.all,
    )
}

/// Found items and what the person asked to do with them.
struct Offer<'a> {
    found: &'a [base::Found],
    run: &'a Selection,
    /// Agreed that a permanent deletion cannot be undone.
    for_good: bool,
}

/// Shows the found items as a plan, then simulates or acts on the ones
/// picked: `--item`, else those `default` keeps.
fn offer(
    context: &Context,
    loaded: &Loaded,
    json: bool,
    interrupt: Arc<AtomicBool>,
    offer: Offer<'_>,
    default: impl Fn(&Candidate) -> bool,
) -> Result<Done, Failure> {
    let lang = context.lang;
    let Offer {
        found,
        run,
        for_good,
    } = offer;
    let mut plan = base::chosen_plan(
        found,
        &context.env,
        &loaded.places.exclusions_file,
        SystemTime::now(),
    )
    .map_err(|error| Failure::Error(error.to_string()))?;
    let labels = labels(lang)?;
    let fingerprint = plan_fingerprint(&plan, &loaded.settings);
    let total: u64 = plan
        .candidates()
        .iter()
        .map(|candidate| candidate.bytes)
        .sum();
    let mut text = Vec::new();
    if plan.candidates().is_empty() {
        text.push(lang.nothing_found().to_string());
    } else {
        text.push(lang.plan_line(
            short(&fingerprint),
            plan.candidates().len(),
            &lang.size(total),
        ));
        text.extend(table(lang, plan.candidates(), &labels));
    }
    let mut value = json!({
        "interrupted": false,
        "planId": fingerprint,
        "totalBytes": total,
        "candidates": plan
            .candidates()
            .iter()
            .map(|candidate| candidate_json(candidate, &labels))
            .collect::<Vec<_>>(),
        "action": Value::Null,
    });
    let selection = pick(context, &plan, &run.items, default)?;
    if selection.is_empty() {
        if !plan.candidates().is_empty() {
            text.push(lang.sweep_pick_hint().to_string());
        }
        return Ok(Done {
            code: OK,
            json: value,
            text,
        });
    }
    let permanent = plan.candidates().iter().any(|candidate| {
        selection.contains(&candidate.id) && candidate.disposal == Disposal::Permanent
    });
    if permanent && run.apply && !for_good {
        return Err(Failure::Refused(lang.sweep_needs_for_good().to_string()));
    }
    let vault = loaded.settings.disposal == DefaultDisposal::Vault;
    if vault {
        for candidate in plan.candidates().to_vec() {
            if selection.contains(&candidate.id) && candidate.disposal == Disposal::Trash {
                plan.set_disposal(&candidate.id, Disposal::Vault)
                    .map_err(|error| Failure::Error(format!("{error:?}")))?;
            }
        }
    }
    let done = run_selection(
        context,
        loaded,
        &mut plan,
        &selection,
        &Confirmation {
            interrupt,
            apply: run.apply,
            permanent: for_good,
            plan: run.plan.as_deref(),
            yes: run.yes,
            json,
            vault,
        },
    )?;
    text.extend(done.text);
    value["action"] = done.json;
    Ok(Done {
        code: done.code,
        json: value,
        text,
    })
}

fn interrupt_flag() -> Result<Arc<AtomicBool>, Failure> {
    let interrupt = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&interrupt);
    ctrlc::set_handler(move || flag.store(true, Ordering::SeqCst))
        .map_err(|error| Failure::Error(error.to_string()))?;
    Ok(interrupt)
}

fn apps(context: &Context, action: &AppsAction, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    if context.os != OsKind::Macos {
        return Err(Failure::Refused(lang.apps_macos_only().to_string()));
    }
    let installed = base::installed_apps(&context.env);
    let refused =
        |refusal: base::AppRefusal| Failure::Refused(lang.app_refused(lang.app_reason(refusal)));
    let named = |given: &str| -> Result<&base::InstalledApp, Failure> {
        let matches = |app: &&base::InstalledApp| {
            app.name.eq_ignore_ascii_case(given)
                || app
                    .bundle_id
                    .as_deref()
                    .is_some_and(|id| id.eq_ignore_ascii_case(given))
        };
        installed
            .iter()
            .filter(matches)
            .find(|app| !app.apple)
            .or_else(|| installed.iter().find(matches))
            .ok_or_else(|| Failure::Usage(lang.app_unknown(given)))
    };
    let (found, run, select_all): (Vec<base::Found>, &Selection, bool) = match action {
        AppsAction::List {
            unused,
            search,
            #[cfg(target_os = "macos")]
            publisher,
        } => {
            #[cfg(not(target_os = "macos"))]
            let publisher: Option<String> = None;
            return Ok(app_list(
                context,
                &installed,
                *unused,
                search.as_deref(),
                publisher.as_deref(),
            ));
        }
        AppsAction::Intel { app, apply, yes } => {
            let chosen = app.as_deref().map(named).transpose()?;
            return intel::intel(context, &installed, chosen, *apply, *yes, json);
        }
        AppsAction::Remove { app, run } => {
            let item = base::app_removal(named(app)?, &context.env).map_err(refused)?;
            (vec![item], run, true)
        }
        AppsAction::Reset { app, run } => (
            base::reset_files(named(app)?, &context.env).map_err(refused)?,
            run,
            true,
        ),
        AppsAction::Leftovers {
            bundle_id,
            name,
            run,
        } => {
            let found = base::leftovers(
                bundle_id,
                name.as_deref(),
                &context.env,
                &installed,
                &base::spotlight_has,
            )
            .map_err(|presence| Failure::Refused(lang.leftovers_refused(presence).to_string()))?;
            (found, run, false)
        }
        AppsAction::Orphans { run } => (
            base::orphans(&context.env, &installed, &base::spotlight_has),
            run,
            false,
        ),
    };
    let loaded = load(context)?;
    let interrupt = interrupt_flag()?;
    offer(
        context,
        &loaded,
        json,
        interrupt,
        Offer {
            found: &found,
            run,
            for_good: false,
        },
        |candidate| select_all || run.all || candidate.suggested,
    )
}

fn startup(context: &Context, action: &StartupAction, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let items = base::startup_items(&context.env);
    match action {
        StartupAction::List => {
            let mut text: Vec<String> = items
                .iter()
                .map(|item| lang.startup_line(&item.name, item.broken, item.own, item.disabled))
                .collect();
            if text.is_empty() {
                text.push(lang.nothing_found().to_string());
            }
            let rows: Vec<Value> = items
                .iter()
                .map(|item| {
                    json!({
                        "name": item.name,
                        "path": item.path.to_string_lossy(),
                        "program": item.program,
                        "broken": item.broken,
                        "own": item.own,
                        "disabled": item.disabled,
                    })
                })
                .collect();
            Ok(Done {
                code: OK,
                json: json!({ "items": rows }),
                text,
            })
        }
        StartupAction::Disable { run } => {
            let found = base::startup_disable(&items);
            let loaded = load(context)?;
            let interrupt = interrupt_flag()?;
            offer(
                context,
                &loaded,
                json,
                interrupt,
                Offer {
                    found: &found,
                    run,
                    for_good: false,
                },
                |candidate| run.all || candidate.suggested,
            )
        }
    }
}

fn processes(context: &Context, action: &ProcessesAction) -> Result<Done, Failure> {
    let lang = context.lang;
    let list = base::list_processes().map_err(Failure::Error)?;
    match action {
        ProcessesAction::List { count } => {
            let shown: Vec<&base::ProcessInfo> = list.iter().take(*count).collect();
            let text = shown
                .iter()
                .map(|process| {
                    let note = if process.protected {
                        lang.process_protected()
                    } else {
                        ""
                    };
                    lang.process_line(
                        process.pid,
                        &process.name,
                        process.cpu,
                        &lang.size(process.memory),
                        process.start_time,
                        note,
                    )
                })
                .collect();
            let rows: Vec<Value> = shown
                .iter()
                .map(|process| {
                    json!({
                        "pid": process.pid,
                        "name": process.name,
                        "started": process.start_time,
                        "cpu": process.cpu,
                        "memory": process.memory,
                        "own": process.own,
                        "protected": process.protected,
                    })
                })
                .collect();
            Ok(Done {
                code: OK,
                json: json!({ "processes": rows }),
                text,
            })
        }
        ProcessesAction::End { pid, started, yes } => {
            let refused = |refusal: base::EndRefusal| {
                Failure::Refused(lang.process_refused(refusal).to_string())
            };
            let process = list
                .iter()
                .find(|process| process.pid == *pid && process.start_time == *started)
                .ok_or_else(|| refused(base::EndRefusal::NotTheSame))?;
            if process.protected {
                return Err(refused(base::EndRefusal::Protected));
            }
            if !process.own {
                return Err(refused(base::EndRefusal::NotOwn));
            }
            if !*yes {
                return Ok(Done {
                    code: OK,
                    json: json!({"pid": pid, "name": process.name, "ended": false}),
                    text: vec![lang.process_would_end(*pid, &process.name)],
                });
            }
            base::end_process(*pid, *started, &process.name).map_err(refused)?;
            Ok(Done {
                code: OK,
                json: json!({"pid": pid, "name": process.name, "ended": true}),
                text: vec![lang.process_ended(*pid, &process.name)],
            })
        }
    }
}

fn app_list(
    context: &Context,
    installed: &[base::InstalledApp],
    unused: Option<u64>,
    search: Option<&str>,
    publisher: Option<&str>,
) -> Done {
    let lang = context.lang;
    let now = SystemTime::now();
    let mut rows = Vec::new();
    let mut text = Vec::new();
    for app in installed {
        if search.is_some_and(|q| !app.matches_query(q))
            || publisher.is_some_and(|q| !app.matches_publisher(q))
        {
            continue;
        }
        let last = base::last_used(&app.path);
        if let Some(days) = unused {
            let idle = last
                .and_then(|time| now.duration_since(time).ok())
                .is_some_and(|age| age.as_secs() >= days.saturating_mul(86_400));
            if !idle || app.apple {
                continue;
            }
        }
        let last_text = last.map_or_else(
            || lang.never().to_string(),
            |time| utc_minute(unix_seconds(time)),
        );
        text.push(lang.app_line(
            &app.name,
            app.version.as_deref().unwrap_or("-"),
            app.bundle_id.as_deref().unwrap_or("-"),
            &last_text,
        ));
        rows.push(json!({
            "name": app.name,
            "path": app.path.to_string_lossy(),
            "bundleId": app.bundle_id,
            "version": app.version,
            "apple": app.apple,
            "lastUsed": last.map(unix_seconds),
        }));
    }
    if rows.is_empty() {
        text.push(lang.nothing_found().to_string());
    }
    Done {
        code: OK,
        json: json!({ "apps": rows }),
        text,
    }
}

/// The copy that stays: the newest or the oldest; equal dates keep the first path.
fn keeper(group: &base::DuplicateGroup, keep: KeepArg) -> Option<&std::path::Path> {
    let chosen = group.files.iter().reduce(|best, file| {
        let better = match keep {
            KeepArg::Newest => file.modified > best.modified,
            KeepArg::Oldest => {
                file.modified.is_some()
                    && (best.modified.is_none() || file.modified < best.modified)
            }
        };
        if better { file } else { best }
    });
    chosen.map(|file| file.path.as_path())
}

fn file_lines(lang: Lang, files: &[base::FileFound]) -> Vec<String> {
    files
        .iter()
        .map(|file| {
            let modified = file
                .modified
                .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
                .map_or_else(|| "?".to_string(), |at| utc_minute(at.as_secs()));
            format!(
                "  {:>10}  {modified}  {}",
                lang.size(file.allocated),
                file.path.display()
            )
        })
        .collect()
}

fn files_json(files: &[base::FileFound]) -> Value {
    Value::Array(
        files
            .iter()
            .map(|file| {
                json!({
                    "path": file.path,
                    "allocated": file.allocated,
                    "modified": file
                        .modified
                        .and_then(|at| at.duration_since(SystemTime::UNIX_EPOCH).ok())
                        .map(|at| at.as_secs()),
                })
            })
            .collect(),
    )
}

fn history(context: &Context, args: &HistoryArgs) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let mut past: Vec<base::HistoryEntry> = base::history(&loaded.places.journal)
        .map_err(|error| Failure::Error(error.to_string()))?
        .into_iter()
        .filter(|item| item.entry.result != "simulated")
        .collect();
    if let Some(limit) = args.limit {
        let skip = past.len().saturating_sub(limit);
        past.drain(..skip);
    }
    let mut text = Vec::new();
    if past.is_empty() {
        text.push(lang.history_empty().to_string());
    }
    for item in &past {
        let reason = item
            .entry
            .reason
            .as_deref()
            .map(|reason| format!(" ({})", lang.reason(reason)))
            .unwrap_or_default();
        text.push(format!(
            "{}  {:<16} {:<13} {:>10}  {}{reason}",
            utc_minute(item.at),
            lang.result(&item.entry.result),
            short(&item.entry.id),
            lang.size(item.entry.bytes),
            item.entry.path,
        ));
    }
    Ok(Done {
        code: OK,
        json: json!({
            "entries": past
                .iter()
                .map(|item| json!({
                    "at": item.at,
                    "id": item.entry.id,
                    "rule": item.entry.rule,
                    "path": item.entry.path,
                    "bytes": item.entry.bytes,
                    "disposal": item.entry.disposal,
                    "result": item.entry.result,
                    "reason": item.entry.reason,
                    "destination": item.entry.destination,
                }))
                .collect::<Vec<_>>(),
        }),
        text,
    })
}

fn rules(context: &Context, action: &RulesAction) -> Result<Done, Failure> {
    let lang = context.lang;
    let all = bundled()?;
    let labels = labels(lang)?;
    match action {
        RulesAction::List { all_systems } => {
            let shown: Vec<&Rule> = all
                .iter()
                .filter(|rule| *all_systems || rule.platform == platform(context.os))
                .collect();
            let mut text: Vec<String> = shown
                .iter()
                .map(|rule| format!("{:<44} {}", rule.id, rule_name(&labels, &rule.id)))
                .collect();
            text.push(lang.rules_count(shown.len()));
            Ok(Done {
                code: OK,
                json: json!({
                    "rules": shown
                        .iter()
                        .map(|rule| json!({
                            "id": rule.id,
                            "name": rule_name(&labels, &rule.id),
                            "platform": rule.platform,
                            "category": rule.category,
                            "status": rule.evidence.status,
                        }))
                        .collect::<Vec<_>>(),
                }),
                text,
            })
        }
        RulesAction::Show { rule } => {
            let Some(found) = all.iter().find(|candidate| candidate.id == *rule) else {
                return Err(Failure::Usage(lang.unknown_rule(rule)));
            };
            let action = serde_json::to_value(&found.action)
                .map_err(|error| Failure::Error(error.to_string()))?;
            let action_text = action
                .get("kind")
                .and_then(Value::as_str)
                .map_or_else(|| action.to_string(), ToOwned::to_owned);
            let [
                name,
                system,
                category,
                risk,
                status,
                roots,
                action_label,
                close,
            ] = lang.rule_fields();
            let mut text = vec![
                found.id.clone(),
                format!("  {name}: {}", rule_name(&labels, &found.id)),
                format!("  {system}: {}", found.platform),
                format!("  {category}: {}", found.category),
                format!("  {risk}: {}", found.risk),
                format!("  {status}: {}", found.evidence.status),
                format!("  {action_label}: {action_text}"),
                format!("  {roots}:"),
            ];
            text.extend(found.roots.iter().map(|root| format!("    {root}")));
            if !found.requires_closed.is_empty() {
                text.push(format!("  {close}: {}", found.requires_closed.join(", ")));
            }
            let rule_json =
                serde_json::to_value(found).map_err(|error| Failure::Error(error.to_string()))?;
            Ok(Done {
                code: OK,
                json: json!({"rule": rule_json, "name": rule_name(&labels, &found.id)}),
                text,
            })
        }
    }
}

fn config(context: &Context, action: &ConfigAction) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    match action {
        ConfigAction::Show => {
            let mut values = serde_json::Map::new();
            let mut text = Vec::new();
            for key in base::SETTING_KEYS {
                let value = loaded
                    .settings
                    .value(key)
                    .map_err(|error| Failure::Error(error.to_string()))?;
                text.push(format!("{key} = {value}"));
                values.insert((*key).to_string(), Value::String(value));
            }
            text.push(format!("# {}", loaded.places.settings_file.display()));
            Ok(Done {
                code: OK,
                json: json!({
                    "settings": values,
                    "settingsFile": loaded.places.settings_file,
                    "dataDir": loaded.places.data_dir,
                }),
                text,
            })
        }
        ConfigAction::Set { key, value } => {
            let mut settings = loaded.settings;
            settings.set(key, value).map_err(|error| match error {
                base::SettingsError::UnknownKey(_) | base::SettingsError::BadValue { .. } => {
                    Failure::Usage(error.to_string())
                }
                other => Failure::Error(other.to_string()),
            })?;
            if key == "scan-schedule" {
                // The system is asked first; the choice is saved only once
                // the scan is really scheduled.
                base::set_scan_schedule(
                    &loaded.places.settings_file,
                    std::path::Path::new(&loaded.home),
                    settings.scan_schedule,
                )
                .map_err(Failure::Refused)?;
            } else {
                base::save_settings(&loaded.places.settings_file, &settings)
                    .map_err(|error| Failure::Error(error.to_string()))?;
            }
            Ok(Done {
                code: OK,
                json: json!({"key": key, "value": value}),
                text: vec![lang.setting_saved(key, value)],
            })
        }
    }
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs())
}

/// `YYYY-MM-DD HH:MM UTC` from seconds since the Unix epoch.
fn utc_minute(seconds: u64) -> String {
    let days = seconds / 86_400;
    let rest = seconds % 86_400;
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02} UTC",
        rest / 3600,
        (rest % 3600) / 60
    )
}

/// Gregorian date of a day count since 1970-01-01 (Howard Hinnant's
/// `civil_from_days`, public domain).
fn civil_from_days(days: u64) -> (u64, u64, u64) {
    let z = days + 719_468;
    let era = z / 146_097;
    let day_of_era = z - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + u64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_written_in_utc() {
        assert_eq!(utc_minute(0), "1970-01-01 00:00 UTC");
        assert_eq!(utc_minute(951_782_400), "2000-02-29 00:00 UTC");
        assert_eq!(utc_minute(1_797_224_282), "2026-12-14 04:58 UTC");
    }
}
