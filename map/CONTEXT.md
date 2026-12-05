# Lire la carte

[CLAUDE.md](CLAUDE.md) donne une ligne par concept. Ce fichier dit quels chemins
sont actifs et quels noms prêtent à confusion. La carte ne décrit ni la production
ni un déploiement.

## Univers

Tout le code de la bibliothèque est actif. Les tests et exemples ne sont pas listés.

## Noms en double

| Nom | Sens 1 | Sens 2 |
|---|---|---|
| Authentification d'un webhook | Clé partagée comparée : `src/webhook.rs:70` | Signature `X-Tornado-Signature` (`t=…,v1=…`) : `src/webhook.rs:92`, `:142` |
| Événement | Événement de job : `src/webhook.rs:195` | Événement d'organisation : `src/webhook.rs:168` |

## Frontières

Le SDK suit le contrat public de TornadoAPI (`TornadoAPI/docs/api-reference/`). Un champ ou une route ajoutés au serveur n'existent dans le SDK qu'une fois ajoutés ici et publiés ; comparer avec les huit autres SDK (`tornado-*-sdk`) pour garder la même surface.
