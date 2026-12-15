# Prompt de reprise du projet Arkwren

Tu reprends le projet Arkwren, dans ce dossier (dépôt GitHub `Soflutionltd/arkwren`, branche `wip/squelette`).
C'est un nettoyeur de disque et un antimalware écrit 100 % en Rust, interface en gpui 0.3.0.

## À lire d'abord, dans cet ordre

1. `AGENTS.md` : règles non négociables (licences GPL interdites, sûreté des données, 0 avertissement, pas de
   `#[allow]`, pas de `unwrap()` hors tests, `unsafe` seulement dans `crates/platform`, commandes externes en chemin
   absolu sans shell). Tu les respectes toutes.
2. `ETAT.md` : où en est chaque étape. Tu le mets à jour à chaque sous-étape finie.
3. `PROMPT.md` : le plan complet du produit.
4. `docs/cli.md`, `docs/service.md` : ce que le moteur sait déjà faire.

## Ce qui est fait

- Moteur `crates/base` : analyse par règles, plan signé, exécution vers corbeille ou coffre, historique, restauration,
  doublons, apps, désinstallation, santé du système, entretien, scan récurrent (macOS, agent launchd).
- Antimalware `crates/security` (YARA-X, paquet de règles signé). Service `crates/service` (Mac). CLI `crates/cli`.
- L'interface `crates/ui` propose Accueil, Nettoyage, Applications, Sécurité et Réglages.
- Sur Mac, la barre de menus garde l'app active à la fermeture de la fenêtre. « Quitter » suspend
  les analyses planifiées jusqu'à la prochaine ouverture. L'arrêt d'une analyse demande confirmation.
- La préparation des mises à jour signées depuis GitHub est décrite dans `docs/mises-a-jour.md`.
  Le canal de diffusion n'est pas activé. Arkwren utilise PolyForm Strict 1.0.0 avec exception de contribution.
  Lire `LICENSE`, `LICENSE-ADDITIONAL-PERMISSIONS.md`, `CONTRIBUTING.md` et `CLA.md` avant de contribuer.
  La consultation publique du code ne vaut pas autorisation de publier une version de l'application.
- L'écran **Sécurité** permet l'analyse rapide ou ciblée, l'examen des
  règles qui signalent chaque fichier, la quarantaine chiffrée après aperçu et confirmation, la restauration
  et la consultation des éléments de démarrage. Voir les essais et limites dans `ETAT.md`, étape 7.4.
- L'écran **Applications** sur Mac montre les tailles et permet de désinstaller une app puis d'examiner
  les fichiers résiduels. Chaque opération a son aperçu et sa confirmation. Voir `ETAT.md`, étape 7.5.

## Ce qui reste à faire, dans cet ordre

1. Faire valider **Applications**, les **Réglages** et la barre de menus par Antoine.
2. Écran **Fichiers** : gros fichiers, doublons (le moteur le fait), même schéma aperçu puis confirmation.
3. Écran **Performance** : tâches d'entretien proposées par le moteur (`run_admin_maintenance`, entretien utilisateur).
4. Écran **Historique** et écran **Activité** : historique des actions avec restauration, cumul de l'espace gagné,
   nombre de recherches de malwares, dernière analyse.
5. Scan récurrent sur Linux (minuterie systemd utilisateur) et Windows (planificateur de tâches) ; la désinstallation
   d'Arkwren doit retirer l'agent de scan.
6. Retirer l'ancien squelette Tauri et Svelte (`crates/app`) et son job CI, une fois l'interface gpui validée.
7. Étape 6.2 restante : transport Linux, tube nommé Windows, enregistrement du service (`SMAppService`).
8. Étape 8 : vérifier le canal de mise à jour sur une version signée et préparer la diffusion. **Ne rien publier, signer, notariser ni rendre public
   sans l'accord explicite d'Antoine.**

## Règles de travail

- Aucune logique métier dans `crates/ui` : chaque écran appelle une fonction de `crates/base` ou `crates/security`.
- Seuls `act.rs` et `internal_files.rs` de `crates/base` écrivent, déplacent ou suppriment. Jamais de suppression sans
  aperçu puis confirmation portant sur exactement la même sélection.
- Les essais ne touchent jamais le vrai dossier personnel : dossier temporaire, `HOME` simulé.
- Avant chaque commit, tout doit passer :
  `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo clippy -p base --all-targets --target x86_64-unknown-linux-gnu -- -D warnings`,
  `cargo clippy -p service -p cli --all-targets --features service/dev -- -D warnings`,
  `cargo test --workspace`, `cargo test -p service --features dev`,
  `cargo run -p xtask -- check-deletions` (et `check-unsafe`, `check-vendor`, `check-rules`, `check-product`),
  `cargo deny check all`.
- Un commit par changement, format `type(scope): description` en anglais, poussé sur `wip/squelette`.
- Toute dépendance nouvelle : licence permissive (jamais GPL, LGPL, AGPL) et une ligne dans `THIRD_PARTY_NOTICES.md`
  dans le même commit.
- Pour voir l'app : `cargo run -p ui -- --appearance light` avec `HOME` pointé vers un dossier d'essai. macOS ne
  redessine pas une fenêtre cachée : la garder au premier plan pour la capturer.
- Le dossier `target/debug` grossit vite (70 Go) : surveiller l'espace disque.
- Tout ce qu'Antoine lit est en français, court, sans tiret cadratin, avec une partie « Risques » et « Mon avis ».
