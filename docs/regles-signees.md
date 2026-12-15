# Actualiser les règles antivirus

Le réglage des règles est indépendant de la mise à jour de l’application. Il est
désactivé par défaut. Sans clé de vérification valide, la fenêtre signale que les
règles locales sont utilisées et ne propose pas d’activer les téléchargements.

## Côté application

1. Compiler l’application et le service avec la même valeur de
   `ARKWREN_RULES_PUBLIC_KEY`, une clé publique Ed25519 de 32 octets représentée
   par 64 caractères hexadécimaux. La clé de développement est refusée.
2. Sur Mac, conserver `ARKWREN_PACK_SHA256` et la ressource `Resources/main.pack`.
   Son empreinte reste vérifiée, même quand les mises à jour sont activées.
3. Après activation, l’application effectue une requête HTTPS vers
   `https://github.com/Soflutionltd/arkwren/releases/download/rules/main.pack`
   puis recommence toutes les six heures tant qu’elle tourne. Limites de 128 Mio,
   90 secondes et trois redirections HTTPS. Le serveur voit les données normales
   d’une connexion, notamment l’adresse IP. La requête ne dépend pas des fichiers.
4. Le moteur vérifie la signature, le format, l’empreinte des règles compilées,
   la présence de règles et la version. Les écritures sont sérialisées. Deux
   emplacements alternent dans le sous-dossier `signed` du répertoire des règles.
   Le seuil persistant empêche d’installer une version plus ancienne après une
   corruption. Ce stockage local ne protège pas contre la suppression volontaire
   de tous les fichiers de l’application.
5. Les analyses lancées depuis l’app et le service planifié relisent les copies
   et utilisent la version valide la plus récente, même sans connexion. La ligne
   de commande conserve son propre flux de gestion manuelle.

## Préparer une publication distincte

Utiliser une clé de signature dédiée, conservée hors du dépôt et de l’application.
Faire contrôler les licences, tester les règles et produire le format de
`security::build_pack` avec une version entière positive strictement croissante,
supérieure à celle du paquet embarqué. Vérifier la compatibilité avec les moteurs
cibles. Le paquet généré avec la clé de développement par défaut de `xtask`
ne convient pas au téléchargement automatique.

Après validation de publication, distribuer le fichier `main.pack` sous le tag
`rules` du dépôt Arkwren, sans modifier la dernière version de l’application.
L’application ne publie rien. Elle ne contacte aucune base tierce lors du scan.
