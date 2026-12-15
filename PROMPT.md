# Mission : construire une suite de nettoyage et de sécurité en Rust

Tu es l'ingénieur principal du projet. Tu construis, étape par étape, une application de bureau pour
Windows, macOS et Linux qui nettoie l'ordinateur et cherche les malwares. L'étude préalable est terminée :
elle est jointe et tu n'as pas à la refaire. Ce document est le plan de construction complet.

Éditeur : Soflution. Décideur : Antoine, qui n'est pas développeur Rust. Tu lui parles en français simple.

---

## 1. Le produit en une phrase

« Le nettoyeur qui ne supprime rien définitivement sans te le dire, et qui scanne les malwares. »

Ce qui le différencie, dans l'ordre d'importance :

1. **Réversibilité** : corbeille ou sauvegarde restaurable par défaut, aperçu strictement lié à l'exécution.
2. **Sécurité réelle** : scan de malwares qui ouvre les archives, quarantaine chiffrée, inventaire de ce qui
   se lance tout seul sur la machine, comparé au scan précédent.
3. **Confiance** : code consultable selon `LICENSE`, aucune télémétrie, aucun accès réseau par défaut, chaîne de publication publique.

La vitesse est une exigence, pas l'argument principal : un concurrent en Rust, MangoDisk, existe déjà.
Ne jamais écrire dans un texte du produit « protection en temps réel », « antivirus complet », « protège contre
tous les virus » ni « le seul ». Le terme juste est « scanner de malwares à la demande et planifié ».

**Nom provisoire : Arkwren.** Il n'est pas validé et les marques n'ont pas été vérifiées. Le nom affiché,
l'identifiant d'application et les noms de dossiers de données viennent d'un seul endroit du code, pour pouvoir
changer de nom en un commit. Les crates portent des noms neutres. Ne réserve rien.

---

## 2. Documents joints et ordre de priorité

| Document | Contenu | Quand le lire |
|---|---|---|
| `AGENTS.md` | Règles permanentes | Toujours |
| `etude/ETUDE.md` | Synthèse de l'étude | En entier à l'étape 0 |
| `etude/notes/kudu.md` | Format de règles JSON (section 3), bugs à ne pas reproduire (section 6), licence | Étape 2 |
| `etude/notes/mole.md` | Garde-fous (section 3), moteur d'analyse (section 4) | Étapes 2 et 4 |
| `etude/notes/mangodisk.md` | Comparaison des formats de règles (section 3), faiblesses (section 8) | Étape 2 |
| `etude/notes/macsai.md` | Doublons, désinstallation, moniteur (section 4), licence (section 8) | Étape 4 |
| `etude/notes/mesures.md`, `mesures-mangodisk.md` | Mesures de parcours disque | Étape 4 |
| `etude/notes/av-clamav.md` | Ouverture des conteneurs (section 8) | Étape 5 |
| `etude/notes/av-outils.md` | 20 catégories de persistance macOS (section 2.3) | Étape 5 |
| `etude/notes/av-signatures.md` | Sources de règles et licences | Étape 5 |
| `etude/notes/av-mesures.md` | Mesures des moteurs de scan | Étape 5 |
| `etude/notes/limites.md` | Limites de chaque système, avec sources | Étapes 5, 6 et 8 |
| `etude/notes/noms.md` | Noms proposés | Si Antoine en parle |
| `etude/outils/gen_tree.py` | Générateur de 500 000 fichiers de test | Étape 4 |

En cas de contradiction : `AGENTS.md`, puis ce document, puis `ETUDE.md`, puis les notes. Exemple connu :
`limites.md` conseille d'éviter les règles Elastic, `ETUDE.md` a corrigé ce point après relecture de la licence.

Les crédits sont limités : ne lis que les sections utiles à l'étape en cours, n'affiche pas de longs fichiers
et ne lance pas plusieurs agents en parallèle.

Les notes datent du 24 et 25 novembre 2026. Les versions citées sont des repères : revérifie à la source avant
d'ajouter une dépendance.

---

## 3. Méthode de travail

1. **Une étape à la fois.** Au début de chaque étape : un plan court (constat, ce qui change, ce que ça rapporte,
   risques, ton avis), puis tu attends le « go » d'Antoine.
2. **Petites sous-étapes** (2.1, 2.2...). Chacune se termine par : code, tests, vérifications à zéro
   avertissement, commit, mise à jour de `ETAT.md`.
3. **À la fin de chaque étape** : compte rendu court avec ce qui marche, la preuve (commande et résultat), ce qui
   n'est pas fait ou pas vérifié, les risques, ton avis. Puis tu t'arrêtes.
4. **`ETAT.md`** permet à un autre assistant de reprendre sans toi si les crédits s'épuisent. Il contient : étape
   en cours, sous-étapes finies avec leur commit, décisions prises et pourquoi, questions ouvertes, prochaine
   action précise, commandes de vérification. Il est à jour à chaque commit.
5. Si les crédits baissent, termine la sous-étape en cours, commite, mets `ETAT.md` à jour. Ne commence jamais une
   sous-étape que tu risques de laisser à moitié.

---

## 4. Décisions déjà prises (ne pas les rouvrir)

- Rust pour tout le moteur, avec une fine couche Swift ou `objc2` sur macOS là où Apple l'impose.
- Espace de travail Cargo avec cinq crates : `core`, `security`, `service`, `cli`, `app`.
- Interface : gpui (bibliothèque d'interface de Zed, Apache-2.0), 100 % Rust. Décision d'Antoine du 2026-12-14 :
  aucune ligne de code écrite par nous dans un autre langage que Rust. Plan B si gpui bloque : iced (MIT).
- PolyForm Strict 1.0.0 avec exception de contribution, « Copyright (c) 2026 Soflution ».
  Les licences des tiers restent applicables. Voir `LICENSE`, `LICENSE-ADDITIONAL-PERMISSIONS.md`,
  `CONTRIBUTING.md` et `CLA.md`.
- Moteur de motifs : **YARA-X (BSD-3), copié dans le dépôt, non modifié**, avec sa licence et une vérification
  automatique des nouvelles versions.
- Aucune licence de signatures payante au départ. Le taux de détection réel sera mesuré plus tard dans une
  machine virtuelle isolée, par quelqu'un d'autre. **Ne télécharge jamais de vrai malware.**
- Distribution directe seulement. Mac App Store et Flatpak sont exclus : ils sont incompatibles.
- Systèmes visés (à confirmer à l'étape 0) : macOS 13 et plus (arm64 et x86_64), Windows 11 et Windows 10 22H2
  (x86_64), Linux avec systemd en deb et rpm (x86_64). Pas de mobile.

**Exclu de la v1, à ne pas ajouter même si c'est facile :** protection en temps réel, nettoyeur de registre,
broyeur de fichiers, amincissement d'apps et retrait de langues, Touch ID pour sudo, mise à jour des apps tierces
(rapport seulement), retrait des apps préinstallées de Windows, pare-feu, pilotes, agent cloud, IA, bases de
signatures ClamAV.

---

## 5. Architecture

```
arkwren/
  Cargo.toml  rust-toolchain.toml  deny.toml  LICENSE  README.md
  THIRD_PARTY_NOTICES.md  AGENTS.md  PROMPT.md  ETAT.md
  crates/
    core/        sûreté, règles, plans, journal, corbeille, parcours disque, apps, démarrage, moniteur
    security/    YARA-X, ouverture des archives, index de hachages, persistance, quarantaine
    service/     service privilégié et planifié, protocole de communication
    cli/         ligne de commande
    app/         interface gpui (Rust)
  rules/
    schema/      JSON Schema
    darwin/  windows/  linux/  projects/
  signatures/    sources retenues, filtre de licences, compilation du paquet
  vendor/yara-x/ copie non modifiée
  xtask/         tâches internes : import des règles Kudu, contrôles, génération
  fuzz/
  docs/
```

Règles de dépendance : `security` dépend de `core` ; `service`, `cli` et `app` dépendent de `core` et `security` ;
`core` ne dépend d'aucun autre. `app` ne contient que de l'affichage et des appels étroits vers `base` et `security`.

`docs/etude/` contient l'étude et reste **ignoré par git** : c'est un document interne qui critique des
concurrents, il ne doit pas être publié.

### Types centraux de `core` (indicatifs, à affiner dans le plan de l'étape 2)

```rust
pub enum RiskLevel { Regenerable, Recoverable, UserData }

pub enum Disposal {
    Trash,            // system trash
    Vault,            // restorable backup, for items the system trash cannot hold
    Permanent,        // only on explicit user request, per category
    NativeTool,       // docker prune, brew cleanup: not restorable, says so
}

pub struct Candidate {
    pub id: CandidateId,
    pub path: PathBuf,
    pub identity: FileIdentity,   // device + inode, or volume serial + file index
    pub allocated_bytes: u64,
    pub modified: SystemTime,
    pub rule: RuleId,
    pub risk: RiskLevel,
    pub reason: ReasonCode,       // translated by the UI
}

pub struct Plan {
    pub id: PlanId,
    pub created_at: SystemTime,
    pub expires_at: SystemTime,
    pub candidates: Vec<Candidate>,
    pub digest: [u8; 32],         // BLAKE3 over the ordered content
}

pub enum ExecutionMode { Simulate, Apply(ConfirmationToken) }

pub fn execute(plan: &Plan, selection: &[CandidateId], mode: ExecutionMode)
    -> Result<Receipt, ExecutionError>;
```

Le `ConfirmationToken` est lié à l'empreinte du plan **et** à la sélection exacte. Il expire, ne sert qu'une fois,
et ne peut pas être fabriqué par l'interface. L'interface n'envoie que des identifiants, **jamais un chemin**.

---

## 6. Sûreté : le cœur du produit

À écrire avant toute fonction de nettoyage. Chaque point a ses tests.

### 6.1 Une seule porte de suppression

Une seule fonction de `core` peut supprimer, déplacer ou renommer un fichier de l'utilisateur ou du système. Un
contrôle en CI (`xtask check-deletions`) refuse `remove_file`, `remove_dir`, `remove_dir_all`, `rename` et leurs
équivalents partout ailleurs, sauf pour les fichiers internes de l'application dans un module identifié.

### 6.2 Contrôles d'un chemin

Chacun peut refuser, aucun ne peut accorder un droit refusé par un autre :

1. Chemin non vide, absolu, sans octet nul ni caractère de contrôle, sans composant `..`. Sous Windows : refus des
   préfixes de périphérique et des racines de partage réseau.
2. **Liste blanche de périmètre** : le chemin doit être sous une racine déclarée par la règle qui le propose.
3. Liste de refus : racine, dossiers système de chaque OS, dossier personnel lui-même, et racines nues
   (Applications, Library, Users, Volumes, Documents, Bureau, Program Files...).
4. Données sensibles toujours refusées au nettoyage automatique : trousseaux, gestionnaires de mots de passe, clés
   SSH et GPG, identifiants cloud, portefeuilles, photothèques, bases de messagerie, dépôts git, dossiers
   synchronisés dans le cloud, sauvegardes.
5. Liens symboliques et points d'analyse Windows : jamais suivis. Si un ancêtre est un lien, on résout et on rejoue
   les refus. La résolution ne peut que refuser, jamais autoriser.
6. Jamais de passage d'un système de fichiers à un autre, au scan **et** à la suppression.
7. Fichiers cloud non téléchargés : ignorés, jamais déclenchés.
8. Exclusions de l'utilisateur. Fichier d'exclusions illisible : on s'arrête, on ne l'ignore pas.

Écris ces listes à partir des documentations officielles d'Apple, de Microsoft et de la FHS, jamais depuis un
projet GPL.

### 6.3 Juste avant d'agir

Pour chaque élément, au dernier moment : même identité physique, même type, même date et même taille (pour un
dossier : aucun fichier plus récent que le scan), application concernée fermée si la règle l'exige, contrôles du
6.2 rejoués. Travailler par descripteur de dossier (`openat`, `fstatat`, `renameat` avec refus des liens, ou
l'équivalent Windows par handle) pour réduire la fenêtre entre contrôle et action. Au moindre écart : élément
conservé, raison écrite dans le reçu. Les autres éléments continuent.

### 6.4 Destination

- Par défaut : corbeille du système, en vérifiant ensuite que l'élément y est bien.
- Élément que la corbeille ne peut pas recevoir (droits administrateur, autre volume sans corbeille) : coffre
  restaurable daté, avec manifeste, droits et propriétaire d'origine. Coffre impossible : on ne supprime pas.
- Suppression définitive : seulement sur demande explicite, par catégorie, avec une seconde confirmation.
- **Exceptions à la réversibilité, à faire valider par Antoine à l'étape 2** : vider la corbeille et appeler
  un outil natif (`docker builder prune`, `brew cleanup`, `pnpm store prune`...). Ces actions sont irréversibles
  par nature. Elles sont désélectionnées, marquées « non restaurable » et confirmées à part.

**Point de produit à trancher par Antoine à l'étape 2 :** un fichier mis à la corbeille ne libère pas l'espace tant
qu'elle n'est pas vidée. Présente au moins ces options, avec ta recommandation :
A. corbeille du système, avec affichage séparé « déplacé » et « réellement libéré », et un bouton qui ne vide que ce
que l'application y a mis ;
B. coffre interne avec suppression automatique après un délai réglable ;
C. A pour les données récupérables, suppression définitive proposée pour les caches purement régénérables.

### 6.5 Simulation, confirmation, journal

- Premier lancement en simulation, dans l'application comme en ligne de commande. La désactiver est un geste
  explicite.
- Simulation et exécution utilisent le même code et le même plan ; seule la dernière action change.
- Journal local des actions : date, règle, chemin, taille, destination, résultat, raison d'un refus. Caractères de
  contrôle échappés, rotation, durée de conservation réglable, effaçable par l'utilisateur.
- Restauration depuis le journal. Elle n'écrase jamais un fichier existant.

### 6.6 Bugs réels relevés ailleurs, à couvrir par un test chez nous

- Une commande de vérification qui échoue n'est jamais prise pour « désinstallé » ou « absent ».
- Une variable vide ne fait jamais retomber un chemin sur son parent.
- Une correspondance de nom trop courte ou trop large ne rattache pas les fichiers d'une autre app ou version.
- Une règle qui vise `Mono` ne touche pas le moteur d'un jeu Unity.
- Une sauvegarde qui échoue annule l'action qu'elle devait protéger.
- Un disque débranché ne rend pas ses fichiers « orphelins ».
- Un réglage absent ou mal typé vaut refus, jamais autorisation.
- Un montage imbriqué dans un dossier à supprimer bloque la suppression.

---

## 7. Règles de nettoyage

Format JSON, une règle par fichier, validé par JSON Schema en CI **et** embarqué dans le binaire après validation à
la compilation : une règle invalide empêche de compiler.

Point de départ : règles de Kudu (MIT), `github.com/adventdevinc/kudu`, commit `4fb0dbdc51f65362b966d327c781dd2a874e0f00`. Écris `xtask import-kudu`
qui les convertit dans notre format. Le résultat est relu, pas pris tel quel.

Exemple indicatif :

```json
{
  "$schema": "../../schema/rule.schema.json",
  "schemaVersion": 1,
  "id": "darwin.dev.xcode-derived-data",
  "revision": 1,
  "platform": "darwin",
  "category": "developer",
  "risk": "regenerable",
  "preselected": true,
  "roots": ["${HOME}/Library/Developer/Xcode/DerivedData"],
  "match": { "kind": "children", "minAgeDays": 7 },
  "applicability": { "anyOf": [{ "rootExists": true }] },
  "requiresClosed": ["com.apple.dt.Xcode"],
  "elevation": "none",
  "action": { "kind": "remove" },
  "evidence": {
    "status": "verified",
    "rationale": "Build products and indexes, recreated by Xcode on the next build.",
    "references": ["https://developer.apple.com/documentation/..."],
    "verifiedOn": "2026-12-11",
    "verifiedPlatform": "macOS 27"
  },
  "origin": "soflution"
}
```

Exigences :

- **Variables contrôlées** en tête de chemin, aucun chemin absolu libre. `XDG_CONFIG_HOME`, `XDG_CACHE_HOME` et
  `XDG_DATA_HOME` respectées sous Linux. Variable absente ou vide : règle inapplicable.
- **Risque explicite** : `regenerable`, `recoverable`, `userData`. Seul `regenerable` avec preuve `verified` peut
  être présélectionné.
- **Preuve** : `candidate`, `verified`, `deprecated`. Une règle importée arrive en `candidate`, donc jamais
  présélectionnée. Elle ne passe en `verified` qu'avec une source officielle que tu as réellement lue. N'invente
  jamais une référence : sans source, elle reste `candidate`.
- **Aucun sens caché dans un libellé** (défaut de Kudu) : chaque comportement a son champ.
- **Recouvrements** entre règles rejetés à la compilation. À l'exécution, une règle non sélectionnée protège ses
  fichiers contre une règle parente.
- **Fraîcheur** : les fichiers modifiés depuis moins de 60 minutes sont conservés, en plus de l'âge propre à la
  règle.
- **Textes hors des règles** : noms et descriptions dans les fichiers de langue, indexés par `id`.
- Les formats spécialisés de Kudu pour les navigateurs (profils Chromium, forks Firefox) et les bases sont gardés
  comme types distincts.

**Tests automatiques pour chaque règle, sans exception**, sur les 3 systèmes : un banc générique crée dans un
dossier temporaire une arborescence qui doit correspondre et une qui ne doit pas (voisin au nom proche, fichier
récent, lien symbolique, dossier parent), puis vérifie l'aperçu, la simulation, l'exécution et la restauration.
Ajouter une règle sans cas de test fait échouer la CI.

---

## 8. Étapes de construction

### Étape 0 : prise en main (aucun code)

1. Lire `AGENTS.md`, ce document, `ETUDE.md`.
2. Vérifier les outils présents sur la machine et les versions actuelles : Rust, Tauri 2, Svelte 5, Tailwind 4,
   YARA-X, et les crates pressenties. YARA-X 1.24.0 demande Rust 1.95 au moins. Ne rien mettre à jour globalement
   sans accord.
3. Rendre : le plan de l'étape 1, ce qui te paraît faux ou dépassé dans ce document, et les décisions à prendre
   (nom provisoire accepté ou non, systèmes visés, création du dépôt privé).

**Arrêt : attendre le « go ».**

### Étape 1 : squelette

- Créer `~/Cursor/App/arkwren`, y copier `AGENTS.md`, `PROMPT.md`, et l'étude dans `docs/etude/` (ignorée par git).
- Espace de travail, cinq crates qui compilent, `xtask`, `rust-toolchain.toml`, licence, README, `ETAT.md`.
- `THIRD_PARTY_NOTICES.md` avec les textes exacts des licences de Kudu, Mac Sai et YARA-X, uniquement pour ce qui est
  réellement repris, au moment où c'est repris.
- `cargo deny` (licences, failles, sources) et détection de secrets.
- GitHub Actions sur macOS, Windows et Linux : format, clippy, tests, `cargo deny`, interface. Actions épinglées par
  empreinte de commit, droits minimaux, aucun secret.
- Dépôt `Soflutionltd/arkwren` public sous PolyForm Strict 1.0.0 avec exception de contribution.

**Fini quand** : la CI est verte sur les 3 systèmes et un avertissement volontaire la fait échouer (essai montré,
puis retiré).

### Étape 2 : sûreté, règles, plans

- 2.1 Types, variables, contrôles de chemin (section 6.2), tests par propriétés (`proptest`) et fuzzing.
- 2.2 Format de règles, schéma, validation à la compilation, import Kudu, rejet des recouvrements.
- 2.3 Scan des règles et construction du plan.
- 2.4 Exécution, corbeille, coffre, reçus, journal, restauration.
- 2.5 Banc de test générique pour toutes les règles.

**Fini quand** :
- un corpus d'au moins 150 chemins dangereux, écrit par toi et réparti sur les 3 systèmes, est refusé à 100 % ;
- aucun test ne peut sortir du dossier temporaire, et un essai volontaire échoue ;
- un fichier modifié, remplacé par un lien ou déplacé entre l'aperçu et l'exécution est conservé ;
- tout ce qui est supprimé dans les tests est restauré à l'identique (contenu, droits, dates) ;
- un jeton périmé, réutilisé ou d'un autre plan est refusé ;
- `xtask check-deletions` bloque une suppression ajoutée ailleurs.

**Arrêt obligatoire.** Antoine fera relire cette étape par un autre assistant avant la suite : c'est la partie qui
peut faire perdre des données.

### Étape 3 : ligne de commande

- Commandes : `scan`, `clean`, `restore`, `history`, `rules list`, `rules show`, `config`.
- `clean` simule par défaut. L'action réelle demande `--apply` **et** une confirmation tapée. Hors terminal, elle
  exige `--apply --plan <id> --yes`, donc un plan déjà affiché. Une lecture vide ou en erreur vaut « non ».
- Sortie lisible, et `--json` au format versionné et documenté. Codes de sortie documentés. Français et anglais.
- Interruption propre : Ctrl+C termine l'élément en cours et écrit le reçu.

**Fini quand** : des tests de bout en bout couvrent simulation, exécution, restauration et interruption sur les 3
systèmes, dans un `HOME` temporaire. À ce stade le produit est utilisable.

### Étape 4 : le reste de `core`

- **4.1 Parcours disque.** macOS : `getattrlistbulk` en parallèle. Linux : `statx` en parallèle. Windows : l'API qui
  donne la taille réellement allouée, sans exiger les droits administrateur. Partir de `dua-cli` (MIT) si son code
  s'y prête, avec sa mention. Taille allouée, liens physiques comptés une fois (Windows compris), clones APFS
  signalés, fichiers creux justes, montages non traversés. Agrégats par dossier, pas d'arbre complet des fichiers.
  Annulation et progression.
- **4.2 Carte du disque, gros et vieux fichiers.** Index enregistré sur disque pour comparer deux scans.
- **4.3 Doublons.** Taille, retrait des liens physiques, BLAKE3 partiel, BLAKE3 complet, revérification avant action.
  Une copie au moins reste toujours, quel que soit le choix de l'utilisateur.
- **4.4 Nettoyeurs spécialisés.** Navigateurs sans fermeture forcée ; traces de confidentialité désélectionnées, base
  sauvegardée avant modification ; jeux sans redistribuables ; outils de développement et d'IA ; artefacts de projets
  (jamais un dossier suivi par git) ; fichiers d'installation ; pièces jointes Mail en IMAP seulement ; corbeilles.
- **4.5 Applications.** Inventaire, désinstallation avec revue des restes, réinitialisation, orphelins, apps
  inutilisées. Les restes ne sont proposés qu'après preuve que l'app est partie. Correspondance par identifiant exact
  d'abord ; une correspondance par nom est signalée comme incertaine et désélectionnée.
- **4.6 Performance.** Éléments au démarrage (désactivation persistante et réversible), agents cassés, maintenance
  sûre (cache DNS, compactage de bases d'apps fermées), moniteur, fin de processus avec liste protégée et contrôle
  que le numéro désigne toujours le même processus.

**Mesures à fournir**, avec `gen_tree.py` (500 008 fichiers), cache chaud, 1 passage de chauffe puis 5 mesures, et
`dua` et `du` relancés le même jour sur la même machine :

| Objectif | Cible | Repère mesuré en novembre 2026 (M2 Max) |
|---|---|---|
| Total d'un dossier | au plus 1,3 fois le temps de `dua` | dua : 1,34 à 1,46 s |
| Carte navigable | 3 s et 250 Mo au plus | MangoDisk : 3,03 s, 243 Mo |
| Exactitude | identique à `du` sur l'arborescence de test | `du` : 4,89 Go |

Cible manquée : donner le chiffre réel et la cause, sans maquiller la mesure.

### Étape 5 : `security`

- **5.1 YARA-X.** Copie non modifiée dans `vendor/`, version et empreinte notées. Règles compilées une fois,
  partagées, un scanner réutilisé par thread, délai maximal par fichier. Contrôle hebdomadaire des nouvelles versions,
  qui signale sans mettre à jour.
- **5.2 Paquet de règles.** Sources : Elastic protections-artifacts (Elastic License 2.0, paquet séparé de l'app,
  texte joint), ReversingLabs (MIT), YARAify (CC0 et CC BY seulement), signature-base (DRL 1.1, auteur affiché dans la
  détection). Filtre de licence **règle par règle** : licence absente ou inconnue, règle exclue. Interdits :
  YARA-Forge tel quel, bases ClamAV, règles XProtect, Yara-Rules, Malpedia, API publique VirusTotal, flux abuse.ch
  soumis à abonnement. Livré compilé, versionné et signé, avec retour à la version précédente et refus d'une version
  plus ancienne. Clé de test en développement ; la vraie clé sera créée par Antoine et n'entre jamais dans le dépôt.
- **5.3 Nos propres règles**, peu nombreuses et documentées, chacune avec un exemple synthétique qui doit correspondre
  et des fichiers sains qui ne doivent pas.
- **5.4 Ouverture des archives.** zip, tar, gz, récursifs. Limites strictes et réglables : profondeur, nombre
  d'entrées, taille totale, taux de compression, temps. Rien n'est écrit sur le disque à partir d'un nom contenu dans
  l'archive. Archive chiffrée ou limite atteinte : signalée « non analysée », jamais « saine ». Fuzzing obligatoire.
- **5.5 Hachages.** Cache des verdicts, invalidé quand le fichier ou les règles changent. Liste de fichiers sains
  issue de CIRCL hashlookup (CC BY, mention) : étudier un sous-ensemble local de taille raisonnable. Une consultation
  en ligne envoie l'empreinte des fichiers de l'utilisateur : option désactivée par défaut et expliquée. Un fichier
  connu comme sain n'annule jamais une détection sans trace dans le rapport.
- **5.6 Persistance.** macOS : les 20 catégories décrites dans la note. Windows : clés Run, dossier de démarrage,
  tâches planifiées, services, abonnements WMI. Linux : systemd, cron, autostart, profils de shell. Pour chaque
  élément : cible, éditeur, état de signature, nouveauté depuis le dernier scan.
- **5.7 Détection par comportement.** Faisceau d'indices (persistance non signée, signature cassée, binaire dans un
  dossier temporaire, extension de navigateur aux permissions excessives). Elle signale avec ses raisons et ne met
  **jamais** rien en quarantaine automatiquement.
- **5.8 Quarantaine.** Chiffrement authentifié par une crate reconnue, clé dans le trousseau du système, manifeste
  protégé contre la modification. La restauration lit la destination dans le manifeste, jamais dans l'interface, et
  n'écrase rien. Jamais de mise en quarantaine d'un fichier du système.
- **5.9 Extensions de navigateur, permissions, réglages de confidentialité** : inventaire et lecture ; chaque
  réglage modifié garde sa valeur d'avant et s'annule.
- **5.10 Windows** : second avis par Microsoft Defender sur les fichiers suspects.

**Fini quand** :
- sur les mêmes 20 variantes EICAR que l'étude (simples, zip, zip imbriqués, tar.gz, gz), les 20 sont trouvées ;
- le fichier EICAR est assemblé pendant le test, jamais présent en clair dans le dépôt ;
- les bombes de décompression de test s'arrêtent dans les limites de temps et de mémoire ;
- un scan en lecture seule de dossiers d'applications saines donne le nombre de fausses alertes, chiffre publié ;
- le rapport de licences du paquet est produit en CI et bloque toute licence non autorisée.

Ne jamais annoncer un taux de détection : il n'a pas été mesuré.

### Étape 5 bis : entretien et état de l'ordinateur

Ajoutée le 2026-12-14 à la demande d'Antoine. Inspirée des fonctions décrites dans `docs/etude/notes/mole.md`
(salle blanche : jamais leur code). Mêmes garde-fous que le reste : aperçu, confirmation, retour arrière quand c'est
possible, rien sans preuve, tests dans un `HOME` simulé.

- **5b.1 Tâches d'entretien macOS**, chacune avec son aperçu et sa raison : rafraîchir vignettes et cache d'icônes,
  vider le cache DNS, reconstruire l'index Spotlight seulement s'il est jugé lent, compacter les bases de Mail,
  Safari et Messages uniquement quand ces apps sont fermées, effacer les états de fenêtres de plus de 30 jours,
  signaler les préférences illisibles (un fichier illisible est gardé), lancer les tâches périodiques en retard,
  vérifier le disque (lecture seule), signaler les éléments de connexion cassés, purger les anciennes notifications.
  Équivalents Windows et Linux quand ils existent, sinon la tâche n'est pas proposée.
- **5b.2 Tableau d'état en direct** : processeur, carte graphique, mémoire et pression mémoire, disques, réseau,
  batterie, température, processus gourmands, score de santé expliqué. Lecture seule, sortie JSON et suivi continu.
- **5b.3 Alléger les apps** (Mac Apple Silicon) : retirer la partie Intel des apps de l'utilisateur, sur une copie
  vérifiée, signature contrôlée après coup, original gardé en corbeille ; jamais une app Apple ni une app système.
- **5b.4 Nettoyages précis** : métadonnées du Finder sur un disque externe (jamais réseau), sauvegardes Time
  Machine ratées seulement si Time Machine est inactif, firmwares iPhone et iPad en cache, Homebrew et simulateurs
  Xcode par leur propre commande avec aperçu, instantanés du disque affichés pour information sans suppression.
- **5b.5 Confort** : désinstallation propre de l'outil (le journal est gardé), complétion des commandes du terminal.
  La mise à jour automatique est faite à l'étape 8 avec la signature.
- **Écartés volontairement** : Touch ID dans la configuration des droits administrateur, remise à zéro du réseau,
  réparation des permissions du dossier personnel (une erreur peut bloquer la machine).

**Fini quand** : chaque tâche a un test dans un `HOME` simulé ou un dossier temporaire, un aperçu en français et en
anglais, et un refus propre sur les systèmes qui ne l'ont pas ; aucune commande lancée par un test ne touche le vrai
système.

### Étape 6 : `service`

- macOS : daemon via `SMAppService`. Windows : service système. Linux : unité et minuterie systemd, actions polkit.
- Rôle : scan planifié et opérations qui demandent des droits élevés. Rien d'autre. Pas de port réseau.
- Communication locale seulement (socket Unix ou canal nommé), protocole versionné, taille et débit de messages
  limités, délais.
- **Authentification du client à chaque connexion** : macOS, signature de code et équipe attendue, à partir de
  l'identité fournie par le noyau et non du seul numéro de processus ; Windows, droits du canal, refus des clients
  distants et signature de l'exécutable ; Linux, identité fournie par le noyau et autorisation polkit.
- **Le service n'accepte jamais un chemin à supprimer.** Il construit lui-même le plan à partir d'identifiants de
  règles, puis exécute une sélection de ce plan avec un jeton. Il rejoue tous les contrôles de la section 6.
- Un scan planifié signale et n'agit jamais seul.
- Un mode développement sans droits élevés est possible, absent du binaire de publication.
- Service absent, refusé ou arrêté : l'application fonctionne en mode réduit et l'explique.

**Fini quand** : un client non autorisé, un message malformé, un rejeu et une demande hors périmètre sont refusés par
des tests. Les points impossibles à tester sans signature réelle sont listés, pas supposés.

### Étape 7 : `app`

**Commencer par un seul écran, l'accueil.** Antoine le valide, en clair et en sombre, avant les autres.

Direction visuelle :
- Minimaliste, proche d'une application Mac native : fenêtre claire ou sombre selon le système, beaucoup d'espace,
  police du système, icônes au trait (`@lucide/svelte`), une seule couleur d'accent, animations discrètes et
  désactivées si le système le demande.
- **Une action principale par écran.** Peu de catégories dans la barre latérale : Accueil, Nettoyage, Applications,
  Fichiers, Performance, Sécurité, Historique.
- Accueil : un état général compréhensible en deux secondes, le bouton « Analyser », le dernier résultat.
- Pendant une analyse : ce qui est examiné en direct, l'espace trouvé, un bouton d'arrêt.
- Résultats : groupes repliables, taille, raison en langage simple, niveau de risque, chemin visible, sélection.
- Confirmation : nombre d'éléments, taille, destination, ce qui est restaurable ou non. Focus initial sur « Annuler ».
- Menu de la barre des menus ou de la zone de notification : état, espace, mémoire, processeur, accès à l'analyse.
- Interdits : dégradé violet ou magenta, icônes 3D en verre, mascotte, jauge alarmiste, compte à rebours, faux
  problèmes, message qui fait peur. Rien ne doit rappeler CleanMyMac : ni noms de modules, ni disposition, ni
  illustrations.

Technique :
- Interface gpui en Rust : appels étroits et typés vers `base` et `security`, aucune ressource distante, aucune
  vue web. Le squelette Tauri et Svelte est retiré au début de l'étape.
- Premier lancement : simulation activée et expliquée. Sur macOS, guide pour l'accès complet au disque, avec un mode
  réduit si l'utilisateur refuse.
- Français et anglais complets, aucun texte en dur. Clavier et lecteur d'écran utilisables partout.
- Listes longues virtualisées : 100 000 éléments sans blocage.
- Aucun contenu fictif dans l'application livrée.

**Fini quand** : chaque écran a été vu en fonctionnement (captures claires et sombres), les états vide, chargement,
erreur, droits manquants et annulé existent, et le parcours analyse, aperçu, confirmation, restauration passe de
bout en bout. Donner la taille de l'application et sa mémoire au repos, mesurées.

### Étape 8 : préparation de la publication (sans publier)

- Revue de sécurité complète : service, archives, quarantaine, chemins, règles, interface.
- Chaîne de publication en CI décrite et testée à blanc : signature macOS avec notarisation, signature Windows, deb
  et rpm, empreintes, inventaire des composants (SBOM).
- Mise à jour de l'application : désactivée par défaut, vérifiée par signature, proposée au premier lancement.
- Page de confidentialité et documentation utilisateur exactes, y compris les limites : pas de temps réel, détection
  non garantie.
- Liste de ce qu'Antoine doit fournir ou décider : nom et recherche de marque, certificats, clés, domaine, dépôt public.

**Aucun build de distribution, aucune signature réelle et aucune publication sans son ordre.**

---

## 9. Interdits, en résumé

1. Ouvrir, chercher, copier ou reproduire de mémoire du code, des règles ou des listes d'un projet GPL.
2. Lancer un nettoyage réel, une désinstallation ou une commande système modifiante sur la machine d'Antoine.
3. Télécharger un vrai malware.
4. Affirmer un résultat non vérifié, inventer une source, une API ou une mesure.
5. Ajouter une fonction hors périmètre.
6. Passer à l'étape suivante sans « go ».

---

## 10. Ta première réponse

Fais l'étape 0 et seulement elle. Réponds en français avec :

1. Ce que tu as compris du produit, en cinq lignes au plus.
2. Ce qui te paraît faux, dépassé ou risqué dans ce plan, avec ta source.
3. Les versions vérifiées des outils principaux.
4. Le plan de l'étape 1.
5. Les décisions que tu attends d'Antoine, avec ta recommandation pour chacune.

Puis arrête-toi.
