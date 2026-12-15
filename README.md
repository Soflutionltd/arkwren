# Arkwren

Nom provisoire. Logiciel de bureau qui nettoie une machine sans rien supprimer
définitivement par défaut, et qui scanne les malwares à la demande.

## Lire et contribuer

Vous pouvez étudier le code, vous inspirer de ses idées et [contribuer à Arkwren](CONTRIBUTING.md).
Les modifications sont réservées aux contributions au projet officiel. Reprendre du
code ou des ressources dans un autre projet, même gratuit, redistribuer Arkwren ou
l'exploiter commercialement est interdit sans autorisation écrite de Soflution,
sous réserve des exceptions de la [licence Arkwren 1.1](LICENSE).
Les [composants tiers](THIRD_PARTY_NOTICES.md) conservent leurs propres licences.

## Crates

| Crate | Rôle |
|---|---|
| `base` | Identité produit et logique centrale (`PROMPT.md` dit `core`) |
| `security` | Analyse et quarantaine |
| `service` | Service local et analyses planifiées |
| `cli` | Outil en ligne de commande |
| `ui` | Interface Rust et gpui, barre de menus macOS |
| `app` | Ancien squelette Tauri 2 et interface Svelte (`crates/app`) |

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
cargo deny check all
```

Avant les essais, configurez un dossier personnel temporaire comme indiqué dans
[la procédure de reprise](docs/reprise.md). Les contrôles suivants concernent l'ancien squelette.

```sh
cd crates/app
pnpm install --frozen-lockfile
pnpm check
```

L'étude interne est dans `docs/etude/`. Elle n'est pas versionnée.