use super::Lang;
macro_rules! copy {
    ($($name:ident: $en:literal, $fr:literal;)*) => {
        $(pub fn $name(self) -> &'static str { self.pick($en, $fr) })*
    }
}

impl Lang {
    copy! {
        desktop_error:"Unable to save these settings. Your previous choices are unchanged.", "Enregistrement impossible. Vos réglages précédents sont conservés.";
        rule_title: "Detection rules", "Règles de détection";
        rule_toggle: "Automatically download signed rules", "Télécharger automatiquement les règles signées";
        rule_privacy: "When enabled, Arkwren checks GitHub at startup and every six hours. Scans stay on this device.", "Une fois l’option activée, Arkwren consulte GitHub au démarrage puis toutes les six heures. L’analyse reste sur cet appareil.";
        stop_many: "Are you sure you want to stop all scans?", "Êtes-vous sûr de vouloir arrêter toutes les analyses ?";
        stop_question: "Are you sure you want to stop the scan?", "Êtes-vous sûr de vouloir arrêter l’analyse ?";
        keep_many: "Continue all scans", "Continuer les analyses";
        keep_scan: "Continue scanning", "Continuer l’analyse";
        stop_now: "Stop scan", "Arrêter l’analyse";
        stop_exit: "Stop and quit", "Arrêter et quitter";
        quit_many: "All current scans will stop. Scheduled scans will resume when you next open the app.", "Les analyses en cours vont s’arrêter. Les analyses planifiées reprendront à la prochaine ouverture de l’app.";
        quit_effect: "This scan will stop. Scheduled scans will resume when you next open the app.", "L’analyse en cours va s’arrêter. Les analyses planifiées reprendront à la prochaine ouverture de l’app.";
        stop_effect: "The current scan will stop. Files will stay in place.", "L’analyse en cours va s’arrêter. Les fichiers resteront en place.";
        safe_wait: "Finishing the current operation before quitting…", "Fin de l’opération en cours avant de quitter…";
    }
    #[cfg(target_os = "macos")]
    pub fn product_action(self, quit: bool) -> String {
        let verb = if quit {
            self.pick("Quit", "Quitter")
        } else {
            self.pick("Open", "Ouvrir")
        };
        format!("{verb} {}", base::PRODUCT.name)
    }
}
#[cfg(target_os = "macos")]
impl Lang {
    copy! {
        charging:"Charging", "En charge";
        unplugged:"On battery", "Sur batterie";
        release_memory:"Free up memory", "Libérer de la mémoire";
        pick_app:"Choose an app to quit. Memory usage is an estimate.", "Choisissez une application à fermer. La mémoire affichée est une estimation.";
        quit_safe:"Save your work before quitting this app.", "Enregistrez votre travail avant de quitter cette application.";
        quit_now:"Quit this app", "Quitter cette application";
        no_app:"No eligible apps", "Aucune application à proposer";
        sent_quit:"Quit requested. Check available memory after the app closes.", "Fermeture demandée. Vérifiez la mémoire disponible après la fermeture.";
        refused_quit:"Unable to request a normal quit.", "Impossible de demander une fermeture normale.";
        updates:"Application updates","Mises à jour de l’application";
        update_toggle:"Check GitHub and download signed updates automatically","Rechercher et télécharger automatiquement les mises à jour signées sur GitHub";
        restart_toggle:"Install and restart silently when the window is closed","Installer et redémarrer discrètement quand la fenêtre est fermée";
        update_hint:"Checks on launch and every six hours. Installation waits until all work and reviews are finished.","Vérification au démarrage puis toutes les six heures. L’installation attend la fin des opérations et des confirmations.";
        no_channel:"This build has no release key or signing team configured. No network request will be sent.","Cette version ne dispose pas de la clé ou de l’équipe de signature requise. Aucune requête réseau ne sera envoyée.";
        update_checking:"Checking for a signed update…","Recherche d’une mise à jour signée…";
        update_current:"Up to date","À jour";
        update_ready:"Ready to install","Prête à installer";
        update_install:"Hide and install when idle","Masquer et installer dès que possible";
        update_pending:"Waiting for current work or review to finish","En attente de la fin des opérations ou des confirmations";
        update_invalid:"Update refused. The package or its signature is invalid.","Mise à jour refusée. Le paquet ou sa signature est invalide.";
        update_network:"GitHub release unavailable. The app will try again later.","Version GitHub indisponible. Un nouvel essai aura lieu plus tard.";
        update_failed:"Installation failed. The previous version is still in place.","Installation impossible. La version précédente est toujours en place.";
        recovery_failed:"Restart failed and the previous version could not be restored. Both versions have been retained.","Échec du redémarrage et de la restauration. Les deux versions sont conservées.";
        dock_error:"Dock quit handling is unavailable. Use this menu to quit.", "La commande Quitter du Dock ne peut pas être gérée. Quittez depuis ce menu.";
        close_window:"Close Window", "Fermer la fenêtre";
        menu_ready:"Ready", "Prêt";
        stay_menu:"Keep running in the menu bar", "Rester actif dans la barre de menus";
        stay_hint:"Closing the window or quitting from the Dock keeps the app running. Use Quit in the menu bar to stop it.", "Fermer la fenêtre ou quitter depuis le Dock laisse l’app active. Pour tout arrêter, choisissez Quitter dans la barre de menus.";
        desktop_title:"Window and menu bar", "Fenêtre et barre de menus";
        hide_dock:"Hide the Dock icon when the window is closed", "Masquer l’icône du Dock quand la fenêtre est fermée";
        menu_stats:"Show live statistics in the menu bar panel", "Afficher les statistiques en direct dans le volet de la barre des menus";


        menu_error:"The menu bar is unavailable. The window will stay accessible from the Dock.", "La barre de menus est indisponible. La fenêtre reste accessible depuis le Dock.";
        gate_error:"Could not change the scheduled scan state. Check access to the app’s data folder.", "Impossible de modifier l’état des analyses planifiées. Vérifiez l’accès au dossier de données de l’app.";

    }
}

impl Lang {
    pub fn rule_status(self, status: security::updates::Status) -> String {
        use security::updates::Status::*;
        match status {
            Disabled => self
                .pick(
                    "Automatic rule updates are off.",
                    "Mise à jour automatique des règles désactivée.",
                )
                .into(),
            Unconfigured => self
                .pick(
                    "Local rules only. No update key configured.",
                    "Règles locales uniquement. Clé de mise à jour non configurée.",
                )
                .into(),
            Checking => self
                .pick("Checking for new rules…", "Recherche de nouvelles règles…")
                .into(),
            Offline => self
                .pick(
                    "Download unavailable. Local rules unchanged.",
                    "Téléchargement indisponible. Les règles locales restent inchangées.",
                )
                .into(),
            Rejected => self
                .pick(
                    "Rule pack rejected. Local rules unchanged.",
                    "Paquet de règles refusé. Les règles locales restent inchangées.",
                )
                .into(),
            Storage => self
                .pick(
                    "Unable to save the rule pack.",
                    "Impossible d’enregistrer les règles.",
                )
                .into(),
            Installed(v) => format!(
                "{} · v{v}",
                self.pick(
                    "Rules installed for the next scan",
                    "Règles installées pour la prochaine analyse"
                )
            ),
            Current(v) => format!("{} · v{v}", self.pick("Rules up to date", "Règles à jour")),
        }
    }
}

#[cfg(target_os = "macos")]
impl Lang {
    copy! {
        panel_cpu:"CPU", "Processeur (CPU)";
        panel_disk:"Storage", "Stockage";
        panel_processes:"Top memory users", "Les plus gourmands en mémoire";
    }
}
