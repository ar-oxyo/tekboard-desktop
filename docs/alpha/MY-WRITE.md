# Alpha privée : écriture vers MY Epitech (séances, créneaux, préinscriptions)

Branche `alpha/my-write-access`, strictement locale. Étude faite le 27/11/2026, avant tout code.

**Légende.** **[OBSERVÉ]** = lu dans un fichier public (documentation de l'API servie par le site,
code JavaScript public du site) ou dans la réponse d'une requête GET anonyme. **[SUPPOSÉ]** =
déduit, non confirmé avec une vraie session. Aucune requête authentifiée et aucune requête
d'écriture n'a été faite pendant l'étude : il n'y avait pas de session, et il n'en fallait pas.

## Conclusion

**Faisable proprement, sous conditions, pour l'inscription et la désinscription simples à une
séance (sans créneaux).**

- Le site publie lui-même la description de son API (OpenAPI 3, `GET /api/docs-json`, interface
  Swagger sur `/api/docs`), sans authentification **[OBSERVÉ]**. Elle décrit exactement les deux
  opérations : « Register current user to event » et « Unregister current user from event ».
- Ce sont les appels que le site fait quand l'étudiant clique sur « register » dans le détail d'une
  séance **[OBSERVÉ]** dans le code public. TekBoard ne ferait rien que le site ne propose déjà à
  l'étudiant, sur son propre compte, avec sa propre session.
- Aucune restriction n'est contournée : pas d'en-tête imité, pas d'`Origin` falsifié, pas de
  rejeu, pas de jeton d'un autre compte. Toutes les règles (capacité, délai, prérequis, examen)
  restent appliquées par le serveur, et TekBoard affiche son refus tel quel.

Conditions et limites qui empêchent d'aller plus loin :

- **Aucun mécanisme officiel pour un client tiers.** Les jetons d'API personnels
  (`/auth/api_token`) sont réservés aux administrateurs **[OBSERVÉ]** (texte du site, voir
  `docs/ARCHITECTURE.md`). Le prototype réutilise donc la session de l'utilisateur, comme la
  synchro en lecture seule. Ce n'est pas un usage « supporté » par l'école : c'est l'étudiant qui
  agit sur son compte via le même appel que le site.
- **Aucune condition d'utilisation publiée pour l'API** : la documentation ne dit ni « usage
  tiers autorisé », ni « interdit ». À l'utilisateur de vérifier le règlement de son école.
- **Aucune garantie de stabilité** : l'API peut changer sans préavis (documentation version
  `1.0`, sans politique de versionnement).
- Les séances **à créneaux** (`activitySlotsEnabled`) ont leurs propres routes et règles (ordre
  séquentiel, délai en heures, groupes). Elles restent hors du prototype : il renvoie au site.

## Mécanismes officiels disponibles

| Mécanisme | État | Source |
|---|---|---|
| Documentation OpenAPI publique | existe, 663 chemins, schéma de sécurité unique `bearer` (JWT) | `GET https://my.epitech.eu/api/docs-json` **[OBSERVÉ]** |
| Jetons d'API personnels | réservés aux administrateurs | texte du site **[OBSERVÉ]** (déjà noté dans `docs/ARCHITECTURE.md`) |
| OAuth pour applications tierces | aucun trouvé | ni dans la documentation, ni dans le code public **[OBSERVÉ]** |
| Session de l'utilisateur (MSAL puis `POST /auth/token`) | celle du site, gardée dans son `localStorage` | code public **[OBSERVÉ]** |

`robots.txt` autorise tout avec `Crawl-delay: 1` **[OBSERVÉ]** (sans rapport direct avec une API,
mais cohérent avec une seconde au moins entre deux requêtes).

## Appels d'inscription et de désinscription

Relevés dans la documentation OpenAPI et dans le client JavaScript du site (classe des
événements, `registerToEvent`, `unregisterFromEvent`, `getMyEventRegistration`) **[OBSERVÉ]** :

| Action | Méthode et chemin | Corps | Réponses documentées |
|---|---|---|---|
| S'inscrire | `POST /api/events/{eventId}/registrations` | aucun dans la documentation ; le site envoie `{}` avec `Content-Type: application/json` | `201` : l'inscription créée (`id`, `eventId`, `studentId`, `registeredBy`, `createdAt`, `updatedAt`) |
| Se désinscrire | `DELETE /api/events/{eventId}/registrations` | aucun | `200` : inscription supprimée ; `409` : « The student has already been assessed on this event » |
| Relire son état | `GET /api/events/{eventId}/registrations/me` | — | `200` : l'inscription, ou `null` quand on n'est pas inscrit |
| Nombre d'inscrits | `GET /api/events/{eventId}/registrations/count` | — | `200` : un nombre |

Pas de clé d'idempotence, pas de paramètre supplémentaire **[OBSERVÉ]**. Les routes
`…/registrations/{login}` et `…/registrations/bulk` sont les inscriptions forcées du personnel :
jamais utilisées.

Avant l'appel, le site vérifie côté client **[OBSERVÉ]** : la séance n'est pas finie (« cannot
register to past events »), l'étudiant est inscrit au module, et il demande confirmation si une
autre séance où il est inscrit chevauche celle-ci (« schedule conflict »). Le reste est décidé par
le serveur.

Données utiles d'une séance (`GET /api/events?startDate&endDate`, déjà synchronisé) **[OBSERVÉ]** :
`maxCapacity` (plafond, ou capacité des salles), `registrationsCount` (inscrits, séance et
créneaux), `registrationDeadlineHours` (heures avant le début après lesquelles l'inscription
ferme, 0 = sans limite), `activitySlotsEnabled`, `isExam`, `isCalendarEvent`, `unitCode`,
`fullTitle`. Le paramètre `registered=me` ne garde que les séances où l'on est inscrit.

## Authentification et session

- **En-tête** `Authorization: Bearer <jeton d'accès>` ajouté par le client du site, plus
  `Content-Type: application/json` **[OBSERVÉ]**. Pas de `withCredentials`, aucun cookie
  utilisé par l'API.
- Le jeton d'accès est un JWT avec `exp` (et `roles`) ; le site le rafraîchit 30 s avant
  l'expiration ou sur un `401`, via `POST /auth/refresh` et un jeton de rafraîchissement
  **[OBSERVÉ]**. TekBoard ne reçoit **que** le jeton d'accès (le script de la fenêtre ne
  cherche que les clés `token` / `accessToken`) et ne rafraîchit jamais rien lui-même : quand le
  jeton expire, il faut que la fenêtre MY Epitech en fournisse un nouveau.
- Durée de vie du jeton : **[SUPPOSÉ]** courte (de l'ordre de l'heure), non mesurée.
- Permissions : la route agit sur « current user » ; le serveur refuse si l'étudiant n'est pas
  inscrit au module (« not registered to the unit ») ou n'a pas accès à la séance (« you are not
  authorized to access this event. ») **[OBSERVÉ]** (messages traduits par le site). Aucune
  permission de personnel n'est nécessaire, aucune n'est demandée.

## CSRF, Origin, SameSite

- L'API répond `Access-Control-Allow-Origin: *` et ne pose aucun cookie (`Set-Cookie` absent sur
  les réponses anonymes) **[OBSERVÉ]** sur `GET /api/auth/verify` et
  `GET /api/events/1/registrations/me` sans jeton (`401 You are not authenticated`).
- L'authentification passe uniquement par un en-tête `Authorization` qu'une page tierce ne peut
  pas ajouter sans connaître le jeton : pas d'exposition au CSRF classique. Aucun jeton
  anti-CSRF dans le client, ni dans la documentation (0 occurrence de `csrf`) **[OBSERVÉ]** ; les
  mentions de `csrf` dans le code public viennent de l'outil de suivi d'erreurs (liste d'en-têtes
  à masquer).
- Contrôle d'`Origin` sur les écritures : **[SUPPOSÉ]** absent (CORS ouvert, client Bearer).
  TekBoard n'envoie pas d'`Origin` et n'imite pas le site ; son `User-Agent` dit ce qu'il est
  (`TekBoard (personal desktop client, experimental write)`).
- SameSite : sans objet, aucun cookie de session côté API.

## Erreurs possibles

Le serveur (NestJS) répond `{ message, error, statusCode }` ; le site traduit `message` mis en
minuscules **[OBSERVÉ]**. Messages trouvés dans les traductions publiques, et code HTTP
**[SUPPOSÉ]** sauf mention :

| Cas | Message serveur | Code |
|---|---|---|
| Session absente ou expirée | `You are not authenticated` | 401 **[OBSERVÉ]** |
| Pas accès à la séance | `you are not authorized to access this event.` | 403 |
| Pas inscrit au module | `not registered to the unit` / `student not registered to the unit` | 403 ou 400 |
| Déjà inscrit | `already registered to this event` / `already registered` | 409 ou 400 |
| Déjà inscrit à une autre séance de l'activité | `already registered to another session` (`… of this exam`) | 409 ou 400 |
| Séance passée | `cannot register to past events` / `cannot unregister from past events` | 400 ou 403 |
| Désinscription fermée | `unregistration period is closed` | 400 ou 403 |
| Activité à inscription forcée | `you cannot unregister from a force registered activity` | 403 |
| Déjà évalué | `you cannot unregister from an event on which you have already been assessed.` | 409 **[OBSERVÉ]** (documentation) |
| Pas inscrit (désinscription) | `student not registered to this event` / `event registration not found` | 404 |
| Séance complète | aucun message trouvé | **[SUPPOSÉ]** 400/409/422 avec un message propre |
| Trop de requêtes | aucun `429` documenté, aucun en-tête de limite vu | **[SUPPOSÉ]** possible derrière un proxy |

TekBoard affiche le code, une phrase française pour les cas connus, et le message serveur
expurgé pour les autres. Une absence de réponse (coupure réseau) ne prouve pas que l'écriture n'a
pas eu lieu : c'est la relecture qui fait foi.

## Risques de l'écriture

- **Double inscription** : le serveur refuse (« already registered ») **[OBSERVÉ]**. TekBoard
  relit l'état juste avant l'aperçu et refuse de préparer une inscription déjà faite.
- **Désinscription impossible ensuite** : après la séance, après la fermeture des
  désinscriptions, sur une activité à inscription forcée, ou après une évaluation **[OBSERVÉ]**.
  L'aperçu le dit avant chaque inscription.
- **Présence et projets** : une séance où l'on est inscrit a un suivi de présence
  (`attendance`), et le site a une fonction « invalidation automatique du projet en cas
  d'absentéisme important » **[OBSERVÉ]**. Une inscription suivie d'une absence peut donc
  **[SUPPOSÉ]** compter comme absence, avec un effet sur un projet ou une note. Dit dans l'aperçu.
- **Examens** : une séance d'examen (`isExam`) peut avoir des règles propres (une seule session,
  étudiants requis) **[OBSERVÉ]**. Le prototype les montre en avertissement, le serveur décide.
- **Notifications** : `EVENT_REGISTERED` / `EVENT_UNREGISTERED` existent **[OBSERVÉ]** : l'action
  est probablement **[SUPPOSÉ]** visible du personnel et de l'étudiant.
- **Jeton** : un jeton d'accès permet tout ce que le compte peut faire. Il reste en mémoire, n'est
  jamais écrit, journalisé, envoyé à un tiers ni mis dans le contexte d'Artix (voir les tests).
- **Changement de l'API** : une route qui change ferait échouer l'appel (aucune écriture
  ailleurs : la route est construite à partir d'un identifiant numérique, rien d'autre).

## Ce que le prototype en tire

- Uniquement `POST` / `DELETE /events/{id}/registrations` et
  `POST` / `DELETE /events/{id}/slots/{slotId}/registrations` (créneaux, sans corps : la doc n'en
  liste aucun) sur des identifiants numériques, et les `GET` de relecture. Rien d'autre : ni lot,
  ni inscription forcée (`…/registrations/{login}`), ni répartition automatique de groupe.
- Fonction Cargo `my-write` absente des builds normaux, réglage désactivé par défaut, mode à blanc
  par défaut, envoi réel à réarmer à chaque session, deux temps avec un nonce de 60 s, une écriture
  toutes les 5 s au plus, relecture de l'état réel après l'écriture.
- Artix n'a aucun outil d'écriture vers MY Epitech, ni accès aux préinscriptions ou au journal.

## Activités disponibles (lecture seule)

`myactivities` (compilé dans **tous** les builds : il n'écrit rien) lit les deux réponses que la
synchro lit déjà, `GET /events?startDate&endDate` (dont `audience` vaut `mine` par défaut
**[DOC]** : séances des modules suivis et celles où l'on est inscrit) et la même avec
`registered=me`, de nouveau seulement si elles ont plus de 2 minutes. La liste garde les
21 prochains jours. Places = `registrationsCount` / `maxCapacity` (repli `maxRegistrations`) ;
état `open`, `soon` (fermeture dans moins de 24 h), `full` ou `closed` (date de début moins
`registrationDeadlineHours`, ou fin moins ce délai pour une séance à créneaux) ; salle par
`rooms[].name`, sinon `roomIds` → `GET /campus/rooms/by-user` (une fois par jour, en mémoire) ; type
déduit de `isExam` et des mots des titres (aucun champ « type » **[DOC]**). Créneaux :
`GET /events/{id}/slots` à la demande, gardés 2 minutes en mémoire ; le schéma n'a pas de champ
d'inscription **[DOC]**, donc « pris » n'est affiché que si la réponse le dit. Tous les textes sont
coupés, nettoyés des caractères de contrôle et de tout ce qui ressemble à un JWT.

**Pourquoi hors de `my-write`** : c'est un `GET` de même nature que la synchro, avec le même jeton
en mémoire et les mêmes garanties (aucune redirection suivie, réponse bornée). Les boutons
d'action, eux, n'existent que dans TekBoard Dev.

## Éligibilité avant toute inscription

Aucune route « suis-je éligible » n'existe **[DOC]**. TekBoard n'inscrit qu'à une séance présente
dans la liste `audience=mine` gardée par la synchro, ouverte (avant sa date limite), non complète,
et, avec l'envoi réel armé, relue juste avant l'aperçu (`GET /events/{id}` pour les places et le
délai, `GET …/registrations/me` ou le `mySlotStartDate` de `registered=me` pour l'état). Un créneau
doit avoir été lu il y a moins de 2 minutes, être avant son délai et ne pas être annoncé pris ; un
deuxième créneau de la même séance est refusé. La relecture d'un créneau passe par
`GET /events?…&registered=me` (`mySlotStartDate`), seule façon documentée de lire son propre
créneau : tout autre résultat est « inconnu », jamais une confirmation.

## Préinscriptions (alpha `my-write`)

Une préinscription est une demande sur **une** séance (et, à créneaux, les créneaux voulus dans
l'ordre). Table `my_prereg` (dernière migration), états `waiting`, `available`, `registering`,
`registered`, `full`, `expired`, `failed`, `cancelled`, une seule demande active par séance (index
unique) et par activité.

- **Consentement** : l'automatisme est une case explicite dans la modale de transparence, propre à
  cette demande, horodaté (`consent_at`), révocable d'un clic (« Retirer l'automatique »). Sans lui,
  TekBoard notifie « place disponible » et l'étudiant confirme par l'aperçu habituel.
- **Ordonnanceur local** (`myprereg::tick`, fil lancé seulement dans un build `my-write`) : un tour
  toutes les 20 s au plus, qui ne fait rien s'il n'y a pas de demande due, si le réglage est coupé
  ou si la session MY est absente ou expirée ; rien ne tourne quand TekBoard est fermé. Chaque
  demande est regardée toutes les 2 à 5 minutes (120 s + 0 à 180 s de jitter), avec recul
  exponentiel (jusqu'à 30 min) sur erreur, `429` compris. Au plus 10 demandes actives.
- **Une écriture** : au plus une par tour, jamais deux en même temps (`reserve_write`, partagé avec
  les écritures à la main, et l'intervalle de 5 s), jamais sans une lecture « pas inscrit » juste
  avant, jamais sur une séance fermée, complète ou dont tous les créneaux voulus sont pris. Une
  demande donne au plus une inscription : dès qu'un créneau passe, les autres sont abandonnés ;
  au plus deux envois par demande, le second seulement après une relecture « pas inscrit ».
- **État relu avant chaque envoi** : l'annulation, le retrait du consentement, le désarmement ou
  l'interrupteur coupé pendant un tour empêchent le POST (relecture de la ligne juste après
  `reserve_write` et juste avant l'envoi). Les états `registered`, `expired`, `failed` et
  `cancelled` sont définitifs : chaque `UPDATE` d'un tour exige un état actif.
- **Écriture réelle** : toujours soumise à l'envoi réel armé pour la session en cours. Non armé,
  une demande automatique ne fait que notifier.
- **Résultat** : relecture, journal, notification système (`notify-send` sous Linux, `osascript`
  sous macOS, texte en arguments, jamais via un shell ; rien sous Windows) et toast dans la
  fenêtre (`my-prereg`).

## Journal local des écritures

Table `my_write_log` : chaque écriture et chaque essai à blanc (origine manuelle ou automatique,
méthode, route avec identifiants seulement, code HTTP, résultat, message serveur expurgé). Tout
texte passe par `redact` (jeton, JWT, valeur `Bearer`, clés) avant d'être écrit ; purge au-delà de
90 jours ; consultable et vidable dans Planning › Journal. Tests : un JWT factice renvoyé par le
serveur n'apparaît ni dans l'aperçu, ni dans le résultat, ni dans le journal, ni dans l'export de
données (archive relue fichier par fichier), ni dans le rapport Doctor (`secrets::scrub` masque
désormais tout JWT et toute valeur `Bearer`), ni dans les copies mobiles (`cloud::dto`) ; ces
modules n'impriment rien.

## Risques résiduels de la préinscription

- **Débit** : aucune limite documentée **[DOC]**. 10 demandes × 2 à 3 lectures toutes les 2 à
  5 min restent sous une requête toutes les 6 s en moyenne ; à tester en réel avant d'en ouvrir
  plusieurs.
- **« Pris » inconnu** : sans champ d'inscription par créneau, TekBoard peut tenter un créneau
  déjà pris ; le site refuse, la demande repasse « Complet » et attend le tour suivant.
- **Fermeture approchée** : pour une séance à créneaux, la fermeture globale est estimée à la fin
  moins le délai ; chaque créneau garde son propre délai.
- **Écriture ambiguë** (coupure après l'envoi) : état « Inscription en cours » et relecture au tour
  suivant avant tout nouvel envoi.
- **Notification** : rien sous Windows hors de la fenêtre ; sous Linux, dépend de `notify-send`.
- **Session** : un jeton expiré arrête tout (bandeau) ; un `401` oublie la session en mémoire.

## Sources

- `https://my.epitech.eu/api/docs-json` (OpenAPI 3.0.0, « My API », 930 ko, empreinte SHA-256
  commençant par `449a5c46f65b04e5`), lue le 27/11/2026.
- Code public du site : `index-CRdYbWz6.js` et ses modules (`timezone-*.js` : client HTTP et
  client des événements ; `MyAuthProviderWrapper-*.js` : mutations ; `EventDetailsModal-*.js` :
  bouton d'inscription ; `Utils-*.js` : traductions et en-tête `Authorization`). Fichiers
  statiques récupérés sans cookie ni jeton, gardés hors du dépôt.
- Deux `GET` anonymes (réponses `401`) pour lire les en-têtes CORS et cookies.
