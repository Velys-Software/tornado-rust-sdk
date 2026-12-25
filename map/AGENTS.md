# Carte des concepts — tornado-rust-sdk

Une ligne par concept du SDK Rust de l'API publique TornadoAPI. Tous les SDK partagent ces concepts ; seuls les fichiers changent. Petit dépôt : la carte tient en deux fichiers, sans dossier de
fiches. Le code reste la référence ; chaque ligne cite `chemin:ligne`. L'entrée du
dépôt reste [README.md](../README.md).

## Selon la question

| Question | Aller à |
|---|---|
| Qu'est-ce que X ? | la ligne ci-dessous, puis la source citée |
| Ce nom désigne deux choses ? Quel chemin est encore actif ? | [CONTEXT.md](CONTEXT.md) |
| Que touche un changement de X ? | la source citée et ses appelants ; si la question revient, écrire une fiche (voir Règles) |

## Concepts

Relevés sur `main` le 2026-12-05. Univers : `live` actif, `leftover` résiduel, `ghost` non branché.

| Concept | Ce que c'est | Univers | Source |
|---|---|---|---|
| client | Point d'entrée : clé API, URL de base, délais | live | `src/client.rs:39`, `:238` |
| client-options | Options de construction (URL, délai, nouvelles tentatives) | live | `src/client.rs:59`, `:102`, `:115` |
| create-job | Création d'un job et ses options (format, résolution, découpe, live, destination) | live | `src/client.rs:261`, `src/models.rs:553`, `:880` |
| job | Job renvoyé par l'API, avec son statut et ses fichiers | live | `src/models.rs:1023`, `src/client.rs:274` |
| job-status | Statuts d'un job et statuts terminaux | live | `src/models.rs:109`, `:129` |
| wait | Attente d'un job ou d'un lot jusqu'à un statut terminal | live | `src/client.rs:193`, `:286` |
| bulk | Création de plusieurs jobs en une requête | live | `src/client.rs:343`, `src/models.rs:724` |
| batch | Lot : lecture, renommage, démarrage | live | `src/client.rs:358`, `:365`, `:384`, `src/models.rs:1243` |
| metadata | Métadonnées d'une URL, Short YouTube, vidéo d'émission Spotify | live | `src/client.rs:399`, `:406`, `:413`, `src/models.rs:1309` |
| usage | Consommation du compte | live | `src/client.rs:428`, `src/models.rs:1379` |
| storage | Destination de stockage portée par le job ou par le compte | live | `src/models.rs:300` |
| errors | Hiérarchie des erreurs par statut HTTP | live | `src/error.rs:16`, `:98` |
| retry | Nouvelles tentatives sur 429 et 5xx | live | `src/retry.rs:25` |
| secret | Clé masquée dans les journaux et l'affichage | live | `src/secret.rs:11` |
| webhook | Vérification et lecture des webhooks | live | `src/webhook.rs:70`, `:92`, `:142`, `:168`, `:195` |

## Règles

- Quand un concept demande plus qu'une ligne, créer `objects/<slug>.md` à partir du
  modèle de TornadoAPI (`internal-docs/map/_templates/object.md`) et lier la ligne.
- Ce fichier est la source ; `AGENTS.md` en est la copie générée par
  `python3 ../TornadoAPI/scripts/sync_map_entry.py --map-dir map`
  (depuis la racine du dépôt). Ne jamais éditer `AGENTS.md` à la main.
