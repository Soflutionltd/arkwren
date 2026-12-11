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
| 2.1 Essai `check-deletions` | `9ea748a`, revert dans ce commit | run rouge `48703524230` (`cargo test`, sonde refusée) |

## CI

- Workflow : `.github/workflows/ci.yml`
- Dernier run vert : https://github.com/Soflutionltd/arkwren/actions/runs/48702720641 (contrôles de chemin, trois systèmes)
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
- L'essai `9ea748a` a fait échouer les trois systèmes. Le fichier a été retiré.

## Prochaine action

Attendre le run vert du revert, puis 2.2. Pas d'étape 3.

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo xtask check-deletions
cargo deny check all
cd crates/app && pnpm install --frozen-lockfile && pnpm check && pnpm typecheck && pnpm build
```