//! The command line, as clap reads it. Help texts are set in the chosen
//! language by `localized`.

use clap::{Args, CommandFactory, Parser, Subcommand, ValueEnum};

use crate::text::Lang;

#[derive(Debug, Parser)]
#[command(name = env!("CARGO_BIN_NAME"), version)]
pub struct Cli {
    #[arg(long, global = true)]
    pub json: bool,
    #[arg(long, global = true, value_enum)]
    pub lang: Option<LangArg>,
    #[command(subcommand)]
    pub command: Request,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum LangArg {
    Fr,
    En,
}

impl From<LangArg> for Lang {
    fn from(value: LangArg) -> Self {
        match value {
            LangArg::Fr => Self::Fr,
            LangArg::En => Self::En,
        }
    }
}

#[derive(Debug, Subcommand)]
pub enum Request {
    Scan(ScanArgs),
    Clean(CleanArgs),
    Restore(RestoreArgs),
    History(HistoryArgs),
    Size(SizeArgs),
    Duplicates(DuplicatesArgs),
    Sweep(SweepArgs),
    Apps {
        #[command(subcommand)]
        action: AppsAction,
    },
    Startup {
        #[command(subcommand)]
        action: StartupAction,
    },
    Processes {
        #[command(subcommand)]
        action: ProcessesAction,
    },
    Rules {
        #[command(subcommand)]
        action: RulesAction,
    },
    Security {
        #[command(subcommand)]
        action: SecurityAction,
    },
    Config {
        #[command(subcommand)]
        action: ConfigAction,
    },
    Status(StatusArgs),
    Maintenance {
        #[command(subcommand)]
        action: MaintenanceAction,
    },
    Uninstall {
        /// Really remove the files. Without it, the command only simulates.
        #[arg(long)]
        apply: bool,
        /// Confirm without a prompt.
        #[arg(long, requires = "apply")]
        yes: bool,
    },
    Service {
        #[command(subcommand)]
        action: ServiceAction,
    },
    Completions {
        /// The shell to write the completion script for.
        #[arg(value_enum)]
        shell: clap_complete::Shell,
    },
}

#[derive(Debug, Subcommand)]
pub enum ServiceAction {
    /// Whether the background service answers, and the last scheduled scan.
    Status,
}

#[derive(Debug, Subcommand)]
pub enum MaintenanceAction {
    /// The tasks this system has.
    List,
    /// Run one task. A task that changes something only shows what it would do unless --apply.
    Run {
        /// The task, as the list names it.
        task: String,
        /// Really run it.
        #[arg(long)]
        apply: bool,
        /// Confirm without a prompt.
        #[arg(long, requires = "apply")]
        yes: bool,
    },
}

#[derive(Debug, Args)]
pub struct StatusArgs {
    /// Read again every this many seconds, until Ctrl-C.
    #[arg(long, value_name = "SECONDS")]
    pub watch: Option<u64>,
    /// With --watch, stop after this many readings.
    #[arg(long, requires = "watch", value_name = "N")]
    pub count: Option<u64>,
}

#[derive(Debug, Args)]
pub struct ScanArgs {
    /// Only this rule (repeatable).
    #[arg(long = "rule", value_name = "RULE")]
    pub rules: Vec<String>,
    /// Plan for the vault instead of the trash.
    #[arg(long)]
    pub vault: bool,
}

#[derive(Debug, Args)]
pub struct CleanArgs {
    #[command(flatten)]
    pub scan: ScanArgs,
    /// Only this item, by the start of its id (repeatable).
    #[arg(long = "item", value_name = "ITEM")]
    pub items: Vec<String>,
    /// Every item of the plan.
    #[arg(long, conflicts_with = "items")]
    pub all: bool,
    /// Really move the items. Without it, the command only simulates.
    #[arg(long)]
    pub apply: bool,
    /// Id of the plan already shown (at least 12 characters).
    #[arg(long, value_name = "PLAN", requires = "apply")]
    pub plan: Option<String>,
    /// Confirm without a prompt. Needs --plan.
    #[arg(long, requires = "plan")]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct RestoreArgs {
    /// The item, by the start of its id (at least 8 characters).
    pub item: String,
    /// Original path, when the receipt key is gone.
    #[arg(long, requires = "destination")]
    pub origin: Option<String>,
    /// Stored path, when the receipt key is gone.
    #[arg(long, requires = "origin")]
    pub destination: Option<String>,
}

#[derive(Debug, Args)]
pub struct HistoryArgs {
    /// Only the last lines.
    #[arg(long)]
    pub limit: Option<usize>,
}

#[derive(Debug, Args)]
pub struct SizeArgs {
    /// Combine name, folder:work, type:video, ext:mov, min:1gb, max:5gb, older:30d and newer:90d.
    #[arg(long)]
    pub search: Option<String>,
    /// The folder to measure.
    pub path: std::path::PathBuf,
    /// Only the largest folders.
    #[arg(long, default_value_t = 10)]
    pub top: usize,
    /// Also list the largest files.
    #[arg(long, value_name = "N")]
    pub files: Option<usize>,
    /// Also list the largest files not modified for this many days.
    #[arg(long, value_name = "DAYS", value_parser = clap::value_parser!(u32).range(1..))]
    pub old: Option<u32>,
    /// Save the map of this folder and show what changed since the last one saved.
    #[arg(long)]
    pub save: bool,
}

#[derive(Debug, Args)]
pub struct DuplicatesArgs {
    /// The folders to search.
    #[arg(required = true, value_name = "PATH")]
    pub paths: Vec<std::path::PathBuf>,
    /// Smaller files are not compared.
    #[arg(long, value_name = "BYTES", default_value_t = 1)]
    pub min_size: u64,
    /// Only the groups that free the most space.
    #[arg(long, value_name = "N", default_value_t = 20)]
    pub groups: usize,
    /// Select every copy but one in each group, keeping this one.
    #[arg(long, value_enum)]
    pub keep: Option<KeepArg>,
    /// Really move the selected copies. Without it, the command only simulates.
    #[arg(long, requires = "keep")]
    pub apply: bool,
    /// Id of the plan already shown (at least 12 characters).
    #[arg(long, value_name = "PLAN", requires = "apply")]
    pub plan: Option<String>,
    /// Confirm without a prompt. Needs --plan.
    #[arg(long, requires = "plan")]
    pub yes: bool,
}

#[derive(Debug, Args)]
pub struct SweepArgs {
    /// What to look for.
    #[arg(value_enum)]
    pub kind: SweepKind,
    /// Where to look. Artifacts: required. Installers: Downloads and Desktop by default.
    /// Finder metadata: one volume under /Volumes.
    #[arg(value_name = "PATH")]
    pub paths: Vec<std::path::PathBuf>,
    #[command(flatten)]
    pub run: Selection,
    /// Agree that emptying the trash cannot be undone.
    #[arg(long)]
    pub for_good: bool,
}

/// Which items to act on, and whether to act for real.
#[derive(Debug, Args)]
pub struct Selection {
    /// Only this item, by the start of its id (repeatable).
    #[arg(long = "item", value_name = "ITEM")]
    pub items: Vec<String>,
    /// Every item found.
    #[arg(long, conflicts_with = "items")]
    pub all: bool,
    /// Really move the items. Without it, the command only simulates.
    #[arg(long)]
    pub apply: bool,
    /// Id of the plan already shown (at least 12 characters).
    #[arg(long, value_name = "PLAN", requires = "apply")]
    pub plan: Option<String>,
    /// Confirm without a prompt. Needs --plan.
    #[arg(long, requires = "plan")]
    pub yes: bool,
}

#[derive(Debug, Subcommand)]
pub enum StartupAction {
    /// What starts with the session; broken items are marked.
    List,
    /// Move your own startup items to the vault: they no longer start.
    Disable {
        #[command(flatten)]
        run: Selection,
    },
}

#[derive(Debug, Subcommand)]
pub enum ProcessesAction {
    /// The busiest processes.
    List {
        /// How many to show.
        #[arg(long = "limit", default_value_t = 15)]
        count: usize,
    },
    /// Ask one of your processes to stop, if it is still the one shown.
    End {
        pid: u32,
        /// Its start time, as `processes list` shows it.
        #[arg(long)]
        started: u64,
        /// Really ask it to stop. Without it, the command only shows it.
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum AppsAction {
    /// The installed apps.
    List {
        /// Only apps not opened for this many days.
        #[arg(long, value_name = "DAYS")]
        unused: Option<u64>,
        /// Match the app name, path or bundle identifier.
        #[arg(long)]
        search: Option<String>,
        /// Require a matching signing authority or team ID (macOS).
        #[cfg(target_os = "macos")]
        #[arg(long)]
        publisher: Option<String>,
    },
    /// Move an app to the trash, closed first.
    Remove {
        app: String,
        #[command(flatten)]
        run: Selection,
    },
    /// What a removed app left, once it is proven gone.
    Leftovers {
        bundle_id: String,
        /// The app's name, to also list folders named after it (uncertain).
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        run: Selection,
    },
    /// Files of apps no longer on this computer.
    Orphans {
        #[command(flatten)]
        run: Selection,
    },
    /// The files of an installed app, to start it afresh.
    Reset {
        app: String,
        #[command(flatten)]
        run: Selection,
    },
    /// The Intel part of universal apps (Apple Silicon); with an app, remove it from that app.
    Intel {
        app: Option<String>,
        /// Really remove it. Without it, the command only simulates.
        #[arg(long, requires = "app")]
        apply: bool,
        /// Confirm without a prompt.
        #[arg(long, requires = "apply")]
        yes: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum SweepKind {
    /// Build folders of projects, never one git tracks anything in.
    Artifacts,
    /// Disk images, packages and setup programs.
    Installers,
    /// The items in the trash, deleted for good.
    Trash,
    /// Browser history files; cookies and passwords are never listed.
    Traces,
    /// Finder files (.DS_Store, orphan ._ files) on one external disk; never a network disk.
    FinderMetadata,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum KeepArg {
    Newest,
    Oldest,
}

#[derive(Debug, Subcommand)]
pub enum RulesAction {
    List {
        /// Rules of every system, not only this one.
        #[arg(long)]
        all_systems: bool,
    },
    Show {
        rule: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum SecurityAction {
    /// Read Gatekeeper, firewall and SIP status and the installed XProtect version.
    #[cfg(target_os = "macos")]
    System,
    /// Look for threats in files and folders. Flagged files can go to the encrypted quarantine.
    Scan {
        /// Files or folders to check.
        #[arg(required = true, value_name = "PATH")]
        paths: Vec<std::path::PathBuf>,
        #[command(flatten)]
        run: Selection,
    },
    /// What starts on its own, with the clues that call for a closer look.
    Startup,
    /// Browser extensions and what they may reach.
    Extensions,
    /// What apps were allowed or refused: camera, microphone, full disk access (macOS).
    Permissions,
    /// Privacy settings that can be changed and set back (Linux, GNOME).
    Privacy {
        #[command(subcommand)]
        action: PrivacyAction,
    },
    /// Ask Microsoft Defender about one file (Windows).
    Defender {
        /// The file to ask about.
        file: std::path::PathBuf,
    },
    /// The signed rule pack.
    Pack {
        #[command(subcommand)]
        action: PackAction,
    },
}

#[derive(Debug, Subcommand)]
pub enum PrivacyAction {
    /// Each setting, its value now and the value suggested.
    List,
    /// Change settings to the suggested value. Without --apply, only shows what would change.
    Change {
        /// Only this setting, by its name (repeatable).
        #[arg(long = "item", value_name = "SETTING")]
        items: Vec<String>,
        /// Really change them.
        #[arg(long)]
        apply: bool,
        /// Confirm without a prompt.
        #[arg(long, requires = "apply")]
        yes: bool,
    },
    /// Changes made, and whether they were set back.
    History,
    /// Set one change back to the value before.
    Undo {
        /// The change id, as the history shows it.
        id: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum PackAction {
    /// The pack in use.
    Status,
    /// Check a pack's signature and put it in use; the previous one is kept.
    Install {
        /// The pack file.
        file: std::path::PathBuf,
    },
    /// Go back to the previous pack.
    Rollback,
}

#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    Show,
    Set { key: String, value: String },
}

/// The clap command with its descriptions and headings in `lang`.
pub fn localized(lang: Lang) -> clap::Command {
    let help = lang.help_texts();
    let command = Cli::command()
        .disable_help_subcommand(true)
        .disable_help_flag(true)
        .disable_version_flag(true)
        .arg(
            clap::Arg::new("help")
                .short('h')
                .long("help")
                .global(true)
                .action(clap::ArgAction::Help)
                .help(help.help),
        )
        .arg(
            clap::Arg::new("version")
                .short('V')
                .long("version")
                .action(clap::ArgAction::Version)
                .help(help.version),
        );
    let command = headings(command, &help)
        .about(lang.about())
        .mut_arg("json", |arg| arg.help(help.json))
        .mut_arg("lang", |arg| arg.help(help.lang).hide_possible_values(true))
        .mut_subcommand("scan", |command| command.about(help.scan))
        .mut_subcommand("clean", |command| command.about(help.clean))
        .mut_subcommand("restore", |command| command.about(help.restore))
        .mut_subcommand("history", |command| command.about(help.history))
        .mut_subcommand("size", |command| command.about(help.size))
        .mut_subcommand("duplicates", |command| command.about(help.duplicates))
        .mut_subcommand("sweep", |command| command.about(help.sweep))
        .mut_subcommand("apps", |command| command.about(help.apps))
        .mut_subcommand("startup", |command| command.about(help.startup))
        .mut_subcommand("processes", |command| command.about(help.processes))
        .mut_subcommand("rules", |command| command.about(help.rules))
        .mut_subcommand("security", |command| command.about(help.security))
        .mut_subcommand("config", |command| command.about(help.config))
        .mut_subcommand("status", |command| command.about(help.status))
        .mut_subcommand("maintenance", |command| command.about(help.maintenance))
        .mut_subcommand("uninstall", |command| command.about(help.uninstall))
        .mut_subcommand("service", |command| command.about(help.service))
        .mut_subcommand("completions", |command| command.about(help.completions));
    if lang == Lang::En {
        return command;
    }
    let command=command.mut_subcommand("size",|sub|sub.mut_arg("search",|arg|arg.help("Combiner un nom, folder:travail, type:video, ext:mov, min:1gb, max:5gb, older:30d et newer:90d.")))
        .mut_subcommand("apps",|apps|apps.mut_subcommand("list",|list|{
            let list=list.mut_arg("search",|arg|arg.help("Rechercher par nom, chemin ou identifiant d’application."));
            #[cfg(target_os="macos")]
            let list=list.mut_arg("publisher",|arg|arg.help("Filtrer par signataire ou identifiant d’équipe sur macOS."));
            list
        }));
    #[cfg(target_os="macos")]
    let command=command.mut_subcommand("security",|sub|sub.mut_subcommand("system",|system|system.about("Lire l’état de Gatekeeper, du pare-feu, de SIP et la version installée de XProtect.")));
    command
}

/// Headings and the usage line in the chosen language, at every level.
fn headings(command: clap::Command, help: &crate::text::HelpTexts) -> clap::Command {
    let names: Vec<String> = command
        .get_subcommands()
        .map(|sub| sub.get_name().to_string())
        .collect();
    let mut command = command
        .help_template(format!(
            "{{about-with-newline}}\n{} {{usage}}\n\n{{all-args}}{{after-help}}",
            help.usage
        ))
        .subcommand_help_heading(help.commands)
        .subcommand_value_name(help.command_value)
        .mut_args(|arg| {
            let arg = match help.arg(arg.get_id().as_str()) {
                Some(text) => arg.help(text),
                None => arg,
            };
            if arg.is_positional() {
                arg.help_heading(help.arguments)
            } else {
                arg.help_heading(help.options)
            }
        });
    for name in names {
        command = command.mut_subcommand(name, |sub| headings(sub, help));
    }
    command
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::FromArgMatches;

    fn parse(words: &[&str]) -> Result<Cli, clap::Error> {
        let matches = localized(Lang::En).try_get_matches_from(words)?;
        Cli::from_arg_matches(&matches)
    }

    #[test]
    fn the_command_line_is_consistent() {
        localized(Lang::Fr).debug_assert();
        localized(Lang::En).debug_assert();
    }

    #[test]
    fn apps_commands_read_their_targets() {
        assert!(parse(&["x", "apps", "list", "--unused", "90"]).is_ok());
        assert!(parse(&["x", "apps", "remove"]).is_err());
        assert!(parse(&["x", "apps", "remove", "Editor", "--apply", "--yes"]).is_err());
        assert!(
            parse(&[
                "x",
                "apps",
                "leftovers",
                "com.example.editor",
                "--name",
                "Editor"
            ])
            .is_ok()
        );
        assert!(parse(&["x", "apps", "orphans", "--all"]).is_ok());
    }

    #[test]
    fn yes_needs_a_plan_and_a_plan_needs_apply() {
        assert!(parse(&["x", "clean", "--apply", "--yes"]).is_err());
        assert!(parse(&["x", "clean", "--plan", "abcdefabcdef"]).is_err());
        assert!(parse(&["x", "clean", "--apply", "--plan", "abcdefabcdef", "--yes"]).is_ok());
        assert!(parse(&["x", "clean", "--all", "--item", "abcd1234"]).is_err());
    }

    #[test]
    fn duplicates_need_a_folder_and_apply_needs_keep() {
        assert!(parse(&["x", "duplicates"]).is_err());
        assert!(parse(&["x", "duplicates", "/a", "--apply"]).is_err());
        let cli = parse(&["x", "duplicates", "/a", "/b", "--keep", "oldest"]).expect("parse");
        let Request::Duplicates(args) = cli.command else {
            panic!("duplicates expected");
        };
        assert_eq!(args.paths.len(), 2);
        assert_eq!(args.keep, Some(KeepArg::Oldest));
        assert_eq!(args.groups, 20);
    }

    #[test]
    fn size_needs_a_path_and_shows_ten_folders_by_default() {
        assert!(parse(&["x", "size"]).is_err());
        let cli = parse(&["x", "size", "/tmp"]).expect("parse");
        let Request::Size(args) = cli.command else {
            panic!("size expected");
        };
        assert_eq!(args.top, 10);
    }

    #[test]
    fn json_and_lang_are_accepted_after_the_subcommand() {
        let cli = parse(&["x", "history", "--json", "--lang", "fr"]).expect("parse");
        assert!(cli.json);
        assert_eq!(cli.lang, Some(LangArg::Fr));
    }
}
