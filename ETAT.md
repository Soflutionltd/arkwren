# État

Étape en cours : 1, squelette.

## Décisions

- Nom de code : Arkwren, en interne seulement. Rien n'est réservé. `arkwren.com` n'était pas enregistré le 11 décembre 2026 (RDAP Verisign, réponse 404). Ce n'est pas une recherche de marque.
- Systèmes : macOS 15 et suivants (arm64 et x86_64), Windows 11 (x86_64), Linux avec systemd en paquets deb et rpm (x86_64).
- Dépôt privé : `Soflutionltd/arkwren`, branche de travail `wip/squelette`.
- Rust épinglé à 1.100.1 dans `rust-toolchain.toml`. Cela installe cette chaîne à côté de celle par défaut, sans la remplacer.
- Node de la chaîne d'intégration : 26.15.0. Le Node du Mac (25.0.0) n'est pas modifié.
- pnpm du projet : 10.28.0, déjà installé sur le Mac.
- TypeScript : 6.0.3. La 7.0.2 est publiée, mais `svelte-check` 4.7.9 n'accepte que TypeScript 5 ou 6.
- YARA-X n'est pas copié. Au moment de l'étape 5, repartir de la version publiée (1.25.0 le 26 novembre 2026), pas de la 1.24.0 citée dans le plan.
- Le nom affiché, l'identifiant et le dossier de données sont dans `crates/core/src/product.rs`. Tauri relit son propre fichier : un contrôle doit refuser tout écart.

## Sous-étapes

- 1.1 Espace Cargo, cinq crates, `xtask`, licence, README. Inclus dans le commit `chore(workspace): scaffold the cargo workspace`.
- 1.2 Coquille Svelte. Pas commencée.
- 1.3 `cargo deny`, détection de secrets, chaîne d'intégration. Pas commencée.
- 1.4 Essai d'un avertissement qui fait échouer la chaîne, puis retrait. Pas commencé.

## Prochaine action

Écrire la coquille Svelte 5 dans `crates/app`, la faire vérifier, puis commiter.

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
```
