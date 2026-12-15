# Mises à jour macOS

## État de développement

L'application ne contacte aucun serveur par défaut. Le réglage de téléchargement
automatique est facultatif. En l'absence de clé publique de version ou d'identifiant
d'équipe Apple, les réglages l'indiquent et aucune requête n'est envoyée.

La source prévue est le dépôt `Soflutionltd/arkwren` lui-même. Tant qu'il reste privé,
un utilisateur anonyme ne peut pas obtenir les versions. Aucun jeton GitHub n'est
embarqué. Ne pas ouvrir le dépôt, signer, notariser ou diffuser sans accord distinct.
Avant toute ouverture, examiner l'historique, y compris les anciens commits MIT,
les données privées et les obligations envers les tiers. Une licence dans la dernière
révision ne retire pas les droits déjà accordés sur les anciennes copies.

## Contrat de version

Pour le binaire macOS de diffusion, prévoir à la compilation deux valeurs publiques.

- `ARKWREN_UPDATE_PUBLIC_KEY` contient les 32 octets de la clé publique Ed25519
  des versions, en hexadécimal. Cette clé est indépendante des règles antivirus.
- `ARKWREN_APPLE_TEAM` contient l'identifiant à dix caractères de l'équipe Developer ID.

La clé privée doit rester hors du dépôt, de l'application et des journaux. Le binaire
principal du paquet s'appelle `Contents/MacOS/arkwren-app`. La version courte de
l'application doit correspondre à la version Cargo. Le paquet installé et le nouveau
paquet doivent respecter la même identité Apple et l'identifiant du produit.

Pour chaque architecture Rust (`aarch64` ou `x86_64`), la version stable `vX.Y.Z`
doit contenir deux ressources sur GitHub Releases.

- `latest-macos-ARCH.json` contient uniquement quatre champs. `version` est une
  chaîne SemVer stable sans préfixe, `bytes` la taille entière de l'archive,
  `blake3` son empreinte hexadécimale minuscule et `signature` la signature
  Ed25519 de 64 octets en hexadécimal.
- `macos-ARCH.tar.gz` contient les fichiers ordinaires du paquet sous `Contents/`,
  sans dossier parent, entrées de dossiers, liens ou en-têtes étendus. Les fichiers
  exécutables doivent porter le bit d'exécution. Limites de 160 Mio compressés,
  512 Mio de données et 10 000 fichiers.

Le message signé contient cinq lignes UTF-8 terminées chacune par LF, y compris
la dernière. Remplacer les chevrons et leur contenu par les valeurs réelles.

```text
<identifiant du produit>
macos-<architecture>
<version>
<taille en octets>
<empreinte BLAKE3>
```

Le client vérifie la signature avant de télécharger l'archive de la version précise.
Il construit les adresses depuis la constante de dépôt et n'accepte aucune URL dans
le manifeste. Les redirections sont limitées à HTTPS. La longueur et l'empreinte
sont vérifiées avant l'extraction. Les signatures macOS sont contrôlées à nouveau
avant l'échange atomique des deux paquets.

## Comportement

La vérification a lieu à l'ouverture puis toutes les six heures si l'option est
activée. Le redémarrage automatique attend que l'application soit masquée, sans
analyse, opération, alerte ou sélection à confirmer. Sans redémarrage automatique,
le bouton d'installation apparaît dans les réglages quand une version est prête.

L'échange exige que le dossier de données et l'application soient sur le même
volume et que les deux emplacements soient accessibles en écriture. L'application
ne demande aucune élévation de privilèges. Le système redémarre le programme avec
`--background-update`, sans afficher sa fenêtre. Si l'appel de relance échoue, le
client tente l'échange inverse. Une panne après le démarrage du nouveau processus
n'est pas détectée par ce mécanisme. L'ancien paquet reste dans le répertoire
privé de préparation sous `updates/` après une relance réussie.

## Vérification avant diffusion

Les tests locaux utilisent des clés de test et des paquets fictifs sans publication.
Valider séparément une mise à jour complète sur Mac avec un paquet signé et
notarisé, le vrai canal GitHub, le retour arrière, les droits du volume et la
réouverture depuis la barre de menus. Aucun essai local ne vaut validation du
canal de production.
