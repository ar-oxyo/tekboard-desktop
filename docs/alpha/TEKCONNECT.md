# TekConnect Cloud : architecture (alpha)

Branche `alpha/tekconnect-cloud`, locale, rien n'est déployé. Le modèle de menaces est dans `THREAT-MODEL.md` ; le suivi du lot dans `SUIVI-CLOUD.md`.

TekConnect Cloud ajoute deux services **facultatifs** à TekBoard, qui reste entièrement utilisable sans eux :
- **TekConnect** : compte sans mot de passe, présence, amis, blocages, notifications et invitations par lien, au-delà du LAN de Connect.
- **Mobile Sync** : une copie chiffrée de bout en bout de quelques catégories (agenda, projets, tâches, stats essentielles), lisible depuis le téléphone. Il fonctionne sans les fonctions sociales de TekConnect.

## Composants

| Composant | Où | Phase |
|---|---|---|
| Serveur (axum, SQLite) | `server/` (crate séparé, hors des dépendances du desktop) | A (fait) |
| Client desktop (garde de sortie, synchro, association, carte d'invitation, lien profond, Réglages › Confidentialité) | `src-tauri/src/cloud/`, `src/features/…` | B |
| PWA mobile (Vite + Preact, lecture seule) | `mobile/` | B |
| Déploiement (Docker Compose, Caddy, sauvegardes `age`) | `deploy/` | B |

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
- **Purge** toutes les 60 s : défis et associations expirés (avec le téléphone confirmé mais jamais réclamé), sessions expirées (une session révoquée est effacée sur-le-champ), notifications de plus de 30 jours, invitations mortes depuis plus de 30 jours, téléphones révoqués depuis plus de 30 jours. Les clés de desktop révoquées restent, pour qu'elles ne puissent pas revenir.

### Comptes et sessions
- Un compte = une clé publique Ed25519 d'appareil, **distincte** de l'identité LAN de Connect (qui reste un certificat mTLS épinglé). Pas de mot de passe, pas d'e-mail.
- Empreinte publique : `SHA-256(clé publique)` en hexadécimal ; c'est elle que le client compare pour les codes de sécurité.
- Connexion :
  1. `POST /v1/auth/challenge {pubkey}` → `{challenge_id, nonce, origin, expires_at}` (60 s, usage unique).
  2. Le client signe `"TekConnect auth v1\0" ‖ origin ‖ 0x00 ‖ challenge_id (16 o) ‖ nonce (32 o) ‖ pubkey (32 o)`.
  3. `POST /v1/auth/login {challenge_id, pubkey, signature, device_name, display_name?}` → `{token, account_id, device_id, expires_at, created}`. Le compte est créé à la première connexion.
- Vérification : `ed25519-dalek` `verify_strict`, clés faibles refusées.
- Jeton : `tkc_` + 32 octets aléatoires en base64url ; en base seulement `SHA-256(jeton)` ; durée 30 jours ; portée `full` (desktop) ou `sync_read` (téléphone). Révoqué par `POST /v1/auth/logout`, la révocation de l'appareil ou la suppression du compte.
- Le jeton passe dans `Authorization: Bearer …`. Pour le WebSocket, le premier message est `{"type":"hello","token":"…"}`, attendu sous 5 s (pas de jeton dans l'URL).

### API (v1)

Publiques (limitées par IP) :
- `GET /healthz`
- `POST /v1/auth/challenge`, `POST /v1/auth/login`
- `GET /i/{id}` : page d'aperçu HTML sans script
- `POST /v1/pair/{id}/offer`, `POST /v1/pair/{id}/claim` (téléphone pendant l'association)

Portée `full` (desktop) :
- Compte : `GET /v1/me`, `PATCH /v1/me`, `DELETE /v1/account`, `POST /v1/auth/logout`
- Appareils : `GET /v1/devices`, `DELETE /v1/devices/{id}`, `PUT /v1/devices/{id}/wrapped-key`
- Amis : `GET /v1/friends`, `POST /v1/friends/requests`, `POST /v1/friends/requests/{id}/accept|decline`, `DELETE /v1/friends/{account}`
- Blocages : `GET /v1/blocks`, `POST /v1/blocks`, `DELETE /v1/blocks/{account}`
- Notifications : `GET /v1/notifications`, `POST /v1/notifications/read`, `DELETE /v1/notifications`
- Présence : `GET /v1/presence`, WebSocket `GET /v1/ws`
- Invitations : `POST /v1/invites`, `GET /v1/invites`, `GET /v1/invites/{id}`, `POST /v1/invites/{id}/accept`, `DELETE /v1/invites/{id}`
- Association : `POST /v1/pair`, `GET /v1/pair/{id}`, `POST /v1/pair/{id}/confirm`, `DELETE /v1/pair/{id}`
- Synchro : `GET /v1/sync`, `PUT|GET|DELETE /v1/sync/{cat}`, `DELETE /v1/sync`

Portée `sync_read` (téléphone) : `GET /v1/sync`, `GET /v1/sync/{cat}`, `GET /v1/sync/key`, `GET /v1/presence`, `GET /v1/me`, `POST /v1/auth/logout`. Tout le reste répond 403.

### Présence
- Le client ouvre `/v1/ws`, s'authentifie (réponse `{"type":"ready","friends":[{account_id,status}]}`), puis envoie `{"type":"ping","status":"online|away|busy|invisible"}` toutes les **25 s**. Sans message pendant **60 s**, le serveur ferme et passe le compte hors ligne.
- La présence n'est visible que des amis acceptés et non bloqués ; `invisible` apparaît hors ligne. Le serveur pousse `presence` et `notification` aux connexions ouvertes.
- Reconnexion (client, phase B) : attente progressive 1 s → 60 s avec jitter complet ; hors ligne, les notifications attendent en base et sont relues à la reconnexion.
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
- Catégories : `agenda`, `projects`, `tasks`, `stats`. Toutes désactivées par défaut côté desktop.
- `PUT /v1/sync/{cat}` reçoit un corps `application/octet-stream` de 512 Kio au plus. Format attendu : `TKS1` ‖ nonce (12 o) ‖ chiffré AES-256-GCM (étiquette de 16 o incluse). Le serveur vérifie l'en-tête et la taille minimale, refuse un corps qui ressemble à du texte clair (ceinture, pas garantie) et ne voit que **la catégorie, la taille, la version et les dates**.
- `GET /v1/sync` liste `{category, size, version, updated_at}` ; `GET /v1/sync/{cat}` renvoie le blob ; `DELETE /v1/sync/{cat}` et `DELETE /v1/sync` suppriment, un `GET` suivant répond 404.

### Association du téléphone (côté serveur)
1. Desktop : `POST /v1/pair` → `{pair_id, expires_at}` (5 min, usage unique, 3 associations ouvertes au plus par compte).
2. Le desktop affiche le QR `https://<domaine>/m/pair#<pair_id>.<clé publique P-256 éphémère>.<secret>` ; le fragment ne part jamais au serveur.
3. Téléphone : `POST /v1/pair/{id}/offer {phone_pubkey, mac}` → `{claim}`. Une seule offre par association ; le serveur ne garde que `SHA-256(claim)`.
4. Desktop : `GET /v1/pair/{id}` voit l'offre, vérifie `mac = HMAC-SHA256(secret, "tekboard-pair-offer-v1" ‖ pair_id ‖ phone_pubkey)`, affiche le code à 6 chiffres, puis `POST /v1/pair/{id}/confirm {wrapped_key, device_name}`. Le serveur crée l'appareil mobile et son jeton `sync_read`.
5. Téléphone : `POST /v1/pair/{id}/claim {claim}` → 202 tant que le desktop n'a pas confirmé, puis une seule fois `{token, device_id, wrapped_key, expires_at}` ; l'association est alors consommée.
- `GET /v1/sync/key` redonne au téléphone sa clé enveloppée ; `PUT /v1/devices/{id}/wrapped-key` la remplace après une rotation.

## Cryptographie

| Usage | Choix | Où |
|---|---|---|
| Compte, connexion | Ed25519 (`ed25519-dalek` 2, `verify_strict`) | serveur + desktop |
| Jetons, ids, nonces | 32 / 16 octets de `getrandom` | serveur |
| Stockage des jetons et du secret de réclamation | SHA-256 (`sha2`) ; comparaison en temps constant (`subtle`) | serveur |
| Données synchronisées | AES-256-GCM sous K (32 o), nonce aléatoire de 12 o, AAD = `"tekboard-sync-v1" ‖ catégorie ‖ version` | desktop (phase B, RustCrypto `aes-gcm`) |
| Enveloppe de K | ECDH P-256 + HKDF-SHA256 (sel = `pair_id`, info = `"tekboard-pair-v1" ‖ clé desktop ‖ clé téléphone`) puis AES-256-GCM | desktop (`p256`, `hkdf`) / téléphone (WebCrypto, clé privée non extractible) |
| Preuve de l'offre | HMAC-SHA256 avec le secret du QR | téléphone → desktop |
| Code de sécurité | 6 chiffres tirés de `SHA-256(clé desktop ‖ clé téléphone)` | desktop + téléphone |

Pas de crypto maison : uniquement des crates éprouvés (RustCrypto, dalek) et WebCrypto.

## Métadonnées visibles du serveur

- Les clés publiques des comptes, leurs empreintes, noms affichés et noms d'appareils.
- Le graphe social : demandes, amitiés, blocages, invitations (type, permissions, aperçu choisi, cible opaque, acceptations).
- La présence et les horaires de connexion ; l'adresse IP au niveau réseau (non journalisée par le serveur, visible de l'hébergeur).
- Pour Mobile Sync : quelles catégories existent, leur taille, leur version et leurs dates ; le nombre d'appareils associés. Jamais le contenu ni K.

## Limites de l'alpha

- Un seul desktop par compte (lier un deuxième desktop viendra plus tard) ; perdre la clé du desktop, c'est perdre le compte.
- Pas de protection contre le retour en arrière d'une copie (le client compare la version vue, phase B).
- Une PWA servie par un serveur compromis peut voler K (voir le modèle de menaces).
- SQLite sur un seul nœud ; pas de haute disponibilité.
- La jonction réelle à un espace ou un projet HUB invité passe encore par Connect (LAN) ; un relais Internet n'est pas prévu dans ce lot.

## Phase B (reste à faire)

- **Client desktop** (`src-tauri/src/cloud/`) : un seul client HTTP avec garde de sortie (refuse le jeton MY en mémoire, le lien ICS, un motif de cookie, un chemin local), clé Ed25519 TekConnect en 0600 distincte de Connect, connexion par défi, WebSocket avec battement 25 s et reconnexion progressive avec jitter, jeton dans `secrets.json`.
- **Mobile Sync** côté desktop : DTO mobiles en liste blanche et leurs tests, chiffrement AES-256-GCM (`aes-gcm`), clé K, rotation après révocation, suppression vérifiée des copies distantes, respect des préférences (tout désactivé par défaut).
- **Association** : QR, ECDH (`p256`, `hkdf`), vérification du HMAC, code à 6 chiffres, confirmation.
- **Invitations** : carte d'invitation (copie, rejoindre), lien profond `tekboard://invite/<id>` avec `tauri-plugin-deep-link`, préfixe d'empreinte dans le fragment du lien, code de sécurité.
- **Réglages › Confidentialité** en trois blocs (Local, TekConnect, Mobile) : ce qui reste local, ce qui part et pourquoi, dernière synchro, appareils, désactivation et suppression des copies distantes.
- **PWA `mobile/`** : Aujourd'hui, Agenda (jour, semaine), Projets, Organisation, TekConnect minimal ; bandeau de fraîcheur ; manifest, icônes, clair et sombre, CSP stricte ; service worker limité à la coquille. Le serveur devra servir `/m/` avec sa propre CSP.
- **`deploy/`** : Docker Compose, Caddy (TLS automatique, `tls internal` en local), réseau interne, image non-root, système de fichiers en lecture seule, `cap_drop: ALL`, sauvegardes `age` avec rotation, healthcheck, `.env.example` seulement, `DEPLOY.md` (rétention, suppression).
- **Tests de bout en bout** avec `docker compose up` en local, puis relecture finale `security-review`.

Interfaces prêtes pour la phase B : l'API ci-dessus est stable pour l'alpha ; `server/src/api.rs` regroupe les types de requête et de réponse (le client peut les recopier), et `server/src/guard.rs` donne la liste des motifs refusés que le garde de sortie du desktop doit au moins couvrir.
