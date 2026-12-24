# État

L’étape 7.7 ajoute Fichiers, Performance et Historique. Le dépôt est public sous PolyForm Strict 1.0.0
avec exception de contribution. Le canal de mises à jour reste désactivé.
Terminer les lots de noms d'apps avant l'étape 8.

## 0.1.3

- Aperçu et Nettoyage affichent le dernier bilan sans relancer la recherche. Les anciens bilans donnent le total et le nombre d’éléments. Les nouvelles analyses conservent aussi les catégories, chemins et tailles dans un seul bilan local privé.
- Le bilan reste consultable après redémarrage, expiration, annulation et pendant une nouvelle analyse. Une sélection exige toujours un plan valide, un aperçu et une confirmation. Aucune autorisation de nettoyage n’est enregistrée.
- Sur Mac, les caches sccache et les résultats de compilation Xcode ont désormais des contrôles de fermeture. Les anciens éléments restent repérables à côté des fichiers récents. Les projets et les sources des dépendances restent en dehors des dossiers de compilation ciblés.
- Les profils Chrome, Brave, Edge et Chromium sont pris en compte dans les caches utilisateur. Aucune nouvelle présélection. Une erreur de lecture dans un dossier empêche de déplacer le dossier entier.

Contrôles sur Mac Apple Silicon, 383 tests Rust réussis, formatage, Clippy, cinq contrôles du dépôt, Svelte et TypeScript validés. Vérification hors écran des deux formats de bilan sur données fictives. Aucun essai comparatif sur le disque réel, aucune installation ni publication de version.

## 0.1.2

- Accueil, Nettoyage, bilan de sécurité et analyse planifiée partagent le même inventaire Rust. L’aperçu reprend le plan de l’accueil tant qu’il reste valide. Les éléments bloqués restent hors du total.
- Recherche sans plafond de 100 résultats dans les dossiers personnels locaux. Fichiers dès 50 Mo, doublons dès 100 ko, installateurs du Bureau et des Téléchargements, téléchargements non modifiés depuis 90 jours. Aucun de ces fichiers personnels n’est présélectionné.
- Les chemins, les dossiers déjà couverts et les identités de fichiers ne comptent qu’une fois. Pour les doublons, la copie modifiée le plus récemment est réservée et son contenu est revérifié avant tout déplacement. Une détection de sécurité qui recoupe un aperçu oblige à refaire la sélection.
- La durée de validité démarre après l’inventaire. La recherche des identifiants sélectionnés utilise la liste triée du plan.

Contrôle sur Mac Apple Silicon, 380 tests Rust réussis, formatage, Clippy, cinq contrôles du dépôt, Svelte et TypeScript sans erreur. Vérification des libellés anglais et français et rendu natif hors écran sur un dossier fictif. Comparaison réelle de la couverture avec CleanMyMac non effectuée. Aucune installation ni publication de cette version.

## 0.1.1

- Accueil natif animé, jauge du processeur, carte du disque et recherche au clavier (⌘K sur Mac). La carte réutilise le relevé sélectionné pour naviguer dans les sous-dossiers.
- Groupes de doublons classés par espace récupérable et choix de la copie à conserver avant aperçu et confirmation.
- Recherche par nom, dossier, type, extension, taille réelle et ancienneté avant classement des fichiers. Les totaux restent en espace disque occupé.
- Recherche des applications par nom, chemin, identifiant ou signataire à la demande. Contrôles macOS en lecture seule pour Gatekeeper, le pare-feu, SIP et la version de XProtect.
- Doublons, lecture du début et de la fin à budget constant, vérification intégrale avant regroupement.
- Protection des photothèques, projets et machines virtuelles pendant la recherche et la validation.

Contrôle sur Mac Apple Silicon, 377 tests Rust réussis, formatage, Clippy et cinq contrôles du dépôt réussis. Rendus GPUI hors écran avec données fictives en clair et sombre, saisie au clavier vérifiée. Aucune installation ni publication de version.

## Décisions

- Nom de code : Arkwren, en interne seulement.
- Systèmes : macOS 15+ (arm64, x86_64), Windows 11 (x86_64), Linux systemd deb/rpm (x86_64).
- Crate métier : `base` (évite le conflit `core` / Tauri). `PROMPT.md` dit encore `core` pour le même périmètre.
- Dépôt officiel [Soflutionltd/arkwren](https://github.com/Soflutionltd/arkwren), branche `wip/squelette`.

## Sous-étapes (commits)

| Sous-étape | Commit | Preuve |
|---|---|---|
| 1.1 Workspace Cargo | `e254c84` | tests locaux |
| 1.2 Renommage `base` | `ca94ebd`, `59657c6` | |
| 1.3 Coquille Tauri + Svelte | `c356ef3`, `18205ae` (icône Windows) | `pnpm check`, build local |
| 1.4 CI, deny, gitleaks | `405efa8` | run vert `48696185773` |
| 1.5 Essai échec CI | `9b71d2b`, revert `92cbad4` | run rouge `48695951671` (`cargo fmt`) |
| CI frontend | `22318b7` | run vert `48700581649` |
| 2.1 Contrôles de chemin | `cb617c3` | run vert `48702720641` |
| 2.1 Essai `check-deletions` | `9ea748a`, revert `208e74c` | run rouge `48703524230`, puis run vert `48704392150` |
| 2.2 Règles et import Kudu | `8c99a92` | run vert `48707505026` |
| 2.2 Run enregistré | `445c387` | inclus dans le run de 2.3 |
| 2.3 Plan et jeton | `ce68416`, correctif `59630eb` | run `48710080098` rouge, puis run vert `48710849072` |
| 2.4 Exécution | `4cd92f6`, `c266915`, `3e8d00a`, `8e49621`, `0c21701`, `145f466` | run vert `48764291597` |
| 2.5 Banc de règles | `654e096`, `d40c577` | run vert `48768137562` |
| Relecture, point 1 | `2e36109` | tests locaux. La CI n'a pas démarré (facturation du compte) |
| Relecture, point 2 | `97422c9` | tests locaux |
| Relecture, point 3 | `6b42ee8` | tests locaux |
| Relecture, point 4 | `8e31b0b` | tests locaux. Le second rappel du même reçu échoue, confirmé |
| Reprise 1, vidage du dossier | `18d411a` | tests locaux. Windows compilé, pas exécuté |
| Reprise 2, un seul renommage | `1e25f76` | tests locaux |
| Reprise 4, ligne coupée | `d41eb68` | tests locaux, `q03` |
| Reprise 5, reçus purgés | `812d16b` | tests locaux, `q04` |
| Clippy Windows sur le journal | `5a9eaa1` | run vert `48778372422`, trois systèmes |
| Relecture, points 5 et 18 | `56a6fec`, `b9dd240` | run vert `48786442771`, trois systèmes |
| Relecture, point 6 | `54d9c03`, `a30904a`, `d362d1d`, `9821f84` | run vert `48796487038`, trois systèmes |
| Relecture, point 10 | `87469e5` | run vert `48799657014`, trois systèmes |
| Relecture, point 11 | `09ebf0b`, `84a6b9c` | run vert `48805119954`, trois systèmes |

## CI

- Workflow : `.github/workflows/ci.yml`
- Dernier run vert : https://github.com/Soflutionltd/arkwren/actions/runs/49196876908 (`508ca63`, trois systèmes)
- Le blocage de facturation est terminé. Les runs qui s'arrêtaient sans étape (exemple `48774424660`) ne décrivent plus l'état actuel.
- Essai d'échec de `check-deletions` : https://github.com/Soflutionltd/arkwren/actions/runs/48703524230 (`crates/base/src/probe_deletion.rs`, les trois jobs Rust)
- Essai d'échec volontaire : https://github.com/Soflutionltd/arkwren/actions/runs/48695951671 (étape `cargo fmt`, diff sur `crates/cli/src/main.rs`)

## Relecture de l'étape 1 (Claude, 2026-12-11)

Corrigé :

- `54a6b7b` : un avertissement Svelte laissait la CI verte, il la fait maintenant échouer.
- `deceb30` : une dépendance git inconnue ou une version `*` passait `cargo deny`, elle est maintenant refusée.

Tranché :

- `unsafe_code = "forbid"` reste sur tout l'espace de travail. Aucun `unsafe` dans notre code.
- Le job frontend lance `pnpm typecheck` et `pnpm build`.

## Décisions de l'étape 2

- Unsafe : option 1 au départ, puis option A pour le renommage Windows. Toutes les crates sauf `platform` gardent `unsafe_code = "forbid"`. `platform` contient deux blocs : `NtSetInformationFile` avec `FileRenameInformation` (fichier déjà ouvert, dossier déjà ouvert, sans remplacer un nom existant), et la lecture des flux NTFS et de la liste d'accès. `cargo xtask check-unsafe` fait échouer la CI s'il y en a un troisième, ou un ailleurs. Pas de `#[allow]`. `rustix` sur Unix. `winapi-util` pour l'identité Windows. La crate `windows` n'est pas une dépendance directe.
- Corbeille : option 1. Corbeille du système pour tout. Vider toute la corbeille et les outils natifs : désélectionnés, non restaurables, confirmés à part.
- macOS : `objc2-foundation` 0.3.2, `trashItemAtURL_resultingItemURL_error`, destination et identité dans le reçu.
- Si la vérification après déplacement échoue : arrêt de tout le plan, erreur dans le reçu.

## 2.1

Contrôles de chemin pour les trois systèmes, variables sans repli, corpus d'au moins 150 chemins refusés, proptest, fuzz borné (8 000 tirages), preuve qu'un test ne sort pas du dossier temporaire, décisions de la section 6.6 testées là où elles ne dépendent pas encore du moteur. `cargo xtask check-deletions` est dans la CI. Aucun code ne supprime encore un fichier hors des tests.

Limites assumées :

- Linux n'a pas de drapeau « fichier nuage » dans l'API sûre. Les dossiers de synchro connus sont refusés. On ne lit pas le fichier, donc on ne le télécharge pas.
- Un ancêtre qui est un lien est résolu, et cette résolution ne peut qu'ajouter un refus. Sur macOS, `/var` et `/tmp` sont des liens vers `/private`. Le chemin résolu est revu. L'ouverture sans suivre le lien se fera à l'exécution.
- L'identité Windows (volume et index) est lue par `winapi-util`, pas par la crate `windows`. Le déplacement par descripteur sans suivre un point de reparse n'est pas encore écrit : s'il est impossible sans `unsafe`, l'étape 2.4 s'arrête.
- L'essai `9ea748a` a fait échouer les trois systèmes. Le fichier a été retiré dans `208e74c`. Le run `48704392150` est vert.

## 2.2

488 règles importées depuis Kudu (commit `4fb0dbdc51f65362b966d327c781dd2a874e0f00`), 162 écartées. Aucune n'est présélectionnée. Toutes sont `candidate`, sans référence inventée. Les textes sont dans `locales/en.json` et `locales/fr.json`.

Écartées : chemins absolus, `SYSTEMDRIVE`, racines qui exigeraient des droits admin, racine trop large (`HOME`, `TMPDIR`, `LOCALAPPDATA` seuls, Windows, Program Files), dossiers sensibles (trousseaux, profils, clés), recouvrement de racine identique, motif `Mono`. Un dossier enfant d'une autre règle n'est pas un recouvrement. Les bases restent en attente, elles ne sont pas des suppressions. Les outils natifs (`pnpm-prune`, `docker-build-prune`, `uv-prune`, `journal-vacuum`, `windows-components`, `delivery-optimization`) sont désélectionnés et non restaurables. `misc.json` (corbeille et journaux protégés) n'est pas converti en règle.

`childDirSuffix` et `skipIfChildExists` sont des champs du format. La seule règle Kudu qui les portait visait tout `LOCALAPPDATA` : elle est écartée, pas élargie.

Une règle invalide empêche `cargo build -p xtask` et `cargo test`. Le schéma JSON est vérifié par `cargo xtask check-rules`, ajouté à la CI. Les règles sont embarquées dans le binaire. Run vert : https://github.com/Soflutionltd/arkwren/actions/runs/48707505026

## 2.3

Le scan construit un plan. Une variable vide, un fichier récent, un lien, un fichier hors périmètre ou un dossier protégé par une règle plus précise ne deviennent pas des candidats. Une règle `Mono` ne prend pas le moteur d'un jeu. Les bases ne produisent rien. Un outil natif est listé, désélectionné, non restaurable, sans chemin.

L'empreinte change si le fichier change. Le jeton est lié au plan et à la sélection exacte. Il expire, ne sert qu'une fois, et un jeton d'un autre plan est refusé. L'interface n'a pas la clé : elle n'envoie que des identifiants.

Le scan ne supprime rien. La corbeille, le coffre et la restauration sont l'étape 2.4.

Le run `48710080098` est rouge. Sur macOS, deux tests parallèles créaient le même dossier temporaire (horloge trop grossière). Sur Windows, `cargo clippy` refusait un import `std::fs` inutilisé dans la lecture d'identité. Les deux sont corrigés dans `59630eb`. Run vert : https://github.com/Soflutionltd/arkwren/actions/runs/48710849072

## 2.4

L'exécution déplace vers une corbeille de test, ou vers le coffre si ce déplacement échoue. Une copie vers un autre volume n'efface la source qu'après égalité du contenu. Une suppression définitive exige une deuxième confirmation. Un outil natif n'est pas lancé. La restauration remet le même contenu, les mêmes droits et la même date, et refuse si le chemin d'origine est repris. Un fichier modifié, remplacé par un lien, ou déplacé entre le plan et l'exécution est gardé. Un jeton expiré, réutilisé ou d'un autre plan est refusé. Un dossier qui contient un lien est gardé.

Limites assumées :

- Les tests n'appellent ni la corbeille macOS ni la corbeille Windows. `system_trash` est faux dans les tests : le fichier est renommé dans un dossier du bac à sable. L'accès complet au disque n'est pas vérifié.
- Sur macOS, l'appel système prend un chemin. L'identité est revérifiée juste avant, et la destination est revérifiée à l'arrivée. Il reste une fenêtre entre les deux. Un écart à l'arrivée arrête tout le plan.
- Sur Windows, la corbeille prend un chemin, pas le descripteur. Le renommage par descripteur sert au coffre et à la restauration. Même fenêtre, même arrêt si l'arrivée ne correspond pas.
- Trois runs Windows étaient rouges avec `SetFileInformationByHandle` : `48715217594`, `48716776103`, `48718009076`. Cet appel ne honore pas un descripteur de dossier (erreur 87). Il est remplacé par `NtSetInformationFile` (`FileRenameInformation`) : un seul bloc, le dossier est ouvert sans suivre un lien, refusé si c'est un lien ou une jonction, et le nom est résolu sur ce descripteur. Pas de repli par chemin. La date d'un dossier restauré est corrigée dans `8e49621` et `145f466`. Run vert : https://github.com/Soflutionltd/arkwren/actions/runs/48764291597
- `cargo test` lance `--no-fail-fast`, pour que les tests de `platform` tournent même si ceux de `base` échouent.
- Aucune sonde de processus en production. Si l'état d'une application est inconnu, le fichier est gardé. Les tests injectent l'état.
- Un vrai point de montage imbriqué n'est pas créé dans la CI (droits manquants). Le moteur appelle le contrôle sur les numéros de volume lus sans suivre les liens. Un lien apparu dans le dossier après le plan fait garder le dossier.

## 2.5

Chaque règle du système en cours est plantée dans un dossier temporaire, avec un fichier ancien, un fichier récent, un voisin et un lien. Le scan doit retenir le bon chemin et écarter les autres. Rien n'est présélectionné. Une simulation ne déplace rien. L'application déplace dans la corbeille du bac à sable, et la restauration ramène le même contenu, les mêmes droits et la même date. Une règle sans essai fait échouer ce test. Les règles des autres systèmes ne sont pas plantées ici : chaque job de CI couvre le sien.

Les outils natifs ne sont pas lancés. Une règle en attente ne produit aucun candidat.

## Relecture de l'étape 2 (en cours)

L'étape 2 n'est pas validée. Les points 1 à 20 de la relecture sont écrits. L'étape 3 n'est pas commencée.

- Point 1 : l'intention est écrite et synchronisée avant le déplacement. Si le journal ne s'écrit pas, le fichier reste. Une intention sans résultat est reprise au démarrage. En cas de doute, rien n'est supprimé.
- Point 2 : l'historique peut tourner. Le reçu d'un déplacement réussi est aussi gardé à côté du journal, et la restauration le lit encore après deux rotations.
- Point 3 : une ligne trop ancienne dont le fichier est encore à destination est gardée. La réécriture de l'historique passe par un fichier temporaire synchronisé, puis un renommage.
- Point 4 : chaque nettoyage a son identifiant et son nom de destination. Trois nettoyages du même chemin déplacent tous les trois. `q01` ramène les trois versions, une par une. Le second rappel du même reçu reste un échec : la copie n'est plus à destination. Confirmé.
- Reprise 1 : sous Windows le dossier du journal est ouvert avec `GENERIC_WRITE`, exigé par `FlushFileBuffers`. L'erreur n'est pas ignorée.
- Reprise 2 : le journal est remplacé par un seul `rename`, qui remplace déjà le fichier sous Windows.
- Reprise 4 : une ligne sans saut de ligne final est terminée avant l'écriture suivante (`q03`).
- Reprise 5 : un reçu restauré, ou dont le fichier n'est plus à destination, est retiré par réécriture atomique (`q04`). Une erreur de lecture ou un autre volume ne compte pas comme une absence.
- Reprise 3 (`q02`) : faite avec le point 5. Une intention sans reçu, après un vrai déplacement, se termine et se restaure.
- Point 5 et point 18 : sur le même volume, la restauration compare l'inode (ou l'index Windows), la taille, la date et le type. Le numéro de disque n'est pas un motif de refus : il change quand le volume est remonté. Un inode différent exige le même hash de contenu. Sans hash et sans le même inode, rien n'est déplacé et le reçu reste. Le hash n'est pas calculé pour un déplacement sur le même volume, dossier compris. `p10` déplace un dossier qui contient un fichier creux de 3 Gio en 39 ms sur cette machine, puis le restaure. Un objet absent de la corbeille du système laisse l'intention ouverte. Si le fichier est revenu et que le nettoyage du reçu échoue, la restauration reste un succès.
- Les points 1 à 5 et le point 18 sont couverts par le run vert `48786442771`.
- Point 6 : un autre volume est copié avec les droits, la date et les attributs étendus, contrôlé, puis l'original est supprimé. La restauration refait le chemin inverse. Un lien physique, un flux NTFS nommé ou une entrée d'accès posée sur le fichier lui-même laisse l'original en place. Le test crée le second volume : `/dev/shm`, une image `hdiutil`, ou un VHD `diskpart`. S'il ne peut pas le créer, il échoue et montre l'erreur. Deux blocs unsafe, tous les deux dans `platform` : le renommage, et la lecture des flux et de la liste d'accès. Le run `48796487038` (`9821f84`) est vert sur les trois systèmes, y compris le flux NTFS et le renommage d'une jonction. Deux essais Windows précédents ont échoué pour une autre raison : le flux rajeunissait le fichier (`48791889416`), puis deux tests créaient le même dossier parce que l'horloge Windows rendait le même instant (`48794279298`).
- Point 10 : la liste du plan, son empreinte et sa clé ne sont plus modifiables de l'extérieur. La lecture de la liste reste possible. Le mode (corbeille, coffre, suppression) et le nom de destination se choisissent avant le jeton, et entrent dans l'empreinte. À l'exécution, l'empreinte est recalculée : un jeton émis avant ce choix est refusé, et le fichier reste. Le dossier de corbeille vient toujours des options d'exécution. `p05` ne compile plus s'il écrit dans la liste, et un test public change le mode après le jeton. Couvert par le run vert `48799657014`.
- Point 11 : avant de ramener un fichier, on vérifie que c'est le même à destination, et que le chemin d'origine est encore dans le dossier accepté. Chaque ligne est signée avec une clé à côté du journal, lisible par l'utilisateur seul, créée une fois, et jamais recréée tant qu'un journal existe. `p09` : un contenu remplacé en corbeille n'est pas reposé, et l'original n'existe pas. `p15` : un journal modifié pour viser un autre chemin ne crée pas ce chemin. Une clé absente n'empêche pas la restauration, après une confirmation qui répète l'origine et la destination. La signature détecte une altération. Elle ne protège pas contre un programme du même utilisateur, qui peut lire la clé. Le run `48802907370` (`09ebf0b`) est vert sur macOS et Linux, rouge sur Windows : `p15` cherchait le chemin brut dans le JSON, où les barres obliques inverses sont échappées, donc le journal n'était pas modifié. `84a6b9c` réécrit le chemin dans sa forme JSON. Le run `48805119954` est vert sur les trois systèmes. Sur Windows, `icacls` a accepté la clé (sinon aucun déplacement n'aurait abouti). Le test du mode `0600` ne tourne que sur Unix : le détail de la liste d'accès Windows n'est pas affirmé.

## Sept trous

L'ordre est dans `GO-SEPT-TROUS.md`. Cinq envois. L'étape 3 n'est pas commencée.

- Envoi 1 : une ligne relue est vérifiée avant d'être signée, dans la reprise et dans l'archive des reçus. Un cache recréé répond qu'un fichier est déjà là. Une intention dont le fichier est introuvable n'est plus « rien à restaurer ». Linux écrit la destination `files/<nom>` avant le déplacement. macOS cherche dans la corbeille du dossier personnel reçu, pas dans `/Users`. Une copie entre volumes écrit l'empreinte avant d'effacer l'original. Chaque restauration rejoue les chemins protégés avec le dossier personnel de l'appelant. `p10` change le fichier avant le déplacement : l'ancienne attente de 1,5 s partait après la fin. Le run `48819167650` (`67a0c6`) est vert sur les trois systèmes.
- Envoi 2 : une restauration depuis un autre volume copie à côté de l'origine, sous un nom créé sans remplacer, contrôle, synchronise, puis renomme sans remplacer. Un échec efface ce temporaire, pas un fichier déjà présent. Linux : la CI monte un petit volume et passe son chemin. S'il manque, le test échoue. Le run `48823480164` (`48e42ab`) est vert sur les trois systèmes.
- Envoi 3 : une clé qui n'a pas 32 octets compte comme absente, trop longue comprise. Sans historique, une clé abîmée est remplacée. Avec un journal, elle ne l'est jamais. Sous Windows le fichier est créé vide, sa liste d'accès est remplacée par la lecture et l'écriture de l'utilisateur seul, puis la clé est écrite. Si ce remplacement échoue, le fichier de clé est effacé. Le run `48868871866` (`2af38b8`) est vert sur les trois systèmes.
- Envoi 4 : la copie est créée privée, puis les droits réels sont posés. Le reçu garde les droits de l'original. macOS recopie les drapeaux posés par l'utilisateur (pas la compression) et les règles d'accès lues avec `ls -le`. Sous Windows, une entrée posée sur le fichier laisse l'original, et le dossier de destination est réservé à l'utilisateur avant une copie vers un autre volume. Le run `48875559529` (`8fa822f`, correctif de test `3e3bfe0`) est vert sur les trois systèmes.
- Envoi 5 : le contrôle voit un bloc placé après le caractère '"', et une chaîne brute ne compte ni ne cache un bloc. Le run `48878281058` (`860bba2`) est vert sur les trois systèmes.
- Envoi 6 : un fichier en lecture seule, ou interdit d'écriture par une règle macOS, revient avec la réponse « restored ». La date est remise sans ouvrir le fichier en écriture, et avant les droits. Le run `48883369995` (`8590e66`) est vert sur macOS et Linux, rouge sur Windows : vider un descripteur qui ne peut changer que les attributs est refusé, donc toute copie vers un autre volume s'arrêtait. `55a8825` vide ensuite par un second descripteur quand le fichier l'accepte, sinon il synchronise le dossier. Le run `48885469165` est vert sur les trois systèmes. Arrêt ici.

## Points 7, 8, 9 et 12 (2026-12-14)

- Point 7 (`e22c7ca`, `fc94296`) : si le dossier d'origine a disparu, la restauration recrée les dossiers manquants, de haut en bas, chacun strictement dans le dossier personnel. Un ancêtre qui n'est pas un dossier bloque. Si le retour échoue, les dossiers créés pour lui sont retirés. Une racine protégée comme `~/.cache` peut être recréée vide : la liste protégée vise les suppressions, et le chemin complet du fichier y passe toujours.
- Point 8 (`d94ca36`) : la corbeille Linux réserve le nom en créant `info/<nom>.trashinfo` sans remplacer, avant l'intention, avec la vraie date en heure locale (`jiff` 1.1.1, Linux seulement). Un nom pris reçoit un numéro (`a.txt.2`). Un déplacement raté retire la réservation. La restauration retire la description. Un fuseau illisible arrête la réservation : le fichier va au coffre, sans date inventée.
- Point 9 (`ef293d8`) : sous Windows, la corbeille lit tous les éléments venus du même chemin et ne retient que celui qui a l'identité du fichier déplacé.
- Point 12 (`03ce375`) : le renommage `NOREPLACE` était déjà là sur macOS. Il est isolé dans une fonction, et un test échoue si le drapeau est retiré.

Preuves :

- macOS : `cargo fmt`, `clippy`, `cargo test --workspace`, les quatre `xtask` et `cargo deny` passent.
- Linux : dans un conteneur `rust:1.100.1` (arm64) avec le petit volume monté, `clippy` et `cargo test --workspace --exclude app` passent. Les trois tests `p08` échouent avec l'ancien code.
- CI : les runs `49184205690`, `49184855853` et `49185127655` n'ont pas démarré (budget Actions de l'organisation atteint, 15 $). Le budget est passé à 30 $ le 14/12/2026. Le run `49186234207` (`25588c0`) est vert sur les trois systèmes, Windows compris.

## Points 13 à 17, 19 et 20 (2026-12-14)

- Point 13 (`d8affde`) : un fichier d'exclusions illisible, ou un lien cassé à sa place, arrête tout. Seul un fichier vraiment absent vaut une liste vide.
- Point 14 (`1cf0fff`) : les noms se comparent comme le système. macOS ignore la casse et la forme des accents (`icu_normalizer` 2.4.0), Windows ignore la casse au-delà de l'ASCII, Linux compare les octets. Les exclusions utilisent la comparaison la plus large partout, puisqu'en trop elles ne font que garder un fichier.
- Point 15 (`acb379d`) : un dossier qui contient une exclusion n'est ni proposé ni déplacé, même si l'exclusion est ajoutée après l'aperçu.
- Point 16 (`4a30460`, `ba022ed`) : une règle ne peut viser que les dossiers cachés du profil ou les quelques dossiers visibles créés par des outils (`Library`, `AppData`, `go`, `snap`, `scoop`, `miniconda3`, `anaconda3`). `Downloads`, `Desktop`, leurs noms traduits sous Linux (`Bureau`, `Images`) et `Google Drive` sont donc refusés, quelle que soit la langue. Portefeuilles (Exodus, Ethereum, Bitcoin, Electrum), Outlook, Firefox et Thunderbird sont protégés. Les profils Chromium restent fermés sauf leurs dossiers de cache nommés dans le code de Chromium (`Cache`, `Code Cache`, `GPUCache`, `DawnWebGPUCache`, `DawnGraphiteCache`). L'import Kudu relancé retire 19 règles qui ne faisaient que mesurer un profil : 470 règles.
- Point 17 (`944f14d`) : `check-deletions` reconnaît les noms entiers, les préfixes (`renameat_with`, `trashItemAtURL_…`), les éléments atteints par `fs::` (chemin ou import sur plusieurs lignes), la caisse `trash`, `File::create`, `set_len`, `truncate(true)`, et les programmes lancés par nom ou chemin (`rm`, `/bin/sh`…). `xtask` et `build.rs` ne sont plus lus : ils ne sont pas livrés. Essai local : les dix appels interdits insérés un par un dans un fichier du produit sont bloqués. L'ancien contrôle en laissait passer cinq sur six.
- Point 19 (`ee43fbe`) : sous macOS et Linux, un dossier qui contient un lien symbolique part par renommage, le lien tel quel, jamais suivi. L'aperçu garde l'empreinte des liens (place et cible) : un lien ajouté, retiré ou redirigé ensuite garde le dossier. La suppression définitive et la copie vers un autre disque refusent toujours les liens. Windows refuse toujours liens et jonctions dans un dossier.
- Point 20, option A+ (`17febbd`) : une règle d'app ou de navigateur ne peut pas être « vérifiée » sans `requiresClosed`. À l'exécution, une telle règle sans liste garde ses fichiers (« app-unknown »). Toutes les règles d'app et de navigateur importées sont donc inactives jusqu'à leur vérification (étape 4). Le banc vérifie la sélection de chacune, puis ce refus.
- Règle Claude (`1665ac1`) : `~/.claude/plugins/cache` contient les extensions installées (`installPath` de `installed_plugins.json`). L'import l'écarte.
- Tests Windows (`e77d39c`) : les nouveaux tests d'exclusion écrivaient le chemin sous la forme `\\?\`, que les candidats n'ont pas.

Preuves :

- macOS : `cargo fmt`, `clippy`, `cargo test --workspace`, les quatre `xtask` et `cargo deny` passent. Les tests des points 14, 15, 16 et 19 échouent sur l'ancien code.
- Linux (conteneur `rust:1.100.1`, petit volume monté) : `clippy` et les tests passent, sauf `p06_des_exclusions_illisibles_arretent_tout`, qui échoue sous root (root lit un dossier en mode `000`). Lancé sous un utilisateur normal, il passe.
- CI : le run `49190550312` (`acb379d`) était rouge sous Windows (chemins `\\?\` dans les nouveaux tests), le run `49195224264` (`60a3e1e`) aussi (le banc plaçait ProgramData dans le profil simulé, puis à côté, dans le compte du runner, refusé comme profil étranger). `e77d39c`, `60a3e1e` et `508ca63` corrigent les tests, pas le produit. Le run `49196876908` (`508ca63`) est vert sur les trois systèmes.
- Banc (`508ca63`) : les dossiers système simulés (ProgramData, Windows, Program Files) sont dans `~/.machine`, un dossier caché du profil d'essai.

## Après le dossier de relecture (2026-12-14)

- `79bb8bd` : les règles `gaming` et `steam` exigent aussi la liste des apps à fermer, comme `app` et `browser` (contrôle de validation et garde à l'exécution). Les 31 règles de jeux et les 2 règles Steam ne nettoient donc rien avant leur vérification. Les caches graphiques (`gpu`) restent hors de cette règle : tous les programmes qui affichent quelque chose les utilisent, et le pilote recrée une entrée manquante. Les 32 règles `database` sont toutes en `hold`. Preuves : un test de validation (jeux et Steam refusés, cache graphique accepté), un test `p20` pour les jeux et Steam, le banc mis à jour. Sur macOS : 129 tests, les quatre `xtask` et `cargo deny` passent. Run CI `49202266737` (`c2cc35c`) vert sur Ubuntu, macOS et Windows.
- Demande d'Antoine : interface graphique en Rust aussi, au lieu de Svelte. La bibliothèque (Slint, iced, egui, Dioxus ou autre) se choisit au début de l'étape de l'interface, sur une comparaison sourcée. La licence de chacune est à vérifier, aucune GPL.

## Relecture finale indépendante (2026-12-14)

Une relecture indépendante (sous-agent sans mon contexte, verdict dans `VERDICT-RELECTURE-FINALE.md`) n'a pas validé l'étape 2 : les 20 points sont corrigés, mais elle a trouvé de nouveaux défauts. Ses 5 pièges échouaient sur `07af431`, rejoués et confirmés. Corrections :

- R1 et R2 (`92f38e0`) : le contrôle avant action ne comparait que la taille totale, la date la plus récente et les liens. Un fichier ajouté après l'aperçu partait avec le dossier, supprimé définitivement en mode suppression. L'analyse et le contrôle partagent maintenant l'empreinte de chaque entrée du dossier (place, type, taille, date et numéro pour un fichier, cible pour un lien). Le champ `links` du candidat devient `contents`.
- R4 (`a23adc5`) : avec le coffre sur un disque externe débranché, le reçu était effacé (le point de montage vide comptait comme preuve de suppression). Seul le dossier qui contenait la copie compte maintenant.
- `check-deletions` (`46b47bb`) : sept contournements bouchés (renommage de `fs`, `OpenOptions` avec `write(true)`, espaces dans un appel, `find`, `cp` et d'autres programmes, `//` dans une chaîne). Les commentaires sont retirés avec le lecteur de `check-unsafe`. Seuls le dossier `tests` d'une caisse et les dossiers générés connus sont sautés. Les fichiers de contournement du relecteur, posés dans `crates/base/src`, sont tous bloqués, puis retirés.
- R3 (`8fde16c`) : `childSubdir` se lit `racine/*/sous-dossier`, comme Kudu. Les 22 règles qui l'utilisent visaient des chemins inexistants. Containers, Snap et Flatpak passent en catégorie `app`.
- R5 (`80865d0`) : les endroits protégés s'appliquent aussi dans `~/snap/<app>/<révision>` et `~/.var/app/<app>` (avec `config` et `data` de Flatpak, et le profil Chromium en Snap).
- Suppression définitive (`c14b248`) : l'identité et chaque dossier parent sont relus juste avant de supprimer.
- Intentions du journal (`e5ea517`) : une intention sans résultat n'est plus jamais effacée. La reprise lit aussi l'ancien journal, et une rotation recopie les intentions ouvertes. Le test échoue sans le report.
- Caches d'apps (`d60725f`) : Saved Application State et les caches de Xcode (DerivedData, CoreSimulator, SwiftPM, DeveloperTools) passent en catégorie `app`.
- Les 5 pièges du relecteur restent dans `crates/base/tests/relecture_finale.rs` (`2bb660a`).

Preuves sur macOS : `cargo fmt`, `clippy`, 138 tests, les quatre `xtask` et `cargo deny` passent.

CI : le run `49208288010` (`d60725f`) a échoué sur Linux et Windows (import `restore` inutilisé hors macOS dans le fichier des pièges, corrigé par `c2bb28e`), puis le run `49208814463` sur Windows seul (préfixe `\\?\` du dossier d'essai, corrigé par `b6cd411`). Le run `49210243291` (`b6cd411`) est vert sur Ubuntu, macOS et Windows.

## Seconde relecture indépendante (2026-12-14)

Verdict (`VERDICT-SECONDE-RELECTURE.md`) : étape 2 validée, toutes les corrections précédentes confirmées, aucun chemin trouvé qui supprime ou déplace un fichier absent de l'aperçu. Cinq nouveaux défauts, aucun capable de perdre un fichier aujourd'hui (aucun appelant d'`execute`). Ses trois pièges ont été rejoués et confirmés rouges, puis corrigés :

- N1, deux exécutions simultanées effaçaient des lignes du journal : verrou exclusif sur un fichier à côté du journal pour `execute`, `restore`, `reconcile_journal`, `reseal_journal` et `erase_journal`, nom temporaire unique par appel (`cf99323`). Un dossier de journal en lecture seule laisse une restauration se faire sans verrou.
- N2, coffre à la racine d'un point de montage resté vide : le reçu note le disque du dossier qui tient la copie ; un dossier présent sur un autre disque garde le reçu (`529c35d`). Le piège monte un vrai disque virtuel, l'éjecte et laisse le point de montage vide ; il échoue sans la vérification du disque.
- N3, 14 contournements du contrôle des suppressions : passage à une liste blanche (`92361a4`). Hors de la porte : seuls les éléments de `fs` qui lisent, `File` ouvert seulement, aucune méthode d'écriture, `custom_flags` limité aux constantes `FILE_FLAG_*`, aucun programme lancé, renommage du crate `platform` réservé à ce crate. Les 14 contournements posés dans le vrai code sont tous bloqués.
- N4, données personnelles hors du filet (corrigé aussi, faille repérée) : Signal traité comme un profil Chromium (seuls ses caches restent nettoyables), Evolution et Vivaldi sous Linux refusés, dossiers personnels et lieux protégés appliqués dans `~/Library/Containers/<id>/Data` (`d593348`). Réimport Kudu : la règle de base de données sur `~/.config/vivaldi` est écartée comme celle de Chrome, 469 règles conservées (`c15a77e`).
- N5, coupure pendant une copie entre disques : rien n'est perdu (la copie complète reste au coffre), reste de la source à retirer à la main. Corrigé au lot 4.0 de l'étape 4 (`9da62b8`).
- Les pièges S1 à S3 restent dans `crates/base/tests/seconde_relecture.rs` (`520b716`).

Preuves sur macOS : `cargo fmt`, `clippy`, 144 tests, les quatre `xtask` et `cargo deny` passent.

CI : le run `49214466114` (`92361a4`) a échoué sur Linux seul (la règle de base de données de Vivaldi visait le profil désormais protégé, corrigé par `c15a77e`). Le run `49216630215` (`c15a77e`) est vert sur Ubuntu, macOS et Windows.

## Étape 3, ligne de commande (2026-12-14)

| Morceau | Commit |
|---|---|
| Lieux du programme et réglages | `249911b` |
| Historique, arrêt entre deux éléments, ligne « restored » | `f485ced` |
| Noms des règles en anglais et en français | `1f087b7` |
| Code stable d'un élément et empreinte du plan | `b54f64c` |
| Programme `arkwren` : scan, clean, restore, history, rules, config | `9378383` |
| `--lang` lu avant l'aide | `36114a0` |
| Tests de bout en bout dans un HOME simulé | `53f9be7` |
| Documentation (`docs/cli.md`) | `9055c28` |
| Relecture du vérificateur : liste avant confirmation, empreinte élargie, simulations hors journal, mentions, tests | 5 commits après `10e0d8c` |

- clap 4.6.10, ctrlc 3.5.4, serde_json : MIT OR Apache-2.0, notés dans `THIRD_PARTY_NOTICES.md`.
- L'identifiant d'un élément changeant à chaque analyse (un reçu par action), la ligne de commande s'appuie sur
  un code stable (règle + chemin) et sur une empreinte du plan (éléments, tailles, dates, identités, destination).
  `clean --plan` refuse si l'empreinte a changé depuis l'affichage.
- Confirmation dans un terminal : la liste des éléments choisis s'affiche, puis il faut taper les six premiers
  caractères de l'empreinte. Sans terminal :
  `--apply --plan <12 caractères> --yes`. Réponse vide, fermée ou autre : annulé, code 3.
- Ctrl+C : test automatique sur macOS et Linux (3 000 fichiers, code 130, le reste intact). Sous Windows, envoyer
  Ctrl+C à un programme enfant n'a pas d'équivalent simple : l'arrêt entre deux éléments y est couvert par les
  tests de `base` seulement.
- Une simulation n'écrit plus rien dans le journal (elle y laissait des lignes « kept »).
- Limite connue : les règles des catégories app, browser, gaming et steam restent toujours gardées
  (« app-unknown ») tant que la détection des apps ouvertes n'existe pas (étape 4). La ligne de commande ne
  nettoie donc aujourd'hui que les caches système, GPU, développeur sans app à fermer, etc.
- Preuves sur macOS : `cargo fmt`, `clippy` (macOS et cible Linux), tous les tests, les quatre `xtask` et
  `cargo deny` passent.

## Étape 4, lot 4.0 (2026-12-14)

Plan accordé par Antoine le 2026-12-14 (« Oui, go ») : lot de 30 apps parmi les plus utilisées dans le monde
d'abord, puis les lots suivants jusqu'à couvrir toutes les règles d'apps avant la publication.

| Commit | Contenu |
|---|---|
| `0a13200` | Détection des apps ouvertes (`sysinfo` 0.40.5, MIT, seule la fonction `system`) : nom du processus et nom du fichier exécutable, sans tenir compte de la casse, nom coupé à 15 octets sous Linux accepté. Liste illisible : toutes les apps « inconnues », donc gardées. |
| `4f7d8df` | Liste sourcée `xtask/apps-to-close.json` (app, noms par système, sources https, règles). `cargo xtask apply-apps-to-close` l'écrit dans les règles, `import-kudu` l'applique après un import, `check-rules` échoue si une règle et la liste diffèrent. |
| `b2a1569` | Profils Linux des navigateurs dérivés refusés en entier, aussi en Flatpak et Snap : Opera, Opera GX, Thorium, Helium, Yandex, LibreWolf, Zen, Floorp, Waterfox. Les sources faibles sont gardées ici, car refuser ne fait que garder plus. |
| `bceb4bd` | Noms des programmes de 28 apps sur 70 règles. Seuls les noms à source vérifiée sont utilisés. |
| `4ebde3b` | Réimport Kudu avec les nouveaux profils protégés : règles d'affichage des bases Opera et Thorium écartées, racine `~/.zen` de Zen écartée (son cache dans `~/.cache/zen` reste). 467 règles. Trouvé par la CI Ubuntu (banc des règles). |
| `9da62b8` | N5 (choix 1 d'Antoine, « fais un ») : après la copie vérifiée vers un autre disque, l'original est d'abord renommé à côté (`.arkwren-leaving-<reçu>`), puis effacé. Une coupure ne laisse plus de demi-dossier à l'origine (la restauration marche) ; le lancement réel suivant finit le reste si la copie du coffre a toujours l'empreinte du reçu. Une source qui ne peut pas être renommée reste entière et sa copie est retirée (`source-busy`). Deux tests avec un disque monté (macOS). |
| `b229ec1` | La liste accepte un nom Windows en `.bin` (LibreOffice tourne sous `soffice.bin`). |
| `732ff2d` | Lot 2 des noms : 28 apps de plus sur 64 règles (navigateurs dérivés, apps de création et utilitaires, lanceurs de jeux Windows). Chaque nom a été retrouvé dans la page de sa source. |

Notes :
- Lot 1 : 91 couples app et système étudiés, 67 vérifiés, 22 faibles, 2 non vérifiés. 23 règles restent gardées faute
  de nom vérifié (dont Teams, dont les règles visent l'ancien client, Minecraft, Roblox, CapCut, Steam sous Linux,
  Epic, Spotify, Notion, Obsidian et OBS sous macOS). Pas de version Linux : Arc, WhatsApp, Notion, Figma, nouveau Teams.
- Les journaux de l'app Claude (partagés avec l'outil en ligne de commande) et ceux de mise à jour d'Edge restent gardés.
- Essai réel dans un HOME simulé : cache de VLC déplacé quand VLC est fermé, gardé quand un programme nommé VLC tourne.
  Le cache de Chrome a été gardé car le vrai Chrome tournait sur le Mac.
- Lot 2 : 33 apps étudiées, 28 retenues. Gardées faute de source primaire : Opera GX, DaVinci Resolve, Rockstar,
  Ubisoft, TeamViewer sous macOS, GIMP sous Windows, journaux EA dans ProgramData. Les règles qui couvrent plusieurs
  apps à la fois (conteneurs macOS, Snap, Flatpak) ne peuvent pas recevoir une liste de noms : elles restent gardées.
- Reste : lots suivants des noms d'apps
  (environ 267 règles restent sans nom, toutes gardées) ; un contrôle avant publication qui refuse une règle d'app sans nom.

## Étape 4, sous-étape 4.1 : parcours disque (2026-12-14)

Choix d'Antoine : option A (s'appuyer sur dua-core, « je te valide A »), avec le code copié dans notre dépôt.

| Commit | Contenu |
|---|---|
| `f55ec9d` | `vendor/dua-core` : dua-core 7.1.0 (MIT, Sebastian Thiel), copié tel quel depuis le paquet crates.io (SHA-256 `1227a310…aba32`, identique à l'index). Manifeste blake3 par fichier ; `check-vendor` refuse toute modification, et `check-unsafe` et `check-deletions` ne sautent `vendor/` que si la copie est intacte. Hors de l'espace de travail, fins de ligne gardées à l'octet. Relu : aucune écriture, suppression ni renommage dans son code (hors tests). |
| `fb6b64c` | `base::measure` : octets alloués comme `du`, dossiers compris ; lien physique compté une fois ; autre disque nommé, non parcouru ; clones APFS comptés en entier et signalés ; arrêt et progression. Totaux par dossier, additionnés en parallèle par chaque fil puis fusionnés. 10 tests en dossier temporaire (dont total égal à `du`, disque monté, fichier creux, clone). |
| `1ed871b` | `arkwren size CHEMIN [--top N]`, en français, anglais et JSON ; lecture seule. Test de bout en bout. |

Mesures (Mac M2 Max, 2026-12-14, `gen_tree.py` graine 20261124 : 500 331 entrées, 1 passage de chauffe puis 5 mesures alternées, charge moyenne entre 100 et 140 pendant les séries, donc chiffres absolus pessimistes) :

| Outil | Médiane | Min | Max | Mémoire max |
|---|---|---|---|---|
| arkwren size (8 fils, clones APFS lus) | 3,32 s | 2,82 | 3,54 | 25 Mo |
| dua 3.2.0 aggregate (8 fils, sans clones) | 3,20 s | 2,99 | 3,70 | 13 Mo |
| du -sk | 19,17 s | 17,98 | 19,51 | 2 Mo |

- Rapport à dua : 1,04 (cible : 1,3 au plus). Total identique à l'octet : 4 892 282 880 octets pour arkwren, dua et `du` (4 777 620 Kio), comme à l'étude.
- Première version (un seul fil additionnait tout) : 6,62 s, 2,2 fois dua. Corrigée avant commit.
- À refaire sur machine calme pour les chiffres absolus. Vitesse non mesurée sous Windows et Linux (totaux vérifiés par les tests en CI).
- Limites : un fichier à plusieurs liens est compté dans le premier dossier où il est vu (comme `du`, mais l'ordre du parcours varie) ; sous Windows, l'identifiant de chaque fichier est gardé pendant le parcours (pas de nombre de liens fourni), environ 40 octets par fichier (estimé).

## Étape 4, sous-étape 4.2 : carte, gros et vieux fichiers (2026-12-14)

Antoine, le 2026-12-14 : « fais toutes les étapes, arrête de me demander, fonce jusqu'à la fin ». Les choix sont faits
et notés ici ; restent soumis à son ordre exprès : signature réelle, publication, build de distribution, clés réelles,
achats, actions irréversibles.

- `base::measure_with` : en plus des totaux, les N plus gros fichiers et les N plus gros fichiers non modifiés depuis
  une durée, gardés par chaque fil dans un tas borné puis fusionnés (un fichier à plusieurs liens n'apparaît qu'une
  fois). Carte navigable : `root_folder`, `children(FolderId)`, `every_folder`, nombre de sous-dossiers.
- Index : totaux par dossier seulement (aucun nom de fichier), `Places::indexes/<blake3 du chemin>.json`, le précédent
  gardé en `.previous.json` ; `compare` donne les dossiers qui ont changé, plus gros écart d'abord, sans répéter les
  sous-dossiers d'un dossier apparu ou disparu.
- `arkwren size` : `--files N`, `--old JOURS`, `--save`.
- Mesures (même arborescence, charge 145 à 155) : carte avec 100 gros et 100 vieux fichiers, médiane 3,59 s (3,13 à
  3,97), 27 Mo ; avec `--save` (HOME simulé) 3,9 à 4,1 s, 57 Mo, index de 7,0 Mo pour 50 001 dossiers. Cible « 3 s et
  250 Mo » : mémoire largement tenue ; temps à remesurer sur machine calme (dua faisait 3,2 s sous la même charge).
- Limite : un chemin qui n'est pas de l'UTF-8 valide est écrit de façon approchée dans l'index.

## Étape 4, sous-étape 4.3 : doublons (2026-12-14)

- `base::find_duplicates` : taille, puis une seule entrée par fichier réel (un lien physique en plus est « un autre
  nom », jamais une copie), puis BLAKE3 des 64 premiers Kio, puis BLAKE3 complet. Fichiers du nuage non téléchargés
  jamais ouverts. Annulation et progression par étape. Listes triées sur place, sans copies.
- `base::duplicate_plan` : un candidat par copie que les contrôles acceptent. Nouveau contrôle `review_chosen_path`
  pour un dossier choisi par la personne (ses propres dossiers peuvent autoriser, jamais le système, un autre profil
  ou un endroit sensible ; le chemin passe par tous les contrôles habituels). Une copie dans `.git` ou exclue reste
  une copie et n'est jamais proposée.
- Une copie au moins reste toujours : le jeton est refusé si la sélection couvre tout un groupe (`LastCopy`), et
  juste avant le déplacement, la copie est rehachée et une autre copie hors sélection doit avoir le même contenu
  (sinon `no-copy-left`, rien ne bouge).
- `arkwren duplicates DOSSIER... [--keep newest|oldest] [--apply --plan --yes]`, confirmation partagée avec `clean`.
- Mesure (500 360 fichiers, dont 480 447 partagent une taille, charge 65 à 115) : 18,7 à 19,0 s, 277 à 281 Mo,
  37 groupes, 1,82 Go à libérer. Avant réécriture : 495 Mo. Pas de cible dans le plan ; le temps vient surtout de
  l'ouverture de 480 000 petits fichiers (temps système 50 s cumulé sur 8 fils).
- Choix fait sans demander (consigne du 2026-12-14) : la copie gardée est choisie par date (`newest` ou `oldest`) ;
  l'interface pourra laisser choisir copie par copie.

## Étape 4, sous-étape 4.4 : nettoyeurs spécialisés, première partie (2026-12-14)

- Déjà couverts par les règles avant cette étape : caches de navigateurs (sans fermeture forcée, `requiresClosed`),
  jeux (redistribuables exclus), outils de développement et d'IA.
- Nouveau `base::find_artifacts` : dossiers de compilation à côté du fichier qui marque le projet (12 écosystèmes) ou
  portant un `CACHEDIR.TAG`. **Jamais un dossier dont le dépôt git suit un fichier** : l'index git est lu directement
  (versions 2, 3, 4, SHA-1 et SHA-256, dossiers d'index clairsemé), sans lancer git ; index illisible ou scindé, on
  garde.
- `find_installers` (Downloads et Desktop par défaut), `find_trash` (macOS et Linux, suppression définitive avec la
  seconde confirmation `--for-good`; Windows laissé au système).
- `chosen_plan` : chaque dossier est parcouru en entier avec les contrôles « dossier choisi » ; un seul élément
  refusé à l'intérieur garde tout le dossier. Rien n'est présélectionné.
- `arkwren sweep artifacts|installers|trash`.
- Limites : sous Linux, vider la corbeille laisse le fichier `.trashinfo` de chaque élément (ignoré par les
  gestionnaires de fichiers) ; un dossier de plus de 100 000 entrées n'est pas proposé.
- Seconde partie (même jour) : traces de navigation et pièces jointes Mail.
  - `arkwren sweep traces` : fichiers d'historique de Chrome, Chromium, Edge, Brave, Vivaldi et l'historique de
    formulaires de Firefox. **Choix fait sans Antoine (option recommandée)** : on met le fichier entier à la
    corbeille, navigateur fermé, au lieu de modifier la base SQLite ligne par ligne. Plus simple, restaurable, pas de
    dépendance SQLite ; le navigateur recrée un historique vide. Cookies, mots de passe, cartes, favoris et sessions
    ne sont jamais proposés.
  - Le marqueur « choisi » devient un type d'autorisation à trois cas (règle, dossier choisi, trace). L'autorisation
    « trace » n'ouvre que les noms de fichiers listés, directement dans un profil reconnu ; tout autre fichier du
    profil reste refusé (test dédié).
  - Pièces jointes Mail : **choix fait sans Antoine** : au lieu de prouver qu'un compte est IMAP (lecture d'une base
    système protégée), règle `darwin.app.mail-downloads` sur le dossier « Mail Downloads », qui ne contient que des
    copies d'ouverture (source : Macworld). Jamais présélectionnée, copies inchangées depuis 30 jours, Mail fermé.
    Première règle écrite par le projet (origine `arkwren`).
- Antoine, le 2026-12-14 : « J'adore la bibliothèque gpui de zed pour le design ». gpui 0.3.0, Apache-2.0, dépôt
  séparé depuis le 2026-12-09, macOS, Windows et Linux, avant 1.0 (changements cassants annoncés). À l'étape 7 :
  essai court en gpui, comparé à Tauri et Svelte sur l'écran d'accueil, accessibilité vérifiée, puis choix d'Antoine.

## Étape 4, sous-étape 4.5 : applications (2026-12-14)

- macOS seulement. Windows et Linux : refus expliqué, le désinstalleur du système reste l'outil (noté comme limite).
- `arkwren apps list|remove|leftovers|orphans|reset`. Lecture des `Info.plist` par la crate plist 1.10.5 (MIT,
  mention ajoutée).
- Nouvelle autorisation « app » : seulement un paquet `.app` directement dans `/Applications` ou `~/Applications`
  (et son contenu, parcouru avant de bouger), jamais une app Apple, l'app fermée d'abord.
- **Preuve de départ** avant tout reste : aucune app installée avec cet identifiant ni du même éditeur (deux premiers
  segments, pour garder les aides d'une suite encore installée) et Spotlight (`mdfind`) n'en connaît aucune.
  Spotlight muet ou en échec : on garde. Correspondance par identifiant exact : proposée ; par nom : « incertaine »,
  jamais cochée. Orphelins : jamais cochés (une app sur un autre disque peut échapper aux deux tests).
- « Apps inutilisées » : date de dernière ouverture lue par `mdls` (Spotlight). Inconnue, l'app n'est pas classée
  inutilisée.
- Nouveau lanceur commun de commandes système : chemin absolu, pas de shell, délai, sortie bornée, les deux sorties
  vidées pendant l'exécution (l'ancien lanceur de `act.rs` peut bloquer sur une sortie de plus de 64 Ko ; il ne sert
  qu'à `ls -le` d'un seul fichier, gardé tel quel et noté).
- Tests : dossier personnel simulé, Spotlight remplacé par une doublure. Aucun essai sur le vrai `/Applications`.
- Limite : un paquet de plus de 100 000 entrées n'est pas proposé (plafond du parcours).

## Étape 4, sous-étape 4.6 : performance (2026-12-14)

- `arkwren startup list|disable` : éléments au démarrage (agents macOS, autostart Linux, dossier Démarrage Windows),
  cassés quand le programme visé a disparu. **Désactivation persistante et réversible** : le fichier va au coffre par
  la seule porte qui déplace des fichiers ; une restauration le remet. Seulement les éléments de la personne ; ceux de
  l'ordinateur sont affichés, pas touchés (ils demandent le service privilégié, étape 6).
- `arkwren processes list|end` : moniteur (CPU, mémoire) et fin de processus. On n'envoie qu'une demande d'arrêt
  (SIGTERM), seulement à un processus de la personne, hors liste protégée, et **seulement si le numéro désigne
  toujours le même processus** (même heure de démarrage, même nom). Windows : fin de processus non disponible.
- **Choix faits sans Antoine** : vider le cache DNS demande les droits administrateur, renvoyé au service de
  l'étape 6 ; le compactage des bases d'apps fermées n'est pas fait (bénéfice faible, les apps le font elles-mêmes,
  et ce serait écrire dans leurs fichiers).
- Clés Run du registre Windows et tâches planifiées : pas encore lues (étape 5.6, persistance).
- Mesures de l'étape 4 (tableau de PROMPT.md) : à refaire sur une machine au calme, avec `dua` et `du` le même jour ;
  les chiffres de 4.2 ont été pris avec une charge de 65 à 155.

## Étape 5, sous-étape 5.1 : moteur YARA-X (2026-12-14)

- YARA-X 1.25.0 (BSD-3, publié le 2026-11-26 sur crates.io) copié **sans modification** dans `vendor/yara-x`,
  `vendor/yara-x-macros`, `vendor/yara-x-parser`, avec manifestes d'empreintes blake3 (750, 8 et 307 fichiers)
  vérifiés par `cargo xtask check-vendor`. Branché par `[patch.crates-io]`. Licence recopiée mot pour mot.
- Modules par défaut de YARA-X (aucun n'accède au réseau, aucun ne demande de bibliothèque en C ; wasmtime compile
  un petit fichier C d'aide, ce qui exige un compilateur C : la vérification croisée Linux depuis le Mac exclut donc
  `security`, compilé nativement par la CI Ubuntu) ; avec un ensemble réduit, son code
  produisait 5 avertissements, d'où ce choix.
- `security::Engine` : règles compilées une fois, partagées ; un analyseur réutilisé par fil ; délai par fichier
  (30 s par défaut) ; fichier trop gros, illisible, trop lent ou analyse interrompue : « non analysé », jamais sain.
  Forme compilée exportable (pour livrer le paquet de règles déjà compilé, 5.2).
- Première règle du projet (5.3) : `rules/security/arkwren.yar`, fichier de test EICAR. Le fichier EICAR est
  assemblé pendant le test à partir de morceaux, jamais présent en entier dans le dépôt.
- Surveillance hebdomadaire (`.github/workflows/yara-x-watch.yml`) : signale une nouvelle version, ne met rien à jour.
- Compilation de YARA-X et wasmtime : environ 1 min 30 en plus sur cette machine.

## Étape 5, sous-étape 5.4 : archives (2026-12-14)

- zip 9.9.0 (MIT, deflate en Rust seulement), tar 0.4.46 et flate2 1.1.11 (MIT ou Apache-2.0).
- Lecture en mémoire uniquement, rien n'est écrit sur le disque. Limites : profondeur 4, 10 000 entrées, 128 Mo par
  entrée, 512 Mo au total, rapport de décompression 250, 60 s. Entrée chiffrée, archive abîmée ou limite atteinte :
  « non analysé », jamais sain.
- Tests : 20 variantes EICAR (seul, avec espaces, zip, gzip, tar, tar.gz, imbrications jusqu'à 3 niveaux), bombes
  zip et gzip arrêtées, profondeur, nombre d'entrées, délai, chiffrement, archive abîmée, et fuzzing proptest
  (256 cas d'octets au hasard et d'archives modifiées : ni plantage ni dépassement).
- Note pour Antoine (question du 2026-12-14) : Arkwren sera un deuxième avis à la demande, pas un antivirus en temps
  réel. Le blocage avant ouverture demande une autorisation Apple (Endpoint Security) et un pilote signé Microsoft :
  projet à part, à décider plus tard.

## Étape 5, sous-étape 5.5 : cache des verdicts et fichiers connus comme sains (2026-12-14)

- Cache enregistré par `base` (fichier interne, écriture atomique) : chemin, taille, date, SHA-256, verdict. Seul
  « aucune règle ne correspond » est réutilisé, et seulement si taille, date, empreinte et règles sont identiques ;
  une détection ou un fichier non analysé en entier est toujours réanalysé. Règles changées : cache vidé.
- Liste locale de fichiers sains (une empreinte SHA-256 par ligne) : un fichier connu comme sain **garde sa
  détection**, le rapport montre les deux. sha2 0.11.3 (MIT OR Apache-2.0).
- Pas encore fait : le sous-ensemble réel de CIRCL hashlookup (CC BY) n'est pas téléchargé (taille à choisir,
  mention à ajouter avec les données), et la consultation en ligne n'est pas codée. Elle restera désactivée par
  défaut et expliquée, car elle envoie l'empreinte des fichiers.

## Étape 5, sous-étape 5.2 : paquet de règles, partie 1, mécanisme (2026-12-14)

- Tri **règle par règle** : la licence vient de la métadonnée `license` de la règle, sinon de la licence du dépôt
  quand tout le dépôt en a une seule. Licence absente, inconnue ou refusée (GPL, NC, SA, ND, propriétaire) : règle
  exclue, avec sa raison dans le rapport. Paquet principal : MIT, CC0-1.0, CC-BY-4.0, DRL-1.1. Elastic-2.0 reconnue
  mais réservée au paquet séparé. Un fichier qui ne compile plus une fois filtré est exclu en entier.
- Lecture des règles par l'arbre syntaxique de yara-x-parser (copie inchangée).
- Paquet : en-tête, manifeste JSON (version, empreinte SHA-256 des règles compilées, liste des règles avec source,
  licence, auteur), règles compilées, signature Ed25519 (ed25519-dalek 3.0.0, BSD-3). Ouverture : signature, puis
  empreinte, puis version ; plus ancien que celui en service : refusé. Le précédent est gardé, retour arrière
  possible (seul cas où une version plus ancienne est acceptée, et toujours avec signature valide).
- Clé de test fixe dans les tests seulement ; la vraie clé sera créée par Antoine et n'entre jamais dans le dépôt.
- Reste pour la partie 2 : télécharger les vraies sources à un commit figé, rapport de licences en CI.

## Étape 5, sous-étape 5.2 : paquet de règles, partie 2, vraies sources (2026-12-14)

- Sources figées par empreinte dans `crates/security/rule-sources.json` : ReversingLabs (MIT, commit e0a0be5),
  signature-base (DRL 1.1, commit a64d708), Elastic protections-artifacts (Elastic License 2.0, commit 7e5ed1d,
  paquet séparé), YARAify (licence par règle ; flux quotidien sans empreinte fixe, empreinte notée à chaque build ;
  téléchargement libre sans compte, vérifié le 2026-12-14). Aucune source interdite.
- `scripts/fetch-rule-sources.sh` télécharge et contrôle ; `cargo xtask rule-pack <sources> <sortie> [version]`
  construit, écrit le rapport de licences et échoue si une règle gardée a une licence non permise. Tâche CI
  « Rule pack licences » qui garde les rapports.
- Mesuré le 2026-12-14 : paquet principal 8 363 règles gardées (DRL 5 124, CC0 1 324, MIT 1 242, CC BY 673),
  939 exclues ; paquet Elastic 3 153 règles. Principales exclusions : ~650 règles de signature-base qui utilisent
  des variables propres à leur scanner (nom, chemin, extension du fichier), 130 YARAify en NC/SA/ND, 90 Apache-2.0,
  quelques licences inconnues.
- À faire plus tard : fournir les variables nom, chemin et extension pour récupérer ces ~650 règles ; mesurer les
  fausses alertes sur des dossiers d'apps saines (exigé en fin d'étape 5) ; joindre le texte de l'Elastic License au
  paquet Elastic lors de la livraison (étape 8).

## Étape 5, sous-étape 5.6 : persistance (2026-12-14)

- `base::persistence_items(os, racine, dossier personnel)`, lecture seule, testé sur un faux système.
  macOS : agents et daemons launchd (système, administrateur, utilisateur) avec programme lancé et bibliothèques
  injectées (`DYLD_INSERT_LIBRARIES`), éléments de connexion intégrés aux apps, plugins de tuile du Dock,
  extensions de noyau, base des extensions système, plugins d'autorisation et d'annuaire, importeurs Spotlight,
  générateurs QuickLook, scripts périodiques, scripts de démarrage historiques, règles emond, crochets de connexion
  et de déconnexion, profils de shell. Linux : systemd, cron, autostart, profils de shell. Windows : dossiers de
  démarrage (utilisateur et tous) et tâches planifiées.
- Signature (macOS) par `codesign -dv` puis `codesign --verify --strict` : Apple, Developer ID (autorité et
  équipe), ad hoc, non signé, signature cassée, ou inconnu (jamais lu comme signé). `codesign` ajouté à la liste des
  programmes autorisés du lanceur, qui garde maintenant aussi la sortie d'erreur.
- Nouveauté : les clés du dernier inventaire sont gardées dans un fichier interne, un élément absent de la liste
  est nouveau.
- Pas encore fait : base BTM (format binaire, demande les droits administrateur), extensions d'applications
  (registre des plugins), bibliothèques « proxy » (analyse Mach-O), crontabs utilisateurs (droits administrateur) ;
  Windows : clés Run, services et abonnements WMI (lecture du registre à ajouter dans `platform`). Commande
  `arkwren security` à brancher avec le scan.

## Étape 5, sous-étape 5.7 : comportement (2026-12-14)

- `security::assess` : indices pondérés par élément de démarrage (signature cassée 3, bibliothèques injectées 3,
  non signé 2, dossier temporaire ou Téléchargements 2, ad hoc 1, chemin caché 1, programme absent 1, nouveau 1).
  Signalé à partir de 3, avec toutes ses raisons, le plus fort en premier. Ne déplace, ne désactive et ne met
  jamais rien en quarantaine. Les extensions de navigateur aux permissions excessives s'ajouteront avec la 5.9.

## Étape 5 : fausses alertes mesurées (2026-12-14, chiffre publié)

- Mesure en lecture seule sur le Mac d'Antoine, commande `cargo xtask measure-pack` : `/System/Applications`
  (14 217 fichiers) et `/Applications` (599 934 fichiers), toutes des apps saines.
- Premier paquet (avec YARAify) : 590 fichiers signalés à tort sur les apps Apple, environ 41 000 sur les apps
  installées, tous par YARAify (154 règles) sauf 5 fichiers par signature-base (3 règles) ; ReversingLabs : 0.
- Décision (recommandation appliquée, à confirmer par Antoine) : YARAify passe dans un paquet « communauté » non
  installé par défaut ; les 3 règles de signature-base et 2 règles Elastic qui se déclenchaient sont exclues exprès
  (`denied` dans `crates/security/rule-sources.json`, avec la raison).
- **Résultat publié : paquet principal (6 366 règles) : 0 fichier signalé sur 614 151 fichiers d'apps saines.**
  Paquet Elastic (3 153 règles) : 2 fichiers avant exclusion de ses 2 règles, 0 sur les apps Apple.
- Limite : un seul Mac, un seul jeu d'apps ; aucun taux de détection n'est annoncé (non mesuré).

## Étape 5, sous-étape 5.8 : quarantaine chiffrée, partie 1 (2026-12-14)

- Nouvelle façon de retirer un fichier : `Disposal::Quarantine`, dans la seule fonction qui déplace des fichiers.
  Le fichier est lu (fichier seul, pas de dossier, pas de lien, 256 Mo au plus), relu pour vérifier qu'il n'a pas
  changé, scellé (XChaCha20-Poly1305, nonce aléatoire, lié au numéro du reçu et au chemin d'origine) dans le
  dossier de quarantaine, puis l'original est retiré par le même chemin que les copies vers un autre disque
  (empreinte notée avant, reprise après coupure).
- Sans clé : le fichier est gardé (`no-quarantine-key`). La restauration ordinaire refuse (`NeedsKey`) ;
  `restore_quarantined` exige la même clé, le même reçu et le même chemin, n'écrase jamais rien (fichier neuf
  à côté puis renommage sans remplacement), remet date et droits d'origine, puis efface la copie scellée.
- Tests sur dossier personnel simulé : sans clé, mauvaise clé, bonne clé, fichier recréé à l'origine (rien
  écrasé), copie scellée modifiée (refusée).
- Partie 2 : clé de 32 octets dans le trousseau du système (`base::quarantine_key(&SystemKeychain, créer)`),
  bibliothèque `keyring` 4.2.0 (choix recommandé appliqué : une seule dépendance pour les trois systèmes ;
  inconvénient : environ 120 dépendances de plus sur Linux, pour le Secret Service). Créée une fois, relue pour
  vérifier, jamais remplacée si la valeur trouvée est anormale (sinon toute la quarantaine serait perdue). Tests
  sur un trousseau en mémoire, jamais le vrai. La commande qui s'en sert arrive avec `arkwren security`.
- À trancher à l'étape 6 : si le service tourne en administrateur, le trousseau de l'utilisateur n'est pas le
  sien ; la clé devra alors vivre côté service.

## Étape 5, sous-étape 5.9 : extensions de navigateur, partie 1 (2026-12-14)

- `base::browser_extensions(os, dossier personnel)`, lecture seule : Chrome, Brave, Edge, Chromium, Vivaldi, Opera
  (manifestes de chaque profil, version la plus haute, nom traduit lu dans la langue par défaut) et Firefox
  (liste des modules du profil, extensions seulement, parties de Firefox exclues, état activé ou non).
- Chaque extension donne ses autorisations et, à part, celles qui portent loin : tous les sites, cookies,
  historique, débogueur, échange avec des programmes, proxy, gestion des autres extensions, presse-papiers,
  capture d'écran, blocage des requêtes, réglages de confidentialité, effacement des données.
- Pas encore fait : les réglages de confidentialité modifiables et annulables. Il faut d'abord une liste précise de
  réglages sûrs à changer par système (beaucoup demandent les droits administrateur ou sont réécrits par
  l'application ouverte) ; à proposer à Antoine avant de coder.

## Étape 5, sous-étape 5.9 : vue des autorisations des apps (2026-12-14)

- `base::app_permissions(racine, dossier personnel)`, lecture seule, macOS : bases de consentement (`TCC.db`) de la
  personne et du système, lues par `/usr/bin/sqlite3 -readonly -json` (ajouté à la liste fermée des programmes).
  Chaque décision : service, type (caméra, micro, disque complet, écran, clavier, automatisation…), app ou chemin,
  accordée, refusée, limitée ou non décidée, date, et si elle porte loin. Schéma de macOS 11 et plus (`auth_value` :
  0 refusé, 1 inconnu, 2 accordé, 3 limité ; source : guides publics d'analyse de TCC, Apple ne documente pas la
  base). Base illisible (sans accès complet au disque) : signalée avec la raison, jamais devinée.
- Commande `arkwren security permissions` ; refus propre hors macOS. Windows (registre `ConsentStore`) noté pour
  plus tard.

## Étape 5, sous-étape 5.9 : réglages de confidentialité annulables (2026-12-14)

- Choix fait seul (Antoine : « tu n'as pas besoin de mon accord ») : seuls les réglages par personne documentés par
  leur éditeur, sans droits administrateur. Linux GNOME : `remember-recent-files`, `remember-app-usage`,
  `send-software-usage-stats`, `report-technical-problems` de `org.gnome.desktop.privacy` (source : le fichier
  `gschema.xml` officiel de gsettings-desktop-schemas, lu le 2026-12-14). macOS et Windows : rien, Apple et
  Microsoft ne documentent ces réglages que pour les administrateurs (profils MDM, stratégies de groupe).
- Le changement passe par la porte unique (`act.rs`) : `change_setting` vérifie que la valeur est celle montrée,
  écrit d'abord la ligne du journal (valeur d'avant), change, relit ; `undo_setting` remet la valeur d'avant
  seulement si le réglage a encore la valeur donnée par l'outil. Lecture et écriture par `/usr/bin/gsettings`.
- Commande `arkwren security privacy list|change|history|undo`. Tests sur un magasin en mémoire ; le vrai
  `gsettings` n'est jamais modifié par un test (la commande réelle n'est pas essayée en écriture en CI).

## Étape 5, sous-étape 5.10 : second avis de Microsoft Defender (2026-12-14)

- `base::defender_opinion(chemin)` (Windows) : `MpCmdRun.exe -Scan -ScanType 3 -File <chemin> -DisableRemediation`,
  d'après la documentation Microsoft (learn.microsoft.com, page « Use the command line to manage Microsoft Defender
  Antivirus », lue le 2026-12-14) : avec cette option, Defender ne touche pas le fichier. Code 0 = rien trouvé ;
  code 2 = menace trouvée OU erreur d'analyse (Microsoft ne les distingue pas) : affiché comme tel, jamais comme une
  détection certaine. Tout autre cas = avis indisponible, jamais « sain ».
- Seul le chemin fixe `C:\Program Files\Windows Defender\MpCmdRun.exe` est autorisé dans le lanceur (pas les
  dossiers versionnés de ProgramData). Microsoft indique que l'outil demande une invite administrateur : sans elle,
  l'avis peut revenir « indisponible » ou « menace ou erreur » ; à vérifier sur un vrai Windows à l'étape 6.

## Étape 5 : commande `arkwren security` (2026-12-14)

- `security pack install|status|rollback`, `security scan` (détection puis plan, simulation, puis quarantaine
  chiffrée avec code de confirmation, comme le nettoyage), `security startup`, `security extensions`,
  `security defender`. `restore` rouvre un élément en quarantaine avec la clé du trousseau.
- La clé publique des paquets dans le produit est pour l'instant la clé de DÉVELOPPEMENT (son secret est dans
  `xtask`) : n'importe qui peut signer un paquet avec. Elle doit être remplacée par la vraie clé, créée par
  Antoine, avant toute publication (étape 8). Un test de `xtask` vérifie le lien pour qu'on ne l'oublie pas.
- Tests de bout en bout sur dossier personnel simulé : pas de paquet (refus), installation, paquet plus ancien
  refusé, EICAR assemblé pendant le test et trouvé, fichier ordinaire non signalé, simulation qui ne déplace
  rien, extensions lues dans le dossier simulé. La mise en quarantaine réelle n'est pas testée par la ligne de
  commande (elle écrirait dans le vrai trousseau) ; elle l'est dans `base` avec une clé de test.

## Décision : 100 % Rust (2026-12-14)

- Antoine : « Je ne veux pas une ligne qui n'est pas du Rust ». Tout le code écrit par nous est en Rust.
- Interface (étape 7) : gpui 0.3.0 (Apache-2.0, vérifié sur crates.io le 2026-12-14) au lieu de Tauri + Svelte ;
  plan B iced 0.14 (MIT). Le squelette Tauri et Svelte (7 fichiers) sera retiré au début de l'étape 7, avec la
  tâche « Frontend (Svelte) » de la vérification en ligne.
- Le script shell de téléchargement des sources de règles est remplacé par `cargo xtask fetch-rule-sources`
  (ureq 3.6.0, sha2, tar, flate2, zip ; outil de développement seulement, jamais dans le produit). Essai réel :
  mêmes empreintes, même paquet principal (6 366 règles, même taille au octet près).
- Antoine (2026-12-14) : « Si elle a des risques avec le C, transforme-le en Rust ». Fait :
  - téléchargement des règles chiffré par rustls-rustcrypto (Rust pur) au lieu d'aws-lc (C) ; essai réel réussi ;
  - empreintes BLAKE3 en Rust pur (`pure`) réparties sur les cœurs (`rayon`). Mesuré sur le Mac d'Antoine :
    C NEON 1,59 Go/s, Rust pur un cœur 0,27 Go/s, Rust pur plusieurs cœurs 2,81 Go/s.
  - Restent en C : `helpers.c` de wasmtime (50 lignes, macOS et Linux, moteur YARA-X) ; objc2-exception-helper et
    embed-resource, amenés par Tauri, qui partiront avec Tauri à l'étape 7.
  - Conséquence : la vérification croisée Linux depuis le Mac ne couvre plus que `base` (la commande `cli` tire le
    moteur et son C) ; Ubuntu vérifie tout en ligne.
- Restent hors Rust, parce que ce ne sont pas des programmes : règles YARA, règles de nettoyage JSON, réglages TOML,
  documentation Markdown, fichiers YAML de GitHub. Dans des bibliothèques tierces : un peu de C (wasmtime, et
  aws-lc pour le chiffrement du téléchargement dans `xtask`), les programmes graphiques de gpui.

## Étape 5 bis, sous-étape 5b.2 : tableau d'état (2026-12-14)

- `base::Sampler` et `base::health_score`, lecture seule : processeur (global, par cœur, charge moyenne), carte
  graphique, mémoire et échange, disques, débits réseau, capteurs de température, batterie (charge, santé, cycles ;
  starship-battery 0.12.0, ISC), cinq processus les plus actifs.
- Note sur 100, raisons dites : moins de 10 % de mémoire ou de disque libre (−20), plus de la moitié de l'échange
  utilisée (−10), capteur à 90 °C ou à son seuil critique (−15), processeur au-dessus de 90 % (−10), batterie sous
  80 % de sa capacité neuve (−10). Deux montages d'un même espace (macOS : `/` et `/System/Volumes/Data`) comptent
  une fois. La « pression mémoire » de macOS n'est pas lue telle quelle : approchée par mémoire libre et échange.
- Commande `arkwren status [--watch S] [--count N]`, JSON par relevé. Essai réel sur le Mac d'Antoine (lecture) :
  note 70 ; disque à 2 % libre (59 Go sur 2 To).

## Étape 5 bis, sous-étape 5b.1 : tâches d'entretien (2026-12-14)

- Déjà couvert par les règles de nettoyage (aperçu, corbeille, restauration) : vignettes Quick Look
  (`darwin.system.5`), vignettes Linux (`linux.system.3`) et Windows (`win32.system.6`), états de fenêtres
  (`darwin.system.7`, passé de 1 à 30 jours comme le plan le demande).
- Rapports, lecture seule (`base::maintenance`) : préférences illisibles (lues avec la crate `plist`, fichier gardé),
  éléments de démarrage dont le programme a disparu, état de Spotlight (`mdutil -s /`), vérification du disque
  (`diskutil verifyVolume /`, sans réparation ; demande souvent les droits). `command.rs` tient ces programmes à leur
  usage en lecture (`sqlite3 -readonly`, `mdutil -s`, `diskutil verifyVolume`), test à l'appui.
- Changements, dans la porte unique : cache Quick Look (`qlmanage -r cache`, vérifié par l'aide du programme), cache
  DNS (Windows `ipconfig /flushdns`, Linux `resolvectl flush-caches`, docs officielles ; macOS demande les droits
  administrateur : refusé jusqu'au service de l'étape 6), compactage SQLite des bases de Mail, Safari et Messages :
  app fermée, `quick_check` avant, copie de la base et de ses journaux d'abord, `VACUUM`, `quick_check` après,
  copie remise si échec.
- Écartés, avec la raison : tâches périodiques (le programme `periodic` n'existe plus sur le macOS d'Antoine),
  reconstruction de Spotlight (droits administrateur, seulement l'état est montré), purge des anciennes
  notifications (base ouverte en permanence par le système : risque de la casser).
- Les vraies commandes (qlmanage, ipconfig, resolvectl) ne sont jamais lancées par un test : seule la simulation
  l'est. Le compactage est testé sur une base créée dans un dossier temporaire.

## Étape 5 bis, sous-étape 5b.3 : partie Intel des apps (2026-12-14)

- Lecture des en-têtes universels en Rust (`base::universal`) : les fichiers de classes Java, qui ont le même nombre
  magique, sont écartés par le nombre de tranches et la taille. Testé sur des en-têtes écrits à la main.
- Retrait dans la porte unique : copie `ditto` à côté, `lipo -remove x86_64` sur chaque fichier de la copie,
  `codesign --verify --deep --strict` et Gatekeeper sur la copie, puis original à la corbeille et copie renommée.
  Toute erreur avant la corbeille retire la copie et laisse l'app intacte. Refus : apps Apple, App Store
  (`_MASReceipt`), hors des deux dossiers d'apps, ouvertes, ou dont la signature d'origine ne se vérifie pas.
- Testé sur une fausse app signée ad hoc dans un dossier temporaire (copie allégée vérifiée, original intact).
  L'échange avec la vraie corbeille n'est jamais lancé par un test.
- Commande `apps intel [APP] [--apply] [--yes]`.

## Étape 5 bis, sous-étape 5b.4 : nettoyages précis (2026-12-14)

- Déjà couverts par des règles : firmwares iPhone et iPad (`darwin.system.21`, `.22`), caches Xcode et des
  simulateurs, cache Homebrew.
- Métadonnées du Finder : `sweep finder-metadata /Volumes/NOM`, disque externe seulement (monté directement sous
  `/Volumes`, listé par le système, système de fichiers local), jamais réseau. `.DS_Store` et `._` orphelins
  seulement : un `._` dont le fichier compagnon existe porte ses étiquettes et reste. Testé dans un dossier
  temporaire ; aucun vrai disque externe n'était branché pour un essai réel.
- Homebrew et simulateurs par leur propre commande, avec aperçu (`brew cleanup --dry-run`,
  `simctl list devices unavailable`) ; `command.rs` n'accepte ces programmes que dans leur forme en lecture.
  Syntaxe de `simctl delete unavailable` lue dans l'aide d'Apple citée sur Ask Different (le garde-fou McpHub
  bloque `simctl` dans mon terminal ; je ne l'ai pas contourné).
- Time Machine : état et instantanés locaux, pour information, sans suppression.
- Écarté : suppression des sauvegardes Time Machine ratées. Sur les Mac actuels, les sauvegardes sont des
  instantanés APFS gérés par Time Machine, et leur suppression demande les droits administrateur : rien à faire
  sans risque ici. À revoir avec le service de l'étape 6 si un besoin réel apparaît.
- CI en ligne arrêtée le 2026-12-14 : GitHub refuse de lancer les tâches (paiement du compte en échec ou plafond
  de dépenses atteint). Toutes les vérifications passent en local ; à relancer une fois la facturation réglée.

## Étape 5 bis, sous-étape 5b.5 : confort (2026-12-14)

- `uninstall` : retire définitivement les réglages, exclusions, cartes de disque, paquets de règles et la liste des
  éléments de démarrage déjà vus. Garde le journal (demandé par le plan), le coffre et la corbeille interne s'ils
  contiennent quelque chose, la quarantaine, les copies d'entretien et le journal des réglages modifiés. Chaque
  chemin est vérifié à l'intérieur des deux dossiers de l'outil ; un lien est refusé. Le fichier du programme
  reste en place (son chemin est affiché) : l'installeur de l'étape 8 saura le retirer.
- `completions` : scripts bash, zsh, fish, PowerShell et elvish par la crate `clap_complete` 4.6.12 (MIT ou
  Apache-2.0). Syntaxe des scripts bash et zsh vérifiée (`bash -n`, `zsh -n`).
- L'étape 5 bis est terminée. Mise à jour automatique : étape 8, comme prévu.

## Étape 6, sous-étape 6.1 : cœur du service (2026-12-14)

- Crate `service` : protocole version 1 (`docs/service.md`), trames bornées à 64 Ko, débit borné (30 demandes en
  10 s), autorisation du client (`Policy`), session par connexion, plans construits par le service à partir
  d'identifiants de règles de sa propre liste, exécution d'une sélection par jeton à usage unique en repassant
  par `base::execute` (donc tous les contrôles de la porte unique).
- Aucun champ « chemin » n'existe dans une demande ; un champ inconnu rend le message invalide.
- Le service ne supprime jamais définitivement et ne met rien en quarantaine.
- Tests (`crates/service/tests/service.rs`, dossier personnel simulé) : client non signé, mauvaise équipe, mauvais
  identifiant, client distant, polkit refusé ou absent, message malformé (7 formes), version inconnue, trame trop
  grande (corps non lu), règle hors périmètre, plan inconnu, jeton forgé, rejeu refusé, plan d'une autre connexion
  refusé, débit dépassé.
- Mode développement : fonction `dev` de la crate, absente par défaut.
- **Reste pour 6.2, non fait** : l'écoute réelle (socket Unix, canal nommé), la lecture de l'identité du client
  auprès du noyau (jeton d'audit macOS et vérification de signature, identité du canal Windows et signature,
  `SO_PEERCRED` et polkit sous Linux), l'inscription auprès du système (`SMAppService`, service Windows, unité et
  minuterie systemd), le scan planifié et le mode réduit de l'application.
- **Impossible à tester sans signature réelle, à ne pas supposer** : la vérification de signature du client sur
  macOS et Windows, l'approbation du daemon dans les Réglages de macOS, l'autorisation polkit réelle. Les tests
  actuels utilisent des identités fabriquées.
- Choix fait seul : la liste des règles du service est son périmètre entier (pas de liste noire). Quelles règles
  y entrent se décide en 6.2, avec les opérations qui demandent vraiment des droits élevés.

## Étape 6, sous-étape 6.2, partie Mac (2026-12-14)

- Programme `arkwren-service` : `serve` (écoute) et `scan` (scan planifié qui signale, sauve
  `scheduled-report.json`, ne change rien).
- Écoute sur socket Unix (`transport.rs`) : socket ancien remplacé, autre fichier laissé, client muet 30 s écarté.
- Identité du client sur macOS (`macos.rs`) : utilisateur et jeton d'audit donnés par le noyau (crate `nix`),
  signature vérifiée par le système sur le programme que le jeton désigne (crate `security-framework`), exigence
  « chaîne Apple, équipe TB8CC687M3, identifiant com.soflution.arkwren ». Jamais le numéro de processus.
  Aucun `unsafe` ajouté : les deux crates offrent des fonctions sûres.
- Testé sur un vrai socket : le programme de test, non signé par l'équipe, est refusé par le contrôle du
  système ; l'utilisateur lu auprès du noyau est le bon. Bout en bout essayé à la main en mode développement
  dans un dossier personnel simulé (service absent puis présent).
- Ligne de commande : `service status`, et `maintenance run dns-flush` sur macOS passe par le service. Service
  absent : mode réduit expliqué, code 3.
- Choix faits seul :
  1. Aucune règle de nettoyage ne demande les droits administrateur aujourd'hui : la liste de règles du service
     publié est vide, et il lance une liste fermée de tâches (`dns-flush` seulement).
  2. Vidage DNS sur macOS : `dscacheutil -flushcache` seul (manuel d'Apple). Le signal HUP à mDNSResponder,
     souvent cité, n'est pas dans son manuel : non utilisé.
  3. Le scan planifié tourne au nom de la personne (il lit son dossier personnel), pas dans le daemon root.
- **Non fait** : l'inscription auprès de macOS (`SMAppService`) demande un paquet d'application signé : elle se
  fera avec l'interface (étape 7) et la signature (étape 8). Windows (canal nommé, service système, signature)
  et Linux (`SO_PEERCRED`, polkit, systemd) : non écrits, en attente de la vérification en ligne ; sur ces
  systèmes `serve` refuse tout client (Linux) ou refuse de démarrer (Windows).
- **Jamais testé, à ne pas supposer** : un client réellement signé par l'équipe accepté par le service publié ;
  le service lancé en root par launchd ; le vidage DNS réel (seule la simulation a tourné).

## Étape 7, sous-étape 7.1 : écran d'accueil en gpui (2026-12-14), À VALIDER PAR ANTOINE

- Nouvelle crate `crates/ui`, programme `arkwren-app`. gpui 0.3.0 et gpui_platform 0.3.0 (Apache-2.0), options
  `font-kit` (texte sur macOS), `wayland` et `x11` (Linux), comme le demande la documentation gpui.rs.
  `cargo deny` passe. Sur Mac, gpui ne compile aucun code C.
- Écran : barre latérale (seul « Accueil » actif, les autres marqués « Plus tard », non cliquables), note de santé
  avec ses raisons, espace disque et mémoire libres, bouton « Analyser » (compte, enregistre, ne retire rien),
  dernière analyse. Clair et sombre suivent le système (`--appearance light|dark` pour forcer). Français et anglais.
- Aucune logique dans l'interface : le comptage est dans `base::analyse_and_report`, partagé avec le scan planifié.
- Icônes : sept dessins au trait faits pour le projet (`crates/ui/assets/icons`), aucun repris d'ailleurs.
- Accessibilité vérifiée sur l'app lancée : titre, bouton et chaque texte sont lus par l'arbre d'accessibilité de
  macOS ; le bouton s'active par cet arbre. Non vérifié : VoiceOver à l'oreille, navigation au clavier complète.
- Captures : `docs/ecrans/accueil-clair.png` et `accueil-sombre.png` (app lancée dans un dossier personnel simulé).
- Erreur trouvée grâce à l'écran et corrigée (`8f650ca`) : le disque de démarrage comptait deux fois dans la note
  (ses deux points de montage donnaient un espace libre différent de quelques blocs). Note réelle : 70, pas 50.
- **Pas encore fait** : le squelette Tauri et Svelte reste en place tant qu'Antoine n'a pas validé cet écran.
  Windows et Linux : jamais compilés (vérification en ligne bloquée) ; les paquets Linux de gpui sont ajoutés à la CI.

## Étape 7, sous-étape 7.2 : tableau de bord et scan récurrent (2026-12-14), À VALIDER PAR ANTOINE

- Antoine a refusé le premier écran d'accueil (« pourrie », trop pauvre face aux concurrents). Il a montré quatre
  captures de CleanMyMac : il veut la richesse (menus, options, chiffres), pas leur style néon. Mole (GPL) non regardé.
- Accueil refait en tableau de bord vivant, rafraîchi toutes les 2 secondes : note de santé, processeur (courbe,
  charge), mémoire et échange, disque, réseau (courbe, reçu et envoyé), processeur cœur par cœur, température la
  plus haute, batterie (charge, santé, cycles), carte graphique, six programmes qui consomment le plus.
- Navigation : la barre latérale ouvre « Accueil » et « Réglages ». Les six autres rubriques restent « Plus tard ».
- Scan récurrent : réglage `scan-schedule` (off, daily, weekly, monthly), dans l'écran Réglages et par
  `arkwren config set scan-schedule weekly`. Sur macOS : agent de lancement dans `~/Library/LaunchAgents`, chargé
  par `launchctl bootstrap gui/<uid>`, qui lance `arkwren-service scan` à 12 h 30 (chaque jour, chaque lundi, ou le
  premier du mois). Le choix n'est enregistré qu'une fois le système d'accord.
- Le scan planifié cherche maintenant aussi les malwares dans Téléchargements et Bureau, si un paquet de règles est
  installé ; le rapport dit combien de fichiers suspects, ou que la recherche n'a pas eu lieu. Il ne retire rien.
- Choix faits seul : heure fixe 12 h 30 ; dossiers Téléchargements et Bureau seulement (là où arrivent les fichiers).
- **Jamais essayé pour de vrai** : le chargement de l'agent par `launchctl` (cela inscrirait une tâche dans la vraie
  session d'Antoine). Essayé : le texte de l'agent, la simulation, et le refus quand le programme de scan manque.
- **Non fait** : Windows et Linux pour la récurrence (refus expliqué) ; la désinstallation ne retire pas encore
  l'agent ; les écrans Nettoyage, Applications, Fichiers, Performance, Sécurité, Historique et un écran d'activité
  (espace gagné au fil du temps).
- Piège noté : macOS ne redessine pas une fenêtre cachée ; pour capturer l'app il faut la mettre devant.
- Le cache de compilation (`target/debug`, 70 Go) a été vidé : le disque d'Antoine était tombé à 9 Go libres.

## Étape 7, sous-étape 7.3 : écran Nettoyage (2026-12-14), À VALIDER PAR ANTOINE

- Rubrique « Nettoyage » ouverte dans la barre latérale : Analyser, liste par catégorie (taille, nombre, app à fermer),
  cases à cocher, Aperçu (simulation), puis « Mettre à la corbeille », actif seulement si la sélection est exactement
  celle de l'aperçu. Corbeille seulement, jamais de suppression définitive ni de quarantaine.
- Les lignes dont l'app à fermer est inconnue sont montrées grisées, non cochables (le moteur les garde de toute façon).
- Les nettoyages faits par un outil externe (pnpm, uv, Docker) ne sont pas proposés dans cet écran.
- Essayé dans un HOME simulé : aperçu juste, 2 éléments déplacés dans la corbeille interne, 1 gardé car Chrome ouvert,
  historique à jour. Test ajouté en dossier temporaire.
- Reste : Sécurité, Applications, Fichiers, Performance, Historique, écran d'activité. Voir `docs/reprise.md`.

## Étape 7, sous-étape 7.4 : écran Sécurité (2026-12-15)

- Analyse rapide des dossiers Téléchargements et Bureau, comme le scan planifié. Le sélecteur permet
  aussi de choisir des fichiers ou des dossiers. Analyse locale en arrière-plan, arrêt possible.
  Si le paquet de règles manque ou ne peut pas être vérifié, aucune analyse n'est annoncée.
- Chaque alerte montre le chemin, la taille et les règles, y compris les entrées d'archive.
  Les éléments non analysés sont signalés séparément. Rien n'est présélectionné.
- Le moteur vérifie une seconde fois les détections sur les octets liés au plan. L'aperçu simule
  la sélection et garde son jeton pour la confirmation. Le fichier est revérifié après chiffrement,
  juste avant de retirer la source. Une restauration demande confirmation et ne remplace rien.
- Quarantaine disponible indépendamment du paquet. Reprise des reçus interrompus avant la liste.
  L'onglet Démarrage liste en lecture seule les éléments et les indices à examiner.
- Les essais utilisent un dossier temporaire, des marqueurs inoffensifs et un trousseau en mémoire.
  La clé de signature des règles est toujours celle de développement, à remplacer avant diffusion.
- Sur macOS, interface vue en clair et en sombre, en français et en anglais. Quatre fichiers analysés,
  deux signalés, un seul choisi, restauré à l'identique. Deux entrées de démarrage fictives vérifiées.
  Le sélecteur macOS a permis de cibler un fichier signalé, puis un dossier sans alerte.
  Le vrai trousseau et les interfaces Windows et Linux restent à essayer.
- Sur ce Mac, le binaire de développement pèse 161 Mio. La mémoire résidente mesurée au repos
  était de 93 Mio à l'ouverture, puis 162 Mio après les deux analyses ciblées.
- 331 tests du projet et 14 tests du service en mode développement passent sur macOS. Neuf tests
  ciblent l'écran et la quarantaine, dont la modification pendant le chiffrement, la reprise après
  interruption et le refus de restaurer sur un fichier existant. Correctif du moteur dans `ac09171`.
- Formatage, trois contrôles Clippy, cinq contrôles `xtask`, Svelte et TypeScript passent. `cargo deny`
  passe avec 61 alertes de versions multiples et 2 licences autorisées inutilisées. Aucun ajout externe.

### Alerte Arkwren (2026-12-15), accord pour passer à Applications

- La fin d'une analyse manuelle avec détection affiche un dialogue dans la fenêtre de Sécurité.
  Le bandeau reprend l'oiseau dans le bouclier, le nom du produit et un bouton clair ou sombre.
  Aucun changement des alertes de macOS ni du service de fond.
- Pour un fichier éligible, « Voir l’aperçu » lance la simulation du moteur. Pour plusieurs alertes,
  « Examiner les fichiers » renvoie à la sélection manuelle. Fermer le dialogue ne déplace rien.
  La confirmation et la restauration donnent le focus à Annuler. Le succès exige des reçus de déplacement.
- Essai macOS dans un dossier temporaire avec une règle de test, un fichier inoffensif et une clé en
  mémoire. Vérifications en français des deux apparences, d'Échap, d'Entrée sur Annuler, de la mise en
  quarantaine et de la restauration à l'identique. Textes français et anglais relus.

## Étape 7, sous-étape 7.5 : écran Applications (2026-12-15), À VALIDER PAR ANTOINE

- Sur macOS, liste alphabétique des applications avec version, chemin et espace sur disque.
  La taille des cinq apps de la page se mesure en arrière-plan. Filtre des apps désinstallables.
  L'écran renvoie aux outils du système sur Linux et Windows.
- Les apps Apple, Arkwren, les apps ouvertes ou dont l'état est incertain restent en place.
  Le moteur simule le retrait de l'app seule. La confirmation réutilise le plan affiché et son jeton.
  Le reçu du déplacement permet ensuite de rechercher les fichiers résiduels.
- Les correspondances par identifiant et par nom sont distinguées. Rien n'est coché par défaut.
  Un deuxième aperçu et une deuxième confirmation portent sur la seule sélection. Le moteur vérifie
  à nouveau la présence de l'app et des autres apps du même éditeur, les chemins et les exclusions.
  Un inventaire incomplet ou une erreur de Spotlight bloque la recherche des résidus.
- Essai de l'interface en français et en clair sur Mac dans un dossier temporaire avec sept apps
  fictives, inventaire limité à ce dossier, processus et Spotlight simulés, corbeille locale.
  Pagination, filtre, états bloqués et annulation par Entrée vérifiés. L'aperçu en anglais et en
  mode sombre a été fermé avec Échap sans déplacer l'app. Après les deux confirmations en français,
  l'app et le seul cache choisi étaient dans la corbeille locale. Le cache incertain est resté en place.
  Aucun essai de désinstallation avec le vrai dossier Applications ni avec la corbeille du Finder.
- Dix tests ciblés couvrent notamment restauration, collision de noms, remplacement, réinstallation
  et changement des exclusions après l'aperçu. Les textes français et anglais ont été relus.
- Sur Mac, 341 tests du projet et 14 tests du service en mode développement passent. Formatage,
  trois contrôles Clippy (dont la cible Linux pour le moteur), cinq contrôles `xtask`, Svelte et
  TypeScript passent. `cargo deny` passe avec les 61 alertes de versions multiples et les deux
  licences autorisées inutilisées déjà signalées à l'étape 7.4. Aucune dépendance ajoutée.

## Étape 7, sous-étape 7.6, présence sur Mac et mises à jour (2026-12-15), À VALIDER

- Antoine souhaite conserver l'app dans la barre de menus quand la fenêtre est fermée ou depuis
  la commande Quitter du Dock. « Quitter » dans le menu du bouclier suspend aussi le scan planifié
  jusqu'à la prochaine ouverture. La fréquence choisie est conservée. L'agent vérifie le marqueur
  de pause à chaque réveil. Un verrou exclut le changement de fréquence pendant un scan.
- Réglages de présence, affichage dans le Dock, statistiques, téléchargement des versions signées
  et redémarrage quand la fenêtre est masquée. Les analyses en cours demandent confirmation avant
  arrêt. Les déplacements et restaurations doivent finir. Le rapport planifié n'est enregistré
  qu'à la fin des deux phases de l'analyse.
- L'intégration macOS ajoute la méthode manquante du délégué GPUI avant le lancement. Le contrôle
  des blocs de code natif vérifie séparément les trois blocs Windows et le bloc macOS. Les nouvelles
  bibliothèques et leurs licences sont recensées dans `THIRD_PARTY_NOTICES.md`.
- Une partie de l'étape 8 a été avancée à la demande d'Antoine. Voir `docs/mises-a-jour.md` pour
  le format du manifeste, les contrôles d'intégrité et les prérequis. Accès réseau désactivé
  par défaut. Aucun jeton GitHub embarqué. Aucun paquet officiel signé ou diffusé.
- Le 15 décembre 2026, Antoine a choisi PolyForm Strict 1.0.0 avec exception de contribution.
  `LICENSE` reprend le texte officiel sans modification. `LICENSE-ADDITIONAL-PERMISSIONS.md`
  permet de proposer des changements au projet officiel. `CLA.md` définit les droits de
  Soflution sur les contributions soumises avec cet accord. La lecture et l'inspiration indépendante
  sont permises. La reprise du code dans un autre produit et la revente ne sont pas autorisées.
  L'historique reste intact, y compris les versions antérieures sous MIT. Les nouvelles conditions
  ne retirent pas les droits déjà accordés.
- Les huit composants Cargo renvoient à la même licence. Le modèle de demande d'intégration
  reprend la déclaration du guide de contribution, sans acceptation précochée.
- Sur un profil de test temporaire en français, les préférences ont persisté après réouverture.
  Avec la présence désactivée, le bouton rouge et la commande « Fermer la fenêtre » ont demandé
  confirmation face à un verrou d'analyse simulé. Entrée a laissé l'analyse continuer. Après
  confirmation, l'app a quitté et posé la pause. La réouverture a levé la pause. Avec la présence
  activée, la fermeture a laissé l'app en cours d'exécution. En Sécurité, l'arrêt et l'annulation
  ont aussi été essayés pendant une vraie analyse de fichiers fictifs.
- Service lancé directement sur ce profil, sans installer d'agent système. L'arrêt n'a pas laissé
  de rapport partiel. Une nouvelle invocation en pause n'a pas analysé de fichier. Après réouverture
  de l'app, le service a produit un rapport portant sur 3 120 fichiers de test.
- Le mode de relance en arrière-plan a été lancé séparément sans fenêtre visible. La vérification
  de signature, le refus d'une version antérieure et le retour arrière sur échec de relance ont
  été testés avec des données fictives. Le trajet complet d'une version officielle reste à valider.
  Le clic droit sur l'icône, la commande Quitter du Dock et le raccourci ⌘W restent à vérifier
  directement sur le Mac. Les libellés français et anglais ont été relus.
- Après le refus initial du contrôle des écritures, la création du verrou et l'extraction ont
  rejoint `internal_files.rs`. Le contrôle est resté inchangé. Sur Mac, les 346 tests du projet
  et 14 tests du service en mode développement passent, sans échec ni test ignoré. Formatage,
  trois contrôles Clippy dont le moteur pour Linux, cinq contrôles `xtask`, Svelte et TypeScript
  passent. `cargo deny` passe avec les mêmes 61 avertissements de versions multiples et deux
  autorisations de licence inutilisées qu'en 7.5. GitHub Actions n'a lancé aucun test sur le
  commit de licence `c16e2b3` (état `startup_failure`).

## Étape 7, sous-étape 7.7, Fichiers, Performance et Historique (2026-12-15)

- Fichiers ouvre le sélecteur de dossier, classe les 100 plus gros fichiers ou groupe les copies
  identiques. Aucune présélection. Une simulation précède la confirmation de la sélection exacte.
  Le moteur interdit la dernière copie et contrôle de nouveau les fichiers avant déplacement.
  Pour borner la mémoire des listes de copies, le plan retient des groupes entiers, jusqu’à
  4 096 fichiers et 32 Mio de chemins de contrôle estimés. Les autres sont comptés parmi les écarts.
- Performance liste les diagnostics et tâches du moteur pour le système courant. Sur Mac, la
  réinitialisation des vignettes et les compactages demandent confirmation. Le chemin et l’identité
  de la base doivent correspondre à l’aperçu. Le cache DNS demande le service administrateur.
  Homebrew et les simulateurs restent en inventaire, car leurs commandes recalculent la sélection.
- Historique présente les opérations récentes et permet de restaurer un élément de la corbeille
  ou du coffre après aperçu des deux chemins et contrôle du reçu signé. Les éléments en quarantaine
  restent gérés dans Sécurité. Aucun remplacement d’un élément existant.
- Le mode automatique sur Mac consulte la première langue de macOS. Le réglage explicite reste
  prioritaire. La barre latérale associe directement les sept libellés à sept destinations.
- Sur Mac, un bouton lance les quatre diagnostics courants en lecture seule. La vérification
  longue du volume et les interventions restent séparées dans les outils avancés.
- Sécurité et le service lisent le même paquet intégré au Mac. Pour reproduire la compilation
  locale, définir et exporter `ARKWREN_PACK_SHA256` avec l’empreinte SHA-256 hexadécimale
  du fichier main.pack vérifié, puis lancer
  `cargo build --release --locked -p security -p ui -p service --features yara-x/pulley`.
  Copier main.pack dans Contents/Resources et le rapport des licences, les mentions et les
  licences MIT et DRL dans Contents/Resources/Licenses avant de signer le service puis l’app.
  Le moteur interprété évite le conflit du code généré à la volée avec la protection d’exécution de macOS.
  Si l’empreinte est définie, un paquet absent ou différent bloque l’analyse. La clé de développement
  seule reste insuffisante pour distribuer les règles. Prévoir une clé de production et un canal
  de mise à jour des règles avant diffusion. Aucun paquet n’est suivi dans Git.
- Vérification locale ciblée sur Mac en français avec un profil isolé. L’app et le service ont
  analysé deux documents fictifs avec 6 366 règles. Le diagnostic a repéré la préférence illisible
  de test. Les 353 tests de l’espace de travail et les 17 du service en développement sont passés,
  ainsi que les tests ciblés après les derniers ajustements. L’audit complet reste à faire.

## Étape 7, sous-étape 7.8, analyse et bilan intégrés (2026-12-15), À VALIDER

- « Analyser mon Mac » lance l’inventaire des applications, les diagnostics courants
  de Performance en lecture seule, l’antivirus et l’examen du stockage. Le périmètre
  antivirus comprend le Bureau, les téléchargements et les exécutables principaux
  accessibles des applications recensées sur Mac. Les ressources internes des apps
  restent consultables sans retrait individuel. Un contrôle indisponible est signalé.
  Les résultats Applications et Performance se déplient dans le bilan. L’analyse rapide
  de Sécurité garde ses deux dossiers et l’analyse ciblée ses emplacements choisis.
- L’anneau indique le pourcentage de fichiers traités après recensement. Les compteurs
  distinguent les fichiers analysés, les fichiers suspects, les règles déclenchées et
  les éléments non analysés. La pause prend effet entre deux fichiers. L’arrêt demande
  confirmation. Les derniers noms restent en mémoire, sans journal supplémentaire.
- Le compte rendu remplace l’animation dans la fenêtre. La répartition par extension
  (programmes, scripts, documents, archives, autres) décrit les fichiers analysés.
  L’extension ne décide ni de l’examen ni du verdict. Les correspondances indiquent
  la règle et, le cas échéant, l’entrée dans une archive. La quarantaine reste séparée.
- Le volet de stockage propose les éléments admissibles à la corbeille et les fichiers
  de 100 Mio ou plus, décochés par défaut. Un fichier au-delà de la limite antivirus
  de 512 Mio reste non analysé, même si sa taille est connue. Pas de double décompte
  avec un dossier proposé. Les chemins signalés sont exclus du nettoyage du bilan.
  Choix par groupe ou par élément, aperçu et confirmation de la sélection exacte.
  Le déplacement vers la corbeille ne libère pas immédiatement les octets affichés.
- Statistiques vise un relevé toutes les 500 ms, sans chevauchement. Le volet macOS
  partage les mesures de la fenêtre. Le clic gauche ouvre le volet blanc et ses
  six icônes (ouvrir, analyser, statistiques, réglages, quitter, fermer le volet).
  Le clic droit donne accès à Quitter.
  Pour récupérer de la mémoire, on peut demander la fermeture normale d’une application
  après choix et confirmation. Pas de fermeture forcée ni de promesse de gain.

## Étape 7, sous-étape 7.9, actualisation des règles (2026-12-15), À VALIDER

- Une option indépendante des mises à jour de l’application permet de vérifier
  les règles au démarrage puis toutes les six heures. Aucune connexion par défaut.
  Un paquet signé remplace le précédent pour l’analyse suivante. Une analyse en
  cours garde son moteur. Le service planifié relit les mêmes règles hors ligne.
- Deux copies vérifiées localement, un seuil de version et le paquet embarqué
  épinglé assurent le repli. Aucun nom de fichier, chemin, contenu ou résultat
  d’analyse ne fait partie de la requête.
- Activation publique en attente de la clé de production et du premier paquet signé.
  Voir [la procédure de mise à jour des règles](docs/regles-signees.md).

## Étape 7, sous-étape 7.10, couverture de l’analyse (2026-12-15), À VALIDER

- « Analyser mon Mac » parcourt désormais le disque de démarrage par lots de 128
  fichiers. Les autres systèmes parcourent le dossier personnel. La commande rapide
  de Sécurité reste limitée au Bureau et aux téléchargements. Un scan ciblé conserve
  le périmètre choisi. Aucun de ces parcours ne suit les liens symboliques.
- Deux cases facultatives dans la vue d’ensemble incluent, pour cette analyse,
  iCloud Drive ou les services intégrés à CloudStorage, dont Google Drive.
  Le fournisseur peut télécharger des fichiers et prendre de l’espace. Les scans
  planifiés et ceux lancés depuis la barre de menus restent locaux.
- Le nombre affiché pendant le parcours est celui des fichiers effectivement
  examinés. La jauge de couverture est réservée au cas où le total est connu.
  La recherche de fichiers à nettoyer est une phase distincte. Un rapport partiel
  regroupe les exclusions par motif et permet de consulter les chemins.
- Les limites incluent les droits macOS, les autres volumes, les zones réservées,
  les fichiers de plus de 512 Mio, les délais et les archives incomplètes.
  Le bilan ne mesure pas un taux de détection. Les fichiers système et ceux des
  espaces cloud inclus restent en lecture seule pour la quarantaine du scan global.
  Par prudence, quand iCloud est coché, cette restriction s’étend au Bureau et
  à Documents. Les règles habituelles de nettoyage, aperçu et confirmation restent
  indépendantes.
- Nettoyage et le volet de stockage du bilan partagent le même plan et la même
  sélection. Relancer le nettoyage reste possible après avoir levé la sélection.
- Les essais utilisent un dossier temporaire, 878 fichiers lisibles, des services
  simulés et un parcours séparé de 129 fichiers et 749 liens. Les téléchargements
  réels et une analyse intégrale du Mac personnel ne font pas partie de ces essais.

## Étape 7, sous-étape 7.11, volet de la barre des menus (2026-12-15)

- Retrait d’« Aperçu rapide » dans la barre latérale. Le clic gauche sur le bouclier
  ouvre le volet blanc. Le clic droit conserve la commande « Quitter ».
- Le volet utilise l’écran du clic et ses dimensions utiles en points, indépendamment
  de la fenêtre principale et du facteur d’échelle de son écran. Les mesures défilent
  sur un petit écran et les six commandes restent accessibles en bas.
- Les relevés du tableau de bord alimentent les courbes du processeur et de la mémoire.
  Des icônes identifient le stockage, la batterie, le réseau et la température selon
  les capteurs disponibles. Les deux premiers processus sont classés par mémoire.
- Les neuf tests de l’interface passent, dont le clic gauche unique, le placement aux
  deux bords et la hauteur réduite. Les libellés français et anglais ont été contrôlés.
- Vérification sur macOS avec un profil temporaire. Le volet affiche les mesures, y
  compris avec la fenêtre masquée. Les débits réseau et les processus changent entre
  deux relevés. « Ouvrir Arkwren » rétablit la fenêtre. La commande de test appelle la
  même ouverture de volet. Le clic physique sur le bouclier reste à vérifier.
- Les 369 tests Rust passent. Le formatage, Clippy, TypeScript, Svelte et les contrôles
  du projet sur les règles, le code non sûr, le produit et les suppressions passent.

## Idées notées pour plus tard

- **Écart avec Mole (comparé sur la note `docs/etude/notes/mole.md` seulement, 2026-12-14)**. Manquent : les tâches
  d'entretien (cache DNS, index Spotlight, vignettes, compactage SQLite apps fermées, préférences invalides,
  états sauvegardés anciens, éléments de connexion cassés), un tableau d'état en direct (processeur, GPU, mémoire,
  batterie, température), le retrait des tranches Intel avec vérification de signature, les métadonnées Finder sur
  disque externe, les sauvegardes Time Machine ratées, les firmwares iOS en cache, Homebrew et simulateurs Xcode par
  leur propre commande, mise à jour et retrait de l'outil, complétion du shell. Écartés (risque) : Touch ID dans PAM,
  remise à zéro réseau, réparation des permissions. Décision d'Antoine (2026-12-14) : étape 5 bis « entretien et état de l'ordinateur » ajoutée au plan, après l'étape 5.

- Antoine, 2026-12-14 : visuel d'un concurrent (pas en Rust) donné **pour les fonctions seulement**, pas comme modèle.
  Rien n'est repris (ni textes, ni mise en page, ni icônes). Fonctions qu'il montre et qui nous manquent encore :
  destruction sécurisée de fichiers, nettoyage des fichiers du cloud, mises à jour d'apps disponibles, écran
  d'accueil qui résume espace libérable, disque, sécurité et mises à jour. À examiner à l'étape 7 (et la
  destruction sécurisée à part : sur un SSD elle ne garantit rien, à expliquer avant tout choix).

- Étapes 6 et 7 (service et barre de menus) : alerte « disque presque plein » depuis l'icône de la barre de
  menus. Notre propre dessin et nos propres textes (rien de CleanMyMac), seuil réglable, chiffre réel de
  l'espace libre, bouton « Ignorer » respecté (pas de relance avant le prochain franchissement du seuil).

## Prochaine action

Faire valider les trois écrans sur Mac. L’écran Activité reste distinct de l’historique des opérations.

## Repères antérieurs de la CI

Étape 3 validée par Antoine le 2026-12-14. Sous Windows, PowerShell mettait 12 à 18 secondes à démarrer avec un
environnement réduit (diagnostic, run `49227015616`) : les droits du fichier de clé et des dossiers du coffre et de
la corbeille sont maintenant posés par des appels directs à Windows dans `platform` (troisième bloc `unsafe`,
`check-unsafe` en attend trois). Run `49230641260` vert sur Ubuntu, macOS et Windows. Budget Actions de
l'organisation passé de 30 à 50 $ par mois (2026-12-14). Lot 4.0 en cours : détection des apps, liste sourcée et profils Linux faits ; N5 corrigé. CI `49242073434` verte sur les trois systèmes. Lot 2 des noms d'apps fait (`732ff2d`). Sous-étape 4.1 faite (`1ed871b`), à valider par Antoine.

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo xtask check-deletions
cargo xtask check-unsafe
cargo xtask check-rules
cargo deny check all
cd crates/app && pnpm install --frozen-lockfile && pnpm check && pnpm typecheck && pnpm build
```
