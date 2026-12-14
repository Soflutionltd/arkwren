//! `apps intel`: the Intel part of universal apps on an Apple Silicon Mac,
//! and removing it from one app. The list only reads; removing works on a
//! copy and is simulated unless `--apply`.

use std::hash::{Hash, Hasher};
use std::io::IsTerminal;
use std::path::Path;

use serde_json::json;

use super::{Context, Done, Failure, OK, load};
use crate::text::Lang;

fn thin_error(lang: Lang, error: base::ThinError) -> Failure {
    let refused = |en: String, fr: String| {
        Failure::Refused(match lang {
            Lang::En => en,
            Lang::Fr => fr,
        })
    };
    match error {
        base::ThinError::NotOffered => refused(
            "Only on a Mac with Apple Silicon.".to_string(),
            "Seulement sur un Mac à puce Apple.".to_string(),
        ),
        base::ThinError::NotEligible(reason) => refused(
            format!("This app is left as it is: {reason}."),
            format!("Cette app est laissée telle quelle : {reason}."),
        ),
        base::ThinError::AppOpen(name) => refused(
            format!("Quit {name} first. Nothing was changed."),
            format!("Quittez d'abord {name}. Rien n'a été modifié."),
        ),
        base::ThinError::NothingToSave => refused(
            "This app has no Intel part.".to_string(),
            "Cette app n'a pas de partie Intel.".to_string(),
        ),
        base::ThinError::UnsignedOriginal(reason) => refused(
            format!(
                "The app's signature does not check out, so the result could not be proven: {reason}. Nothing was changed."
            ),
            format!(
                "La signature de l'app ne se vérifie pas, le résultat ne pourrait donc pas être prouvé : {reason}. Rien n'a été modifié."
            ),
        ),
        base::ThinError::SignatureBroken(reason) => refused(
            format!(
                "The thinned copy failed the signature check ({reason}). It was removed; the app is untouched."
            ),
            format!(
                "La copie allégée n'a pas passé la vérification de signature ({reason}). Elle a été retirée ; l'app est intacte."
            ),
        ),
        base::ThinError::Failed(reason) => Failure::Error(reason),
    }
}

pub(super) fn intel(
    context: &Context,
    installed: &[base::InstalledApp],
    app: Option<&base::InstalledApp>,
    apply: bool,
    yes: bool,
    json: bool,
) -> Result<Done, Failure> {
    let lang = context.lang;
    if std::env::consts::ARCH != "aarch64" {
        return Err(thin_error(lang, base::ThinError::NotOffered));
    }
    let Some(app) = app else {
        let mut rows = Vec::new();
        for candidate in installed.iter().filter(|candidate| !candidate.apple) {
            let parts = base::intel_parts(&candidate.path);
            let intel: u64 = parts.iter().map(|part| part.intel).sum();
            if intel > 0 {
                rows.push((candidate, parts.len(), intel));
            }
        }
        rows.sort_by_key(|row| std::cmp::Reverse(row.2));
        let total: u64 = rows.iter().map(|row| row.2).sum();
        let mut text = vec![match lang {
            Lang::En => format!(
                "{} apps carry an Intel part this Mac does not use: {} in all.",
                rows.len(),
                lang.size(total)
            ),
            Lang::Fr => format!(
                "{} apps portent une partie Intel que ce Mac n'utilise pas : {} en tout.",
                rows.len(),
                lang.size(total)
            ),
        }];
        text.extend(
            rows.iter().map(|(candidate, _, intel)| {
                format!("  {}  {}", lang.size(*intel), candidate.name)
            }),
        );
        text.push(match lang {
            Lang::En => {
                "Apple and App Store apps are refused when it comes to removing it.".to_string()
            }
            Lang::Fr => {
                "Les apps d'Apple et de l'App Store sont refusées au moment du retrait.".to_string()
            }
        });
        return Ok(Done {
            code: OK,
            json: json!({
                "total": total,
                "apps": rows.iter().map(|(candidate, files, intel)| json!({
                    "name": candidate.name,
                    "path": candidate.path,
                    "files": files,
                    "intel": intel,
                })).collect::<Vec<_>>(),
            }),
            text,
        });
    };
    let loaded = load(context)?;
    let home = Path::new(&loaded.home);
    let running = base::running_apps().map_err(Failure::Error)?;
    let preview =
        base::thin_app(&app.path, home, &running, true).map_err(|error| thin_error(lang, error))?;
    let shown = match lang {
        Lang::En => format!(
            "{}: {} files lose their Intel part, {} saved. A thinned copy is made and checked first; the original goes to the trash.",
            app.path.display(),
            preview.files,
            lang.size(preview.saved)
        ),
        Lang::Fr => format!(
            "{} : {} fichiers perdent leur partie Intel, {} gagnés. Une copie allégée est faite et vérifiée d'abord ; l'original va à la corbeille.",
            app.path.display(),
            preview.files,
            lang.size(preview.saved)
        ),
    };
    if !apply {
        return Ok(Done {
            code: OK,
            json: json!({ "app": app.path, "files": preview.files, "saved": preview.saved, "simulated": true }),
            text: vec![
                shown,
                match lang {
                    Lang::En => {
                        "Simulation: nothing was changed. Add --apply to do it.".to_string()
                    }
                    Lang::Fr => "Simulation : rien n'a été modifié. Ajoutez --apply pour le faire."
                        .to_string(),
                },
            ],
        });
    }
    if !yes {
        if !std::io::stdin().is_terminal() {
            return Err(Failure::Refused(match lang {
                Lang::En => "Without a terminal, add --yes to confirm.".to_string(),
                Lang::Fr => "Sans terminal, ajoutez --yes pour confirmer.".to_string(),
            }));
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        shown.hash(&mut hasher);
        let code = format!("{:016x}", hasher.finish());
        if !super::confirmed(
            lang,
            std::slice::from_ref(&shown),
            &code[..super::CONFIRM_CODE],
            json,
        ) {
            return Err(Failure::Refused(lang.cancelled().to_string()));
        }
    }
    let report = base::thin_app(&app.path, home, &running, false)
        .map_err(|error| thin_error(lang, error))?;
    let trashed = report
        .trashed
        .as_deref()
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    Ok(Done {
        code: OK,
        json: json!({ "app": report.app, "files": report.files, "saved": report.saved, "simulated": false, "trashed": report.trashed }),
        text: vec![match lang {
            Lang::En => format!(
                "{} saved. The original is in the trash: {trashed}",
                lang.size(report.saved)
            ),
            Lang::Fr => format!(
                "{} gagnés. L'original est à la corbeille : {trashed}",
                lang.size(report.saved)
            ),
        }],
    })
}
