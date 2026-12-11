# Arkwren

Nom provisoire. Logiciel de bureau qui nettoie une machine sans rien supprimer
définitivement par défaut, et qui scanne les malwares à la demande.

Ce dépôt contient le squelette. Il n'enlève encore aucun fichier.

Éditeur : Soflution. Licence : MIT.

## Vérifier

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo xtask check-product
```

L'étude interne est dans `docs/etude/`. Elle n'est pas versionnée.
