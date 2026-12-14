//! `arkwren security`: threats in files, what starts on its own, browser
//! extensions, Microsoft Defender's opinion and the rule pack. Only the
//! scan acts, and only through the same preview, confirmation and receipt
//! as cleaning: a threat is sealed into the quarantine, never deleted.

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde_json::json;

use super::{Context, Done, Failure, INTERRUPTED, Loaded, OK, Offer, interrupt_flag, load, offer};
use crate::args::{PackAction, SecurityAction, Selection};
use crate::text::Lang;

const PACK_LIMIT: u64 = 256 * 1024 * 1024;

pub(super) fn security(
    context: &Context,
    action: &SecurityAction,
    json: bool,
) -> Result<Done, Failure> {
    match action {
        SecurityAction::Scan { paths, run } => scan(context, paths, run, json),
        SecurityAction::Startup => startup(context),
        SecurityAction::Extensions => extensions(context),
        SecurityAction::Permissions => permissions(context),
        SecurityAction::Defender { file } => defender(context, file),
        SecurityAction::Pack { action } => pack(context, action),
    }
}

fn no_pack(lang: Lang) -> Failure {
    Failure::Refused(
        match lang {
            Lang::En => "No rule pack is installed. Install one with `security pack install <file>`.",
            Lang::Fr => "Aucun paquet de règles n'est installé. Installez-en un avec `security pack install <fichier>`.",
        }
        .to_string(),
    )
}

fn engine(
    lang: Lang,
    loaded: &Loaded,
) -> Result<(security::PackManifest, security::Engine), Failure> {
    match security::load_pack(&loaded.places.rule_packs, &security::PACK_PUBLIC_KEY) {
        Ok(Some(found)) => Ok(found),
        Ok(None) => Err(no_pack(lang)),
        Err(error) => Err(Failure::Error(error)),
    }
}

/// Every file under `folder`, without following links.
fn walk(folder: &Path, files: &mut Vec<(PathBuf, PathBuf)>) {
    let mut pending = vec![folder.to_path_buf()];
    while let Some(next) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&next) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() {
                files.push((entry.path(), folder.to_path_buf()));
            }
        }
    }
}

fn scan(
    context: &Context,
    paths: &[PathBuf],
    run: &Selection,
    json: bool,
) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let (manifest, engine) = engine(lang, &loaded)?;
    let interrupt = interrupt_flag()?;
    let mut files = Vec::new();
    for given in paths {
        let path = std::fs::canonicalize(given)
            .map_err(|error| Failure::Usage(format!("{}: {error}", given.display())))?;
        let meta = std::fs::symlink_metadata(&path)
            .map_err(|error| Failure::Usage(format!("{}: {error}", path.display())))?;
        if meta.is_dir() {
            walk(&path, &mut files);
        } else if let (true, Some(parent)) = (meta.is_file(), path.parent()) {
            let scope = parent.to_path_buf();
            files.push((path, scope));
        }
    }
    files.sort();
    files.dedup();
    let list: Vec<PathBuf> = files.iter().map(|(path, _)| path.clone()).collect();
    let results = security::scan_files(&engine, &list, security::ScanLimits::default(), &interrupt);
    if interrupt.load(Ordering::SeqCst) {
        return Ok(Done {
            code: INTERRUPTED,
            json: json!({"interrupted": true}),
            text: vec![lang.size_interrupted().to_string()],
        });
    }
    let mut found = Vec::new();
    let mut detections = Vec::new();
    let mut not_scanned = Vec::new();
    for ((path, verdict), (_, scope)) in results.iter().zip(&files) {
        match verdict {
            security::Verdict::Detected(rules) => {
                let names: Vec<String> = rules
                    .iter()
                    .map(|detection| match &detection.inner {
                        Some(inner) => {
                            format!("{}/{} ({inner})", detection.namespace, detection.rule)
                        }
                        None => format!("{}/{}", detection.namespace, detection.rule),
                    })
                    .collect();
                detections.push(json!({"path": path, "rules": names}));
                found.push(base::Found {
                    rule: format!(
                        "threat.{}",
                        rules.first().map_or("", |first| first.rule.as_str())
                    ),
                    path: path.clone(),
                    scope: scope.clone(),
                    disposal: base::Disposal::Quarantine,
                    grant: base::Grant::Chosen,
                    requires_closed: Vec::new(),
                    suggested: true,
                });
            }
            security::Verdict::NotScanned(reason) => {
                not_scanned.push(json!({"path": path, "reason": format!("{reason:?}")}));
            }
            security::Verdict::NoMatch => {}
        }
    }
    let mut text = vec![match lang {
        Lang::En => format!(
            "Rule pack {} ({} rules). {} files read, {} flagged, {} not scanned (never counted as clean).",
            manifest.version,
            manifest.rules.len(),
            results.len(),
            detections.len(),
            not_scanned.len()
        ),
        Lang::Fr => format!(
            "Paquet de règles {} ({} règles). {} fichiers lus, {} signalés, {} non analysés (jamais comptés comme sains).",
            manifest.version,
            manifest.rules.len(),
            results.len(),
            detections.len(),
            not_scanned.len()
        ),
    }];
    if !detections.is_empty() {
        text.push(
            match lang {
                Lang::En => "Flagged files go to the encrypted quarantine, never deleted. Pick them with --item or --all, then --apply.",
                Lang::Fr => "Les fichiers signalés vont en quarantaine chiffrée, jamais supprimés. Choisissez-les avec --item ou --all, puis --apply.",
            }
            .to_string(),
        );
    }
    let mut done = offer(
        context,
        &loaded,
        json,
        interrupt,
        Offer {
            found: &found,
            run,
            for_good: false,
        },
        |_| run.all,
    )?;
    text.extend(std::mem::take(&mut done.text));
    done.text = text;
    done.json["pack"] = json!({"version": manifest.version, "rules": manifest.rules.len()});
    done.json["filesRead"] = json!(results.len());
    done.json["detections"] = json!(detections);
    done.json["notScanned"] = json!(not_scanned);
    Ok(done)
}

fn clue_text(lang: Lang, clue: &security::Clue) -> String {
    use security::Clue;
    match (lang, clue) {
        (Lang::En, Clue::Unsigned) => "program not signed".to_string(),
        (Lang::Fr, Clue::Unsigned) => "programme non signé".to_string(),
        (Lang::En, Clue::AdHocSigned) => "signed without an identity".to_string(),
        (Lang::Fr, Clue::AdHocSigned) => "signé sans identité".to_string(),
        (Lang::En, Clue::BrokenSignature(reason)) => format!("broken signature ({reason})"),
        (Lang::Fr, Clue::BrokenSignature(reason)) => format!("signature cassée ({reason})"),
        (Lang::En, Clue::TemporaryPlace) => "runs from a temporary or download folder".to_string(),
        (Lang::Fr, Clue::TemporaryPlace) => {
            "lancé depuis un dossier temporaire ou de téléchargements".to_string()
        }
        (Lang::En, Clue::InjectsLibraries(libraries)) => {
            format!("injects libraries: {}", libraries.join(", "))
        }
        (Lang::Fr, Clue::InjectsLibraries(libraries)) => {
            format!("injecte des bibliothèques : {}", libraries.join(", "))
        }
        (Lang::En, Clue::MissingProgram) => "names a program that is not there".to_string(),
        (Lang::Fr, Clue::MissingProgram) => "désigne un programme absent".to_string(),
        (Lang::En, Clue::HiddenPath) => "hidden folder or file in its path".to_string(),
        (Lang::Fr, Clue::HiddenPath) => "dossier ou fichier caché dans son chemin".to_string(),
        (Lang::En, Clue::New) => "new since the last check".to_string(),
        (Lang::Fr, Clue::New) => "nouveau depuis la dernière vérification".to_string(),
    }
}

fn system_root(context: &Context) -> Result<PathBuf, Failure> {
    match context.os {
        base::OsKind::Windows => context
            .env
            .get("SystemDrive")
            .map(|drive| PathBuf::from(format!("{drive}\\")))
            .ok_or_else(|| Failure::Error("SystemDrive is missing".to_string())),
        base::OsKind::Macos | base::OsKind::Linux => Ok(PathBuf::from("/")),
    }
}

fn startup(context: &Context) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let home = PathBuf::from(&loaded.home);
    let root = system_root(context)?;
    let items = base::persistence_items(context.os, &root, &home);
    let seen_place = loaded.places.data_dir.join("persistence-seen.txt");
    let seen = base::load_seen(&seen_place).map_err(Failure::Error)?;
    // The first inventory has nothing to compare with: nothing is new yet.
    let first = seen.is_empty();
    let suspicions = security::assess(&items, &home, base::signing_of, |item| {
        !first && !seen.contains(&item.key())
    });
    base::save_seen(&seen_place, &items).map_err(Failure::Error)?;
    let mut text = vec![match lang {
        Lang::En => format!(
            "{} items start on their own; {} call for a closer look. Nothing was changed.",
            items.len(),
            suspicions.len()
        ),
        Lang::Fr => format!(
            "{} éléments se lancent seuls ; {} méritent un examen. Rien n'a été modifié.",
            items.len(),
            suspicions.len()
        ),
    }];
    for suspicion in &suspicions {
        let target = suspicion
            .item
            .target
            .as_ref()
            .map_or_else(String::new, |target| format!(" -> {}", target.display()));
        text.push(format!(
            "  [{}] {} {}{target}",
            suspicion.score,
            suspicion.item.kind,
            suspicion.item.path.display()
        ));
        for clue in &suspicion.clues {
            text.push(format!("      - {}", clue_text(lang, clue)));
        }
    }
    Ok(Done {
        code: OK,
        json: json!({
            "items": items.iter().map(|item| json!({
                "kind": item.kind,
                "reach": format!("{:?}", item.reach),
                "path": item.path,
                "target": item.target,
                "injected": item.injected,
            })).collect::<Vec<_>>(),
            "suspicions": suspicions.iter().map(|suspicion| json!({
                "path": suspicion.item.path,
                "score": suspicion.score,
                "clues": suspicion.clues.iter().map(|clue| clue_text(lang, clue)).collect::<Vec<_>>(),
            })).collect::<Vec<_>>(),
        }),
        text,
    })
}

fn extensions(context: &Context) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let found = base::browser_extensions(context.os, Path::new(&loaded.home));
    let wide = found
        .iter()
        .filter(|extension| !extension.far_reaching.is_empty())
        .count();
    let mut text = vec![match lang {
        Lang::En => format!(
            "{} extensions; {wide} can reach far (every site, cookies, history, other programs). Nothing was changed.",
            found.len()
        ),
        Lang::Fr => format!(
            "{} extensions ; {wide} ont une large portée (tous les sites, cookies, historique, autres programmes). Rien n'a été modifié.",
            found.len()
        ),
    }];
    for extension in &found {
        let state = match (lang, extension.enabled) {
            (_, true) => "",
            (Lang::En, false) => " (off)",
            (Lang::Fr, false) => " (désactivée)",
        };
        text.push(format!(
            "  {} [{}] {} {}{state}",
            extension.browser, extension.profile, extension.name, extension.version
        ));
        if !extension.far_reaching.is_empty() {
            text.push(format!("      ! {}", extension.far_reaching.join(", ")));
        }
    }
    Ok(Done {
        code: OK,
        json: json!({
            "extensions": found.iter().map(|extension| json!({
                "browser": extension.browser,
                "profile": extension.profile,
                "id": extension.id,
                "name": extension.name,
                "version": extension.version,
                "enabled": extension.enabled,
                "permissions": extension.permissions,
                "farReaching": extension.far_reaching,
            })).collect::<Vec<_>>(),
        }),
        text,
    })
}

fn permissions(context: &Context) -> Result<Done, Failure> {
    let lang = context.lang;
    if context.os != base::OsKind::Macos {
        return Err(Failure::Refused(match lang {
            Lang::En => "The permissions view exists on macOS only.".to_string(),
            Lang::Fr => "La vue des autorisations n'existe que sur macOS.".to_string(),
        }));
    }
    let loaded = load(context)?;
    let root = system_root(context)?;
    let (found, unreadable) = base::app_permissions(&root, Path::new(&loaded.home));
    let sensitive = found
        .iter()
        .filter(|item| item.sensitive && item.decision == base::Decision::Allowed)
        .count();
    let mut text = vec![match lang {
        Lang::En => format!(
            "{} decisions; {sensitive} apps hold a far-reaching permission (camera, microphone, full disk, screen, keyboard). Nothing was changed.",
            found.len()
        ),
        Lang::Fr => format!(
            "{} décisions ; {sensitive} autorisations à large portée accordées (caméra, micro, disque complet, écran, clavier). Rien n'a été modifié.",
            found.len()
        ),
    }];
    for item in &found {
        let decision = match (lang, &item.decision) {
            (Lang::En, base::Decision::Allowed) => "allowed",
            (Lang::En, base::Decision::Denied) => "refused",
            (Lang::En, base::Decision::Limited) => "limited",
            (Lang::En, base::Decision::Unknown) => "not decided",
            (Lang::Fr, base::Decision::Allowed) => "accordée",
            (Lang::Fr, base::Decision::Denied) => "refusée",
            (Lang::Fr, base::Decision::Limited) => "limitée",
            (Lang::Fr, base::Decision::Unknown) => "non décidée",
        };
        let mark = if item.sensitive { "!" } else { " " };
        text.push(format!(
            "  {mark} {} {}: {decision}",
            item.kind, item.client
        ));
    }
    for item in &unreadable {
        text.push(match lang {
            Lang::En => format!(
                "Could not read {} ({}). Full disk access is needed to read it.",
                item.source.display(),
                item.reason
            ),
            Lang::Fr => format!(
                "Lecture impossible de {} ({}). Il faut l'accès complet au disque pour la lire.",
                item.source.display(),
                item.reason
            ),
        });
    }
    Ok(Done {
        code: OK,
        json: json!({
            "permissions": found.iter().map(|item| json!({
                "service": item.service,
                "kind": item.kind,
                "client": item.client,
                "isPath": item.is_path,
                "decision": format!("{:?}", item.decision).to_lowercase(),
                "changed": item.changed,
                "sensitive": item.sensitive,
                "source": item.source,
            })).collect::<Vec<_>>(),
            "unreadable": unreadable.iter().map(|item| json!({
                "source": item.source,
                "reason": item.reason,
            })).collect::<Vec<_>>(),
        }),
        text,
    })
}

fn defender(context: &Context, file: &Path) -> Result<Done, Failure> {
    let lang = context.lang;
    let path = std::fs::canonicalize(file)
        .map_err(|error| Failure::Usage(format!("{}: {error}", file.display())))?;
    let (state, line, details) = match base::defender_opinion(&path) {
        base::DefenderOpinion::NoThreat => (
            "no-threat",
            match lang {
                Lang::En => "Microsoft Defender found nothing in this file.",
                Lang::Fr => "Microsoft Defender n'a rien trouvé dans ce fichier.",
            }
            .to_string(),
            None,
        ),
        base::DefenderOpinion::ThreatOrError(output) => (
            "threat-or-error",
            match lang {
                Lang::En => "Microsoft Defender reports a threat or could not scan the file. It does not say which.",
                Lang::Fr => "Microsoft Defender signale une menace ou n'a pas pu analyser le fichier, sans préciser lequel.",
            }
            .to_string(),
            Some(output),
        ),
        base::DefenderOpinion::Unavailable(reason) => (
            "unavailable",
            match lang {
                Lang::En => format!("No opinion from Microsoft Defender: {reason}. This is not a clean result."),
                Lang::Fr => format!("Pas d'avis de Microsoft Defender : {reason}. Ce n'est pas un résultat sain."),
            },
            None,
        ),
    };
    let mut text = vec![line];
    if let Some(output) = &details {
        text.extend(output.lines().map(|line| format!("  {line}")));
    }
    Ok(Done {
        code: OK,
        json: json!({"path": path, "opinion": state, "output": details}),
        text,
    })
}

fn pack(context: &Context, action: &PackAction) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let folder = &loaded.places.rule_packs;
    let key = &security::PACK_PUBLIC_KEY;
    let (manifest, verb_en, verb_fr) = match action {
        PackAction::Status => match security::load_pack(folder, key).map_err(Failure::Error)? {
            Some((manifest, _)) => (manifest, "In use", "En service"),
            None => return Err(no_pack(lang)),
        },
        PackAction::Install { file } => {
            let size = std::fs::metadata(file)
                .map_err(|error| Failure::Usage(format!("{}: {error}", file.display())))?
                .len();
            if size > PACK_LIMIT {
                return Err(Failure::Refused(format!(
                    "{}: {size} bytes",
                    file.display()
                )));
            }
            let bytes = std::fs::read(file)
                .map_err(|error| Failure::Usage(format!("{}: {error}", file.display())))?;
            let manifest = security::install_pack(folder, &bytes, key).map_err(Failure::Refused)?;
            (manifest, "Installed", "Installé")
        }
        PackAction::Rollback => {
            let manifest = security::roll_back_pack(folder, key).map_err(Failure::Refused)?;
            (manifest, "Back to", "Retour à")
        }
    };
    let line = match lang {
        Lang::En => format!(
            "{verb_en}: rule pack {} ({} rules), signature checked.",
            manifest.version,
            manifest.rules.len()
        ),
        Lang::Fr => format!(
            "{verb_fr} : paquet de règles {} ({} règles), signature vérifiée.",
            manifest.version,
            manifest.rules.len()
        ),
    };
    Ok(Done {
        code: OK,
        json: json!({
            "version": manifest.version,
            "rules": manifest.rules.len(),
            "compiled": manifest.compiled,
        }),
        text: vec![line],
    })
}

/// The quarantine key, made on first use. Only asked for when a threat is
/// really sealed.
pub(super) fn quarantine_key() -> Result<[u8; 32], Failure> {
    base::quarantine_key(&base::SystemKeychain, true)
        .map_err(|error| Failure::Error(error.to_string()))?
        .ok_or_else(|| Failure::Error("the quarantine key could not be made".to_string()))
}
