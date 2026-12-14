//! `uninstall`: removes the tool's own settings and caches. The journal,
//! what can still be restored, the quarantine and the copies taken before
//! a maintenance task stay. Simulated unless `--apply`.

use std::hash::{Hash, Hasher};
use std::io::IsTerminal;

use serde_json::json;

use super::{Context, Done, Failure, OK, load};
use crate::text::Lang;

fn why(lang: Lang, kept: base::Kept) -> &'static str {
    match (lang, kept) {
        (Lang::En, base::Kept::Journal) => "the journal of what was done",
        (Lang::Fr, base::Kept::Journal) => "le journal de ce qui a été fait",
        (Lang::En, base::Kept::Restorable) => "files that can still be restored",
        (Lang::Fr, base::Kept::Restorable) => "des fichiers encore restaurables",
        (Lang::En, base::Kept::Quarantine) => "sealed threats",
        (Lang::Fr, base::Kept::Quarantine) => "des menaces mises sous scellés",
        (Lang::En, base::Kept::Backups) => "copies taken before a maintenance task",
        (Lang::Fr, base::Kept::Backups) => "des copies faites avant une tâche d'entretien",
        (Lang::En, base::Kept::SettingChanges) => "needed to set a changed setting back",
        (Lang::Fr, base::Kept::SettingChanges) => "nécessaire pour annuler un réglage modifié",
    }
}

pub(super) fn uninstall(
    context: &Context,
    apply: bool,
    yes: bool,
    json: bool,
) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let plan = base::uninstall_plan(&loaded.places);
    let program = std::env::current_exe()
        .map(|path| path.display().to_string())
        .map_err(|error| Failure::Error(error.to_string()))?;
    let mut preview = vec![match lang {
        Lang::En => format!(
            "{} of the tool's own files would be removed for good:",
            plan.remove.len()
        ),
        Lang::Fr => format!(
            "{} fichiers propres à l'outil seraient retirés définitivement :",
            plan.remove.len()
        ),
    }];
    preview.extend(
        plan.remove
            .iter()
            .map(|path| format!("  {}", path.display())),
    );
    if !plan.kept.is_empty() {
        preview.push(match lang {
            Lang::En => "Kept:".to_string(),
            Lang::Fr => "Gardés :".to_string(),
        });
        preview.extend(
            plan.kept
                .iter()
                .map(|(path, kept)| format!("  {} ({})", path.display(), why(lang, *kept))),
        );
    }
    preview.push(match lang {
        Lang::En => format!("The program itself stays where it is: {program}"),
        Lang::Fr => format!("Le programme lui-même reste où il est : {program}"),
    });
    let value = |simulated: bool, removed: &[std::path::PathBuf]| {
        json!({
            "simulated": simulated,
            "remove": plan.remove,
            "removed": removed,
            "kept": plan.kept.iter().map(|(path, kept)| json!({"path": path, "reason": why(Lang::En, *kept)})).collect::<Vec<_>>(),
            "program": program,
        })
    };
    if !apply {
        preview.push(match lang {
            Lang::En => "Simulation: nothing was removed. Add --apply to do it.".to_string(),
            Lang::Fr => {
                "Simulation : rien n'a été retiré. Ajoutez --apply pour le faire.".to_string()
            }
        });
        return Ok(Done {
            code: OK,
            json: value(true, &[]),
            text: preview,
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
        plan.remove.hash(&mut hasher);
        let code = format!("{:016x}", hasher.finish());
        if !super::confirmed(lang, &preview, &code[..super::CONFIRM_CODE], json) {
            return Err(Failure::Refused(lang.cancelled().to_string()));
        }
    }
    let removed = base::uninstall(&loaded.places, &plan).map_err(Failure::Error)?;
    Ok(Done {
        code: OK,
        json: value(false, &removed),
        text: vec![match lang {
            Lang::En => format!(
                "{} files removed. The journal and what can be restored were kept.",
                removed.len()
            ),
            Lang::Fr => format!(
                "{} fichiers retirés. Le journal et ce qui peut être restauré ont été gardés.",
                removed.len()
            ),
        }],
    })
}
