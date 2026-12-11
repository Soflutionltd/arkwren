# État

Étape en cours : 1, squelette (presque terminée).

## Décisions

- Nom de code : Arkwren, en interne seulement. Rien n'est réservé.
- Systèmes : macOS 15 et suivants (arm64 et x86_64), Windows 11 (x86_64), Linux avec systemd en deb/rpm (x86_64).
- Dépôt privé : `Soflutionltd/arkwren`, branche `wip/squelette`.
- Rust épinglé à 1.100.1. Crate métier nommée `base` (conflit évité avec `::core` dans les macros Tauri). `PROMPT.md` dit encore `core` pour le même périmètre.
- Node CI : 26.15.0. pnpm projet : 10.28.0. TypeScript : 6.0.3.
- YARA-X : pas copié à l'étape 1.

## Sous-étapes

- 1.1 Espace Cargo : commit `e254c84` (`chore(workspace): scaffold the cargo workspace`).
- 1.2 Renommage `core` → `base`, coquille Tauri 2 + Svelte 5 : commit à pousser (`refactor(workspace): rename core to base` puis `feat(app): add tauri and svelte shell`).
- 1.3 `deny.toml`, gitleaks 8.30.1 (binaire + checksum), GitHub Actions : commit à pousser (`ci: add multi-platform checks`).
- 1.4 Essai volontaire d'échec CI : en attente après le premier vert.

## Prochaine action

Pousser les commits, attendre un run CI vert, faire échouer `cargo fmt` volontairement, prouver, retirer, pousser. Puis « go » étape 2.

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo deny check all
cd crates/app && pnpm install --frozen-lockfile && pnpm check
```