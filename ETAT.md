# État

Étape en cours : 2 (sûreté, règles, plans). L'étape 3 n'est pas commencée.

## Décisions

- Nom de code : Arkwren, en interne seulement.
- Systèmes : macOS 15+ (arm64, x86_64), Windows 11 (x86_64), Linux systemd deb/rpm (x86_64).
- Crate métier : `base` (évite le conflit `core` / Tauri). `PROMPT.md` dit encore `core` pour le même périmètre.
- Dépôt privé : https://github.com/Soflutionltd/arkwren, branche `wip/squelette`.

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
| 2.3 Plan et jeton | `ce68416`, puis ce correctif | run `48710080098` rouge : macOS (dossier de test en double), Windows (import inutilisé) |

## CI

- Workflow : `.github/workflows/ci.yml`
- Dernier run vert : https://github.com/Soflutionltd/arkwren/actions/runs/48707505026 (règles, trois systèmes)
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

- Unsafe : option 1. Aucun `unsafe` dans notre code. `rustix` sur Unix, `winapi-util` pour l'identité Windows, `cap-std` / `cap-fs-ext` pour ouvrir sans suivre les liens. Pas d'appel direct à la crate `windows`.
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

Le run `48710080098` est rouge. Sur macOS, deux tests parallèles créaient le même dossier temporaire (horloge trop grossière). Sur Windows, `cargo clippy` refusait un import `std::fs` inutilisé dans la lecture d'identité. Les deux sont corrigés. Le run Linux de ce commit n'était pas encore fini au moment du correctif.

## Prochaine action

Attendre le run vert du correctif 2.3, puis 2.4. Pas d'étape 3.

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo xtask check-deletions
cargo xtask check-rules
cargo deny check all
cd crates/app && pnpm install --frozen-lockfile && pnpm check && pnpm typecheck && pnpm build
```