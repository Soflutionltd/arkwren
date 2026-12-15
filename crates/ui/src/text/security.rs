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
