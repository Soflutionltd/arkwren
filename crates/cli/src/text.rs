//! Every sentence the command prints, in English and French.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Self::En => "en",
            Self::Fr => "fr",
        }
    }

    /// French when the locale variables name French, English otherwise.
    /// `LC_ALL` wins over `LC_MESSAGES`, which wins over `LANG`.
    pub fn from_locale(
        lc_all: Option<&str>,
        lc_messages: Option<&str>,
        lang: Option<&str>,
    ) -> Self {
        let chosen = [lc_all, lc_messages, lang]
            .into_iter()
            .flatten()
            .find(|value| !value.is_empty());
        match chosen {
            Some(value) if value.to_ascii_lowercase().starts_with("fr") => Self::Fr,
            _ => Self::En,
        }
    }

    pub(crate) fn pick(self, en: &'static str, fr: &'static str) -> &'static str {
        match self {
            Self::En => en,
            Self::Fr => fr,
        }
    }

    /// A size in bytes, with decimal units as the file managers show them.
    pub fn size(self, bytes: u64) -> String {
        const UNITS_EN: [&str; 5] = ["B", "kB", "MB", "GB", "TB"];
        const UNITS_FR: [&str; 5] = ["o", "ko", "Mo", "Go", "To"];
        let units = match self {
            Self::En => UNITS_EN,
            Self::Fr => UNITS_FR,
        };
        if bytes < 1000 {
            return format!("{bytes} {}", units[0]);
        }
        let mut value = bytes as f64;
        let mut unit = 0;
        while value >= 1000.0 && unit < units.len() - 1 {
            value /= 1000.0;
            unit += 1;
        }
        let text = format!("{value:.1}");
        let text = match self {
            Self::En => text,
            Self::Fr => text.replace('.', ","),
        };
        format!("{text} {}", units[unit])
    }

    pub fn about(self) -> &'static str {
        self.pick(
            "Finds what can be cleaned, shows it, and moves it to the trash or the vault only after confirmation.",
            "Trouve ce qui peut être nettoyé, le montre, et ne le déplace vers la corbeille ou le coffre qu'après confirmation.",
        )
    }

    pub fn help_texts(self) -> HelpTexts {
        HelpTexts {
            scan: self.pick(
                "Show what can be cleaned. Nothing is touched.",
                "Montre ce qui peut être nettoyé. Rien n'est touché.",
            ),
            clean: self.pick(
                "Clean. Simulates unless --apply is given.",
                "Nettoie. Simule seulement, sauf avec --apply.",
            ),
            restore: self.pick(
                "Put a cleaned item back where it was.",
                "Remet un élément nettoyé à sa place.",
            ),
            history: self.pick("Show what was done.", "Montre ce qui a été fait."),
            size: self.pick(
                "Show the space a folder takes. Nothing is touched.",
                "Montre la place prise par un dossier. Rien n'est touché.",
            ),
            duplicates: self.pick(
                "Find identical files. Moves copies to the trash only with --keep and --apply.",
                "Trouve les fichiers identiques. Ne déplace des copies qu'avec --keep et --apply.",
            ),
            sweep: self.pick(
                "List build folders, installers, the trash or browser history; move what you pick.",
                "Liste les dossiers de compilation, les installateurs, la corbeille ou les historiques de navigation ; déplace ce que vous choisissez.",
            ),
            apps: self.pick(
                "List, remove or reset apps, and find what removed apps left (macOS).",
                "Liste, supprime ou réinitialise les apps, et trouve ce que les apps supprimées ont laissé (macOS).",
            ),
            startup: self.pick(
                "List what starts with the session and disable your own items.",
                "Liste ce qui démarre avec la session et désactive vos propres éléments.",
            ),
            processes: self.pick(
                "List the busiest processes and ask one of yours to stop.",
                "Liste les processus les plus actifs et demande à l'un des vôtres de s'arrêter.",
            ),
            rules: self.pick(
                "List or show the cleaning rules.",
                "Liste ou montre les règles de nettoyage.",
            ),
            service: self.pick(
                "The background service: is it there, and its last scheduled scan.",
                "Le service en arrière-plan : est-il là, et son dernier scan planifié.",
            ),
            uninstall: self.pick(
                "Remove the tool's own settings and caches; the journal is kept.",
                "Retirer les réglages et caches de l'outil ; le journal est gardé.",
            ),
            completions: self.pick(
                "Print the completion script for a shell.",
                "Afficher le script de complétion pour un shell.",
            ),
            maintenance: self.pick(
                "Maintenance tasks: caches, databases, checks.",
                "Tâches d'entretien : caches, bases de données, vérifications.",
            ),
            status: self.pick(
                "The state of the computer and a health score that says what lowered it.",
                "L'état de l'ordinateur et une note de santé qui dit ce qui l'a baissée.",
            ),
            security: self.pick(
                "Threats, what starts on its own, browser extensions, rule pack.",
                "Menaces, lancements automatiques, extensions de navigateur, paquet de règles.",
            ),
            config: self.pick(
                "Show or change the settings.",
                "Montre ou change les réglages.",
            ),
            json: self.pick(
                "Print one JSON object (format version 1).",
                "Affiche un objet JSON (format version 1).",
            ),
            lang: self.pick(
                "Language of the output: fr or en.",
                "Langue de l'affichage : fr ou en.",
            ),
            help: self.pick("Show this help.", "Affiche cette aide."),
            version: self.pick("Show the version.", "Affiche la version."),
            // clap adds a colon after a heading: French puts a space before it.
            usage: self.pick("Usage:", "Utilisation :"),
            commands: self.pick("Commands", "Commandes "),
            command_value: self.pick("COMMAND", "COMMANDE"),
            options: self.pick("Options", "Options "),
            arguments: self.pick("Arguments", "Arguments "),
            lang_code: self,
        }
    }

    /// "1 item", "2 items", "1 élément", "2 éléments"; French also takes
    /// the singular for zero.
    pub fn count(self, count: usize, en: (&str, &str), fr: (&str, &str)) -> String {
        let word = match self {
            Self::En if count == 1 => en.0,
            Self::En => en.1,
            Self::Fr if count <= 1 => fr.0,
            Self::Fr => fr.1,
        };
        format!("{count} {word}")
    }

    fn items(self, count: usize) -> String {
        self.count(count, ("item", "items"), ("élément", "éléments"))
    }

    pub fn plan_line(self, short: &str, count: usize, size: &str) -> String {
        let items = self.items(count);
        match self {
            Self::En => format!("Plan {short}: {items}, {size}"),
            Self::Fr => format!("Plan {short} : {items}, {size}"),
        }
    }

    pub fn size_summary(self, path: &str, size: &str, files: u64, folders: u64) -> String {
        let files = self.count(
            usize::try_from(files).unwrap_or(usize::MAX),
            ("file", "files"),
            ("fichier", "fichiers"),
        );
        let folders = self.count(
            usize::try_from(folders).unwrap_or(usize::MAX),
            ("folder", "folders"),
            ("dossier", "dossiers"),
        );
        match self {
            Self::En => format!("{path}: {size}, {files}, {folders}"),
            Self::Fr => format!("{path} : {size}, {files}, {folders}"),
        }
    }

    pub fn size_loose_files(self) -> &'static str {
        self.pick("(files directly in it)", "(fichiers posés directement)")
    }

    pub fn size_more_folders(self, count: usize) -> String {
        let folders = self.count(count, ("folder", "folders"), ("dossier", "dossiers"));
        match self {
            Self::En => format!("and {folders} more (--top to see them)"),
            Self::Fr => format!("et {folders} de plus (--top pour les voir)"),
        }
    }

    pub fn size_hard_links(self, count: u64) -> String {
        let links = self.count(
            usize::try_from(count).unwrap_or(usize::MAX),
            ("extra link", "extra links"),
            ("lien en plus", "liens en plus"),
        );
        match self {
            Self::En => format!("Files with several links, counted once: {links}."),
            Self::Fr => format!("Fichiers à plusieurs liens, comptés une fois : {links}."),
        }
    }

    pub fn size_clones(self, count: u64, size: &str) -> String {
        match self {
            Self::En => format!(
                "APFS clones: {count}, {size}. Counted in full; part of it may be shared with other files."
            ),
            Self::Fr => format!(
                "Clones APFS : {count}, {size}. Comptés en entier ; une partie peut être partagée avec d'autres fichiers."
            ),
        }
    }

    pub fn size_other_device(self, path: &str) -> String {
        match self {
            Self::En => format!("Not entered, another disk: {path}"),
            Self::Fr => format!("Non parcouru, autre disque : {path}"),
        }
    }

    pub fn size_unreadable(self, count: u64) -> String {
        match self {
            Self::En => format!("Unreadable, not counted: {count}."),
            Self::Fr => format!("Illisibles, non comptés : {count}."),
        }
    }

    pub fn duplicates_summary(self, groups: usize, copies: usize, size: &str) -> String {
        let groups_text = self.count(groups, ("group", "groups"), ("groupe", "groupes"));
        let copies_text = self.count(
            copies,
            ("extra copy", "extra copies"),
            ("copie en trop", "copies en trop"),
        );
        match self {
            Self::En => format!("{groups_text} of identical files, {copies_text}, {size} to free"),
            Self::Fr => {
                format!("{groups_text} de fichiers identiques, {copies_text}, {size} à libérer")
            }
        }
    }

    pub fn startup_line(self, name: &str, broken: bool, own: bool, disabled: bool) -> String {
        let mut marks = Vec::new();
        if broken {
            marks.push(self.pick(
                "broken: its program is gone",
                "cassé : son programme a disparu",
            ));
        }
        if disabled {
            marks.push(self.pick("already disabled", "déjà désactivé"));
        }
        if !own {
            marks.push(self.pick(
                "for the whole computer, listed only",
                "pour tout l'ordinateur, affiché seulement",
            ));
        }
        if marks.is_empty() {
            name.to_string()
        } else {
            format!("{name}  ({})", marks.join(", "))
        }
    }

    pub fn process_line(
        self,
        pid: u32,
        name: &str,
        cpu: f32,
        memory: &str,
        started: u64,
        note: &str,
    ) -> String {
        match self {
            Self::En => format!("{pid}  {name}  {cpu:.1}% CPU  {memory}  started {started}{note}"),
            Self::Fr => format!("{pid}  {name}  {cpu:.1} % CPU  {memory}  démarré {started}{note}"),
        }
    }

    pub fn process_protected(self) -> &'static str {
        self.pick("  (protected)", "  (protégé)")
    }

    pub fn process_would_end(self, pid: u32, name: &str) -> String {
        match self {
            Self::En => format!("{name} ({pid}) would be asked to stop. Add --yes to do it."),
            Self::Fr => {
                format!("{name} ({pid}) serait invité à s'arrêter. Ajoutez --yes pour le faire.")
            }
        }
    }

    pub fn process_ended(self, pid: u32, name: &str) -> String {
        match self {
            Self::En => format!("{name} ({pid}) was asked to stop."),
            Self::Fr => format!("{name} ({pid}) a été invité à s'arrêter."),
        }
    }

    pub fn process_refused(self, refusal: base::EndRefusal) -> &'static str {
        match refusal {
            base::EndRefusal::NotTheSame => self.pick(
                "This process ended or its number now names another one: nothing was done.",
                "Ce processus s'est arrêté ou son numéro désigne maintenant un autre : rien n'a été fait.",
            ),
            base::EndRefusal::Protected => self.pick(
                "This process is protected: the system or this program needs it.",
                "Ce processus est protégé : le système ou ce programme en a besoin.",
            ),
            base::EndRefusal::NotOwn => self.pick(
                "This process is not yours: it is left alone.",
                "Ce processus n'est pas à vous : il est laissé tranquille.",
            ),
            base::EndRefusal::Failed => self.pick(
                "The system refused to pass the request.",
                "Le système a refusé de transmettre la demande.",
            ),
        }
    }

    pub fn apps_macos_only(self) -> &'static str {
        self.pick(
            "Apps are handled on macOS only; elsewhere, use the system's own uninstaller.",
            "Les apps ne sont gérées que sur macOS ; ailleurs, utilisez le désinstalleur du système.",
        )
    }

    pub fn app_unknown(self, given: &str) -> String {
        match self {
            Self::En => format!("No installed app is named {given}."),
            Self::Fr => format!("Aucune app installée ne s'appelle {given}."),
        }
    }

    pub fn app_refused(self, reason: &str) -> String {
        match self {
            Self::En => format!("This app cannot be handled here: {reason}."),
            Self::Fr => format!("Cette app ne peut pas être traitée ici : {reason}."),
        }
    }

    pub fn app_reason(self, refusal: base::AppRefusal) -> &'static str {
        match refusal {
            base::AppRefusal::Apple => {
                self.pick("it comes with the system", "elle fait partie du système")
            }
            base::AppRefusal::Place => self.pick(
                "it is not directly in an Applications folder",
                "elle n'est pas directement dans un dossier Applications",
            ),
            base::AppRefusal::NoExecutable => self.pick(
                "its program name is unknown, so nobody can check it is closed",
                "le nom de son programme est inconnu, on ne peut pas vérifier qu'elle est fermée",
            ),
            base::AppRefusal::NoIdentifier => {
                self.pick("it has no identifier", "elle n'a pas d'identifiant")
            }
        }
    }

    pub fn leftovers_refused(self, presence: base::Presence) -> &'static str {
        match presence {
            base::Presence::Present => self.pick(
                "This app, or another of the same maker, is still installed: nothing is proposed.",
                "Cette app, ou une autre du même éditeur, est encore installée : rien n'est proposé.",
            ),
            _ => self.pick(
                "Spotlight could not confirm the app is gone: nothing is proposed.",
                "Spotlight n'a pas pu confirmer que l'app est partie : rien n'est proposé.",
            ),
        }
    }

    pub fn app_line(self, name: &str, version: &str, id: &str, last: &str) -> String {
        match self {
            Self::En => format!("{name}  {version}  {id}  last opened {last}"),
            Self::Fr => format!("{name}  {version}  {id}  ouverte le {last}"),
        }
    }

    pub fn never(self) -> &'static str {
        self.pick("unknown", "inconnu")
    }

    pub fn sweep_needs_paths(self) -> &'static str {
        self.pick(
            "Give the folders to search for build folders.",
            "Indiquez les dossiers où chercher les dossiers de compilation.",
        )
    }

    pub fn sweep_needs_volume(self) -> &'static str {
        self.pick(
            "Give one external disk, as /Volumes/NAME.",
            "Indiquez un seul disque externe, sous la forme /Volumes/NOM.",
        )
    }

    pub fn metadata_refused(self, refusal: base::MetadataRefusal) -> &'static str {
        match refusal {
            base::MetadataRefusal::NotMacos => self.pick(
                "Finder metadata only exists on macOS.",
                "Les métadonnées du Finder n'existent que sur macOS.",
            ),
            base::MetadataRefusal::NotExternalVolume => self.pick(
                "Not a disk mounted under /Volumes. The startup disk is never swept this way.",
                "Ce n'est pas un disque monté sous /Volumes. Le disque de démarrage n'est jamais balayé ainsi.",
            ),
            base::MetadataRefusal::Network => self.pick(
                "A network disk: its Finder files belong to other computers too. Nothing was listed.",
                "Un disque réseau : ses fichiers du Finder servent aussi à d'autres ordinateurs. Rien n'a été listé.",
            ),
        }
    }

    pub fn sweep_needs_for_good(self) -> &'static str {
        self.pick(
            "Emptying the trash cannot be undone: add --for-good.",
            "Vider la corbeille est définitif : ajoutez --for-good.",
        )
    }

    pub fn sweep_pick_hint(self) -> &'static str {
        self.pick(
            "Nothing is selected: choose with --item or --all.",
            "Rien n'est sélectionné : choisissez avec --item ou --all.",
        )
    }

    pub fn duplicates_none(self) -> &'static str {
        self.pick("No identical files.", "Aucun fichier identique.")
    }

    pub fn duplicates_group(self, size: &str, count: usize) -> String {
        match self {
            Self::En => format!("{count} copies of {size}:"),
            Self::Fr => format!("{count} copies de {size} :"),
        }
    }

    pub fn duplicates_links(self, count: usize) -> String {
        let names = self.count(
            count,
            ("other name", "other names"),
            ("autre nom", "autres noms"),
        );
        match self {
            Self::En => format!("(+{names}, same file)"),
            Self::Fr => format!("(+{names}, même fichier)"),
        }
    }

    pub fn duplicates_more(self, count: usize) -> String {
        match self {
            Self::En => format!("and {count} more groups"),
            Self::Fr => format!("et {count} autres groupes"),
        }
    }

    pub fn duplicates_skipped(self, unreadable: u64, cloud: u64) -> String {
        match self {
            Self::En => {
                format!("Left out: {unreadable} unreadable, {cloud} not downloaded (cloud).")
            }
            Self::Fr => format!(
                "Laissés de côté : {unreadable} illisibles, {cloud} non téléchargés (nuage)."
            ),
        }
    }

    pub fn duplicates_kept_mark(self) -> &'static str {
        self.pick("kept", "gardée")
    }

    pub fn duplicates_progress(self, stage: base::DuplicateStage, done: u64, total: u64) -> String {
        match (self, stage) {
            (Self::En, base::DuplicateStage::Walk) => format!("Listing files: {done}"),
            (Self::Fr, base::DuplicateStage::Walk) => format!("Liste des fichiers : {done}"),
            (Self::En, base::DuplicateStage::Partial) => {
                format!("Comparing file samples: {done}/{total}")
            }
            (Self::Fr, base::DuplicateStage::Partial) => {
                format!("Comparaison des extraits de fichiers : {done}/{total}")
            }
            (Self::En, base::DuplicateStage::Full) => format!("Comparing contents: {done}/{total}"),
            (Self::Fr, base::DuplicateStage::Full) => {
                format!("Comparaison des contenus : {done}/{total}")
            }
        }
    }

    pub fn size_largest_files(self) -> &'static str {
        self.pick("Largest files:", "Plus gros fichiers :")
    }

    pub fn size_old_files(self, days: u32) -> String {
        match self {
            Self::En => format!("Largest files not modified for {days} days:"),
            Self::Fr => format!("Plus gros fichiers non modifiés depuis {days} jours :"),
        }
    }

    pub fn size_no_previous(self) -> &'static str {
        self.pick(
            "Map saved. The next --save will show what changed.",
            "Carte enregistrée. Le prochain --save montrera ce qui a changé.",
        )
    }

    pub fn size_changes(self, since: &str) -> String {
        match self {
            Self::En => format!("Changes since {since}:"),
            Self::Fr => format!("Changements depuis le {since} :"),
        }
    }

    pub fn size_no_change(self) -> &'static str {
        self.pick(
            "No folder changed size.",
            "Aucun dossier n'a changé de taille.",
        )
    }

    pub fn size_root_label(self) -> &'static str {
        self.pick("(the folder itself)", "(le dossier lui-même)")
    }

    pub fn size_interrupted(self) -> &'static str {
        self.pick(
            "Interrupted: the measure was stopped before the end.",
            "Interrompu : la mesure a été arrêtée avant la fin.",
        )
    }

    pub fn size_progress(self, entries: u64, size: &str) -> String {
        match self {
            Self::En => format!("{entries} entries, {size}..."),
            Self::Fr => format!("{entries} éléments, {size}..."),
        }
    }

    pub fn nothing_found(self) -> &'static str {
        self.pick("Nothing to clean.", "Rien à nettoyer.")
    }

    pub fn columns(self) -> [&'static str; 4] {
        match self {
            Self::En => ["ITEM", "SIZE", "RULE", "PATH"],
            Self::Fr => ["ÉLÉMENT", "TAILLE", "RÈGLE", "CHEMIN"],
        }
    }

    pub fn suggested_mark(self) -> &'static str {
        self.pick(
            "* suggested. Nothing is cleaned without --apply and a confirmation.",
            "* suggéré. Rien n'est nettoyé sans --apply et une confirmation.",
        )
    }

    pub fn separate_tool(self, tool: &str) -> String {
        match self {
            Self::En => format!("(run by {tool}, separately)"),
            Self::Fr => format!("(lancé par {tool}, à part)"),
        }
    }

    pub fn nothing_selected(self) -> &'static str {
        self.pick(
            "Nothing selected. Name items with --item or --rule, or take everything with --all.",
            "Rien de sélectionné. Choisissez avec --item ou --rule, ou prenez tout avec --all.",
        )
    }

    pub fn simulation_done(self, short: &str) -> String {
        match self {
            Self::En => format!(
                "Simulation only: nothing was moved. To clean, run the same command with --apply (plan {short})."
            ),
            Self::Fr => format!(
                "Simulation seulement : rien n'a été déplacé. Pour nettoyer, relancez la même commande avec --apply (plan {short})."
            ),
        }
    }

    pub fn confirm_summary(self, count: usize, size: &str, vault: bool) -> String {
        let items = self.items(count);
        let destination = match (self, vault) {
            (Self::En, false) => "to the trash",
            (Self::En, true) => "to the vault",
            (Self::Fr, false) => "vers la corbeille",
            (Self::Fr, true) => "vers le coffre",
        };
        format!("{items}, {size}, {destination}.")
    }

    pub fn confirm_prompt(self, code: &str) -> String {
        match self {
            Self::En => format!("Type {code} to confirm. Anything else cancels: "),
            Self::Fr => format!("Tapez {code} pour confirmer. Toute autre réponse annule : "),
        }
    }

    pub fn cancelled(self) -> &'static str {
        self.pick(
            "Cancelled. Nothing was moved.",
            "Annulé. Rien n'a été déplacé.",
        )
    }

    pub fn needs_plan_and_yes(self) -> &'static str {
        self.pick(
            "Without a terminal, cleaning needs --apply --plan <id> --yes, with the id of a plan already shown. Nothing was moved.",
            "Sans terminal, le nettoyage demande --apply --plan <id> --yes, avec l'identifiant d'un plan déjà affiché. Rien n'a été déplacé.",
        )
    }

    pub fn plan_changed(self, given: &str, current: &str) -> String {
        match self {
            Self::En => format!(
                "The plan changed since it was shown ({given} given, {current} now). Run scan again. Nothing was moved."
            ),
            Self::Fr => format!(
                "Le plan a changé depuis son affichage ({given} donné, {current} maintenant). Relancez scan. Rien n'a été déplacé."
            ),
        }
    }

    pub fn plan_id_too_short(self) -> &'static str {
        self.pick(
            "Give at least the 12 characters of the plan shown.",
            "Donnez au moins les 12 caractères du plan affiché.",
        )
    }

    pub fn result(self, result: &str) -> String {
        let text = match (self, result) {
            (Self::En, "simulated") => "would move",
            (Self::Fr, "simulated") => "serait déplacé",
            (Self::En, "moved") => "moved",
            (Self::Fr, "moved") => "déplacé",
            (Self::En, "deleted") => "deleted",
            (Self::Fr, "deleted") => "supprimé",
            (Self::En, "kept") => "kept",
            (Self::Fr, "kept") => "gardé",
            (Self::En, "aborted") => "stopped",
            (Self::Fr, "aborted") => "arrêté",
            (Self::En, "restored") => "restored",
            (Self::Fr, "restored") => "restauré",
            (_, other) => other,
        };
        text.to_string()
    }

    /// The reason codes the engine writes, said plainly. An unknown code is
    /// shown as it is.
    pub fn reason(self, code: &str) -> String {
        let (kind, detail) = match code.split_once(": ") {
            Some((kind, detail)) => (kind, Some(detail)),
            None => (code, None),
        };
        let text = match (self, kind) {
            (Self::En, "app-unknown") => "the app that uses it may be open",
            (Self::Fr, "app-unknown") => "l'app qui l'utilise est peut-être ouverte",
            (Self::En, "app-open") => "the app that uses it is open",
            (Self::Fr, "app-open") => "l'app qui l'utilise est ouverte",
            (Self::En, "changed") => "it changed since the preview",
            (Self::Fr, "changed") => "il a changé depuis l'aperçu",
            (Self::En, "backup-failed") => "the copy could not be made",
            (Self::Fr, "backup-failed") => "la copie n'a pas pu être faite",
            (Self::En, "source-busy") => "it is in use; its copy was taken back",
            (Self::Fr, "source-busy") => "il est en cours d'utilisation ; sa copie a été retirée",
            (Self::En, "unreadable") => "it cannot be read",
            (Self::Fr, "unreadable") => "il ne peut pas être lu",
            (Self::En, "destination-exists") => "the destination already holds that name",
            (Self::Fr, "destination-exists") => "la destination porte déjà ce nom",
            _ => return code.to_string(),
        };
        match detail {
            Some(detail) => format!("{text} ({detail})"),
            None => text.to_string(),
        }
    }

    pub fn clean_summary(self, moved: usize, kept: usize, size: &str) -> String {
        match self {
            Self::En => format!("{moved} moved ({size}), {kept} kept."),
            Self::Fr => {
                let moved = self.count(moved, ("", ""), ("déplacé", "déplacés"));
                let kept = self.count(kept, ("", ""), ("gardé", "gardés"));
                format!("{moved} ({size}), {kept}.")
            }
        }
    }

    pub fn interrupted(self) -> &'static str {
        self.pick(
            "Interrupted: the item in progress was finished and recorded, the others were not touched.",
            "Interrompu : l'élément en cours a été terminé et noté, les autres n'ont pas été touchés.",
        )
    }

    pub fn restore_hint(self) -> &'static str {
        self.pick(
            "Each moved item can be put back with: restore <item>",
            "Chaque élément déplacé peut être remis en place avec : restore <élément>",
        )
    }

    pub fn restored(self, path: &str) -> String {
        match self {
            Self::En => format!("Restored to {path}"),
            Self::Fr => format!("Restauré à {path}"),
        }
    }

    pub fn restore_error(self, error: &base::RestoreError) -> String {
        use base::RestoreError;
        let text = match (self, error) {
            (Self::En, RestoreError::Missing) => "Nothing to restore for this item.",
            (Self::Fr, RestoreError::Missing) => "Rien à restaurer pour cet élément.",
            (Self::En, RestoreError::WouldOverwrite) => {
                "A file is already at the original place. Nothing was overwritten."
            }
            (Self::Fr, RestoreError::WouldOverwrite) => {
                "Un fichier occupe déjà l'emplacement d'origine. Rien n'a été écrasé."
            }
            (Self::En, RestoreError::NotIdentical) => {
                "The file that came back does not match the receipt."
            }
            (Self::Fr, RestoreError::NotIdentical) => {
                "Le fichier revenu ne correspond pas au reçu."
            }
            (Self::En, RestoreError::NeedsKey) => {
                "This item is in quarantine. It opens only with the quarantine key."
            }
            (Self::Fr, RestoreError::NeedsKey) => {
                "Cet élément est en quarantaine. Il ne s'ouvre qu'avec la clé de quarantaine."
            }
            (Self::En, RestoreError::Altered) => "The receipt was altered. Nothing was restored.",
            (Self::Fr, RestoreError::Altered) => "Le reçu a été modifié. Rien n'a été restauré.",
            (Self::En, RestoreError::Unsealed) => {
                "The receipt key is gone. Repeat the original path and the stored path with --origin and --destination."
            }
            (Self::Fr, RestoreError::Unsealed) => {
                "La clé des reçus a disparu. Répétez le chemin d'origine et le chemin stocké avec --origin et --destination."
            }
            (Self::En, RestoreError::Refused) => {
                "Refused: the paths do not match the receipt, or the place is outside what was accepted."
            }
            (Self::Fr, RestoreError::Refused) => {
                "Refusé : les chemins ne correspondent pas au reçu, ou l'emplacement sort de ce qui était accepté."
            }
            (Self::En, RestoreError::Unconfirmed) => {
                "The move of this item was not confirmed and the file was not found."
            }
            (Self::Fr, RestoreError::Unconfirmed) => {
                "Le déplacement de cet élément n'a pas été confirmé et le fichier est introuvable."
            }
            (_, RestoreError::Io(io)) => {
                return match self {
                    Self::En => format!("Cannot restore: {io}"),
                    Self::Fr => format!("Restauration impossible : {io}"),
                };
            }
        };
        text.to_string()
    }

    pub fn unknown_item(self, given: &str) -> String {
        match self {
            Self::En => format!("No item starts with {given} (give at least 8 characters)."),
            Self::Fr => {
                format!("Aucun élément ne commence par {given} (donnez au moins 8 caractères).")
            }
        }
    }

    pub fn ambiguous_item(self, given: &str) -> String {
        match self {
            Self::En => format!("Several items start with {given}. Give more characters."),
            Self::Fr => {
                format!("Plusieurs éléments commencent par {given}. Donnez plus de caractères.")
            }
        }
    }

    pub fn history_empty(self) -> &'static str {
        self.pick("Nothing was done yet.", "Rien n'a encore été fait.")
    }

    pub fn rule_fields(self) -> [&'static str; 8] {
        match self {
            Self::En => [
                "Name",
                "System",
                "Category",
                "Risk",
                "Status",
                "Roots",
                "Action",
                "Apps to close",
            ],
            Self::Fr => [
                "Nom",
                "Système",
                "Catégorie",
                "Risque",
                "Statut",
                "Racines",
                "Action",
                "Apps à fermer",
            ],
        }
    }

    pub fn unknown_rule(self, id: &str) -> String {
        match self {
            Self::En => format!("No rule is named {id}."),
            Self::Fr => format!("Aucune règle ne s'appelle {id}."),
        }
    }

    pub fn rules_count(self, count: usize) -> String {
        format!(
            "{}.",
            self.count(count, ("rule", "rules"), ("règle", "règles"))
        )
    }

    pub fn setting_saved(self, key: &str, value: &str) -> String {
        match self {
            Self::En => format!("{key} = {value} (saved)"),
            Self::Fr => format!("{key} = {value} (enregistré)"),
        }
    }

    pub fn error_prefix(self) -> &'static str {
        self.pick("Error", "Erreur")
    }
}

pub struct HelpTexts {
    pub scan: &'static str,
    pub clean: &'static str,
    pub restore: &'static str,
    pub history: &'static str,
    pub size: &'static str,
    pub duplicates: &'static str,
    pub sweep: &'static str,
    pub apps: &'static str,
    pub startup: &'static str,
    pub processes: &'static str,
    pub rules: &'static str,
    pub security: &'static str,
    pub status: &'static str,
    pub maintenance: &'static str,
    pub uninstall: &'static str,
    pub service: &'static str,
    pub completions: &'static str,
    pub config: &'static str,
    pub json: &'static str,
    pub lang: &'static str,
    pub help: &'static str,
    pub version: &'static str,
    pub usage: &'static str,
    pub commands: &'static str,
    pub command_value: &'static str,
    pub options: &'static str,
    pub arguments: &'static str,
    lang_code: Lang,
}

impl HelpTexts {
    /// The help of one argument, by its id.
    pub fn arg(&self, id: &str) -> Option<&'static str> {
        let (en, fr) = match id {
            "rules" => (
                "Only this rule (repeatable).",
                "Seulement cette règle (répétable).",
            ),
            "vault" => (
                "Send the items to the vault instead of the trash.",
                "Envoie les éléments au coffre plutôt qu'à la corbeille.",
            ),
            "items" => (
                "Only this item, by the start of its id (repeatable).",
                "Seulement cet élément, par le début de son identifiant (répétable).",
            ),
            "all" => ("Every item of the plan.", "Tous les éléments du plan."),
            "apply" => (
                "Really move the items. Without it, nothing is moved.",
                "Déplace vraiment les éléments. Sans cette option, rien n'est déplacé.",
            ),
            "plan" => (
                "Id of the plan already shown (at least 12 characters).",
                "Identifiant du plan déjà affiché (au moins 12 caractères).",
            ),
            "yes" => (
                "Confirm without a prompt. Needs --plan.",
                "Confirme sans question. Demande --plan.",
            ),
            "item" => (
                "The item, by the start of its id (at least 8 characters).",
                "L'élément, par le début de son identifiant (au moins 8 caractères).",
            ),
            "origin" => (
                "Original path, when the receipt key is gone.",
                "Chemin d'origine, quand la clé des reçus a disparu.",
            ),
            "destination" => (
                "Stored path, when the receipt key is gone.",
                "Chemin stocké, quand la clé des reçus a disparu.",
            ),
            "limit" => ("Only the last lines.", "Seulement les dernières lignes."),
            "path" => ("The folder to measure.", "Le dossier à mesurer."),
            "paths" => ("The folders to search.", "Les dossiers où chercher."),
            "kind" => (
                "artifacts, installers, trash or traces.",
                "artifacts (dossiers de compilation), installers (installateurs), trash (corbeille) ou traces (historiques de navigation).",
            ),
            "unused" => (
                "Only apps not opened for this many days.",
                "Seulement les apps non ouvertes depuis ce nombre de jours.",
            ),
            "app" => (
                "The app, by its name or its identifier.",
                "L'app, par son nom ou son identifiant.",
            ),
            "bundle_id" => (
                "The identifier of the removed app (com.example.App).",
                "L'identifiant de l'app supprimée (com.example.App).",
            ),
            "name" => (
                "The app's name: folders with this name are listed as uncertain.",
                "Le nom de l'app : les dossiers à ce nom sont listés comme incertains.",
            ),
            "count" => (
                "How many processes to show (15 by default).",
                "Combien de processus afficher (15 par défaut).",
            ),
            "pid" => ("The process number.", "Le numéro du processus."),
            "started" => (
                "Its start time, as the list shows it.",
                "Son heure de démarrage, telle que la liste l'affiche.",
            ),
            "for_good" => (
                "Agree that emptying the trash cannot be undone.",
                "Accepte que vider la corbeille soit définitif.",
            ),
            "min_size" => (
                "Smaller files are not compared (1 byte by default).",
                "Les fichiers plus petits ne sont pas comparés (1 octet par défaut).",
            ),
            "groups" => (
                "Only the N groups that free the most space (20 by default).",
                "Seulement les N groupes qui libèrent le plus de place (20 par défaut).",
            ),
            "keep" => (
                "Select every copy but one in each group: keep the newest or the oldest.",
                "Sélectionne toutes les copies sauf une par groupe : garde la plus récente (newest) ou la plus ancienne (oldest).",
            ),
            "files" => (
                "Also list the N largest files.",
                "Liste aussi les N plus gros fichiers.",
            ),
            "old" => (
                "Also list the largest files not modified for DAYS days.",
                "Liste aussi les plus gros fichiers non modifiés depuis DAYS jours.",
            ),
            "save" => (
                "Save the map of this folder and show what changed since the last saved one.",
                "Enregistre la carte de ce dossier et montre ce qui a changé depuis la dernière.",
            ),
            "top" => (
                "Only the largest folders (10 by default).",
                "Seulement les plus gros dossiers (10 par défaut).",
            ),
            "all_systems" => (
                "Rules of every system, not only this one.",
                "Les règles de tous les systèmes, pas seulement celui-ci.",
            ),
            "rule" => ("The rule id.", "L'identifiant de la règle."),
            "key" => (
                "language, disposal, trash or retention-days.",
                "language, disposal, trash ou retention-days.",
            ),
            "value" => ("The new value.", "La nouvelle valeur."),
            _ => return None,
        };
        Some(self.lang_code.pick(en, fr))
    }
}

#[cfg(test)]
mod tests {
    use super::Lang;

    #[test]
    fn the_locale_picks_french_or_english() {
        assert_eq!(Lang::from_locale(None, None, Some("fr_FR.UTF-8")), Lang::Fr);
        assert_eq!(
            Lang::from_locale(Some("en_GB.UTF-8"), None, Some("fr_FR.UTF-8")),
            Lang::En
        );
        assert_eq!(Lang::from_locale(Some(""), None, Some("fr_CA")), Lang::Fr);
        assert_eq!(Lang::from_locale(None, None, None), Lang::En);
    }

    #[test]
    fn sizes_use_decimal_units_and_the_local_separator() {
        assert_eq!(Lang::En.size(999), "999 B");
        assert_eq!(Lang::En.size(1_500_000), "1.5 MB");
        assert_eq!(Lang::Fr.size(1_500_000), "1,5 Mo");
        assert_eq!(Lang::Fr.size(2_000_000_000), "2,0 Go");
    }

    #[test]
    fn counts_agree_with_their_noun() {
        assert_eq!(
            Lang::Fr.plan_line("abc", 1, "4 o"),
            "Plan abc : 1 élément, 4 o"
        );
        assert_eq!(
            Lang::En.plan_line("abc", 2, "4 B"),
            "Plan abc: 2 items, 4 B"
        );
        assert_eq!(
            Lang::Fr.clean_summary(1, 0, "4 o"),
            "1 déplacé (4 o), 0 gardé."
        );
        assert_eq!(
            Lang::Fr.confirm_summary(2, "8 o", false),
            "2 éléments, 8 o, vers la corbeille."
        );
    }

    #[test]
    fn reasons_are_said_plainly_and_unknown_codes_stay() {
        assert_eq!(
            Lang::Fr.reason("app-unknown"),
            "l'app qui l'utilise est peut-être ouverte"
        );
        assert_eq!(
            Lang::En.reason("backup-failed: disk full"),
            "the copy could not be made (disk full)"
        );
        assert_eq!(Lang::En.reason("symlink"), "symlink");
    }
}
