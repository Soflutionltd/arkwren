//! `arkwren security`: threats in files, what starts on its own, browser
//! extensions, Microsoft Defender's opinion and the rule pack. Only the
//! scan acts, and only through the same preview, confirmation and receipt
//! as cleaning: a threat is sealed into the quarantine, never deleted.

use std::hash::{Hash, Hasher};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use serde_json::json;

use super::{Context, Done, Failure, INTERRUPTED, Loaded, OK, Offer, interrupt_flag, load, offer};
use crate::args::{PackAction, PrivacyAction, SecurityAction, Selection};
use crate::text::Lang;

const PACK_LIMIT: u64 = 256 * 1024 * 1024;

pub(super) fn security(
    context: &Context,
    action: &SecurityAction,
    json: bool,
) -> Result<Done, Failure> {
    match action {
        SecurityAction::Scan { paths, run } => scan(context, paths, run, json),
        #[cfg(target_os = "macos")]
        SecurityAction::System => {
            use base::protection::State;
            let info = base::protection::inspect();
            let state = |value| match (context.lang, value) {
                (Lang::En, State::Enabled) => "Enabled",
                (Lang::Fr, State::Enabled) => "Activé",
                (Lang::En, State::Disabled) => "Disabled",
                (Lang::Fr, State::Disabled) => "Désactivé",
                (Lang::En, State::Unknown) => "Unknown",
                (Lang::Fr, State::Unknown) => "Inconnu",
            };
            let firewall = match context.lang {
                Lang::En => "Firewall",
                Lang::Fr => "Pare-feu",
            };
            Ok(Done {
                code: OK,
                json: json!(&info),
                text: vec![
                    format!("Gatekeeper · {}", state(info.gatekeeper)),
                    format!("{firewall} · {}", state(info.firewall)),
                    format!("SIP · {}", state(info.sip)),
                    format!(
                        "XProtect · {}",
                        info.xprotect_version
                            .as_deref()
                            .unwrap_or(state(State::Unknown))
                    ),
                ],
            })
        }
        SecurityAction::Startup => startup(context),
        SecurityAction::Extensions => extensions(context),
        SecurityAction::Permissions => permissions(context),
        SecurityAction::Privacy { action } => privacy(context, action, json),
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

/// The path with links resolved. On Windows the `\\?\` prefix that
/// resolving adds to a drive path is taken off again, so the path compares
/// with the home folder and the rest of the safety rules.
fn real_path(given: &Path) -> Result<PathBuf, Failure> {
    let path = std::fs::canonicalize(given)
        .map_err(|error| Failure::Usage(format!("{}: {error}", given.display())))?;
    if cfg!(windows)
        && let Some(rest) = path.to_str().and_then(|text| text.strip_prefix(r"\\?\"))
        && rest.as_bytes().get(1) == Some(&b':')
    {
        return Ok(PathBuf::from(rest));
    }
    Ok(path)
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
        let path = real_path(given)?;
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

pub(super) fn system_root(context: &Context) -> Result<PathBuf, Failure> {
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

fn privacy_log(loaded: &Loaded) -> PathBuf {
    loaded.places.data_dir.join("privacy-changes.jsonl")
}

fn setting_error(lang: Lang, error: base::SettingError) -> Failure {
    match error {
        base::SettingError::NotOffered => Failure::Refused(match lang {
            Lang::En => "This setting is not one this tool changes.".to_string(),
            Lang::Fr => "Ce réglage ne fait pas partie de ceux que l'outil modifie.".to_string(),
        }),
        base::SettingError::Changed { now } => Failure::Refused(match lang {
            Lang::En => {
                format!("The setting changed since (it is now {now}). Nothing was changed.")
            }
            Lang::Fr => format!(
                "Le réglage a changé entre-temps (il vaut maintenant {now}). Rien n'a été modifié."
            ),
        }),
        base::SettingError::UnknownChange => Failure::Usage(match lang {
            Lang::En => "No change has this id.".to_string(),
            Lang::Fr => "Aucun changement ne porte cet identifiant.".to_string(),
        }),
        base::SettingError::AlreadyUndone => Failure::Refused(match lang {
            Lang::En => "This change was already set back.".to_string(),
            Lang::Fr => "Ce changement a déjà été annulé.".to_string(),
        }),
        base::SettingError::Failed(reason) => Failure::Error(reason),
    }
}

fn privacy(context: &Context, action: &PrivacyAction, json: bool) -> Result<Done, Failure> {
    let lang = context.lang;
    let loaded = load(context)?;
    let log = privacy_log(&loaded);
    let store = base::GSettings::session();
    match action {
        PrivacyAction::History => {
            let records = base::setting_changes(&log).map_err(Failure::Error)?;
            let mut text = vec![match lang {
                Lang::En => format!("{} changes.", records.len()),
                Lang::Fr => format!("{} changements.", records.len()),
            }];
            for record in &records {
                let state = match (lang, record.undone) {
                    (Lang::En, true) => " (set back)",
                    (Lang::Fr, true) => " (annulé)",
                    (_, false) => "",
                };
                text.push(format!(
                    "  {} {} {}: {} -> {}{state}",
                    record.id, record.schema, record.key, record.before, record.after
                ));
            }
            return Ok(Done {
                code: OK,
                json: json!({ "changes": records.iter().map(record_json).collect::<Vec<_>>() }),
                text,
            });
        }
        PrivacyAction::Undo { id } => {
            let record =
                base::undo_setting(&log, &store, id).map_err(|error| setting_error(lang, error))?;
            return Ok(Done {
                code: OK,
                json: record_json(&record),
                text: vec![match lang {
                    Lang::En => format!(
                        "{} {} is back to {}.",
                        record.schema, record.key, record.before
                    ),
                    Lang::Fr => format!(
                        "{} {} est revenu à {}.",
                        record.schema, record.key, record.before
                    ),
                }],
            });
        }
        PrivacyAction::List | PrivacyAction::Change { .. } => {}
    }
    let Some(settings) = base::privacy_settings(context.os, &store) else {
        return Err(Failure::Refused(match lang {
            Lang::En => "No privacy setting is offered on this system: Apple and Microsoft document them for administrators only.".to_string(),
            Lang::Fr => "Aucun réglage de confidentialité n'est proposé sur ce système : Apple et Microsoft ne les documentent que pour les administrateurs.".to_string(),
        }));
    };
    let describe = |setting: &base::PrivacySetting| -> String {
        let now = match &setting.current {
            Ok(value) => value.clone(),
            Err(reason) => match lang {
                Lang::En => format!("unreadable ({reason})"),
                Lang::Fr => format!("illisible ({reason})"),
            },
        };
        format!(
            "  {} ({} {}): {now} -> {}",
            setting.choice.id, setting.choice.schema, setting.choice.key, setting.choice.suggested
        )
    };
    let setting_json = |setting: &base::PrivacySetting| {
        json!({
            "id": setting.choice.id,
            "schema": setting.choice.schema,
            "key": setting.choice.key,
            "current": setting.current.as_ref().ok(),
            "unreadable": setting.current.as_ref().err(),
            "suggested": setting.choice.suggested,
            "worthChanging": setting.worth_changing(),
        })
    };
    let PrivacyAction::Change { items, apply, yes } = action else {
        let mut text = vec![match lang {
            Lang::En => "Privacy settings this tool can change and set back. Nothing was changed.".to_string(),
            Lang::Fr => "Réglages de confidentialité que l'outil peut changer puis annuler. Rien n'a été modifié.".to_string(),
        }];
        text.extend(settings.iter().map(describe));
        return Ok(Done {
            code: OK,
            json: json!({ "settings": settings.iter().map(setting_json).collect::<Vec<_>>() }),
            text,
        });
    };
    if let Some(unknown) = items.iter().find(|item| {
        !settings
            .iter()
            .any(|setting| setting.choice.id == item.as_str())
    }) {
        return Err(Failure::Usage(format!("{unknown}: unknown setting")));
    }
    let chosen: Vec<&base::PrivacySetting> = settings
        .iter()
        .filter(|setting| setting.worth_changing())
        .filter(|setting| items.is_empty() || items.iter().any(|item| item == setting.choice.id))
        .collect();
    let preview: Vec<String> = chosen.iter().map(|setting| describe(setting)).collect();
    if chosen.is_empty() {
        return Ok(Done {
            code: OK,
            json: json!({ "simulated": !*apply, "settings": [] }),
            text: vec![match lang {
                Lang::En => "Every setting already has the suggested value, or could not be read. Nothing was changed.".to_string(),
                Lang::Fr => "Chaque réglage a déjà la valeur proposée, ou n'a pas pu être lu. Rien n'a été modifié.".to_string(),
            }],
        });
    }
    if !*apply {
        let mut text = vec![match lang {
            Lang::En => format!(
                "{} settings would change. Simulation: nothing was changed. Add --apply to change them.",
                chosen.len()
            ),
            Lang::Fr => format!(
                "{} réglages changeraient. Simulation : rien n'a été modifié. Ajoutez --apply pour les changer.",
                chosen.len()
            ),
        }];
        text.extend(preview);
        return Ok(Done {
            code: OK,
            json: json!({ "simulated": true, "settings": chosen.iter().map(|setting| setting_json(setting)).collect::<Vec<_>>() }),
            text,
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
        if !super::confirmed(lang, &preview, &code[..super::CONFIRM_CODE], json) {
            return Err(Failure::Refused(lang.cancelled().to_string()));
        }
    }
    let mut changed = Vec::new();
    for setting in chosen {
        let Ok(from) = &setting.current else { continue };
        let record = base::change_setting(
            &log,
            &store,
            setting.choice.schema,
            setting.choice.key,
            from,
        )
        .map_err(|error| setting_error(lang, error))?;
        changed.push(record);
    }
    let mut text = vec![match lang {
        Lang::En => format!(
            "{} settings changed. Each can be set back with: security privacy undo ID",
            changed.len()
        ),
        Lang::Fr => format!(
            "{} réglages changés. Chacun s'annule avec : security privacy undo ID",
            changed.len()
        ),
    }];
    text.extend(changed.iter().map(|record| {
        format!(
            "  {} {} {}: {} -> {}",
            record.id, record.schema, record.key, record.before, record.after
        )
    }));
    Ok(Done {
        code: OK,
        json: json!({ "simulated": false, "changes": changed.iter().map(record_json).collect::<Vec<_>>() }),
        text,
    })
}

fn record_json(record: &base::SettingRecord) -> serde_json::Value {
    json!({
        "id": record.id,
        "schema": record.schema,
        "key": record.key,
        "before": record.before,
        "after": record.after,
        "at": record.at,
        "undone": record.undone,
    })
}

fn defender(context: &Context, file: &Path) -> Result<Done, Failure> {
    let lang = context.lang;
    let path = real_path(file)?;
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
