# TekConnect Cloud : architecture (alpha)

Branche `alpha/tekconnect-cloud`, locale, rien n'est déployé. Le modèle de menaces est dans `THREAT-MODEL.md` ; le suivi du lot dans `SUIVI-CLOUD.md`.

TekConnect Cloud ajoute deux services **facultatifs** à TekBoard, qui reste entièrement utilisable sans eux :
- **TekConnect** : compte sans mot de passe, présence, amis, blocages, notifications et invitations par lien, au-delà du LAN de Connect.
- **Mobile Sync** : une copie chiffrée de bout en bout de quelques catégories (agenda, projets, tâches, stats essentielles), lisible depuis le téléphone. Il fonctionne sans les fonctions sociales de TekConnect.

## Composants

| Composant | Où | Phase |
|---|---|---|
| Serveur (axum, SQLite) | `server/` (crate séparé, hors des dépendances du desktop) | A (fait) |
| Client desktop (garde de sortie, synchro, association, carte d'invitation, lien profond, Réglages › Confidentialité), derrière la feature cargo `cloud` | `src-tauri/src/cloud/`, `src-tauri/src/commands_cloud.rs`, `src/features/cloud/`, `src/features/settings/PrivacyPanel.tsx` | B1 (fait) |
| PWA mobile (Vite + Preact, lecture seule), servie sous `/m/` | `mobile/`, `server/src/shell.rs` | B2 (fait) |
| Journal des appareils (trousseau partagé), client WebSocket de présence | `server/src/devlog.rs`, `src-tauri/src/cloud/devlog.rs`, `cloud/presence.rs` | B2 (fait) |
| Déploiement (Docker Compose, Caddy, sauvegardes `age`) | `deploy/` | B2 (fait, jamais lancé) |

## Serveur

- **Pile** : axum 0.8 (HTTP + WebSocket), tokio, rusqlite (SQLite embarqué) en WAL, `foreign_keys`, migrations intégrées numérotées par `PRAGMA user_version` (ajout en fin de liste, jamais d'édition).
- **Accès base** : une connexion derrière un verrou, appelée dans `spawn_blocking` ; chaque requête porte l'`account_id` de la session.
- **Horloge injectée** (`Clock`) : les tests avancent le temps pour les expirations au lieu d'attendre.
- **Validation** : chaque corps JSON est un type `#[serde(deny_unknown_fields)]` lu par un extracteur qui renvoie une erreur générique (aucun écho de l'entrée) ; tailles maximales par route ; longueurs maximales et caractères de contrôle refusés sur chaque texte ; ids vérifiés (32 caractères hexadécimaux) ; catégories en liste blanche.
- **Erreurs** : `{"error":"<code>"}` avec un statut HTTP ; la ressource d'un autre compte répond 404 comme une ressource inexistante.
- **Limitation de débit** (`ratelimit.rs`) : seaux à jetons en mémoire, bornés à 100 000 clés (au-delà, les nouvelles clés sont refusées tant que rien ne se libère). Trois niveaux : toutes les requêtes par adresse (rafale 120, 300/min), routes publiques sensibles par adresse (connexion, association, page d'invitation : rafale 10, 20/min), écritures par compte (rafale 60, 120/min). Derrière Caddy, l'adresse vient de la dernière entrée de `X-Forwarded-For` seulement si `TEKCONNECT_TRUST_PROXY=1`. Écart assumé avec le plan (`tower_governor`) : un limiteur de 60 lignes piloté par l'horloge injectée se teste de façon déterministe, gère le proxy de confiance et ne tire aucune dépendance ; ce n'est pas de la cryptographie.
- **En-têtes** sur toutes les réponses : `nosniff`, `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, `X-Frame-Options: DENY`.
- **Pas de cookie, pas de CORS** : l'authentification passe par l'en-tête `Authorization` (ou le premier message du WebSocket), donc ni CSRF ni détournement de WebSocket inter-sites ; aucune origine tierce n'est autorisée (la PWA sera servie par le même domaine).
- **Journaux** : une ligne par requête (méthode, route modèle, statut, durée), jamais l'URL brute, les en-têtes, le corps ni l'IP ; passe finale `log::redact`.
- **Suppression du compte** (`DELETE /v1/account`) : cascade sur toutes les tables, défis de la clé, notifications d'autres comptes qui le nomment, puis `wal_checkpoint(TRUNCATE)` ; `secure_delete` écrase les pages libérées.
- **Purge** toutes les 60 s : défis et associations expirés (avec le téléphone confirmé mais jamais réclamé), sessions expirées (une session révoquée est effacée sur-le-champ ; le jeton d'accès expiré d'un téléphone est gardé un jour pour répondre `session_expired`), nonces de preuve expirés, familles de renouvellement inactives au-delà du délai du compte ou closes depuis plus de 30 jours, jetons de renouvellement dépensés depuis plus de 30 jours, notifications de plus de 30 jours, invitations mortes depuis plus de 30 jours, téléphones révoqués depuis plus de 30 jours. Les clés de desktop révoquées restent, pour qu'elles ne puissent pas revenir.

### Comptes et sessions
- Un compte = une clé publique Ed25519 d'appareil, **distincte** de l'identité LAN de Connect (qui reste un certificat mTLS épinglé). Pas de mot de passe, pas d'e-mail. Un deuxième desktop a sa propre clé (`devices.pubkey`), liée par l'association (voir plus bas) ; la connexion cherche la clé parmi les desktops du compte.
- **Kit de récupération** : obligatoire (B2, un compte sans `recovery_pubkey` répond 400 `recovery_required`). À la création, le client envoie `recovery_pubkey` (une seconde clé Ed25519, jamais écrite sur le disque, montrée une seule fois sous la forme `TKR1-…` : la graine en base32 et 2 octets de contrôle). Le serveur ne garde que la clé publique, enregistrée seulement à la création. `POST /v1/auth/recover {challenge_id, recovery_pubkey, new_pubkey, recovery_signature, device_signature, device_name}` : défi demandé pour la clé de récupération, puis les **deux** clés signent `"TekConnect recover v1\0" ‖ origin ‖ 0x00 ‖ challenge_id ‖ nonce ‖ clé de récupération ‖ nouvelle clé`. Effet : nouvelle clé de desktop, tous les appareils révoqués (sessions, clés enveloppées), associations et copies supprimées (elles étaient sous l'ancienne K), clé du compte remplacée (l'empreinte change ; amis et invitations restent), journal des appareils effacé (il partait de l'ancienne clé ; le nouveau desktop en commence un). La clé de récupération ne se connecte jamais et ne fait rien d'autre.
- Empreinte publique : `SHA-256(clé publique)` en hexadécimal ; c'est elle que le client compare pour les codes de sécurité.
- Connexion :
  1. `POST /v1/auth/challenge {pubkey}` → `{challenge_id, nonce, origin, expires_at}` (60 s, usage unique).
  2. Le client signe `"TekConnect auth v1\0" ‖ origin ‖ 0x00 ‖ challenge_id (16 o) ‖ nonce (32 o) ‖ pubkey (32 o)`.
  3. `POST /v1/auth/login {challenge_id, pubkey, signature, device_name, display_name?}` → `{token, account_id, device_id, expires_at, created}`. Le compte est créé à la première connexion.
- Vérification : `ed25519-dalek` `verify_strict`, clés faibles refusées.
- Jeton : `tkc_` + 32 octets aléatoires en base64url ; en base seulement `SHA-256(jeton)`. **Session glissante** (desktop, et téléphone associé sans clé de preuve par une page antérieure) : chaque usage repousse l'expiration à 30 jours (au plus une écriture par heure), jamais au-delà de 90 jours après la connexion (`absolute_expires_at`). Ensuite le desktop se reconnecte seul par défi-réponse. Un téléphone associé par la page actuelle a une **session persistante** (section suivante). Un jeton connu mais expiré répond 401 `session_expired`, un jeton inconnu 401 `unauthorized`. Portée `full` (desktop) ou `sync_read` (téléphone), plus la permission `presence_read` d'un téléphone (voir Présence). Révoqué par `POST /v1/auth/logout`, la révocation de l'appareil, la récupération ou la suppression du compte.
- Le jeton passe dans `Authorization: Bearer …`. Pour le WebSocket, le premier message est `{"type":"hello","token":"…"}`, attendu sous 5 s (pas de jeton dans l'URL).

### Sessions persistantes du téléphone (Lot 3b)
Le téléphone ne doit pas être réassocié tous les 90 jours, sans que sa session soit éternelle ni irrévocable (`server/src/routes/session.rs`, migration 4).
- **Clé de preuve** : à l'association, la page crée une clé ECDSA P-256 **non extractible** (WebCrypto, gardée dans IndexedDB, distincte de la clé ECDH de réception) et envoie sa moitié publique avec l'offre (`proof_pubkey`, 65 octets bruts, point de la courbe vérifié). Elle est acceptée avec l'offre unique, puis copiée sur l'appareil à la confirmation ; elle ne change plus.
- **Deux jetons** : à la réclamation, un **jeton d'accès** de 15 min (une ligne `sessions` liée à la famille, gardé en mémoire seulement par la page) et un **jeton de renouvellement** `tkr_` + 32 octets (IndexedDB), jamais valable comme jeton d'accès. Une **famille** par téléphone (`refresh_families`, `device_id` unique) ; en base, seulement les SHA-256 (`refresh_tokens`), un seul jeton vivant par famille (index unique partiel).
- **Renouvellement** `POST /v1/session/refresh {refresh_token, ts, nonce, signature}` (public, limite générale par adresse seulement : rien à deviner, et les téléphones d'un campus partagent une adresse). La signature ECDSA P-256 / SHA-256 (`r ‖ s`, 64 octets) porte sur `"TekConnect refresh v1\0" ‖ origine ‖ 0x00 ‖ SHA-256(jeton de renouvellement) ‖ ts (u64 BE) ‖ nonce (16 o)` ; vérifiée avec `p256` (RustCrypto). Ordre : horodatage à ± 2 min (sinon 401 `clock_skew`, sans rien chercher), jeton connu, **preuve** de la clé de cet appareil (sinon 401 `reauth_required`, et rien ne change : un jeton volé seul ne peut ni renouveler ni couper le téléphone), nonce à usage unique (`proof_nonces`, gardé 6 min ; un rejeu est refusé sans compter comme réutilisation), puis l'état. Chaque usage dépense le jeton et en émet un nouveau, avec un nouveau jeton d'accès.
- **Réutilisation** : un jeton déjà dépensé, présenté avec une preuve valide, révoque **toute la famille** (jetons et accès coupés sur-le-champ) et notifie le compte (`device_reuse`, avec l'id et le nom du téléphone). Seule exception : le prédécesseur immédiat dans les 60 s qui suivent la rotation (réponse perdue sur le réseau mobile) ; le jeton vivant que le téléphone n'a jamais reçu est alors dépensé à son tour, et le présenter plus tard est une réutilisation. La page renvoie la même demande peu après une erreur réseau (0,5 s, 2 s, 5 s) pour rester dans ce délai.
- **Inactivité** : la famille finit si le téléphone ne renouvelle pas pendant le délai du compte, `accounts.phone_idle_days` : 30, 90 (défaut) ou 180 jours, réglé par le desktop (`PATCH /v1/me {phone_idle_days}`, lu dans `GET /v1/me`) et appliqué tout de suite à tous les téléphones. Il remplace le plafond absolu de 90 jours pour les téléphones liés par clé. `GET /v1/devices` donne `persistent` et `session_until` (dernier usage + délai).
- **Révocation** : la révocation de l'appareil (ou la récupération) coupe les accès et clôt la famille ; le renouvellement suivant répond 403 `device_revoked` (seulement au porteur de la clé). La déconnexion depuis le téléphone (`POST /v1/auth/logout` avec son accès) clôt aussi sa famille.
- **Codes** : `session_expired` (401, renouveler), `reauth_required` (401, réassocier : inactivité, réutilisation, preuve impossible, jeton inconnu), `device_revoked` (403), `clock_skew` (401 : la page prend l'heure du serveur dans l'en-tête `Date`, une fois, et recommence). Aucun ne dit à un tiers si un jeton existe.

### API (v1)

Publiques (limitées par IP) :
- `GET /healthz`, `GET /v1/version` (`{service: "tekconnect", version, api}`, pour le test de connexion du desktop)
- `POST /v1/auth/challenge`, `POST /v1/auth/login`, `POST /v1/auth/recover`
- `GET /i/{id}` : page d'aperçu HTML sans script
- `POST /v1/pair/{id}/offer`, `POST /v1/pair/{id}/claim` (téléphone pendant l'association)
- `POST /v1/session/refresh` (téléphone lié par clé ; limite générale seulement)

Portée `full` (desktop) :
- Compte : `GET /v1/me`, `PATCH /v1/me {display_name?, phone_idle_days?}`, `DELETE /v1/account`, `POST /v1/auth/logout`
- Appareils : `GET /v1/devices`, `DELETE /v1/devices/{id}`, `PATCH /v1/devices/{id} {presence_read}` (téléphone seulement), `PUT /v1/devices/{id}/wrapped-key`, `POST /v1/devices/log` (une entrée signée par la clé du desktop appelant)
- Amis : `GET /v1/friends`, `POST /v1/friends/requests`, `POST /v1/friends/requests/{id}/accept|decline`, `DELETE /v1/friends/{account}`
- Blocages : `GET /v1/blocks`, `POST /v1/blocks`, `DELETE /v1/blocks/{account}`
- Notifications : `GET /v1/notifications`, `POST /v1/notifications/read`, `DELETE /v1/notifications`
- Présence : `GET /v1/presence`, WebSocket `GET /v1/ws`
- Invitations : `POST /v1/invites`, `GET /v1/invites`, `GET /v1/invites/{id}`, `POST /v1/invites/{id}/accept`, `DELETE /v1/invites/{id}`
- Association : `POST /v1/pair {kind: mobile|desktop}`, `GET /v1/pair/{id}`, `POST /v1/pair/{id}/confirm`, `DELETE /v1/pair/{id}`
- Synchro : `GET /v1/sync`, `PUT|GET|DELETE /v1/sync/{cat}`, `DELETE /v1/sync`

Portée `sync_read` (téléphone) : `GET /v1/sync`, `GET /v1/sync/{cat}`, `GET /v1/sync/key`, `GET /v1/devices/log`, `GET /v1/me`, `POST /v1/auth/logout`.

Page du téléphone (publique, si `TEKCONNECT_SHELL_DIR` est défini) : `GET /m/`, `/m/pair` (la page), `/m/<fichier>` (seulement les fichiers listés dans `shell.json`, chacun vérifié par SHA-256 au démarrage : un fichier différent empêche le serveur de démarrer), `/m/shell.json`. En-têtes : CSP `default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `no-cache` (les fichiers `assets/` empreintés : `immutable`), COOP et CORP `same-origin`, `Permissions-Policy` fermée. `GET /v1/presence` seulement avec `presence_read` (403 `presence_not_allowed` sinon). Tout le reste répond 403.

### Présence
- Le client ouvre `/v1/ws`, s'authentifie (réponse `{"type":"ready","friends":[{account_id,status}]}`), puis envoie `{"type":"ping","status":"online|away|busy|invisible"}` toutes les **25 s**. Sans message pendant **60 s**, le serveur ferme et passe le compte hors ligne.
- La présence n'est visible que des amis acceptés et non bloqués ; `invisible` apparaît hors ligne. Le serveur pousse `presence` et `notification` aux connexions ouvertes.
- Client du desktop (`cloud/presence.rs`, B2) : une boucle tokio par compte, `wss://` (racines `webpki-roots`) sauf vers cet ordinateur, `hello` avec le jeton, `ping` toutes les 25 s ; reconnexion avec attente progressive à jitter complet (attente uniforme dans [0, min(60 s, 1 s·2ⁿ)], remise à zéro au `ready`) ; hors ligne, l'état dit « hors ligne, nouvel essai dans N s » et les notifications attendent en base ; un jeton refusé est renouvelé une fois par défi-réponse, un appareil révoqué arrête la boucle. La fenêtre reçoit `cloud-presence` et `cloud-notification` ; Réglages › Confidentialité affiche l'état.
- **Présence sur le téléphone** : permission séparée `presence_read`, désactivée par défaut pour chaque téléphone (`devices.presence_read`), que seul le desktop active (`PATCH /v1/devices/{id}`), quand l'utilisateur active la catégorie « Présence de mes amis ». Le changement s'applique à la session en cours. Le téléphone ne peut pas se l'accorder.
- Au plus 4 connexions WebSocket par compte, messages de 4 Kio au plus ; seule une session `full` ouvre la présence en temps réel (le téléphone lit `GET /v1/presence`). La session est revérifiée à chaque battement, et la déconnexion, la révocation ou la suppression du compte ferment le socket immédiatement.

### Relations et notifications
- Une demande d'ami vise un `account_id` (obtenu par une invitation de type `friend`, ou donné hors bande). Accepter crée l'amitié et notifie le demandeur. Une demande croisée en attente devient une amitié.
- Bloquer supprime l'amitié et les demandes dans les deux sens, masque la présence ; les demandes et invitations du compte bloqué sont ignorées sans le lui révéler.
- Plafonds : 50 demandes sortantes en attente, 500 amis, 200 notifications gardées par compte.
- Les notifications sont produites par le serveur (`friend_request`, `friend_accepted`, `invite_accepted`) ; leur contenu est un petit objet JSON construit par le serveur, jamais du texte libre d'un autre utilisateur au-delà de son nom affiché validé.

### Invitations
- `POST /v1/invites {kind, permissions, ttl_days, max_uses, target?, preview}` :
  - `kind` : `friend`, `space` ou `hub` ;
  - `permissions` en liste blanche par type (`friend` : aucune ; `space` : `join`, `chat` ; `hub` : `view`, `comment`, `edit`) ;
  - expiration 7 jours par défaut, entre 1 et 30 ;
  - `max_uses` entre 1 et 50 (1 par défaut) ;
  - `target` : id opaque côté client (espace, projet HUB), 64 caractères au plus ;
  - `preview` : `{show_name, title?, message?}`, seulement ce que l'invitant choisit de montrer.
- Id aléatoire de 128 bits (32 hex). Liens : `https://<domaine>/i/<id>` et `tekboard://invite/<id>` (lien profond, phase B).
- `GET /v1/invites/{id}` (connecté) donne le type, les permissions, l'invitant (`account_id`, clé publique, empreinte) pour que le client affiche le code de sécurité.
- `POST /v1/invites/{id}/accept` consomme une utilisation (idempotent par compte) ; `friend` crée l'amitié ; `space` et `hub` enregistrent l'acceptation et notifient l'invitant, la jonction réelle passe ensuite par le client.
- Expirée, épuisée ou révoquée : 410 sans détail ; inconnue ou invitant qui a bloqué le compte : 404.
- `/i/{id}` : HTML échappé, en-têtes `Content-Security-Policy: default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `Cache-Control: no-store`, `Referrer-Policy: no-referrer`, `X-Robots-Tag: noindex`, `X-Content-Type-Options: nosniff`.

### Mobile Sync (côté serveur)
- Catégories : `agenda`, `projects`, `tasks`, `stats`, `presence` (l'annuaire des amis pour nommer `GET /v1/presence`). Toutes désactivées par défaut côté desktop.
- **Version choisie par le desktop** : `PUT` porte `X-Sync-Version: n` (1 à 2⁵³−1), le même nombre que dans l'AAD du blob. Le serveur n'accepte qu'une version **strictement supérieure** à celle qu'il garde (409 `stale_version` sinon) et la renvoie telle quelle dans `X-Sync-Version` au `GET`. Le client compare à la dernière version vue et refuse une version inférieure.
- `PUT /v1/sync/{cat}` reçoit un corps `application/octet-stream` de 512 Kio au plus. Format attendu : `TKS1` ‖ nonce (12 o) ‖ chiffré AES-256-GCM (étiquette de 16 o incluse). Le serveur vérifie l'en-tête et la taille minimale, refuse un corps qui ressemble à du texte clair (ceinture, pas garantie) et ne voit que **la catégorie, la taille, la version et les dates**.
- `GET /v1/sync` liste `{category, size, version, updated_at}` ; `GET /v1/sync/{cat}` renvoie le blob ; `DELETE /v1/sync/{cat}` et `DELETE /v1/sync` suppriment, un `GET` suivant répond 404.

### Association du téléphone (côté serveur)
1. Desktop : `POST /v1/pair {kind}` → `{pair_id, kind, expires_at}` (5 min, usage unique, 3 associations ouvertes au plus par compte). `kind` (`mobile` par défaut, ou `desktop`) est fixé ici, par l'intention de l'utilisateur.
2. Le desktop affiche le QR `https://<domaine>/m/pair#<pair_id>.<clé publique P-256 éphémère>.<secret>` ; le fragment ne part jamais au serveur.
3. Téléphone : `POST /v1/pair/{id}/offer {phone_pubkey, mac, proof_pubkey?}` → `{claim}` (`proof_pubkey` : la clé de preuve, téléphone seulement). Un deuxième desktop ajoute `device_pubkey` (sa clé Ed25519), exigée pour `kind = desktop` et refusée pour `mobile`. Une seule offre par association ; le serveur ne garde que `SHA-256(claim)`.
4. Desktop : `GET /v1/pair/{id}` voit l'offre, vérifie `mac = HMAC-SHA256(secret, "tekboard-pair-offer-v1" ‖ pair_id ‖ phone_pubkey [‖ device_pubkey])` (un MAC faux annule l'association), affiche le code à 6 chiffres, puis `POST /v1/pair/{id}/confirm {wrapped_key, device_name}`. Le serveur crée l'appareil (mobile, ou desktop avec sa clé Ed25519, refusée si elle est déjà connue).
5. Téléphone ou desktop : `POST /v1/pair/{id}/claim {claim}` → 202 tant que le desktop n'a pas confirmé, puis une seule fois `{token, scope, device_id, wrapped_key, expires_at, origin}` (`sync_read` ou `full`), plus `refresh_token` et `idle_days` pour un téléphone qui a offert une clé de preuve (`token` est alors un jeton d'accès de 15 min) ; l'association est alors consommée. Un desktop lié se connecte ensuite par défi avec sa propre clé.
- `GET /v1/sync/key` redonne à l'appareil (téléphone ou desktop lié) sa clé enveloppée ; `PUT /v1/devices/{id}/wrapped-key` la remplace après une rotation (tout appareil du compte sauf l'appelant).

## Cryptographie

| Usage | Choix | Où |
|---|---|---|
| Compte, connexion | Ed25519 (`ed25519-dalek` 2, `verify_strict`) | serveur + desktop |
| Jetons, ids, nonces | 32 / 16 octets de `getrandom` | serveur |
| Stockage des jetons et du secret de réclamation | SHA-256 (`sha2`) ; comparaison en temps constant (`subtle`) | serveur |
| Données synchronisées | Blob `TKS1` ‖ nonce (12) ‖ AES-256-GCM sous K (32 o) ; AAD = `"tekboard-sync-v1\0" ‖ catégorie ‖ 0x00 ‖ version (u64 big-endian)` | desktop (`aes-gcm`) |
| Clé d'association W | ECDH P-256 (clé éphémère du QR × clé de réception de l'appareil), puis HKDF-SHA256 (sel = `pair_id`, info = `"tekboard-pair-v1"` ‖ clé du QR ‖ clé de l'appareil) → 32 o ; ne sert qu'à l'enveloppe TKP1, puis est oubliée (B2) | desktop (`p256`, `hkdf`) / téléphone (WebCrypto, non extractible) |
| Enveloppe d'association (TKP1, 180 o) | `TKP1` ‖ époque (8) ‖ nonce (12) ‖ GCM_W(K) (48) ‖ nonce (12) ‖ GCM_W(empreinte du compte 32 ‖ clé Ed25519 du desktop qui associe 32 ‖ son id 16) (96) ; AAD `"tekboard-pair-key-v1\0" ‖ époque` et `"tekboard-pair-meta-v1\0" ‖ époque`. K est scellée seule pour que le téléphone la déballe directement en clé non extractible (`unwrapKey`). L'empreinte du compte vient d'ici, jamais du serveur (B2) | desktop / téléphone |
| K après une rotation (TKW2, 249 o) | `TKW2` ‖ époque (8) ‖ id de l'appareil (16) ‖ clé éphémère P-256 (65) ‖ nonce (12) ‖ GCM(K) (48) ‖ signataire Ed25519 (32) ‖ signature (64). Clé = HKDF-SHA256(ECDH(éphémère, clé de réception de l'appareil), sel = id, info = `"tekboard-wrap-v2"` ‖ éphémère ‖ clé de réception) ; AAD = `"tekboard-wrap-v2\0"` ‖ époque ‖ id ; signature de `"tekboard-wrap-v2-sig\0"` ‖ tout ce qui précède. Acceptée seulement si le signataire est un desktop de confiance du journal, pour cet appareil, avec une époque plus haute | desktop / téléphone |
| Journal des appareils | entrée signée Ed25519 : `"tekboard-devlog-v1\0"` ‖ seq (u64 BE) ‖ prev (32) ‖ op (1 : add, 2 : revoke, 3 : vouch) ‖ id (16) ‖ type (1 : desktop, 2 : mobile) ‖ clé de réception P-256 (65 ou zéros) ‖ clé Ed25519 (32 ou zéros) ‖ signataire (32) ; chaînage `SHA-256(message ‖ signature)` | serveur (forme) / desktop / téléphone (confiance) |
| Preuve de renouvellement (téléphone) | ECDSA P-256 / SHA-256, `r ‖ s` ; message `"TekConnect refresh v1\0" ‖ origine ‖ 0x00 ‖ SHA-256(jeton) ‖ ts ‖ nonce` ; clé privée non extractible ; vecteurs croisés (`vectors.json` › `refresh`, vérifiés par le serveur et la page) | téléphone (WebCrypto) → serveur (`p256`) |
| Preuve de l'offre | HMAC-SHA256 avec le secret du QR (`hmac`), vérifiée en temps constant | téléphone → desktop |
| Code d'association | 4 premiers octets de `SHA-256(clé du QR ‖ clé de l'appareil)`, en entier big-endian, modulo 10⁶, sur 6 chiffres | desktop + téléphone |
| Lien d'invitation | fragment = 16 premiers octets de `SHA-256(clé de l'invitant)` en base32 minuscule sans remplissage (26 caractères) ; code de sécurité = 4 groupes de 4 chiffres (chaque groupe : 4 octets de l'empreinte, modulo 10⁴) | desktop |
| Kit de récupération | graine Ed25519 (32 o) ‖ 2 octets de `SHA-256("tekboard-recovery-v1" ‖ graine)`, en base32 majuscule, préfixe `TKR1`, groupes de 4 | desktop |

Pas de crypto maison : uniquement des crates éprouvés (RustCrypto, dalek) et WebCrypto.

## Journal des appareils (trousseau partagé, B2)

Décision du 29/11 : chaque appareil est inscrit par le desktop qui l'a associé, les desktops liés se signent mutuellement, et une rotation envoie K à **tous** les appareils dont la chaîne remonte au compte.

- **Le journal** (`device_log`, migration 3) est en ajout seul : `POST /v1/devices/log` exige la signature de la clé du desktop appelant, le numéro suivant et le hachage de l'entrée précédente (409 sinon) ; un déclencheur SQLite refuse toute modification ; aucune route ne supprime. Il part avec le compte (cascade) et une récupération le remet à zéro.
- **Entrées** : `add` (l'appareil, son type, sa clé de réception P-256, et pour un desktop sa clé Ed25519), `revoke`, `vouch` (le desktop lié contre-signe celui qui l'a ajouté).
- **Confiance**, recalculée par chaque client (`cloud/devlog.rs`, `mobile/src/crypto.ts`, mêmes règles) : l'entrée 0 doit être la clé du compte qui s'ajoute elle-même, et SHA-256 de cette clé doit être l'empreinte que le client connaît hors du serveur (sa propre clé pour le premier desktop, l'enveloppe d'association pour les autres). Ensuite une entrée ne compte que si elle est signée par un signataire actif ; un desktop ajouté devient signataire une fois qu'il a contre-signé (`vouch`) le desktop qui l'a ajouté (preuve qu'il tient sa clé) ; une révocation retire l'appareil et son pouvoir de signer pour la suite, ce qu'il a signé avant reste. Une entrée qui ne remonte pas à la racine est ignorée et listée ; une chaîne rompue, une autre racine ou un journal plus court ou réécrit que la dernière tête vue (`log_head`) est refusé en bloc.
- **Rotation** (`revoke`) : le desktop inscrit la révocation, puis enveloppe une nouvelle K (TKW2, signée) pour chaque appareil de la liste du serveur qui a une entrée de confiance active, avec la clé de réception de cette entrée (jamais une clé fournie par le serveur). Un appareil de la liste sans entrée valide est ignoré et affiché (« Appareils ignorés ») : un serveur qui injecte un appareil ne reçoit jamais K (testé de bout en bout).
- **Réception** : un desktop lié (`refresh_key`, avant chaque synchro) et le téléphone (`refreshKey`, à chaque ouverture) n'acceptent un TKW2 que s'il est signé par un signataire de leur vue du journal, pour leur id, avec une époque plus haute. Le premier desktop garde sa propre clé de réception (`enc_key`, 0600) pour recevoir K quand un autre desktop la change.
- **Limites** : deux desktops qui font tourner K au même moment produisent deux K de même époque (le dernier écrit gagne, l'autre se resynchronise à la synchro suivante) ; les comptes de la phase B1 sans journal n'ont pas d'entrées pour leurs anciens appareils (à réassocier).

## Page du téléphone (`mobile/`, B2)

- Preact + Vite, 56 Ko de JS (20 Ko compressé), aucune autre dépendance d'exécution ; police Archivo (OFL) pour les titres, polices système ailleurs. Onglets Aujourd'hui, Agenda (jour, semaine), Projets, Organisation, et TekConnect seulement si la catégorie présence est active et que ce téléphone a `presence_read`. Bandeau de fraîcheur depuis l'horloge du desktop (`generatedAt` dans la copie chiffrée) ; clair, sombre ou automatique ; français et anglais.
- **Association** : le fragment du QR est lu une fois puis retiré de l'adresse et de l'historique ; clé ECDH P-256 et clé de preuve ECDSA P-256 générées non extractibles ; MAC, code à 6 chiffres, réclamation toutes les 2 s pendant 5 min ; W dérivée non extractible ; K déballée non extractible ; l'empreinte du compte de l'enveloppe doit être celle que `GET /v1/me` annonce, sinon refus.
- **Lecture** : liste, refus d'une version inférieure à la dernière vue, déchiffrement (AAD catégorie et version), forme du DTO vérifiée (`schema` 1). Rien n'est écrit en clair : IndexedDB garde les clés non extractibles, le jeton de renouvellement, les versions et les dernières copies **encore chiffrées** (lecture hors ligne) ; rien dans `localStorage`.
- **Session** (`mobile/src/session.ts`) : le jeton d'accès vit en mémoire seulement ; il est renouvelé une minute avant son expiration et une fois après un 401 (la requête est alors renvoyée une seule fois : jamais de boucle), un seul renouvellement à la fois (dans la page, et entre onglets par Web Locks, qui relit le dernier jeton dans IndexedDB). Le jeton de renouvellement est écrit seul, dans une transaction qui relit l'appareil : une copie de l'appareil lue avant un renouvellement ne ramène jamais un jeton dépensé. Ce jeton ne sert à rien sans la clé de preuve, que WebCrypto ne donne jamais, même à la page. `endKind()` : `device_revoked` → « Appareil révoqué » ; `reauth_required`, `session_expired` ou `unauthorized` arrivés jusque-là → « Session terminée » ; réseau, horloge ou refus ponctuel → la page reste associée.
- **Coquille** : le build écrit `shell.json` (SHA-256 de chaque fichier et une empreinte globale sur la liste triée) et `mobile/shell.lock.json`, versionné et inclus dans le desktop (`Status.shell`). Le build est reproductible (deux builds, même empreinte). « Tester la page servie » télécharge `/m/shell.json` et chaque fichier et compare. Le service worker ne met en cache que ces fichiers (jamais `/v1/`), sous un nom dérivé de l'empreinte.
- **CSP** : en-tête du serveur et `<meta>` du build ; ni script en ligne ni `eval` (vérifié dans le JS construit) ; les données de démonstration (`src/dev/demo.ts`, `?demo=1`) n'existent qu'en `vite` dev.
- **Tests** : `mobile/src/crypto.test.ts` ouvre les vecteurs produits par le code Rust (`src-tauri/src/cloud/vectors.rs` → `mobile/src/vectors.json`, que le test Rust compare à ce qu'il calcule) : même MAC, même code, même W, même K, même journal de confiance, refus du TKW2 d'un signataire inconnu ; `data.test.ts` pour les écrans et la couverture anglaise.

## Métadonnées visibles du serveur

- Les clés publiques des comptes, leurs empreintes, noms affichés et noms d'appareils.
- Le graphe social : demandes, amitiés, blocages, invitations (type, permissions, aperçu choisi, cible opaque, acceptations).
- La présence et les horaires de connexion ; l'adresse IP au niveau réseau (non journalisée par le serveur, visible de l'hébergeur).
- Pour Mobile Sync : quelles catégories existent, leur taille, leur version et leurs dates ; le nombre d'appareils associés. Jamais le contenu ni K.

## Limites de l'alpha

- Perdre la clé du desktop **et** le kit de récupération (sans autre desktop lié), c'est perdre le compte.
- Après une révocation, la nouvelle K va à tous les appareils dont la chaîne remonte au compte ; un appareil associé pendant la phase B1, sans entrée dans le journal, est ignoré (à réassocier).
- Le retour en arrière est refusé par catégorie (version dans l'AAD, dernière version vue), mais un serveur peut toujours **retenir** une copie (servir la dernière qu'il a, sans la nouvelle).
- Une PWA servie par un serveur compromis peut voler K (voir le modèle de menaces).
- SQLite sur un seul nœud ; pas de haute disponibilité.
- La jonction réelle à un espace ou un projet HUB invité passe encore par Connect (LAN) ; un relais Internet n'est pas prévu dans ce lot.

## Client desktop (phase B1)

Feature cargo `cloud`, absente des builds normaux (`default = []`, toutes ses crates sont optionnelles). Le test `alpha_guard` de `lib.rs` vérifie qu'un build normal n'enregistre aucune commande `cloud_*` et que `tauri.conf.json` ne déclare aucun lien profond ; l'interface détecte l'absence des commandes et dit « Non inclus ».

- `cloud/guard.rs` : **garde de sortie**. Chaque requête (chemin et corps JSON, chaque chaîne relue sans échappement) et chaque copie mobile avant chiffrement y passent. Refuse : le jeton MY en mémoire (étudiant et AER, entier ou par morceaux de JWT), le lien ICS (`calfeed::secret_pieces`), un cookie ou un en-tête d'autorisation, un JWT quelconque, un chemin local (dossier personnel, `/home/`, `C:\Users\`, `file://`, `~/`…). Les textes libres d'une copie mobile sont masqués champ par champ (`•••`, compté et affiché) au lieu de bloquer toute la catégorie.
- `cloud/client.rs` : le seul client HTTP (ureq) ; garde d'abord, aucune redirection suivie, `https` exigé sauf sur cet ordinateur, jeton seulement dans `Authorization`, erreurs sans URL. Un blob binaire n'est accepté que sous la forme `Sealed`, construite après le passage du garde.
- `cloud/crypto.rs` : formats ci-dessus (RustCrypto `aes-gcm`, `p256`, `hkdf`, `hmac`, `sha2` ; `ed25519-dalek`), aléa système refusé s'il est nul, K effacée de la mémoire (`zeroize`).
- `cloud/dto.rs` : DTO mobiles en liste blanche (`*_FIELDS`, testés objet par objet) : agenda (d'hier à +31 j, titre, jour, horaires, module, salle, drapeaux), projets (école : titre, module, rendu, état ; HUB : titre, maturité), tâches (titre, priorité, échéance, état, projet opaque), stats (4 nombres), présence (id et nom des amis). Jamais de chemin, de note, d'id MY, de lien ni de couleur ; les projets sont désignés par un hachage de leur clé locale.
- `cloud/store.rs` : `<données>/cloud/` en 0700 ; `state.json` (préférences, toutes désactivées par défaut, versions monotones, dates, appareils associés d'ici, dernière tête du journal des appareils, appareils ignorés) et `secrets.json` (0600, comme `ai::secrets` : clé d'appareil TekConnect, distincte de Connect ; jeton ; K ; la clé de réception P-256 de ce desktop).
- `cloud/service.rs` : création du compte et kit, récupération, synchro (version = max(locale, serveur) + 1, nouvel essai sur 409), relecture avec refus du retour en arrière, désactivation avec suppression vérifiée (un `GET` suivant doit répondre 404), association (QR, MAC, code, enveloppe TKP1 avec l'empreinte, inscription au journal), liaison d'un deuxième desktop, journal des appareils (racine, contre-signature, entrées en attente), révocation avec rotation de K pour toute chaîne valide (TKW2) et nouvel envoi, test de la page servie, invitations (création avec le préfixe d'empreinte, ouverture vérifiée, acceptation), sortie et suppression du compte. Reconnexion automatique par défi quand la session a expiré.
- `cloud/invite.rs` : liens `https://<domaine>/i/<id>#<préfixe>`, `tekboard://invite/<id>[#<préfixe>]` et `…/m/pair#…` ; `check_inviter` recalcule l'empreinte depuis la clé reçue (jamais le champ du serveur) et refuse un préfixe différent.
- `cloud/devlog.rs` : format et vérification du journal des appareils, plan de rotation. `cloud/presence.rs` : client WebSocket de présence. `cloud/vectors.rs` (test) : vecteurs croisés pour la page du téléphone.
- `commands_cloud.rs` : 25 commandes minces (dont `cloud_presence`, `cloud_shell_check`, `cloud_server_check` et `cloud_phone_idle`), synchro de fond toutes les 15 min seulement si une catégorie est active, lien profond `tekboard://invite/…` (`tauri-plugin-deep-link`, enregistré pour l'utilisateur ; `tauri.cloud.conf.json` le déclare pour un bundle `--config`).
- Interface : section **Phone** (`features/phone/`, Ctrl+0, visible seulement si la feature `cloud` est compilée) : choix d'hébergement au premier lancement (serveur officiel, `OFFICIAL_SERVER` dans `lib/phone.ts`, vide tant qu'il n'existe pas ; mon serveur, avec parcours guidé et test de connexion `cloud_server_check` ; rester en local), création du compte, association pas à pas (catégories, QR, code), appareils, résumé de confidentialité, section « Avancé » (empreinte de la coquille, test de la page servie, versions des copies, suppression des copies). Réglages › Confidentialité (`PrivacyPanel.tsx`) garde Local et TekConnect (ce qui part et pourquoi, compte, code de sécurité, kit, invitations, sortie, suppression) et renvoie vers Phone. Carte d'invitation (`features/cloud/InviteCard.tsx`), association et liaison (`PairDialog.tsx`), kit et récupération (`AccountDialogs.tsx`). Faux backend : `src/dev/cloudFixture.ts`.
- **Test de connexion** (`cloud_server_check`, `client::check_server`) : sans compte et sans rien écrire, par le même client (garde, `https` sauf sur cet ordinateur, aucune redirection, 5 s par requête). `GET /v1/version` dit si c'est TekConnect et sa version (affichée seulement si c'est une version simple) et mesure la latence, puis `GET /m/shell.json` dit si la page du téléphone est publiée. Résultat `kind` : `ok`, `dns`, `refused`, `timeout`, `tls`, `not_tekconnect` (404, ou une réponse qui n'est pas TekConnect) ou `http` (autre statut, redirection comprise). Testé contre un serveur local à réponses fixes.
- **Délai d'inactivité des téléphones** : `cloud_phone_idle(days?)` le lit ou le règle ; Phone › Appareils associés l'affiche sous la liste, et chaque téléphone persistant dit jusqu'à quand il reste connecté.
- Test de bout en bout : `cloud/e2e.rs` (ignoré par défaut) contre le binaire `server/` sur 127.0.0.1 : compte, synchro, association, liaison, rotation, invitation, suppression ; et sessions persistantes (test de connexion, association avec clé de preuve, renouvellements, clé étrangère refusée, aucun jeton en clair en base, réutilisation qui révoque la famille et notifie, délai d'inactivité, révocation pendant une session).

## Reste à faire avant un vrai déploiement

- Lancer réellement `deploy/` (jamais fait ici) et tester le WebSocket à travers Caddy, les sauvegardes et une restauration.
- Tester l'association et la page sur de vrais téléphones (iOS Safari, Android Chrome), et la page installée sur l'écran d'accueil.
- Affichage de la présence dans Connect (le client tourne, Réglages montre son état et le nombre d'amis en ligne).
- Une application installée (ou une extension de vérification) pour sortir du risque « serveur qui sert une page piégée ».

Interfaces : l'API ci-dessus est stable pour l'alpha ; `server/src/api.rs` regroupe les types de requête et de réponse, recopiés dans `src-tauri/src/cloud/service.rs`.
