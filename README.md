# Arkwren

Nom provisoire. Logiciel de bureau qui nettoie une machine sans rien supprimer
définitivement par défaut, et qui scanne les malwares à la demande.

Ce dépôt contient le squelette. Il n'enlève encore aucun fichier.

Éditeur : Soflution. Licence : MIT.

## Crates

| Crate | Rôle |
|---|---|
| `base` | Identité produit et future logique centrale (`PROMPT.md` dit `core`) |
| `security` | Futur scan et quarantaine |
| `service` | Futur service privilégié |
| `cli` | Futur outil en ligne de commande |
| `app` | Tauri 2 et interface Svelte (`crates/app`) |

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo deny check all
```

Interface :

```sh
cd crates/app
pnpm install --frozen-lockfile
pnpm check
```

L'étude interne est dans `docs/etude/`. Elle n'est pas versionnée.