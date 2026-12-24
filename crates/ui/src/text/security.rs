//! Security copy and explanations of the engine's results.
use super::Lang;
use security::{Clue, NotScanned, Unread, review::Error};

macro_rules! labels {
    ($($name:ident: $en:literal, $fr:literal;)*) => {
        $(pub fn $name(self) -> &'static str { self.pick($en, $fr) })*
    }
}

impl Lang {
    labels! {
    on_hold: "Paused", "En pause";
    loading_rules: "Loading rules", "Chargement des règles";
    inventory: "Counting files", "Recensement des fichiers";
    finishing: "Preparing report", "Préparation du bilan";
    continue_work: "Resume", "Reprendre";
    pause_work: "Pause", "Pause";
    throughput: "files/s", "fichiers/s";
    processed: "Items processed", "Éléments traités";
    coverage: "Scan coverage", "Couverture antivirus";
    partial_scan: "Partial scan", "Analyse partielle";
    archive_partial: "Incomplete archives", "Archives incomplètes";
    pending_cleanup: "Finish your cleanup selection before rescanning.", "Terminez votre sélection dans Nettoyage avant de relancer l’analyse.";
    quick_report: "Quick scan", "Analyse rapide";
    custom_report: "Custom scan", "Analyse ciblée";
    suspects: "Suspicious files", "Fichiers suspects";
    rule_hits: "Rule matches", "Règles déclenchées";
    recent_files: "Recently scanned", "Derniers fichiers analysés";
    no_automatic_seal: "Review flagged files before confirming quarantine.", "Vérifiez les fichiers signalés avant de confirmer leur mise en quarantaine.";
    detection_details: "Review alert", "Consulter l’alerte";
    scan_local: "LOCAL SCAN", "ANALYSE LOCALE";
    quarantine_link: "Review or restore isolated files", "Consulter ou restaurer les fichiers isolés";
    startup_link: "Review items that open at login", "Examiner les éléments lancés à la connexion";
    statistics: "Statistics", "Statistiques";
    overview: "Overview", "Vue d’ensemble";
    toolbox: "TOOLS", "OUTILS";
    live_metrics: "System activity", "Activité du système";
    memory_free: "Available memory", "Mémoire disponible";
    by_memory: "Sort by memory", "Trier par mémoire";
    by_cpu: "Sort by CPU", "Trier par processeur";
    storage_check: "Storage scan", "Analyser le stockage";
    system_report: "System check", "Bilan du système";
    check_mac: "Check my Mac", "Analyser mon Mac";
        mac_title:"Mac checkup","Bilan du Mac";
        system_label:"SYSTEM OVERVIEW", "DIAGNOSTIC GLOBAL";
        active_apps:"Most active processes","Processus les plus actifs";
        stats_link:"Open statistics", "Ouvrir les statistiques";
        used_ram:"Memory in use","Mémoire utilisée";
        live_badge:"Live","En direct";
        at_present:"Now","Maintenant";
        activity_chart:"Activity","Activité";
        process_name:"Process","Processus";
        treat:"Treat", "Soigner";
        treat_hint:"Review the files before isolating them in quarantine.", "Vérifiez les fichiers avant de les isoler en quarantaine.";
        edit_selection:"Edit selection","Modifier la sélection";
        open_group:"Browse", "Explorer";
        all_groups:"All categories", "Toutes les catégories";
    inspect_system: "Scan accessible files on the startup disk and review apps, performance and storage.", "Examinez les fichiers accessibles du Mac, les applications, les performances et le stockage.";
    disk_scan: "Startup disk scan", "Analyse du disque de démarrage";
    home_scan: "Home folder scan", "Analyse du dossier personnel";
    inspect_home: "Scan accessible files in your home folder and review apps, performance and storage.", "Examinez les fichiers accessibles du dossier personnel, les applications, les performances et le stockage.";
    unreadable_review: "Could not read the last report. Scan again.", "Impossible de lire le dernier bilan. Relancez l’analyse.";
    unknown_group: "Other items", "Autres éléments";
    saved_review: "Read only. Scan again to select files for cleanup.", "Lecture seule. Relancez l’analyse pour sélectionner les fichiers à nettoyer.";
    summary_only: "Only the total was saved. Scan again to see the file list.", "Seul le bilan a été enregistré. Relancez l’analyse pour voir les fichiers.";
    storage_failure: "Storage analysis could not finish. Check folder access and try again.", "L’analyse du stockage n’a pas abouti. Vérifiez l’accès aux dossiers et réessayez.";
    cache_intro: "Caches and temporary files", "Caches et fichiers temporaires";
    cache_details: "Review files grouped by application and size.", "Consultez les fichiers classés par application et par taille.";
    personal_files: "Personal files", "Fichiers personnels";
    installers: "Installers", "Installateurs";
    old_downloads: "Older downloads", "Anciens téléchargements";
    copy_kept: "The most recently modified copy is kept.", "La copie modifiée le plus récemment est conservée.";
    download_age: "Unchanged for at least 90 days.", "Sans modification depuis au moins 90 jours.";
    large_details: "Review files from 50 MB, duplicates from 100 KB, installers and older downloads. None are preselected.", "Examinez les fichiers dès 50 Mo, les doublons dès 100 ko, les installateurs et les anciens téléchargements. Aucun n’est présélectionné.";
    providers: "Include in this scan", "Inclure dans cette analyse";
    icloud_drive: "iCloud Drive", "iCloud Drive";
    cloud_drives: "Google Drive and other providers", "Google Drive et autres services";
    online_note: "Files up to 512 MiB may download and use disk space. This choice applies once.", "Les fichiers jusqu’à 512 Mio peuvent être téléchargés et occuper de l’espace. Ce choix vaut pour cette analyse.";
    disk_note: "Local files up to 512 MiB each. Online files are excluded unless selected above.", "Fichiers locaux jusqu’à 512 Mio chacun. Les fichiers en ligne sont exclus sauf si vous cochez leur service.";
    checking_apps: "Reviewing installed apps", "Inventaire des applications";
    checking_perf: "Checking performance", "Diagnostic des performances";
    programs_in_scope: "Executables inventoried", "Exécutables recensés";
    unavailable_tests: "Unavailable checks", "Contrôles indisponibles";
    report_details: "Details", "Détails";
    hide_report: "Hide", "Masquer";
    unconfirmed_move: "Move not confirmed. Check the original location and Trash.", "Déplacement non confirmé. Vérifiez le dossier d’origine et la corbeille.";
        not_processed:"Not processed", "Non traités";
    storage_title: "Space to review", "Espace à examiner";
    scan_report: "Scan report", "Compte rendu de l’analyse";
    file_mix: "Scanned files by extension", "Fichiers analysés par extension";
    programs: "Programs and installers", "Programmes et installateurs";
    scripts: "Scripts and shortcuts", "Scripts et raccourcis";
    office: "Documents", "Documents";
    archives: "Archives and disk images", "Archives et images disque";
    other_files: "Other files", "Autres fichiers";
    checking_space: "Checking storage", "Examen du stockage";
    trash_hint: "Review before moving to Trash. Space is reclaimed only after removal from Trash.", "Vérifiez la sélection avant la mise à la corbeille. L’espace sera récupéré une fois la corbeille vidée.";
    details_label: "Show files", "Voir les fichiers";
    collapse_files: "Hide files", "Masquer les fichiers";
    in_review: "Caches and other items", "Caches et autres éléments";


    large_count: "Large files", "Gros fichiers";
    storage_hint: "Review caches and personal files before moving anything to the Trash.", "Examinez les caches et les fichiers personnels avant tout envoi à la corbeille.";
    protection_label: "Antivirus", "Antivirus";
    close_alert: "Close", "Fermer";
    use_dark: "Use dark appearance", "Passer en mode sombre";
    use_light: "Use light appearance", "Passer en mode clair";
    alert_one: "One suspicious file found", "Un fichier suspect détecté";
    alert_many: "Suspicious files found", "Fichiers suspects détectés";
    alert_hint: "A rule matched this file. It hasn’t been moved.", "Une règle a signalé ce fichier. Il n’a pas été déplacé.";
    review_many: "Review files", "Examiner les fichiers";
    review_single: "Show preview", "Voir l’aperçu";
    see_scan: "See results", "Voir les résultats";
    finish_alert: "Done", "Terminer";
    sealed_one: "File quarantined", "Fichier mis en quarantaine";
    sealed_many: "Files quarantined", "Fichiers mis en quarantaine";
    sealed_single_hint: "You can restore this encrypted file from Quarantine.", "Vous pouvez restaurer ce fichier chiffré depuis la quarantaine.";
    seal_single_hint: "Arkwren will move this file into encrypted quarantine. You can restore it later.", "Arkwren isolera ce fichier dans un espace chiffré. Vous pourrez le restaurer depuis la quarantaine.";
    sealed_hint: "The encrypted files can be restored from Quarantine.", "Vous pouvez restaurer les fichiers chiffrés depuis la quarantaine.";
    check_outcome: "Check the results", "Vérifiez les résultats";
    partial_hint: "Check the status of each file before trying again.", "Consultez le résultat de chaque fichier avant de réessayer.";
    scan_tab: "Malware scan", "Analyse antimalware";
    held_tab: "Quarantine", "Quarantaine";
    startup_tab: "Startup", "Démarrage";
    quick: "Quick scan", "Analyse rapide";
    pick_target: "Choose a file or folder", "Choisir un fichier ou un dossier";
    scan_hint: "Scan Downloads and Desktop, or choose another location.", "Analysez les dossiers Téléchargements et Bureau ou choisissez un autre emplacement.";
    scan_privacy: "Files are checked locally. Nothing moves without your confirmation.", "Vos fichiers sont analysés sur cet appareil. Rien ne sera déplacé sans votre confirmation.";
    detection_hint: "A match is a reason to check a file. Select only the files you want to isolate.", "Une règle a signalé ces fichiers. Sélectionnez uniquement ceux que vous souhaitez isoler.";
    no_match: "No rule matched the files scanned.", "Aucune règle ne correspond aux fichiers analysés.";
    no_files: "No files were scanned.", "Aucun fichier n’a été analysé.";
    stop_scan: "Stop", "Arrêter";
    stopping: "Stopping…", "Arrêt en cours…";
    scanned: "Files scanned", "Fichiers analysés";
    flagged: "Flagged", "Signalés";
    skipped: "Not scanned", "Non analysés";
    inaccessible: "Not eligible for quarantine. The file is protected, excluded, too large or has changed.", "Quarantaine indisponible. Le fichier est protégé, exclu, trop volumineux ou a changé.";
    cancel_action: "Cancel", "Annuler";
    seal: "Move to quarantine", "Mettre en quarantaine";
    confirm_seal: "Confirm quarantine", "Confirmer la mise en quarantaine";
    seal_hint: "The originals below will move to encrypted quarantine. You can restore them with this account’s key.", "Les originaux ci-dessous seront placés en quarantaine chiffrée. Vous pourrez les restaurer avec la clé de ce compte.";
    held_empty: "No files in quarantine.", "Aucun fichier en quarantaine.";
    held_hint: "Isolated files are encrypted. Restore a file only if you trust it.", "Les fichiers isolés sont chiffrés. Ne restaurez un fichier que si vous lui faites confiance.";
    restore_file: "Restore", "Restaurer";
    confirm_restore: "Restore this file?", "Restaurer ce fichier ?";
    restore_hint: "The file will be accessible at its original location again. An existing file will never be overwritten.", "Le fichier sera de nouveau accessible à son emplacement d’origine. Aucun fichier existant ne sera écrasé.";
    restored_file: "File restored.", "Fichier restauré.";
    history_missing: "File restored, but the history could not be updated.", "Fichier restauré, mais l’historique n’a pas pu être mis à jour.";
    startup_hint: "Items that start automatically. Review the clues before drawing conclusions. Nothing is disabled here.", "Ces éléments se lancent automatiquement. Les indices sont à vérifier. Rien n’est désactivé ici.";
    startup_empty: "No startup items found in the locations that could be read.", "Aucun élément de démarrage trouvé dans les emplacements accessibles.";
    refresh_list: "Refresh", "Actualiser";
    previous_page: "Previous", "Précédent";
    next_page: "Next", "Suivant";
    not_moved: "Not moved", "Non déplacé";
    moved_to_vault: "Quarantined", "Mis en quarantaine";
    check_move: "Move could not be verified. Check quarantine before retrying.", "Déplacement non vérifié. Consultez la quarantaine avant de réessayer.";
        rules_unverified:"Detection rules have not been checked yet.","Les règles de détection restent à vérifier.";
    retry_rules: "Check again", "Vérifier à nouveau";
    scan_unavailable: "Antivirus scan unavailable. Install a complete version of Arkwren, then check again.", "Analyse antivirus indisponible. Installez une version complète d’Arkwren, puis relancez la vérification.";
    settings_error: "Cannot open security settings. Check the configuration file and its permissions.", "Impossible de lire les réglages de sécurité. Vérifiez le fichier de configuration et ses droits.";
    invalid_picker: "The file picker could not open.", "Impossible d’ouvrir le sélecteur de fichiers.";
    }

    pub fn scan_ready(self, count: usize) -> String {
        match self {
            Self::En if count == 1 => "Ready to scan · 1 detection rule".into(),
            Self::Fr if count == 1 => "Analyse disponible · 1 règle de détection".into(),
            Self::En => format!("Ready to scan · {count} detection rules"),
            Self::Fr => format!("Analyse disponible · {count} règles de détection"),
        }
    }
    pub fn pack_info(self, version: u64, count: usize) -> String {
        match self {
            Self::En if count == 1 => format!("Rule pack {version} · 1 rule"),
            Self::Fr if count == 1 => format!("Paquet {version} · 1 règle"),
            Self::En => format!("Rule pack {version} · {count} rules"),
            Self::Fr => format!("Paquet {version} · {count} règles"),
        }
    }

    pub fn security_error(self, error: &Error) -> String {
        match error {
            Error::NoPack => self.pick(
                "Detection rules are missing. No files have been scanned.",
                "Les règles de détection sont absentes. Aucun fichier n’a été analysé.",
            ),
            Error::BadPack(_) => self.pick(
                "Cannot read or verify the rule pack. The scan did not start.",
                "Impossible de lire ou de vérifier le paquet de règles. L’analyse n’a pas démarré.",
            ),
            Error::Cancelled => self.pick("Scan stopped. No files moved.", "Analyse arrêtée. Aucun fichier déplacé."),
            Error::Changed => self.pick(
                "The selection is no longer valid. Scan again before moving files.",
                "La sélection n’est plus valide. Relancez l’analyse avant tout déplacement.",
            ),
            Error::Key | Error::Restore(base::RestoreError::NeedsKey) => self.pick(
                "Cannot access the quarantine key. Check your system keychain.",
                "Clé de quarantaine inaccessible. Vérifiez le trousseau du système.",
            ),
            Error::Restore(base::RestoreError::WouldOverwrite) => self.pick(
                "A file already exists at the original location. Nothing was overwritten.",
                "Un fichier existe déjà à cet emplacement. Rien n’a été écrasé.",
            ),
            Error::Restore(base::RestoreError::Missing) => self.pick(
                "This item is no longer available. Refresh quarantine.",
                "Cet élément n’est plus disponible. Actualisez la quarantaine.",
            ),
            Error::Restore(_) => self.pick(
                "Could not safely restore this file. Check its location, permissions and receipt.",
                "Restauration impossible en toute sécurité. Vérifiez l’emplacement, les droits et le reçu.",
            ),
            Error::Failed(_) => self.pick(
                "Operation interrupted. Check access to the settings and history, then refresh quarantine before trying again.",
                "Opération interrompue. Vérifiez l’accès aux réglages et à l’historique, puis actualisez la quarantaine avant de réessayer.",
            ),
        }.to_string()
    }

    pub fn skipped_reason(self, reason: &NotScanned) -> String {
        match reason {
            NotScanned::TooLarge => self.pick("File too large", "Fichier trop volumineux"),
            NotScanned::Timeout => self.pick("Time limit reached", "Délai dépassé"),
            NotScanned::Cancelled => self.pick("Stopped", "Arrêté"),
            NotScanned::Unreadable(detail) if detail == "cloud-disabled" => self.pick(
                "Cloud provider not selected",
                "Espace cloud non sélectionné",
            ),
            NotScanned::Unreadable(detail) if detail == "reserved" => self.pick(
                "Reserved location or mount point",
                "Zone réservée ou point de montage",
            ),
            NotScanned::Unreadable(detail) if detail == "cloud-only" => self.pick(
                "Cloud only, download locally to scan",
                "En ligne uniquement, à télécharger pour analyser",
            ),
            NotScanned::Unreadable(detail) if detail == "symbolic-link" => {
                self.pick("Symbolic link not followed", "Lien symbolique non suivi")
            }
            NotScanned::Unreadable(detail) if detail == "other-volume" => {
                self.pick("Different volume", "Autre volume")
            }
            NotScanned::Unreadable(detail) if detail == "app-data" => {
                self.pick("Arkwren data", "Données internes d’Arkwren")
            }
            NotScanned::Unreadable(detail) if detail == "out-of-scope" => self.pick(
                "Link, cloud placeholder or excluded location",
                "Lien, fichier distant ou emplacement exclu",
            ),
            NotScanned::Unreadable(detail) if detail == "permission-denied" => {
                self.pick("Access denied", "Droits de lecture insuffisants")
            }
            NotScanned::Unreadable(detail) if detail == "missing" => {
                self.pick("Location not found", "Emplacement introuvable")
            }
            NotScanned::Unreadable(_) => self.pick("Cannot read", "Lecture impossible"),
            NotScanned::Archive(name, reason) => {
                let why = match reason {
                    Unread::Encrypted => self.pick("Encrypted archive", "Archive chiffrée"),
                    Unread::EngineTimeout | Unread::Timeout => {
                        self.pick("Archive timed out", "Délai dépassé dans l’archive")
                    }
                    Unread::TooDeep | Unread::TooManyEntries | Unread::TooLarge | Unread::Ratio => {
                        self.pick(
                            "Archive safety limit reached",
                            "Limite de sécurité de l’archive atteinte",
                        )
                    }
                    Unread::Unreadable(_) | Unread::EngineError(_) => {
                        self.pick("Unreadable archive entry", "Contenu d’archive illisible")
                    }
                };
                return format!("{why} {name}").trim_end().to_owned();
            }
        }
        .to_owned()
    }

    pub fn quarantine_reason(self, reason: &str) -> &'static str {
        match reason.split(':').next() {
            Some("changed") => self.pick(
                "File changed, left in place",
                "Fichier modifié, conservé sur place",
            ),
            Some("symlink" | "excluded" | "sensitive" | "denied") => self.pick(
                "Protected path, left in place",
                "Chemin protégé, fichier conservé sur place",
            ),
            Some("seal-failed" | "no-quarantine-key") => self.pick(
                "Cannot encrypt, left in place",
                "Chiffrement impossible, fichier conservé sur place",
            ),
            Some("destination-exists") => self.pick(
                "Quarantine destination occupied",
                "Emplacement déjà occupé en quarantaine",
            ),
            Some("unreadable") => self.pick(
                "Cannot read, left in place",
                "Lecture impossible, fichier conservé sur place",
            ),
            _ => self.not_moved(),
        }
    }

    pub fn startup_clue(self, clue: &Clue) -> &'static str {
        match clue {
            Clue::Unsigned => self.pick("Unsigned", "Non signé"),
            Clue::AdHocSigned => self.pick("No signer identity", "Signataire non identifié"),
            Clue::BrokenSignature(_) => self.pick("Invalid signature", "Signature invalide"),
            Clue::TemporaryPlace => self.pick(
                "Temporary or download folder",
                "Dossier temporaire ou de téléchargements",
            ),
            Clue::InjectsLibraries(_) => self.pick(
                "Loads extra libraries",
                "Charge des bibliothèques supplémentaires",
            ),
            Clue::MissingProgram => self.pick("Missing program", "Programme introuvable"),
            Clue::HiddenPath => self.pick("Hidden path", "Chemin masqué"),
            Clue::New => self.pick(
                "New since last check",
                "Nouveau depuis la dernière vérification",
            ),
        }
    }

    pub fn startup_reach(self, reach: base::Reach) -> &'static str {
        match reach {
            base::Reach::System => self.pick("System", "Système"),
            base::Reach::AllUsers => self.pick("All users", "Tous les utilisateurs"),
            base::Reach::User => self.pick("Your account", "Votre compte"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn security_messages_in_both_languages() {
        for (lang, unit, file, refresh) in [
            (Lang::En, "1 rule", "<file>", "Refresh"),
            (Lang::Fr, "1 règle", "<fichier>", "Actualisez"),
        ] {
            assert!(lang.pack_info(2, 1).ends_with(unit));
            let unavailable = lang.security_error(&Error::NoPack);
            assert!(!unavailable.contains(file) && !unavailable.contains("arkwren security"));
            assert!(lang.scan_ready(623).contains("623"));
            assert!(!lang.retry_rules().is_empty());
            assert!(
                lang.security_error(&Error::Restore(base::RestoreError::Missing))
                    .contains(refresh)
            );
            assert!(
                !lang
                    .quarantine_reason("seal-failed")
                    .contains("seal-failed")
            );
            assert_ne!(
                lang.quarantine_reason("changed"),
                lang.quarantine_reason("destination-exists")
            );
        }
    }
}
