//! Files, maintenance and receipt history.
use super::Lang;
use service::upkeep::{Error, Report};
macro_rules! copy {
    ($($name:ident: $en:literal, $fr:literal;)*) => {
        $(pub fn $name(self) -> &'static str { self.pick($en, $fr) })*
    }
}
impl Lang {
    copy! {
        filter_big:"≥ 1 GB","≥ 1 Go";
        filter_age:"Over 180 days","Plus de 180 jours";
        search_busy:"Finish the current selection before searching again.","Terminez la sélection avant une nouvelle recherche.";
        map_empty:"This folder is empty.","Ce dossier est vide.";
        no_search_match:"No results for this search.","Aucun résultat pour cette recherche.";
    }
    #[cfg(target_os = "macos")]
    copy! {
        status_on:"Enabled","Activé";
        status_off:"Disabled","Désactivé";
        firewall_name:"Firewall","Pare-feu";
        protection_note:"XProtect shows the installed version only.","Seule la version installée de XProtect est indiquée.";
        refresh_checks:"Check again","Vérifier à nouveau";
    }
    copy! {
        scan_now:"Scan storage","Analyser le stockage";
        active_cpu:"Processor usage","Utilisation du processeur";
        open_folder_map:"Explore","Explorer";
        disk_overview:"Disk usage","Espace disque";
        map_cancel:"Cancel","Annuler";
        space_map:"Space map","Carte du disque";
        used_space:"Used","Utilisé";
        free_space:"Free","Libre";
        map_hint:"Choose a folder to explore its contents.","Choisissez un dossier à explorer.";
        loose_space:"Files here","Fichiers ici";
        storage_review:"Ready to review","À examiner";
        scan_label:"LAST STORAGE SCAN","DERNIÈRE ANALYSE";
        scan_safe:"Review the files before moving anything to the Trash.","Vérifiez les fichiers avant tout envoi à la corbeille.";
        scan_idle:"Find caches, logs and other items you can review.","Repérez les caches, journaux et autres éléments à vérifier.";
        tile_storage_hint:"Caches and temporary files","Caches et fichiers temporaires";
        apps_hint:"Installed applications","Applications installées";
        check_hint:"System protection status","État des protections système";
        view_check:"View checks","Voir les contrôles";
        search_all:"Search Arkwren","Rechercher dans Arkwren";
        find_apps:"Find applications","Chercher des applications";
        find_signed:"Find by signing identity","Chercher par signataire";
        find_large:"Search in a folder","Chercher dans un dossier";
        find_dups:"Find duplicate groups","Chercher des groupes de doublons";
        search_tip:"Name or filters · ext:mov  folder:work  min:1gb  older:30d","Nom ou filtres · ext:mov  folder:travail  min:1gb  older:30d";
        filter_error:"Check the filter names, sizes and dates.","Vérifiez les filtres, les tailles et les dates.";
        filter_images:"Images","Images";
        filter_video:"Videos","Vidéos";
        filter_archives:"Archives","Archives";
        clear_filter:"Clear filters","Effacer les filtres";
        keep_one:"Keep this copy","Garder cette copie";
        group_note:"Matching groups include every copy available for review.","Chaque groupe trouvé affiche toutes les copies à examiner.";
        map_partial:"Some items could not be measured.","Certains éléments n’ont pas pu être mesurés.";
        folder:"Choose folder","Choisir un dossier";
        largest:"Largest files","Gros fichiers";
        copies:"Duplicates","Doublons";
        largest_hint:"Review up to 100 of the largest files in a folder. You choose which ones to move.","Examinez jusqu’à 100 des plus gros fichiers d’un dossier. Vous choisissez ceux à déplacer.";
        copies_hint:"Compare file contents in a folder. Keep at least one copy of each file.","Comparez le contenu des fichiers d’un dossier. Gardez au moins une copie de chaque fichier.";
        restore_item:"Restore this item?","Restaurer cet élément ?";
        item_hint:"The item will return to its original location. Nothing will be overwritten.","L’élément retrouvera son emplacement d’origine. Aucun élément ne sera écrasé.";
        item_back:"Item restored.","Élément restauré.";
        item_log_failed:"Item restored, but the history could not be updated.","Élément restauré, mais l’historique n’a pas pu être actualisé.";
        ignored_files:"Skipped","Écartés";
        same_group:"Identical copies","Copies identiques";
        last_copy:"Keep at least one copy in each group.","Gardez au moins une copie dans chaque groupe.";
        search_failed:"Cannot read this folder or its exclusions. Check access and try again.","Lecture du dossier ou des exclusions impossible. Vérifiez les autorisations et réessayez.";
        stopped_files:"Search stopped. Nothing was moved.","Recherche arrêtée. Aucun déplacement.";
        retry_preview:"This selection is no longer valid. Scan the folder again.","La sélection n’est plus valide. Relancez l’analyse du dossier.";
        journal_failed:"Check the trash and history before trying again.","Vérifiez la corbeille et l’historique avant de réessayer.";
        perf_intro:"Run the routine checks together. Nothing on your computer will change.","Lancez tous les contrôles courants en une fois. Rien ne sera modifié sur votre ordinateur.";
        perf_start:"Run diagnostics","Lancer le diagnostic";
        perf_repeat:"Run again","Relancer le diagnostic";
        perf_more:"Advanced tools","Outils avancés";
        perf_hide:"Hide advanced tools","Masquer les outils avancés";
        perf_deep:"Read-only. May take up to 30 minutes.","Lecture seule. Peut prendre jusqu’à 30 minutes.";
        perf_summary:"Diagnostic results","Bilan du diagnostic";
        perf_pending:"Checking your system…","Vérification du système en cours…";
        perf_optional:"Select a task to review it before making any changes.","Choisissez une tâche pour en voir le détail avant toute modification.";
        diagnostics:"Diagnostics","Diagnostics";
        maintenance:"Maintenance","Entretien";

        apply_task:"Run task","Exécuter";
        back_tasks:"Back to tasks","Retour aux tâches";
        review_task:"Review this task","Vérifier cette opération";
        no_findings:"No issues found in the items checked.","Aucun problème détecté parmi les éléments examinés.";
        no_inventory:"Nothing to report.","Aucun élément à signaler.";
        inventory_hint:"Inventory only. The external tool may change its selection when it runs.","Inventaire uniquement. L’outil externe peut modifier sa sélection au moment de l’exécution.";
        service_off:"The administrator service did not confirm the operation.","Le service administrateur n’a pas confirmé l’opération.";
        not_available:"This item is missing or inaccessible on this computer.","Cet élément est absent ou inaccessible sur cet ordinateur.";
        task_changed:"The target has changed. Request another preview.","La cible a changé. Demandez un nouvel aperçu.";
        task_failed:"The task could not finish. Check permissions and the tool’s availability.","L’opération a échoué. Vérifiez les autorisations et la disponibilité de l’outil.";
        applied:"Task completed","Opération terminée";
        backup_path:"Backup folder","Dossier de sauvegarde";
        active_backup:"Backup in progress","Sauvegarde en cours";
        idle_backup:"No backup running","Aucune sauvegarde en cours";
        snapshots:"Local snapshots","Instantanés locaux";
        disk_ok:"Disk check passed","Vérification du disque réussie";
        disk_error:"Check incomplete or disk issue detected","Vérification incomplète ou problème détecté sur le disque";
        past_intro:"Review recent file operations and restore items that still have a valid receipt.","Consultez les opérations sur les fichiers et restaurez les éléments dont le reçu est encore valide.";
        no_history:"No recorded file operations yet.","Aucune opération sur les fichiers enregistrée pour le moment.";
        no_receipts:"Could not read the history. Check access to the journal.","Lecture de l’historique impossible. Vérifiez l’accès au journal.";
        restored_label:"Restored","Restauré";
        stored_label:"In vault","Dans le coffre";
        history_quarantine:"Quarantined · Manage in Security","En quarantaine · Gérer dans Sécurité";
        interrupted_label:"Interrupted","Interrompu";
        other_action:"File operation","Opération sur un fichier";
        stored_at:"Current location","Emplacement actuel";
        origin_path:"Original location","Emplacement d’origine";
        no_overwrite:"The original path is occupied. No replacement was made.","L’emplacement d’origine est occupé. Aucun fichier remplacé.";
        restore_failed:"Could not verify the item or receipt. Check the original location and the trash.","Vérification de l’élément ou du reçu impossible. Consultez l’emplacement d’origine et la corbeille.";
        go_back:"Back","Retour";
    }
    pub fn file_error(self, e: base::files::Error) -> &'static str {
        use base::files::Error::*;
        match e {
            Unreadable => self.search_failed(),
            Cancelled => self.stopped_files(),
            LastCopy => self.last_copy(),
            Changed => self.retry_preview(),
            Journal => self.journal_failed(),
        }
    }
    pub fn task_error(self, e: Error) -> String {
        match e {
            Error::Unavailable => self.not_available(),
            Error::Service => self.service_off(),
            Error::Changed => self.task_changed(),
            Error::Failed => self.task_failed(),
            Error::Close(app) => return self.close_first(&app),
        }
        .into()
    }
    pub fn task_name(self, id: &str) -> &'static str {
        match id {
            "quicklook-cache" => self.pick(
                "Reset Quick Look thumbnails",
                "Réinitialiser les vignettes Coup d’œil",
            ),
            "dns-flush" => self.pick("Clear DNS cache", "Vider le cache DNS"),
            "compact-mail" => self.pick("Compact Mail index", "Compacter l’index de Mail"),
            "compact-safari" => {
                self.pick("Compact Safari history", "Compacter l’historique de Safari")
            }
            "compact-messages" => {
                self.pick("Compact Messages database", "Compacter la base de Messages")
            }
            "preferences-check" => self.pick("Unreadable preferences", "Préférences illisibles"),
            "login-items-check" => self.pick(
                "Missing login programs",
                "Programmes de démarrage introuvables",
            ),
            "spotlight-status" => self.pick("Spotlight indexing", "Indexation Spotlight"),
            "verify-disk" => {
                self.pick("Startup disk integrity", "Intégrité du disque de démarrage")
            }
            "time-machine-status" => self.pick("Time Machine backups", "Sauvegardes Time Machine"),
            "homebrew-cleanup" => self.pick(
                "Homebrew cleanup candidates",
                "Éléments nettoyables de Homebrew",
            ),
            "simulators-unavailable" => {
                self.pick("Unavailable simulators", "Simulateurs indisponibles")
            }
            _ => self.maintenance(),
        }
    }
    pub fn task_note(self, id: &str) -> &'static str {
        match id {
        "verify-disk"=>self.perf_deep(),
        "quicklook-cache"=>self.pick("The system will recreate thumbnails as needed.","Le système recréera les vignettes au besoin."),
        "dns-flush"=>self.pick("Refresh saved domain lookups. Administrator service required on Mac.","Renouvelle les adresses de domaines en cache. Service administrateur requis sur Mac."),
        "homebrew-cleanup"|"simulators-unavailable"=>self.pick("Read-only inventory","Inventaire en lecture seule"),
        _=>self.pick("Quit the app first. A backup will be made before compaction.","Quittez l’app au préalable. Une sauvegarde précédera le compactage.")
    }
    }
    pub fn report_lines(self, r: &Report) -> Vec<String> {
        match r {
            Report::Spotlight(state, raw) => vec![
                match state {
                    Some(true) => self.pick(
                        "Spotlight indexing is enabled.",
                        "L’indexation Spotlight est activée.",
                    ),
                    Some(false) => self.pick(
                        "Spotlight indexing is disabled.",
                        "L’indexation Spotlight est désactivée.",
                    ),
                    None => self.pick(
                        "Spotlight status reported by macOS",
                        "État de Spotlight signalé par macOS",
                    ),
                }
                .into(),
                raw.clone(),
            ],
            Report::Lines(v) if v.is_empty() => vec![self.no_findings().into()],
            Report::Lines(v) => v.clone(),
            Report::Inventory(v) => std::iter::once(self.inventory_hint().to_owned())
                .chain(if v.is_empty() {
                    vec![self.no_inventory().to_owned()]
                } else {
                    v.clone()
                })
                .collect(),
            Report::Backup(s) => vec![
                if s.running {
                    self.active_backup()
                } else {
                    self.idle_backup()
                }
                .to_owned(),
                format!("{} · {}", self.snapshots(), s.snapshots.len()),
            ]
            .into_iter()
            .chain(s.snapshots.clone())
            .collect(),
            Report::Volume(ok, log) => vec![
                if *ok {
                    self.disk_ok()
                } else {
                    self.disk_error()
                }
                .to_owned(),
                log.clone(),
            ],
            Report::Compacted(r) => {
                let mut lines = vec![
                    self.applied().into(),
                    format!("{} → {}", self.size(r.before), self.size(r.after)),
                ];
                if let Some(path) = &r.backup {
                    lines.push(format!("{} · {}", self.backup_path(), path.display()));
                }
                lines
            }
            Report::Completed(s) => vec![self.applied().into(), s.clone()],
        }
    }
    pub fn receipt_reason(self, reason: &str) -> &'static str {
        match reason.split(':').next() {
            Some("no-copy-left") => self.last_copy(),
            Some("arrival-mismatch" | "trash-unconfirmed") => self.app_unconfirmed(),
            Some("app-open" | "app-unknown" | "source-busy") => self.pick(
                "This item may be in use.",
                "Cet élément est peut-être utilisé.",
            ),
            Some("changed") => self.pick(
                "The item has changed since the preview.",
                "L’élément a changé depuis l’aperçu.",
            ),
            Some("unreadable") => self.not_available(),
            Some("backup-failed") => self.pick("Backup failed.", "Échec de la sauvegarde."),
            Some("destination-exists") => self.no_overwrite(),
            _ => self.pick(
                "The operation could not be verified.",
                "L’opération n’a pas pu être vérifiée.",
            ),
        }
    }
    pub fn event_label(self, e: &base::ReceiptEntry) -> &'static str {
        match (e.result.as_str(), e.disposal.as_str()) {
            ("moved", "trash") => self.app_moved(),
            ("moved", "vault") => self.stored_label(),
            ("moved", "quarantine") => self.history_quarantine(),
            ("kept", _) => self.app_kept(),
            ("aborted", _) => self.interrupted_label(),
            ("restored", _) => self.restored_label(),
            _ => self.other_action(),
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn all_system_tasks_have_bilingual_titles() {
        use super::Lang::*;
        use base::OsKind::*;
        for system in [Macos, Linux, Windows] {
            for task in base::maintenance_tasks(system) {
                assert_ne!(En.task_name(task.id), Fr.task_name(task.id));
                assert_ne!(En.task_name(task.id), En.maintenance());
            }
        }
    }
}
