//! `maintenance`: the tasks this system has, and running one. A report
//! only reads; a task that changes something is simulated unless
//! `--apply`, and asks for a code unless `--yes`.

use std::hash::{Hash, Hasher};
use std::io::IsTerminal;
use std::path::Path;

use serde_json::json;

use super::{Context, Done, Failure, OK, load};
use crate::args::MaintenanceAction;
use crate::text::Lang;

fn about(lang: Lang, id: &str) -> &'static str {
    match (lang, id) {
        (Lang::En, "quicklook-cache") => {
            "Reset the Quick Look thumbnail cache; it rebuilds itself."
        }
        (Lang::Fr, "quicklook-cache") => {
            "Réinitialiser le cache des vignettes Quick Look ; il se reconstruit seul."
        }
        (Lang::En, "dns-flush") => "Empty the DNS cache, so names are looked up again.",
        (Lang::Fr, "dns-flush") => {
            "Vider le cache DNS, pour que les noms soient de nouveau recherchés."
        }
        (Lang::En, "compact-mail") => {
            "Compact Mail's message index (Mail closed, copy taken first)."
        }
        (Lang::Fr, "compact-mail") => {
            "Compacter l'index des messages de Mail (Mail fermé, copie faite avant)."
        }
        (Lang::En, "compact-safari") => {
            "Compact Safari's history database (Safari closed, copy taken first)."
        }
        (Lang::Fr, "compact-safari") => {
            "Compacter la base d'historique de Safari (Safari fermé, copie faite avant)."
        }
        (Lang::En, "compact-messages") => {
            "Compact the Messages database (Messages closed, copy taken first)."
        }
        (Lang::Fr, "compact-messages") => {
            "Compacter la base de Messages (Messages fermé, copie faite avant)."
        }
        (Lang::En, "preferences-check") => {
            "List preference files that cannot be read. They are kept."
        }
        (Lang::Fr, "preferences-check") => {
            "Lister les fichiers de préférences illisibles. Ils sont gardés."
        }
        (Lang::En, "login-items-check") => "List startup items whose program is gone.",
        (Lang::Fr, "login-items-check") => {
            "Lister les éléments de démarrage dont le programme a disparu."
        }
        (Lang::En, "spotlight-status") => {
            "Show the state of Spotlight's index for the startup disk."
        }
        (Lang::Fr, "spotlight-status") => {
            "Montrer l'état de l'index Spotlight du disque de démarrage."
        }
        (Lang::En, "verify-disk") => "Check the startup disk without repairing anything.",
        (Lang::Fr, "verify-disk") => "Vérifier le disque de démarrage sans rien réparer.",
        (Lang::En, "homebrew-cleanup") => {
            "Remove old Homebrew versions and downloads, with Homebrew's own command."
        }
        (Lang::Fr, "homebrew-cleanup") => {
            "Retirer les anciennes versions et téléchargements de Homebrew, par sa propre commande."
        }
        (Lang::En, "simulators-unavailable") => {
            "Delete simulator devices the installed Xcode no longer supports (Simulator closed)."
        }
        (Lang::Fr, "simulators-unavailable") => {
            "Supprimer les simulateurs que le Xcode installé ne prend plus en charge (Simulator fermé)."
        }
        (Lang::En, "time-machine-status") => {
            "Show whether a backup runs and the local snapshots. Nothing is deleted."
        }
        (Lang::Fr, "time-machine-status") => {
            "Montrer si une sauvegarde tourne et les instantanés locaux. Rien n'est supprimé."
        }
        (_, _) => "",
    }
}

fn maintenance_error(lang: Lang, error: base::MaintenanceError) -> Failure {
    match error {
        base::MaintenanceError::NotOffered => Failure::Refused(match lang {
            Lang::En => "This task does not exist on this system.".to_string(),
            Lang::Fr => "Cette tâche n'existe pas sur ce système.".to_string(),
        }),
        base::MaintenanceError::NeedsAdmin => Failure::Refused(match lang {
            Lang::En => "This task needs administrator rights; it will run through the background service.".to_string(),
            Lang::Fr => "Cette tâche demande les droits administrateur ; elle passera par le service en arrière-plan.".to_string(),
        }),
        base::MaintenanceError::AppOpen(app) => Failure::Refused(match lang {
            Lang::En => format!("Close {app} first. Nothing was changed."),
            Lang::Fr => format!("Fermez d'abord {app}. Rien n'a été modifié."),
        }),
        base::MaintenanceError::NotFound => Failure::Refused(match lang {
            Lang::En => "The database is not there. Nothing was changed.".to_string(),
            Lang::Fr => "La base n'est pas là. Rien n'a été modifié.".to_string(),
        }),
        base::MaintenanceError::Damaged(answer) => Failure::Refused(match lang {
            Lang::En => format!("The database failed its check ({answer}). It was left as it was."),
            Lang::Fr => format!("La base n'a pas passé sa vérification ({answer}). Elle est restée telle quelle."),
        }),
        base::MaintenanceError::Failed(reason) => Failure::Error(reason),
    }
}

pub(super) fn maintenance(
    context: &Context,
    action: &MaintenanceAction,
    json: bool,
) -> Result<Done, Failure> {
    let lang = context.lang;
    let tasks = base::maintenance_tasks(context.os);
    let MaintenanceAction::Run { task, apply, yes } = action else {
        let mut text = vec![match lang {
            Lang::En => "Maintenance tasks on this system:".to_string(),
            Lang::Fr => "Tâches d'entretien sur ce système :".to_string(),
        }];
        for item in tasks {
            let admin = match (lang, item.needs_admin) {
                (_, false) => "",
                (Lang::En, true) => " [administrator]",
                (Lang::Fr, true) => " [administrateur]",
            };
            text.push(format!("  {}{admin}: {}", item.id, about(lang, item.id)));
        }
        return Ok(Done {
            code: OK,
            json: json!({ "tasks": tasks.iter().map(|item| json!({
                "id": item.id,
                "kind": match item.kind { base::TaskKind::Change => "change", base::TaskKind::Report => "report" },
                "needsAdmin": item.needs_admin,
                "requiresClosed": item.requires_closed,
            })).collect::<Vec<_>>() }),
            text,
        });
    };
    let Some(item) = base::maintenance_task(context.os, task) else {
        return Err(maintenance_error(lang, base::MaintenanceError::NotOffered));
    };
    let loaded = load(context)?;
    if item.needs_admin {
        return through_service(context, &loaded.places, item.id, *apply, *yes, json);
    }
    let home = Path::new(&loaded.home);
    match item.id {
        "preferences-check" => {
            let found = base::unreadable_preferences(home);
            let mut text = vec![match lang {
                Lang::En => format!(
                    "{} unreadable preference files. They are kept.",
                    found.len()
                ),
                Lang::Fr => format!(
                    "{} fichiers de préférences illisibles. Ils sont gardés.",
                    found.len()
                ),
            }];
            text.extend(
                found
                    .iter()
                    .map(|(path, reason)| format!("  {} ({reason})", path.display())),
            );
            return Ok(Done {
                code: OK,
                json: json!({ "unreadable": found.iter().map(|(path, reason)| json!({"path": path, "reason": reason})).collect::<Vec<_>>() }),
                text,
            });
        }
        "login-items-check" => {
            let root = super::security::system_root(context)?;
            let broken = base::broken_login_items(context.os, &root, home);
            let mut text = vec![match lang {
                Lang::En => format!(
                    "{} startup items name a program that is gone. Nothing was changed.",
                    broken.len()
                ),
                Lang::Fr => format!(
                    "{} éléments de démarrage nomment un programme disparu. Rien n'a été modifié.",
                    broken.len()
                ),
            }];
            text.extend(broken.iter().map(|entry| {
                format!(
                    "  {} {} -> {}",
                    entry.kind,
                    entry.path.display(),
                    entry
                        .target
                        .as_deref()
                        .map(Path::display)
                        .map_or_else(String::new, |shown| shown.to_string())
                )
            }));
            return Ok(Done {
                code: OK,
                json: json!({ "broken": broken.iter().map(|entry| json!({"kind": entry.kind, "path": entry.path, "target": entry.target})).collect::<Vec<_>>() }),
                text,
            });
        }
        "spotlight-status" => {
            let status = base::spotlight_status().map_err(Failure::Error)?;
            return Ok(Done {
                code: OK,
                json: json!({ "status": status }),
                text: vec![status],
            });
        }
        "time-machine-status" => {
            let status = base::time_machine_status().map_err(Failure::Error)?;
            let mut text = vec![match (lang, status.running) {
                (Lang::En, true) => "A Time Machine backup is running.".to_string(),
                (Lang::Fr, true) => "Une sauvegarde Time Machine est en cours.".to_string(),
                (Lang::En, false) => "No Time Machine backup is running.".to_string(),
                (Lang::Fr, false) => "Aucune sauvegarde Time Machine en cours.".to_string(),
            }];
            text.push(match lang {
                Lang::En => format!(
                    "{} local snapshots of the startup disk. They are Time Machine's own: it removes them itself when space runs short.",
                    status.snapshots.len()
                ),
                Lang::Fr => format!(
                    "{} instantanés locaux du disque de démarrage. Ils appartiennent à Time Machine, qui les retire lui-même quand la place manque.",
                    status.snapshots.len()
                ),
            });
            text.extend(status.snapshots.iter().map(|name| format!("  {name}")));
            return Ok(Done {
                code: OK,
                json: json!({ "running": status.running, "snapshots": status.snapshots }),
                text,
            });
        }
        "verify-disk" => {
            let (passed, output) = base::verify_disk().map_err(Failure::Error)?;
            let mut text = vec![match (lang, passed) {
                (Lang::En, true) => "The startup disk check passed. Nothing was repaired.".to_string(),
                (Lang::Fr, true) => "La vérification du disque de démarrage est passée. Rien n'a été réparé.".to_string(),
                (Lang::En, false) => "The check did not pass, or needs administrator rights. Nothing was repaired.".to_string(),
                (Lang::Fr, false) => "La vérification n'est pas passée, ou demande les droits administrateur. Rien n'a été réparé.".to_string(),
            }];
            text.extend(output.lines().map(|line| format!("  {line}")));
            return Ok(Done {
                code: OK,
                json: json!({ "passed": passed, "output": output }),
                text,
            });
        }
        _ => {}
    }
    let compaction = item.id.starts_with("compact-");
    let apps = base::running_apps().map_err(Failure::Error)?;
    let backups = loaded.places.data_dir.join("maintenance-backups");
    let mut extra: Vec<String> = Vec::new();
    let preview = if compaction {
        let report = base::compact_database(item.id, home, &apps, &backups, true)
            .map_err(|error| maintenance_error(lang, error))?;
        match lang {
            Lang::En => format!(
                "{}: {} ({}). A copy goes to {} first.",
                item.id,
                report.database.display(),
                lang.size(report.before),
                backups.display()
            ),
            Lang::Fr => format!(
                "{} : {} ({}). Une copie va d'abord dans {}.",
                item.id,
                report.database.display(),
                lang.size(report.before),
                backups.display()
            ),
        }
    } else {
        let command =
            base::maintenance_command(item.id).map_err(|error| maintenance_error(lang, error))?;
        let listed = match item.id {
            "homebrew-cleanup" => Some(base::homebrew_preview().map_err(Failure::Error)?),
            "simulators-unavailable" => Some(base::simulators_preview().map_err(Failure::Error)?),
            _ => None,
        };
        if let Some(lines) = &listed {
            if lines.is_empty() {
                return Ok(Done {
                    code: OK,
                    json: json!({ "task": item.id, "simulated": !*apply, "nothing": true }),
                    text: vec![match lang {
                        Lang::En => "Nothing to remove.".to_string(),
                        Lang::Fr => "Rien à retirer.".to_string(),
                    }],
                });
            }
            extra.extend(lines.iter().map(|line| format!("  {line}")));
        }
        match lang {
            Lang::En => format!("{}: runs {command}", item.id),
            Lang::Fr => format!("{} : lance {command}", item.id),
        }
    };
    if !*apply {
        return Ok(Done {
            code: OK,
            json: json!({ "task": item.id, "simulated": true, "preview": preview, "items": extra.iter().map(|line| line.trim()).collect::<Vec<_>>() }),
            text: [about(lang, item.id).to_string(), preview]
                .into_iter()
                .chain(extra)
                .chain(std::iter::once(match lang {
                    Lang::En => {
                        "Simulation: nothing was changed. Add --apply to run it.".to_string()
                    }
                    Lang::Fr => {
                        "Simulation : rien n'a été modifié. Ajoutez --apply pour la lancer."
                            .to_string()
                    }
                }))
                .collect(),
        });
    }
    if !*yes {
        if !std::io::stdin().is_terminal() {
            return Err(Failure::Refused(match lang {
                Lang::En => "Without a terminal, add --yes to confirm.".to_string(),
                Lang::Fr => "Sans terminal, ajoutez --yes pour confirmer.".to_string(),
            }));
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        preview.hash(&mut hasher);
        let code = format!("{:016x}", hasher.finish());
        if !super::confirmed(
            lang,
            &std::iter::once(preview.clone())
                .chain(extra)
                .collect::<Vec<_>>(),
            &code[..super::CONFIRM_CODE],
            json,
        ) {
            return Err(Failure::Refused(lang.cancelled().to_string()));
        }
    }
    if compaction {
        let report = base::compact_database(item.id, home, &apps, &backups, false)
            .map_err(|error| maintenance_error(lang, error))?;
        return Ok(Done {
            code: OK,
            json: json!({
                "task": item.id,
                "simulated": false,
                "database": report.database,
                "before": report.before,
                "after": report.after,
                "backup": report.backup,
            }),
            text: vec![match lang {
                Lang::En => format!(
                    "{} went from {} to {}. The copy taken first is kept.",
                    report.database.display(),
                    lang.size(report.before),
                    lang.size(report.after)
                ),
                Lang::Fr => format!(
                    "{} est passé de {} à {}. La copie faite avant est gardée.",
                    report.database.display(),
                    lang.size(report.before),
                    lang.size(report.after)
                ),
            }],
        });
    }
    let output = base::run_quick_maintenance(item.id, &apps, false)
        .map_err(|error| maintenance_error(lang, error))?;
    let mut text = vec![match lang {
        Lang::En => format!("{} done.", item.id),
        Lang::Fr => format!("{} fait.", item.id),
    }];
    text.extend(output.lines().map(|line| format!("  {line}")));
    Ok(Done {
        code: OK,
        json: json!({ "task": item.id, "simulated": false, "output": output }),
        text,
    })
}

/// A task that needs administrator rights: the background service runs it,
/// from its own closed list. Without the service, the task is unavailable
/// and the reason is given.
fn through_service(
    context: &Context,
    places: &base::Places,
    task: &str,
    apply: bool,
    yes: bool,
    json: bool,
) -> Result<Done, Failure> {
    use super::service_link::{Link, absent, ask};
    let lang = context.lang;
    let command =
        base::admin_maintenance_command(task).map_err(|error| maintenance_error(lang, error))?;
    let preview = match lang {
        Lang::En => format!("{task}: the background service runs {command}"),
        Lang::Fr => format!("{task} : le service en arrière-plan lance {command}"),
    };
    if apply && !yes {
        if !std::io::stdin().is_terminal() {
            return Err(Failure::Refused(match lang {
                Lang::En => "Without a terminal, add --yes to confirm.".to_string(),
                Lang::Fr => "Sans terminal, ajoutez --yes pour confirmer.".to_string(),
            }));
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        preview.hash(&mut hasher);
        let code = format!("{:016x}", hasher.finish());
        if !super::confirmed(
            lang,
            std::slice::from_ref(&preview),
            &code[..super::CONFIRM_CODE],
            json,
        ) {
            return Err(Failure::Refused(lang.cancelled().to_string()));
        }
    }
    let request = json!({"type": "task", "task": task, "simulate": !apply});
    match ask(places, &request) {
        Ok(response) => {
            let output = response["output"].as_str().unwrap_or_default().to_string();
            let mut text = vec![about(lang, task).to_string(), preview];
            text.push(match (lang, apply) {
                (Lang::En, false) => {
                    "Simulation: nothing was changed. Add --apply to run it.".to_string()
                }
                (Lang::Fr, false) => {
                    "Simulation : rien n'a été modifié. Ajoutez --apply pour la lancer.".to_string()
                }
                (Lang::En, true) => format!("{task} done."),
                (Lang::Fr, true) => format!("{task} fait."),
            });
            Ok(Done {
                code: OK,
                json: json!({ "task": task, "simulated": !apply, "output": output, "service": true }),
                text,
            })
        }
        Err(Link::Absent) => Err(Failure::Refused(absent(lang))),
        Err(Link::Refused(reason)) => Err(Failure::Refused(match lang {
            Lang::En => format!("The service refused: {reason}. Nothing was changed."),
            Lang::Fr => format!("Le service a refusé : {reason}. Rien n'a été modifié."),
        })),
        Err(Link::Failed(message)) => Err(Failure::Error(message)),
    }
}
