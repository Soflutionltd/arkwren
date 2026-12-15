//! Application inventory, trash previews and the separate leftovers review.
use super::Lang;
use base::applications::Error;

macro_rules! copy {
    ($($name:ident: $en:literal, $fr:literal;)*) => {
        $(pub fn $name(self) -> &'static str { self.pick($en, $fr) })*
    }
}

impl Lang {
    copy! {
        app_intro: "Sizes show disk space used. You can review related files after removing an app.", "Les tailles indiquent l’espace occupé sur le disque. Vous pourrez examiner les fichiers associés après la désinstallation.";
        app_empty: "No applications found in the folders checked.", "Aucune application trouvée dans les dossiers examinés.";
        app_partial: "Some entries could not be verified. The list may be incomplete.", "Certaines entrées n’ont pas pu être vérifiées. La liste peut être incomplète.";
        app_all: "All", "Toutes";
        app_available: "Removable", "Désinstallables";
        app_none: "No apps are currently eligible for removal.", "Aucune app ne peut être désinstallée pour le moment.";
        app_unavailable: "Size unavailable", "Taille indisponible";
        app_review: "Preview removal", "Aperçu du retrait";
        app_back: "Back to apps", "Retour aux applications";
        app_confirm: "Remove this application?", "Désinstaller cette application ?";
        files_confirm: "Move the selection to the trash?", "Mettre la sélection à la corbeille ?";
        app_only: "Only this app will move. Its data and settings will stay in place.", "Seule cette app sera déplacée. Ses données et ses réglages resteront en place.";
        files_only: "Check each path. Preferences and saved data may be included.", "Vérifiez chaque chemin. La sélection peut inclure des préférences et des données enregistrées.";
        system_bin: "macOS Trash · Recoverable until emptied", "Corbeille de macOS · Restauration possible avant de la vider";
        local_bin: "Local trash · Recoverable with the command line", "Corbeille locale · Restauration possible en ligne de commande";
        app_removed: "Application moved to the trash", "Application placée dans la corbeille";
        app_removed_hint: "Its files are still in place. Check for leftovers or keep them for later.", "Ses fichiers sont restés en place. Vous pouvez les conserver ou rechercher les résidus.";
        app_results: "Results", "Résultats";
        app_moved: "Moved to trash", "Dans la corbeille";
        app_kept: "Kept in place", "Conservé sur place";
        app_excluded: "Kept · Excluded path", "Conservé · Chemin exclu";
        app_unconfirmed: "Move not confirmed. Check the trash.", "Déplacement non confirmé. Vérifiez la corbeille.";
        find_files: "Check for leftovers", "Rechercher les résidus";
        app_files: "Related files", "Fichiers résiduels";
        app_files_hint: "Select only the files you recognise. A name match alone may refer to another app.", "Sélectionnez uniquement les fichiers que vous reconnaissez. Un nom identique peut désigner une autre app.";
        app_no_files: "No eligible files found.", "Aucun fichier à proposer.";
        files_skipped: "Protected or unverifiable items were left out.", "Les éléments protégés ou non vérifiables ont été écartés.";
        match_id: "Exact app identifier", "Identifiant exact";
        match_name: "Name only · Uncertain", "Nom seul · Correspondance incertaine";
        app_protected: "Protected", "Protégée";
        app_missing_info: "Incomplete information", "Infos incomplètes";
        app_open: "Running", "Ouverte";
        app_unknown: "Status unknown", "État inconnu";
    }

    pub fn app_error(self, error: Error) -> &'static str {
        match error {
            Error::Unsupported => self.pick("Use your system’s uninstaller. This screen is available on macOS only.", "Utilisez le désinstalleur de votre système. Cet écran est disponible sur macOS uniquement."),
            Error::Settings => self.pick("Cannot read settings or exclusions.", "Impossible de lire les réglages ou les exclusions."),
            Error::Protected => self.pick("The app is protected, recently changed or contains excluded files. Nothing was moved.", "L’app est protégée, a changé récemment ou contient des fichiers exclus. Aucun déplacement."),
            Error::Incomplete => self.pick("The app’s identity could not be verified.", "L’identité de l’app n’a pas pu être vérifiée."),
            Error::Running => self.pick("Quit the app, then refresh the list.", "Quittez l’app, puis actualisez la liste."),
            Error::Unknown => self.pick("Could not check whether the app is closed.", "Impossible de vérifier si l’app est fermée."),
            Error::Changed => self.pick("The selection is no longer valid. Request a new preview.", "La sélection n’est plus valide. Demandez un nouvel aperçu."),
            Error::Present => self.pick("The app or a related app still appears in the inventory or Spotlight. Its files stay in place.", "L’app ou une app associée apparaît encore dans l’inventaire ou dans Spotlight. Ses fichiers restent en place."),
            Error::Inventory => self.pick("The inventory or Spotlight could not confirm removal. The files stay in place.", "L’inventaire ou Spotlight n’a pas pu confirmer la désinstallation. Les fichiers restent en place."),
            Error::Journal => self.pick("Could not verify the operation. Check the trash and history before trying again.", "Opération non vérifiée. Consultez la corbeille et l’historique avant de réessayer."),
        }
    }

    pub fn app_status(self, reason: Error) -> &'static str {
        match reason {
            Error::Running => self.app_open(),
            Error::Incomplete => self.app_missing_info(),
            Error::Protected => self.app_protected(),
            _ => self.app_unknown(),
        }
    }
}
