use super::Lang;
macro_rules! copy {
    ($($name:ident: $en:literal, $fr:literal;)*) => {
        $(pub fn $name(self) -> &'static str { self.pick($en, $fr) })*
    }
}

impl Lang {
    copy! {
        stop_question: "Are you sure you want to stop the scan?", "Êtes-vous sûr de vouloir arrêter l’analyse ?";
        keep_scan: "Continue scanning", "Continuer l’analyse";
        stop_now: "Stop scan", "Arrêter l’analyse";
        stop_exit: "Stop and quit", "Arrêter et quitter";
        quit_effect: "All current scans will stop. Scheduled scans will resume when you next open the app.", "Les analyses en cours vont s’arrêter. Les analyses planifiées reprendront à la prochaine ouverture de l’app.";
        stop_effect: "The current scan will stop. Files will stay in place.", "L’analyse en cours va s’arrêter. Les fichiers resteront en place.";
        safe_wait: "Finishing the current operation before quitting…", "Fin de l’opération en cours avant de quitter…";
    }
    #[cfg(target_os = "macos")]
    pub fn product_action(self,quit:bool)->String {
        let verb=if quit {self.pick("Quit","Quitter")}else{self.pick("Open","Ouvrir")};
        format!("{verb} {}",base::PRODUCT.name)
    }
}
#[cfg(target_os="macos")]
impl Lang {
    copy! {
        menu_ready:"Ready", "Prêt";
        stay_menu:"Keep running in the menu bar", "Rester actif dans la barre de menus";
        stay_hint:"Closing the window or quitting from the Dock keeps the app running. Use Quit in the menu bar to stop it.", "Fermer la fenêtre ou quitter depuis le Dock laisse l’app active. Pour tout arrêter, choisissez Quitter dans la barre de menus.";
        desktop_title:"Window and menu bar", "Fenêtre et barre de menus";
        hide_dock:"Hide the Dock icon when the window is closed", "Masquer l’icône du Dock quand la fenêtre est fermée";
        menu_stats:"Show disk, memory and CPU in the menu", "Afficher le disque, la mémoire et le processeur dans le menu";
        desktop_error:"Unable to save these settings. Your previous choices are unchanged.", "Enregistrement impossible. Vos réglages précédents sont conservés.";
        menu_error:"The menu bar is unavailable. The window will stay accessible from the Dock.", "La barre de menus est indisponible. La fenêtre reste accessible depuis le Dock.";
        gate_error:"Could not change the scheduled scan state. Check access to the app’s data folder.", "Impossible de modifier l’état des analyses planifiées. Vérifiez l’accès au dossier de données de l’app.";
        scan_link:"Quick malware scan", "Analyse antivirus rapide";
    }
}
