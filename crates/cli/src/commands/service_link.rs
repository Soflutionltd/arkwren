//! Talking to the background service. When it is absent, the program works
//! in a reduced mode and says so: the tasks that need administrator rights
//! are the only thing missing.

use serde_json::{Value, json};

use super::{Context, Done, Failure, OK, load};
use crate::text::Lang;

/// Why the service did not answer a request.
pub(super) enum Link {
    Absent,
    Refused(String),
    Failed(String),
}

#[cfg(unix)]
pub(super) fn ask(places: &base::Places, request: &Value) -> Result<Value, Link> {
    service::call(&service::socket_path(places), request).map_err(|error| match error {
        service::ClientError::Absent => Link::Absent,
        service::ClientError::Refused(reason, message) => {
            Link::Refused(format!("{reason}: {message}"))
        }
        service::ClientError::Failed(message) => Link::Failed(message),
    })
}

#[cfg(not(unix))]
pub(super) fn ask(_places: &base::Places, _request: &Value) -> Result<Value, Link> {
    Err(Link::Absent)
}

pub(super) fn absent(lang: Lang) -> String {
    match lang {
        Lang::En => "The background service is not running. Everything else works; only the tasks that need administrator rights are unavailable.".to_string(),
        Lang::Fr => "Le service en arrière-plan ne tourne pas. Tout le reste fonctionne ; seules les tâches qui demandent les droits administrateur sont indisponibles.".to_string(),
    }
}

pub(super) fn status(context: &Context) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let (state, mut text) = match ask(&loaded.places, &json!({"type": "hello"})) {
        Ok(welcome) => {
            let dev = welcome["dev"] == true;
            (
                json!({"running": true, "version": welcome["version"], "dev": dev}),
                vec![match (lang, dev) {
                    (Lang::En, false) => "The background service answers.".to_string(),
                    (Lang::Fr, false) => "Le service en arrière-plan répond.".to_string(),
                    (Lang::En, true) => {
                        "The development service answers (no administrator rights).".to_string()
                    }
                    (Lang::Fr, true) => {
                        "Le service de développement répond (sans droits administrateur)."
                            .to_string()
                    }
                }],
            )
        }
        Err(Link::Absent) => (json!({"running": false}), vec![absent(lang)]),
        Err(Link::Refused(reason)) => (
            json!({"running": true, "refused": reason}),
            vec![match lang {
                Lang::En => format!("The service is there but refuses this program ({reason})."),
                Lang::Fr => format!("Le service est là mais refuse ce programme ({reason})."),
            }],
        ),
        Err(Link::Failed(message)) => return Err(Failure::Error(message)),
    };
    let report = base::load_scheduled_report(&loaded.places).map_err(Failure::Error)?;
    text.push(match (lang, &report) {
        (Lang::En, None) => "No scheduled scan has run yet.".to_string(),
        (Lang::Fr, None) => "Aucun scan planifié n'a encore tourné.".to_string(),
        (Lang::En, Some(report)) => format!(
            "Last scheduled scan: {} items, {}. It only reports; nothing was removed.",
            report.items,
            lang.size(report.bytes)
        ),
        (Lang::Fr, Some(report)) => format!(
            "Dernier scan planifié : {} éléments, {}. Il signale seulement ; rien n'a été retiré.",
            report.items,
            lang.size(report.bytes)
        ),
    });
    let seconds = |report: &base::ScheduledReport| {
        report
            .at
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |since| since.as_secs())
    };
    Ok(Done {
        code: OK,
        json: json!({
            "service": state,
            "lastScan": report.as_ref().map(|report| json!({
                "at": seconds(report),
                "items": report.items,
                "bytes": report.bytes,
            })),
        }),
        text,
    })
}
