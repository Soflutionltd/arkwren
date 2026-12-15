# Arkwren

Nom provisoire. Logiciel de bureau qui nettoie une machine sans rien supprimer
définitivement par défaut, et qui scanne les malwares à la demande.

## PolyForm Strict 1.0.0 avec exception de contribution

**Vous pouvez lire le code, vous inspirer des idées et contribuer à Arkwren.**
Pour proposer une amélioration au projet officiel, vous pouvez créer un fork,
modifier le code, le compiler, le tester et ouvrir une demande d’intégration.

**Vous ne pouvez pas reprendre le code dans un autre projet, même gratuit,
ni revendre Arkwren ou intégrer son code à une offre commerciale.** Vous pouvez,
par exemple, étudier le fonctionnement d’une analyse et écrire votre propre
solution. Copier le moteur d’Arkwren dans votre application reste interdit.

Soflution publie le code sous [PolyForm Strict 1.0.0](LICENSE), qui autorise
notamment l’usage non commercial, avec une [exception de contribution](LICENSE-ADDITIONAL-PERMISSIONS.md).
Les [composants tiers](THIRD_PARTY_NOTICES.md) conservent leurs licences.
Ces conditions ne retirent pas les droits déjà accordés sur les versions
antérieures, notamment celles sous licence MIT.

[Comment contribuer](CONTRIBUTING.md) · [Droits des contributeurs et de Soflution (CLA)](CLA.md)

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
