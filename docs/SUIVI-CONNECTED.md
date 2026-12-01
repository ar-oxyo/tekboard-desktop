# Suivi : TekBoard Connected Experience

Branche d'intégration : `develop`. Elle est tirée de `feature/tekboard-evolution`, et les deux alphas y sont relues puis intégrées derrière leurs features cargo. Le flux de travail est décrit dans `docs/WORKFLOW.md`.

## Lots
| Lot | Contenu | État |
|---|---|---|
| 0 | Intégration des deux alphas | fait (655be44, 53573f6) |
| 1 | Canaux Dev et Release, icône en pointillés, isolation, commandes | fait (8aa275a). Binaire Dev testé dans des dossiers XDG temporaires ; installé par `npm run dev:install` |
| 2a | Objectifs de logtime (`logplan.rs`), Artix, champ `rhythm` du mobile | fait (0f41919) |
| 2b | Activités disponibles, inscriptions et créneaux, préinscriptions, journal, transparence | fait (7f1b006) ; **test réel par l'utilisateur à faire** |
| 3a | `server/install.sh`, `server/tekboard-server`, INSTALL et TECHNICAL | fait (e10eec1) ; test Docker réel à faire |
| 3b | Sessions persistantes (renouvellement rotatif lié à l'appareil), `cloud_server_check` | en cours |
| 4 | TekConnect distant : interface T3 faite (d0d7ba2) ; serveur T1, crypto T2, service T4 et salles T5 à faire | en cours |
| 5 | Espace Phone | fait (88bc8c4) |
| 6 | Refonte du mobile | fait (eef0057) ; test sur de vrais téléphones à faire |
| 7 | Finitions du desktop, passes 1 et 2 | fait (3eb7ab7, 35dd748) |
| 8 | Validation et Release candidate | à faire |

## Ce que l'utilisateur doit tester en réel (Lot 2b, dans TekBoard Dev)
1. Lancer une synchro, puis ouvrir Planning › Activités disponibles. Comparer places, états, salles et créneaux avec MY Epitech.
2. Activer les actions sans armer l'envoi réel, puis cliquer « S'inscrire… ». Contrôler l'aperçu, les détails techniques et la ligne ajoutée au journal.
3. Armer l'envoi réel. S'inscrire puis se désinscrire d'une séance sans enjeu. Contrôler l'état relu et le code HTTP.
4. Prendre un créneau sans enjeu, puis le libérer.
5. Créer une préinscription sans automatisme sur une séance complète. Attendre la notification, puis confirmer en un clic.
6. Créer une préinscription automatique, une seule, avec l'envoi réel armé. Contrôler la notification, le journal et qu'aucun second envoi ne part.
7. Laisser la session MY expirer. Le bandeau doit s'afficher et rien ne doit partir.

## Passage de Dev à la Release
Une fonctionnalité reste derrière sa feature cargo, donc seulement dans Dev, tant que les critères de `docs/WORKFLOW.md` ne sont pas remplis.

| Fonctionnalité | Feature | Où | Dernier constat |
|---|---|---|---|
| Activités disponibles (lecture) | aucune | Dev et Release | testé seulement sur le faux backend |
| Inscriptions, créneaux, préinscriptions | `my-write` | Dev | jamais testé sur le vrai service |
| Objectifs de logtime | aucune | Dev et Release | testé (Rust et vitest) |
| Phone, Mobile Sync, TekConnect distant | `cloud` | Dev | jamais déployé, jamais testé sur de vrais téléphones |

## Décisions
- 30/11 : la préinscription automatique est autorisée, parce que MY Epitech autorise ce type de script. TekBoard inscrit, puis notifie. Le consentement est explicite, donné activité par activité, et révocable.
- 30/11 : Docker est autorisé en local pour tester le serveur, avec des limites de mémoire.
- 30/11 : l'identifiant de Dev est `dev.tekboard.dev`. Les noms partagés passent tous par `channel.rs` : dossier d'exécution, service réseau local, schéma de lien. Dev lit les liens `tekboard://` et `tekboard-dev://`, mais n'enregistre et n'écrit que le sien.
- 30/11 : Dev ne se met jamais à jour. Son updater n'a aucun point d'accès, et `update_check` comme `update_install` refusent.

## Journal
- 30/11 : création de `develop`. Intégration des deux alphas, avec relecture des conflits : on garde les deux côtés, les tests de garde des deux features restent actifs.
