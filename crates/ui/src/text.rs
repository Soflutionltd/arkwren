//! Every sentence the interface shows, in English and French.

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

    pub fn coming(self) -> &'static str {
        self.pick("Later", "Plus tard")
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

    pub fn free_disk(self) -> &'static str {
        self.pick("Free disk space", "Espace disque libre")
    }

    pub fn free_memory(self) -> &'static str {
        self.pick("Free memory", "Mémoire libre")
    }

    pub fn of(self, total: &str) -> String {
        match self {
            Self::En => format!("of {total}"),
            Self::Fr => format!("sur {total}"),
        }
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

    pub fn never(self) -> &'static str {
        self.pick("No analysis yet.", "Aucune analyse pour l'instant.")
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
    pub fn size(self, bytes: u64) -> String {
        let units: [&str; 5] = match self {
            Self::En => ["B", "KB", "MB", "GB", "TB"],
            Self::Fr => ["o", "Ko", "Mo", "Go", "To"],
        };
        let mut scaled = bytes;
        let mut remainder = 0;
        let mut unit = 0;
        while scaled >= 1000 && unit < units.len() - 1 {
            remainder = scaled % 1000;
            scaled /= 1000;
            unit += 1;
        }
        let decimal = match self {
            Self::En => '.',
            Self::Fr => ',',
        };
        if unit > 0 && scaled < 10 {
            format!("{scaled}{decimal}{} {}", remainder / 100, units[unit])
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
