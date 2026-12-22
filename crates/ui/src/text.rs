//! Every sentence the interface shows, in English and French.

mod applications;
mod desktop;
mod security;
mod tools;

use base::HealthReason;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Lang {
    En,
    Fr,
}

impl Lang {
    /// The language of the settings, or of the system when they say `auto`.
    pub fn choose(setting: base::Language, locale: Option<&str>) -> Self {
        match setting {
            base::Language::Fr => Self::Fr,
            base::Language::En => Self::En,
            base::Language::Auto => {
                if locale.is_some_and(|locale| locale.to_lowercase().starts_with("fr")) {
                    Self::Fr
                } else {
                    Self::En
                }
            }
        }
    }

    fn pick(self, en: &'static str, fr: &'static str) -> &'static str {
        match self {
            Self::En => en,
            Self::Fr => fr,
        }
    }

    /// The sidebar, in order: home, cleaning, apps, files, performance,
    /// security, history.
    pub fn sections(self) -> [&'static str; 7] {
        match self {
            Self::En => [
                "Home",
                "Cleaning",
                "Applications",
                "Files",
                "Performance",
                "Security",
                "History",
            ],
            Self::Fr => [
                "Accueil",
                "Nettoyage",
                "Applications",
                "Fichiers",
                "Performance",
                "Sécurité",
                "Historique",
            ],
        }
    }

    pub fn headline(self, score: u8) -> &'static str {
        match score {
            85..=u8::MAX => self.pick("This computer is doing well.", "Cet ordinateur va bien."),
            60..=84 => self.pick(
                "This computer needs a little attention.",
                "Cet ordinateur demande un peu d'attention.",
            ),
            _ => self.pick(
                "This computer needs attention.",
                "Cet ordinateur demande de l'attention.",
            ),
        }
    }

    pub fn all_clear(self) -> &'static str {
        self.pick(
            "Nothing lowers the score right now.",
            "Rien ne fait baisser la note en ce moment.",
        )
    }

    pub fn unknown_state(self) -> &'static str {
        self.pick(
            "The state of this computer could not be read.",
            "L'état de cet ordinateur n'a pas pu être lu.",
        )
    }

    pub fn score_label(self) -> &'static str {
        self.pick("out of 100", "sur 100")
    }

    pub fn reason(self, reason: &HealthReason) -> String {
        match (self, reason) {
            (Self::En, HealthReason::MemoryNearlyFull { available_percent }) => {
                format!("Only {available_percent}% of memory is free.")
            }
            (Self::Fr, HealthReason::MemoryNearlyFull { available_percent }) => {
                format!("Il ne reste que {available_percent} % de mémoire libre.")
            }
            (Self::En, HealthReason::SwapHeavy { used_percent }) => {
                format!("{used_percent}% of the swap space is in use.")
            }
            (Self::Fr, HealthReason::SwapHeavy { used_percent }) => {
                format!("{used_percent} % de la mémoire d'échange est utilisée.")
            }
            (
                Self::En,
                HealthReason::DiskNearlyFull {
                    free_percent: 0, ..
                },
            ) => "The disk has less than 1% of free space.".to_string(),
            (
                Self::Fr,
                HealthReason::DiskNearlyFull {
                    free_percent: 0, ..
                },
            ) => "Le disque a moins de 1 % d'espace libre.".to_string(),
            (Self::En, HealthReason::DiskNearlyFull { free_percent, .. }) => {
                format!("The disk has only {free_percent}% of free space.")
            }
            (Self::Fr, HealthReason::DiskNearlyFull { free_percent, .. }) => {
                format!("Le disque n'a plus que {free_percent} % d'espace libre.")
            }
            (Self::En, HealthReason::Hot { label, celsius }) => {
                format!("{label} is at {celsius:.0} °C.")
            }
            (Self::Fr, HealthReason::Hot { label, celsius }) => {
                format!("{label} est à {celsius:.0} °C.")
            }
            (Self::En, HealthReason::BusyProcessor { percent }) => {
                format!("The processor is {percent}% busy.")
            }
            (Self::Fr, HealthReason::BusyProcessor { percent }) => {
                format!("Le processeur est occupé à {percent} %.")
            }
            (Self::En, HealthReason::BatteryWorn { health_percent }) => {
                format!("The battery holds {health_percent}% of its original charge.")
            }
            (Self::Fr, HealthReason::BatteryWorn { health_percent }) => {
                format!("La batterie tient {health_percent} % de sa charge d'origine.")
            }
        }
    }

    pub fn of(self, total: &str) -> String {
        match self {
            Self::En => format!("of {total}"),
            Self::Fr => format!("sur {total}"),
        }
    }

    pub fn settings(self) -> &'static str {
        self.pick("Settings", "Réglages")
    }

    pub fn schedule_title(self) -> &'static str {
        self.pick("Automatic scan", "Scan automatique")
    }

    pub fn schedule_about(self) -> &'static str {
        self.pick(
            "At the chosen rhythm, the scan looks at what could be cleaned and searches Downloads and Desktop for malware. It only reports: it never removes anything.",
            "Au rythme choisi, le scan regarde ce qui peut être nettoyé et cherche des malwares dans Téléchargements et Bureau. Il signale seulement : il ne retire jamais rien.",
        )
    }

    pub fn schedule_name(self, schedule: base::Schedule) -> &'static str {
        match schedule {
            base::Schedule::Off => self.pick("Never", "Jamais"),
            base::Schedule::Daily => self.pick("Every day", "Chaque jour"),
            base::Schedule::Weekly => self.pick("Every week", "Chaque semaine"),
            base::Schedule::Monthly => self.pick("Every month", "Chaque mois"),
        }
    }

    pub fn schedule_when(self, schedule: base::Schedule) -> &'static str {
        match schedule {
            base::Schedule::Off => self.pick(
                "No scan runs on its own.",
                "Aucun scan ne se lance tout seul.",
            ),
            base::Schedule::Daily => self.pick(
                "Runs every day at 12:30, or when the computer wakes.",
                "Se lance chaque jour à 12 h 30, ou au réveil de l'ordinateur.",
            ),
            base::Schedule::Weekly => self.pick(
                "Runs every Monday at 12:30, or when the computer wakes.",
                "Se lance chaque lundi à 12 h 30, ou au réveil de l'ordinateur.",
            ),
            base::Schedule::Monthly => self.pick(
                "Runs on the first of each month at 12:30, or when the computer wakes.",
                "Se lance le premier de chaque mois à 12 h 30, ou au réveil de l'ordinateur.",
            ),
        }
    }

    pub fn schedule_failed(self, reason: &str) -> String {
        if reason == "schedule busy" {
            return self
                .pick(
                    "Wait until the current scan ends before changing its schedule.",
                    "Attendez la fin de l’analyse en cours pour modifier sa fréquence.",
                )
                .into();
        }
        match self {
            Self::En => format!("The schedule was not changed: {reason}"),
            Self::Fr => format!("Le rythme n'a pas été modifié : {reason}"),
        }
    }

    pub fn threats(self, threats: Option<u64>, scanned: u64) -> String {
        match (self, threats) {
            (Self::En, None) => "Malware: not searched by this analysis.".to_string(),
            (Self::Fr, None) => "Malwares : non recherchés par cette analyse.".to_string(),
            (Self::En, Some(0)) => format!("Malware: none found in {scanned} files."),
            (Self::Fr, Some(0)) => format!("Malwares : aucun trouvé dans {scanned} fichiers."),
            (Self::En, Some(found)) => format!("Malware: {found} suspect files out of {scanned}."),
            (Self::Fr, Some(found)) => {
                format!("Malwares : {found} fichiers suspects sur {scanned}.")
            }
        }
    }

    /// `fr` or `en`, as the engine names the languages of its rule labels.
    pub fn code(self) -> &'static str {
        self.pick("en", "fr")
    }

    pub fn cleaning_about(self) -> &'static str {
        self.pick(
            "The analysis lists what can go. You choose, you preview, then you confirm. Everything goes to the trash and can be put back.",
            "L'analyse liste ce qui peut partir. Vous choisissez, vous regardez l'aperçu, puis vous confirmez. Tout va à la corbeille et peut être remis.",
        )
    }

    pub fn nothing_found(self) -> &'static str {
        self.pick(
            "Nothing to clean was found.",
            "Rien à nettoyer n'a été trouvé.",
        )
    }

    pub fn category(self, category: &str) -> String {
        match category {
            "personal" => self.personal_files(),
            "large-file" => self.pick(
                "Large files · 50 MB or more",
                "Gros fichiers · 50 Mo ou plus",
            ),
            "app" => self.pick("Applications", "Applications"),
            "browser" => self.pick("Browsers", "Navigateurs"),
            "gaming" | "steam" => self.pick("Games", "Jeux"),
            "system" => self.pick("System", "Système"),
            "database" => self.pick("Databases", "Bases de données"),
            "gpu" => self.pick("Graphics caches", "Caches graphiques"),
            other => return other.to_string(),
        }
        .to_string()
    }

    pub fn items(self, count: usize) -> String {
        match (self, count) {
            (Self::En, 1) => "1 item".to_string(),
            (Self::Fr, 1) => "1 élément".to_string(),
            (Self::En, _) => format!("{count} items"),
            (Self::Fr, _) => format!("{count} éléments"),
        }
    }

    pub fn close_first(self, apps: &str) -> String {
        match self {
            Self::En => format!("Close {apps} first"),
            Self::Fr => format!("Fermez d'abord {apps}"),
        }
    }

    pub fn chosen(self, size: &str, count: usize) -> String {
        match self {
            Self::En => format!("Selected: {size} in {}", self.items(count)),
            Self::Fr => format!("Sélection : {size} en {}", self.items(count)),
        }
    }

    pub fn preview(self) -> &'static str {
        self.pick("Preview", "Aperçu")
    }

    pub fn to_trash(self) -> &'static str {
        self.pick("Move to the trash", "Mettre à la corbeille")
    }

    pub fn preview_first(self) -> &'static str {
        self.pick(
            "Look at the preview first: the button then acts on exactly what it showed.",
            "Regardez d'abord l'aperçu : le bouton agit ensuite exactement sur ce qu'il a montré.",
        )
    }

    pub fn working(self) -> &'static str {
        self.pick("Working…", "En cours…")
    }

    pub fn outcome(self, simulated: bool, done: usize, size: &str) -> String {
        let items = self.items(done);
        match (self, simulated) {
            (Self::En, true) => {
                format!("Preview: {items} would go to the trash, {size}. Nothing was moved.")
            }
            (Self::Fr, true) => {
                format!("Aperçu : {items} à mettre à la corbeille, {size}. Rien n'a été déplacé.")
            }
            (Self::En, false) => format!("Done: {items} moved to the trash, {size}."),
            (Self::Fr, false) => format!("Fait : {items} à la corbeille, {size}."),
        }
    }

    /// Why the engine kept an item, said plainly. An unknown code is shown
    /// as it is.
    pub fn kept(self, count: u64, reason: &str) -> String {
        let (kind, detail) = match reason.split_once(": ") {
            Some((kind, detail)) => (kind, Some(detail)),
            None => (reason, None),
        };
        let text = match kind {
            "app-open" => self.pick(
                "the app that uses it is open",
                "l'app qui l'utilise est ouverte",
            ),
            "app-unknown" => self.pick(
                "the app that uses it may be open",
                "l'app qui l'utilise est peut-être ouverte",
            ),
            "changed" => self.pick(
                "it changed since the preview",
                "il a changé depuis l'aperçu",
            ),
            "unreadable" => self.pick("it cannot be read", "il ne peut pas être lu"),
            "backup-failed" => self.pick(
                "the copy could not be made",
                "la copie n'a pas pu être faite",
            ),
            "source-busy" => self.pick("it is in use", "il est en cours d'utilisation"),
            "destination-exists" => self.pick(
                "the trash already holds that name",
                "la corbeille porte déjà ce nom",
            ),
            other => other,
        };
        let text = match detail {
            Some(detail) => format!("{text} ({detail})"),
            None => text.to_string(),
        };
        match self {
            Self::En => format!("Kept, {count}: {text}."),
            Self::Fr => format!("Gardé, {count} : {text}."),
        }
    }

    pub fn blocked(self) -> &'static str {
        self.pick(
            "Kept as a precaution: the app to close first is not known yet",
            "Gardé par prudence : l'app à fermer d'abord n'est pas encore connue",
        )
    }

    pub fn measuring(self) -> &'static str {
        self.pick("Measuring…", "Mesure en cours…")
    }

    pub fn processor(self) -> &'static str {
        self.pick("Processor", "Processeur")
    }

    pub fn memory(self) -> &'static str {
        self.pick("Memory", "Mémoire")
    }

    pub fn disk(self) -> &'static str {
        self.pick("Disk", "Disque")
    }

    pub fn network(self) -> &'static str {
        self.pick("Network", "Réseau")
    }

    pub fn cores(self, count: usize) -> String {
        match self {
            Self::En => format!("Processor, core by core ({count})"),
            Self::Fr => format!("Processeur, cœur par cœur ({count})"),
        }
    }

    pub fn busiest(self) -> &'static str {
        self.pick("What uses the most", "Ce qui consomme le plus")
    }

    pub fn column_processor(self) -> &'static str {
        self.pick("Processor", "Processeur")
    }

    pub fn percent(self, value: f32) -> String {
        match self {
            Self::En => format!("{value:.0}%"),
            Self::Fr => format!("{value:.0} %"),
        }
    }

    pub fn used_of(self, used: &str, total: &str) -> String {
        match self {
            Self::En => format!("{used} used of {total}"),
            Self::Fr => format!("{used} utilisés sur {total}"),
        }
    }

    pub fn free(self, amount: &str) -> String {
        match self {
            Self::En => format!("{amount} free"),
            Self::Fr => format!("{amount} libres"),
        }
    }

    pub fn swap(self, used: &str) -> String {
        match self {
            Self::En => format!("Swap: {used}"),
            Self::Fr => format!("Échange : {used}"),
        }
    }

    pub fn load(self, one: f64, five: f64, fifteen: f64) -> String {
        match self {
            Self::En => format!("Load {one:.2}  {five:.2}  {fifteen:.2}"),
            Self::Fr => format!("Charge {one:.2}  {five:.2}  {fifteen:.2}").replace('.', ","),
        }
    }

    pub fn rate(self, bytes_per_second: u64) -> String {
        format!("{}/s", self.size(bytes_per_second))
    }

    pub fn down(self) -> &'static str {
        self.pick("Received", "Reçu")
    }

    pub fn up(self) -> &'static str {
        self.pick("Sent", "Envoyé")
    }

    pub fn no_network(self) -> &'static str {
        self.pick("No active connection", "Aucune connexion active")
    }

    pub fn temperature(self) -> &'static str {
        self.pick("Temperature", "Température")
    }

    pub fn celsius(self, value: f32) -> String {
        format!("{value:.0} °C")
    }

    pub fn battery(self) -> &'static str {
        self.pick("Battery", "Batterie")
    }

    pub fn battery_detail(self, health: f32, cycles: Option<u32>) -> String {
        let health = self.percent(health);
        match (self, cycles) {
            (Self::En, Some(cycles)) => format!("Health {health}, {cycles} cycles"),
            (Self::Fr, Some(cycles)) => format!("Santé {health}, {cycles} cycles"),
            (Self::En, None) => format!("Health {health}"),
            (Self::Fr, None) => format!("Santé {health}"),
        }
    }

    pub fn graphics(self) -> &'static str {
        self.pick("Graphics", "Carte graphique")
    }

    pub fn not_reported(self) -> &'static str {
        self.pick(
            "Not reported by this computer",
            "Non fourni par cet ordinateur",
        )
    }

    pub fn analyse(self) -> &'static str {
        self.pick("Analyse", "Analyser")
    }

    pub fn analysing(self) -> &'static str {
        self.pick("Analysing…", "Analyse en cours…")
    }

    pub fn analyse_hint(self) -> &'static str {
        self.pick(
            "The analysis only looks. Nothing is removed.",
            "L'analyse regarde seulement. Rien n'est retiré.",
        )
    }

    pub fn last_title(self) -> &'static str {
        self.pick("Last analysis", "Dernière analyse")
    }

    pub fn found(self, items: u64, size: &str) -> String {
        match (self, items) {
            (Self::En, 0) => "Nothing to clean was found.".to_string(),
            (Self::Fr, 0) => "Rien à nettoyer n'a été trouvé.".to_string(),
            (Self::En, 1) => format!("1 item could be cleaned, {size}."),
            (Self::Fr, 1) => format!("1 élément peut être nettoyé, {size}."),
            (Self::En, _) => format!("{items} items could be cleaned, {size} in all."),
            (Self::Fr, _) => format!("{items} éléments peuvent être nettoyés, {size} en tout."),
        }
    }

    pub fn ago(self, seconds: u64) -> String {
        let (count, en, fr) = match seconds {
            0..=59 => return self.pick("Just now", "À l'instant").to_string(),
            60..=3_599 => (seconds / 60, "min", "min"),
            3_600..=86_399 => (seconds / 3_600, "h", "h"),
            _ => (seconds / 86_400, "d", "j"),
        };
        match self {
            Self::En => format!("{count} {en} ago"),
            Self::Fr => format!("Il y a {count} {fr}"),
        }
    }

    pub fn failed(self, reason: &str) -> String {
        match self {
            Self::En => format!("The analysis could not finish: {reason}"),
            Self::Fr => format!("L'analyse n'a pas pu se terminer : {reason}"),
        }
    }

    /// A size with one decimal under 10, in decimal units as the Finder
    /// shows them.
    pub fn ram_size(self, bytes: u64) -> String {
        self.scaled_size(bytes, 1024, 10)
    }
    pub fn size(self, bytes: u64) -> String {
        self.scaled_size(bytes, 1000, 10)
    }
    pub fn overview_size(self, bytes: u64) -> String {
        self.scaled_size(bytes, 1000, 100)
    }
    fn scaled_size(self, bytes: u64, base: u64, precision_until: u64) -> String {
        let units: [&str; 5] = match self {
            Self::En => ["B", "KB", "MB", "GB", "TB"],
            Self::Fr => ["o", "Ko", "Mo", "Go", "To"],
        };
        let mut scaled = bytes;
        let mut remainder = 0;
        let mut unit = 0;
        while scaled >= base && unit < units.len() - 1 {
            remainder = scaled % base;
            scaled /= base;
            unit += 1;
        }
        let decimal = match self {
            Self::En => '.',
            Self::Fr => ',',
        };
        if unit > 0 && scaled < precision_until {
            format!("{scaled}{decimal}{} {}", remainder * 10 / base, units[unit])
        } else {
            format!("{scaled} {}", units[unit])
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Lang;

    #[test]
    fn sizes_and_ages_read_like_the_system_shows_them() {
        assert_eq!(Lang::En.overview_size(12_400_000_000), "12.4 GB");
        assert_eq!(Lang::Fr.overview_size(12_400_000_000), "12,4 Go");
        assert_eq!(Lang::En.size(999), "999 B");
        assert_eq!(Lang::Fr.size(1_500), "1,5 Ko");
        assert_eq!(Lang::En.size(59_000_000_000), "59 GB");
        assert_eq!(Lang::Fr.size(4_250_000_000), "4,2 Go");
        assert_eq!(Lang::Fr.ago(30), "À l'instant");
        assert_eq!(Lang::En.ago(600), "10 min ago");
        assert_eq!(Lang::Fr.ago(7_200), "Il y a 2 h");
        assert_eq!(Lang::Fr.ago(200_000), "Il y a 2 j");
    }

    #[test]
    fn the_language_follows_the_settings_then_the_system() {
        assert!(Lang::choose(base::Language::Fr, Some("en_US")) == Lang::Fr);
        assert!(Lang::choose(base::Language::Auto, Some("fr_FR.UTF-8")) == Lang::Fr);
        assert!(Lang::choose(base::Language::Auto, None) == Lang::En);
    }
}
