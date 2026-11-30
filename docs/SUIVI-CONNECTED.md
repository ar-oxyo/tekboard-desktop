# Suivi : TekBoard Connected Experience

Branche d'intégration : `develop`. Elle est tirée de `feature/tekboard-evolution`, et les deux alphas y sont relues puis intégrées derrière leurs features cargo. Le flux de travail est décrit dans `docs/WORKFLOW.md`.

## Lots
| Lot | Contenu | État |
|---|---|---|
| 0 | Intégration de `alpha/my-write-access` et `alpha/tekconnect-cloud` dans develop | fait (655be44, 53573f6) : 516 tests Rust avec les features, 446 sans, 268 tests front |
| 1 | Canaux Dev et Release, icône en pointillés, isolation, commandes | en cours |
| 2 | Objectifs de logtime, activités disponibles, inscriptions et préinscriptions, transparence | à faire |
| 3 | Serveur : sessions persistantes, isolation, `install.sh` et administration, documentation | à faire |
| 4 | TekConnect distant : statuts, avatars, conversations chiffrées de bout en bout, TekShare, TekSpace | à faire |
| 5 | Phone, nouvel espace du desktop | à faire |
| 6 | Refonte du mobile | à faire |
| 7 | Finitions du desktop (vocabulaire HUB, audit) | à faire |
| 8 | Validation et Release candidate | à faire |

## Passage de Dev à la Release
Une fonctionnalité reste derrière sa feature cargo, donc seulement dans Dev, tant que les critères de `docs/WORKFLOW.md` ne sont pas remplis.

| Fonctionnalité | Feature | Où | Dernier constat |
|---|---|---|---|
| Inscriptions MY | `my-write` | Dev | jamais testé sur le vrai service |
| Phone, Mobile Sync, TekConnect distant | `cloud` | Dev | jamais déployé, jamais testé sur de vrais téléphones |

## Décisions
- 30/11 : la préinscription automatique est autorisée, parce que MY Epitech autorise ce type de script. TekBoard inscrit, puis notifie. Le consentement est explicite, donné activité par activité, et révocable.
- 30/11 : Docker est autorisé en local pour tester le serveur, avec des limites de mémoire.
- 30/11 : l'identifiant de Dev est `dev.tekboard.dev`. Les noms partagés passent tous par `channel.rs` : dossier d'exécution, service réseau local, schéma de lien. Dev lit les liens `tekboard://` et `tekboard-dev://`, mais n'enregistre et n'écrit que le sien.
- 30/11 : Dev ne se met jamais à jour. Son updater n'a aucun point d'accès, et `update_check` comme `update_install` refusent.

## Journal
- 30/11 : création de `develop`. Intégration des deux alphas, avec relecture des conflits : on garde les deux côtés, les tests de garde des deux features restent actifs.
