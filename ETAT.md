# État

Étape terminée : 1, squelette. Prochaine : 2 (sûreté, règles, plans), après « go ».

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

## CI

- Workflow : `.github/workflows/ci.yml`
- Dernier run vert : https://github.com/Soflutionltd/arkwren/actions/runs/48696185773
- Essai d'échec volontaire : https://github.com/Soflutionltd/arkwren/actions/runs/48695951671 (étape `cargo fmt`, diff sur `crates/cli/src/main.rs`)

## Relecture de l'étape 1 (Claude, 2026-12-11)

Corrigé :

- `54a6b7b` : un avertissement Svelte laissait la CI verte, il la fait maintenant échouer.
- `deceb30` : une dépendance git inconnue ou une version `*` passait `cargo deny`, elle est maintenant refusée.

À traiter dans le plan de l'étape 2 :

- `unsafe_code = "forbid"` s'applique à tout l'espace de travail, alors que `AGENTS.md` autorise `unsafe` dans les
  modules `platform`. Proposer une solution à Antoine avant d'en avoir besoin, sans `#[allow(...)]`.
- La CI ne lance pas `pnpm build` et `vite.config.ts` n'est pas vérifié par TypeScript.

## Prochaine action

Attendre le « go » d'Antoine pour l'étape 2. Relire `PROMPT.md` section 6 et notes `kudu.md` / `mole.md` (sections indiquées).

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo deny check all
cd crates/app && pnpm install --frozen-lockfile && pnpm check
```