# Suivi : TekBoard Connected Experience

Branche d'intégration : `develop`. Elle est tirée de `feature/tekboard-evolution`, et les deux alphas y sont relues puis intégrées derrière leurs features cargo. Le flux de travail est décrit dans `docs/WORKFLOW.md`.

## Lots
| Lot | Contenu | État |
|---|---|---|
| 0 | Intégration des deux alphas | fait (655be44, 53573f6) |
| 1 | Canaux Dev et Release, icône en pointillés, isolation, commandes | fait (8aa275a). Binaire Dev testé dans des dossiers XDG temporaires ; installé par `npm run dev:install` |
| 2a | Objectifs de logtime (`logplan.rs`), Artix, champ `rhythm` du mobile | fait (0f41919) |
| 2b | Activités disponibles, inscriptions et créneaux, préinscriptions, journal, transparence | fait (7f1b006) ; **test réel par l'utilisateur à faire** |
| 3a | `server/install.sh`, `server/tekboard-server`, INSTALL et TECHNICAL | fait (e10eec1). Testé en vrai avec Docker sur ports locaux : 8 étapes OK, 8 correctifs. Reste à valider sur le VPS : ACME, HTTP/3, `update` par git pull |
| 3b | Sessions persistantes (renouvellement rotatif lié à une clé P-256 non extractible), `cloud_server_check` | fait (8356ed4) |
| 4 | TekConnect distant : interface T3 (d0d7ba2), crypto T2 HPKE (df3afb8), serveur T1 (5a0fe6e, 14 tests d'accès croisé), service T4 relu par Opus (9fee04a, e2e A↔B vert) ; salles T5 (758c7da, Dev seulement) | fait, Dev seulement |
| 5 | Espace Phone | fait (88bc8c4) |
| 6 | Refonte du mobile | fait (eef0057) ; test sur de vrais téléphones à faire |
| 7 | Finitions du desktop, passes 1 et 2 | fait (3eb7ab7, 35dd748) |
| 8 | Validation, relectures de sécurité, docs, Release candidate | fait : branche locale `release/1.3.0` (15cf6dd), `.deb` 1.3.0 construit et testé en XDG temporaires. **Non publiée** |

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
| Phone, Mobile Sync, TekConnect distant (amis, messages, TekShare) | `cloud` | Dev | serveur officiel en ligne sur `https://tekboard.eu` (page du téléphone : `/m/`), adresse inscrite dans `src/lib/phone.ts` et `cloud/servers.rs` ; jamais testé sur de vrais téléphones |
| Salles TekSpace relayées | `cloud` + canal Dev | Dev | tests sur un faux relais ; e2e contre le vrai serveur pas fait |

## Décisions
- 30/11 : la préinscription automatique est autorisée, parce que MY Epitech autorise ce type de script. TekBoard inscrit, puis notifie. Le consentement est explicite, donné activité par activité, et révocable.
- 30/11 : Docker est autorisé en local pour tester le serveur, avec des limites de mémoire.
- 01/12 : le serveur officiel est `https://tekboard.eu`. Dans Phone, il est au centre et mis en avant (premier sur écran étroit).
- 30/11 : l'identifiant de Dev est `dev.tekboard.dev`. Les noms partagés passent tous par `channel.rs` : dossier d'exécution, service réseau local, schéma de lien. Dev lit les liens `tekboard://` et `tekboard-dev://`, mais n'enregistre et n'écrit que le sien.
- 30/11 : Dev ne se met jamais à jour. Son updater n'a aucun point d'accès, et `update_check` comme `update_install` refusent.

## Journal
- 30/11 : création de `develop`. Intégration des deux alphas, avec relecture des conflits : on garde les deux côtés, les tests de garde des deux features restent actifs.

## Relectures de sécurité
- 01/12 : relecture du diff de la mission. Un constat MOYEN : l'ordonnanceur de préinscriptions agissait sur un instantané. **Corrigé** (2892d17) : relecture avant chaque envoi, états terminaux définitifs, 3 tests. Rien d'autre.
- 01/12 : relecture Opus du cœur de messagerie (T4). 6 défauts corrigés, chacun avec un test (e298518) :
  - la file sortante bloquée par un refus ;
  - l'absence de plafond sur la file ;
  - une réception perdue en concurrence ;
  - un `share_ack` non lié à l'ami, avec effacement du zip ;
  - les non-lus fantômes ;
  - la rotation des clés faite seulement à la connexion.

## Risques résiduels connus (TekConnect distant, Dev)
- `send_text` et `nudge` n'écrivent pas dans une transaction : un plantage entre les deux étapes laisse un message « en attente » pour toujours.
- Les messages d'un ami dont la clé a changé, venus de ses nouveaux appareils, sont abandonnés au lieu d'attendre la vérification du code.
- Si l'ack réseau échoue, les éléments restent sur le serveur jusqu'à 14 jours, et comptent dans `mailbox_full`.
- La limite de 300 requêtes par minute et par adresse peut gêner plusieurs desktops derrière un même NAT.
- Ceux du modèle de menaces : pas de confidentialité persistante, KCI, métadonnées, page du téléphone servie par le serveur.
