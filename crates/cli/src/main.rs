mod args;
mod commands;
mod text;

use std::process::ExitCode;

use clap::FromArgMatches;

use crate::args::Cli;
use crate::commands::Context;
use crate::text::Lang;

fn main() -> ExitCode {
    let os = base::host_os();
    // A variable that is not valid Unicode cannot name a path the rules use:
    // it is left out rather than stopping the program.
    let variables = std::env::vars_os()
        .filter_map(|(key, value)| Some((key.into_string().ok()?, value.into_string().ok()?)));
    let env = base::process_environment(os, variables);
    let arguments: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // `--lang` is read before clap so that `--lang en --help` shows the help
    // in English. clap still checks the value afterwards.
    let lang = asked_lang(&arguments).unwrap_or_else(|| default_lang(os, &env));
    let matches = match args::localized(lang).try_get_matches_from(&arguments) {
        Ok(matches) => matches,
        Err(error) => return exit_for(&error),
    };
    let cli = match Cli::from_arg_matches(&matches) {
        Ok(cli) => cli,
        Err(error) => return exit_for(&error),
    };
    let context = Context {
        lang: cli.lang.map_or(lang, Lang::from),
        os,
        env,
    };
    ExitCode::from(commands::run(&cli.command, &context, cli.json))
}

/// Help and version exit with 0, a usage error with 2, as clap decides.
fn exit_for(error: &clap::Error) -> ExitCode {
    // Printing can only fail when the output is closed: the code still says
    // what happened.
    let _ = error.print();
    ExitCode::from(u8::try_from(error.exit_code()).unwrap_or(commands::USAGE))
}

/// The value of `--lang` or `--lang=…`, when it names a known language.
fn asked_lang(arguments: &[std::ffi::OsString]) -> Option<Lang> {
    let words: Vec<&str> = arguments
        .iter()
        .skip(1)
        .take_while(|word| *word != "--")
        .filter_map(|word| word.to_str())
        .collect();
    let value = words.iter().enumerate().find_map(|(index, word)| {
        if *word == "--lang" {
            words.get(index + 1).copied()
        } else {
            word.strip_prefix("--lang=")
        }
    })?;
    match value {
        "fr" => Some(Lang::Fr),
        "en" => Some(Lang::En),
        _ => None,
    }
}

/// The language of the settings, or of the locale when the settings say
/// `auto`. Settings that cannot be read are reported by the command that
/// needs them; until then the locale decides.
fn default_lang(os: base::OsKind, env: &base::EnvMap) -> Lang {
    let locale = || {
        let read = |name: &str| std::env::var(name).ok();
        Lang::from_locale(
            read("LC_ALL").as_deref(),
            read("LC_MESSAGES").as_deref(),
            read("LANG").as_deref(),
        )
    };
    let Ok(places) = base::places(os, env) else {
        return locale();
    };
    match base::load_settings(&places.settings_file).map(|settings| settings.language) {
        Ok(base::Language::Fr) => Lang::Fr,
        Ok(base::Language::En) => Lang::En,
        Ok(base::Language::Auto) | Err(_) => locale(),
    }
}
