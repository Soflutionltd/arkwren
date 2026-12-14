# Règles permanentes du projet (nom provisoire : Arkwren)

Ce fichier vaut pour toutes les sessions. Le plan détaillé est dans `PROMPT.md`. L'état d'avancement est
dans `ETAT.md` : le lire en premier à chaque session, le mettre à jour à chaque fin de sous-étape.

## Langue et façon de répondre

- Tout ce qu'Antoine lit est en français : messages, questions, plans, comptes rendus. Court, direct, sans
  jargon ni flatterie. Le code, les commentaires de code et les messages de commit sont en anglais.
- Pas de tiret cadratin ni demi-cadratin dans les textes : virgule, deux-points ou parenthèses.
- Contredire Antoine quand il se trompe, avec la raison et une alternative.
- Chaque plan ou bilan contient une partie « Risques » et une partie « Mon avis ».
- Ne jamais annoncer « fait » ou « testé » sans l'avoir exécuté. Un test qui échoue se montre avec sa sortie.
  Une étape sautée se dit.

## Ce qui exige l'accord d'Antoine

- Le plan court de chaque étape, avant d'écrire du code.
- Tout choix entre plusieurs solutions valables : présenter les options, recommander, le laisser choisir.
- Build de distribution, signature, notarisation, publication, release, dépôt public, achat, réservation de
  nom ou de domaine.
- Toute action irréversible : suppression hors de la tâche, réécriture de l'historique git, force-push.

## Licences (non négociable)

- **Mole, MangoDisk, Sweep, ClamAV, KnockKnock, BlockBlock, LuLu, Loki, Loki-RS, Raspirus sont sous GPL.** Ne jamais ouvrir,
  cloner, chercher en ligne ni citer leur code, leurs règles ou leurs listes. Ne pas les reproduire de mémoire.
  Seules références permises : les notes de `docs/etude/`, qui décrivent des fonctions sans code.
- **Kudu (MIT)** et **Santa (Apache-2.0)** : code et règles réutilisables avec leur mention.
  **Mac Sai (BSD-3)** : réutilisable avec mention, sans jamais utiliser son nom ni celui de ses contributeurs
  pour promouvoir le produit.
- Aucun nom, logo, icône, texte d'interface ou élément graphique repris d'un de ces projets ni de CleanMyMac.
- Toute reprise ou dépendance embarquée ajoute sa ligne dans `THIRD_PARTY_NOTICES.md` dans le même commit.
- Aucune dépendance GPL, LGPL ou AGPL : `cargo deny` le vérifie en CI.

## Sûreté des données (non négociable)

- Une seule fonction du projet a le droit de supprimer ou déplacer un fichier utilisateur ou système.
- Jamais de suppression sans aperçu détaillé puis confirmation. L'exécution porte exactement sur ce qui a été
  montré, rien de plus.
- Corbeille ou sauvegarde restaurable par défaut. Simulation par défaut au premier lancement.
- Dans le doute (sonde en échec, droits manquants, délai dépassé, fichier illisible) : on garde le fichier.
- **Les tests et essais ne touchent jamais le vrai dossier personnel ni le vrai système d'Antoine** : dossier
  temporaire et `HOME` simulé uniquement.

## Code

- Rust stable, dernière version, épinglée dans `rust-toolchain.toml`. Vérifier chaque crate, API et commande
  système dans sa documentation actuelle avant de l'utiliser. Ne jamais inventer une API.
- 0 erreur et 0 avertissement : `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace`, `svelte-check`.
- Interdits : `#[allow(...)]`, `@ts-ignore`, `eslint-disable`, `--no-verify`, test supprimé, ignoré ou
  affaibli, `unwrap()` ou `expect()` hors tests, valeur de repli qui masque une erreur.
- `unsafe` seulement dans les modules `platform`, en fonctions courtes avec un commentaire `SAFETY`.
- Commandes externes : chemin absolu, arguments séparés, jamais de shell, délai maximal, sortie bornée.
- Pas de fonction à moitié faite, de bouton sans effet, de TODO ni de texte de remplissage.
- Aucune logique métier dans l'interface. Aucune télémétrie. Aucun accès réseau par défaut.
- Aucun secret dans le dépôt, les journaux ou la conversation.
- Aucun nom réel de client ou de société dans les exemples.

## Git

- Un commit par changement logique : `type(scope): description` (feat, fix, refactor, docs, test, chore).
- Travail sur `wip/<sujet>`. Pousser après chaque commit une fois le dépôt privé créé.
- Éditeur affiché : « Soflution », jamais « Soflution Ltd ». Organisation GitHub : `Soflutionltd`.

## Blocage

Deux échecs sur le même problème : s'arrêter, expliquer la cause, proposer une autre approche.
