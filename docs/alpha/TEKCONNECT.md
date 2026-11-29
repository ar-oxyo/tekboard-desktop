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
| PWA mobile (Vite + Preact, lecture seule) | `mobile/` | B2 |
| Déploiement (Docker Compose, Caddy, sauvegardes `age`) | `deploy/` | B2 |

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
- Un compte = une clé publique Ed25519 d'appareil, **distincte** de l'identité LAN de Connect (qui reste un certificat mTLS épinglé). Pas de mot de passe, pas d'e-mail. Un deuxième desktop a sa propre clé (`devices.pubkey`), liée par l'association (voir plus bas) ; la connexion cherche la clé parmi les desktops du compte.
- **Kit de récupération** : à la création, le client envoie `recovery_pubkey` (une seconde clé Ed25519, jamais écrite sur le disque, montrée une seule fois sous la forme `TKR1-…` : la graine en base32 et 2 octets de contrôle). Le serveur ne garde que la clé publique, enregistrée seulement à la création. `POST /v1/auth/recover {challenge_id, recovery_pubkey, new_pubkey, recovery_signature, device_signature, device_name}` : défi demandé pour la clé de récupération, puis les **deux** clés signent `"TekConnect recover v1\0" ‖ origin ‖ 0x00 ‖ challenge_id ‖ nonce ‖ clé de récupération ‖ nouvelle clé`. Effet : nouvelle clé de desktop, tous les appareils révoqués (sessions, clés enveloppées), associations et copies supprimées (elles étaient sous l'ancienne K), clé du compte remplacée (l'empreinte change ; amis et invitations restent). La clé de récupération ne se connecte jamais et ne fait rien d'autre.
- Empreinte publique : `SHA-256(clé publique)` en hexadécimal ; c'est elle que le client compare pour les codes de sécurité.
- Connexion :
  1. `POST /v1/auth/challenge {pubkey}` → `{challenge_id, nonce, origin, expires_at}` (60 s, usage unique).
  2. Le client signe `"TekConnect auth v1\0" ‖ origin ‖ 0x00 ‖ challenge_id (16 o) ‖ nonce (32 o) ‖ pubkey (32 o)`.
  3. `POST /v1/auth/login {challenge_id, pubkey, signature, device_name, display_name?}` → `{token, account_id, device_id, expires_at, created}`. Le compte est créé à la première connexion.
- Vérification : `ed25519-dalek` `verify_strict`, clés faibles refusées.
- Jeton : `tkc_` + 32 octets aléatoires en base64url ; en base seulement `SHA-256(jeton)`. **Session glissante** : chaque usage repousse l'expiration à 30 jours (au plus une écriture par heure), jamais au-delà de 90 jours après la connexion (`absolute_expires_at`). Ensuite le desktop se reconnecte seul par défi-réponse ; le téléphone doit être réassocié. Portée `full` (desktop) ou `sync_read` (téléphone), plus la permission `presence_read` d'un téléphone (voir Présence). Révoqué par `POST /v1/auth/logout`, la révocation de l'appareil, la récupération ou la suppression du compte.
- Le jeton passe dans `Authorization: Bearer …`. Pour le WebSocket, le premier message est `{"type":"hello","token":"…"}`, attendu sous 5 s (pas de jeton dans l'URL).

### API (v1)

Publiques (limitées par IP) :
- `GET /healthz`
- `POST /v1/auth/challenge`, `POST /v1/auth/login`, `POST /v1/auth/recover`
- `GET /i/{id}` : page d'aperçu HTML sans script
- `POST /v1/pair/{id}/offer`, `POST /v1/pair/{id}/claim` (téléphone pendant l'association)

Portée `full` (desktop) :
- Compte : `GET /v1/me`, `PATCH /v1/me`, `DELETE /v1/account`, `POST /v1/auth/logout`
- Appareils : `GET /v1/devices`, `DELETE /v1/devices/{id}`, `PATCH /v1/devices/{id} {presence_read}` (téléphone seulement), `PUT /v1/devices/{id}/wrapped-key`
- Amis : `GET /v1/friends`, `POST /v1/friends/requests`, `POST /v1/friends/requests/{id}/accept|decline`, `DELETE /v1/friends/{account}`
- Blocages : `GET /v1/blocks`, `POST /v1/blocks`, `DELETE /v1/blocks/{account}`
- Notifications : `GET /v1/notifications`, `POST /v1/notifications/read`, `DELETE /v1/notifications`
- Présence : `GET /v1/presence`, WebSocket `GET /v1/ws`
- Invitations : `POST /v1/invites`, `GET /v1/invites`, `GET /v1/invites/{id}`, `POST /v1/invites/{id}/accept`, `DELETE /v1/invites/{id}`
- Association : `POST /v1/pair {kind: mobile|desktop}`, `GET /v1/pair/{id}`, `POST /v1/pair/{id}/confirm`, `DELETE /v1/pair/{id}`
- Synchro : `GET /v1/sync`, `PUT|GET|DELETE /v1/sync/{cat}`, `DELETE /v1/sync`

Portée `sync_read` (téléphone) : `GET /v1/sync`, `GET /v1/sync/{cat}`, `GET /v1/sync/key`, `GET /v1/me`, `POST /v1/auth/logout`. `GET /v1/presence` seulement avec `presence_read` (403 `presence_not_allowed` sinon). Tout le reste répond 403.

### Présence
- Le client ouvre `/v1/ws`, s'authentifie (réponse `{"type":"ready","friends":[{account_id,status}]}`), puis envoie `{"type":"ping","status":"online|away|busy|invisible"}` toutes les **25 s**. Sans message pendant **60 s**, le serveur ferme et passe le compte hors ligne.
- La présence n'est visible que des amis acceptés et non bloqués ; `invisible` apparaît hors ligne. Le serveur pousse `presence` et `notification` aux connexions ouvertes.
- Reconnexion (client, phase B) : attente progressive 1 s → 60 s avec jitter complet ; hors ligne, les notifications attendent en base et sont relues à la reconnexion.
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
3. Téléphone : `POST /v1/pair/{id}/offer {phone_pubkey, mac}` → `{claim}`. Un deuxième desktop ajoute `device_pubkey` (sa clé Ed25519), exigée pour `kind = desktop` et refusée pour `mobile`. Une seule offre par association ; le serveur ne garde que `SHA-256(claim)`.
4. Desktop : `GET /v1/pair/{id}` voit l'offre, vérifie `mac = HMAC-SHA256(secret, "tekboard-pair-offer-v1" ‖ pair_id ‖ phone_pubkey [‖ device_pubkey])` (un MAC faux annule l'association), affiche le code à 6 chiffres, puis `POST /v1/pair/{id}/confirm {wrapped_key, device_name}`. Le serveur crée l'appareil (mobile, ou desktop avec sa clé Ed25519, refusée si elle est déjà connue).
5. Téléphone ou desktop : `POST /v1/pair/{id}/claim {claim}` → 202 tant que le desktop n'a pas confirmé, puis une seule fois `{token, scope, device_id, wrapped_key, expires_at}` (`sync_read` ou `full`) ; l'association est alors consommée. Un desktop lié se connecte ensuite par défi avec sa propre clé.
- `GET /v1/sync/key` redonne à l'appareil (téléphone ou desktop lié) sa clé enveloppée ; `PUT /v1/devices/{id}/wrapped-key` la remplace après une rotation (tout appareil du compte sauf l'appelant).

## Cryptographie

| Usage | Choix | Où |
|---|---|---|
| Compte, connexion | Ed25519 (`ed25519-dalek` 2, `verify_strict`) | serveur + desktop |
| Jetons, ids, nonces | 32 / 16 octets de `getrandom` | serveur |
| Stockage des jetons et du secret de réclamation | SHA-256 (`sha2`) ; comparaison en temps constant (`subtle`) | serveur |
| Données synchronisées | Blob `TKS1` ‖ nonce (12) ‖ AES-256-GCM sous K (32 o) ; AAD = `"tekboard-sync-v1\0" ‖ catégorie ‖ 0x00 ‖ version (u64 big-endian)` | desktop (`aes-gcm`) |
| Clé d'enveloppe W (par appareil) | ECDH P-256 (clé éphémère du QR × clé de l'appareil), puis HKDF-SHA256 (sel = `pair_id`, info = `"tekboard-pair-v1" ‖ clé du QR ‖ clé de l'appareil`) → 32 o, gardée des deux côtés | desktop (`p256`, `hkdf`) / téléphone (WebCrypto, clé non extractible) |
| Enveloppe de K | `TKW1` ‖ époque (u64 BE) ‖ nonce (12) ‖ AES-256-GCM_W(K), AAD = `"tekboard-wrap-v1" ‖ époque` ; l'époque croît à chaque rotation, une époque inférieure est refusée | desktop / téléphone |
| Preuve de l'offre | HMAC-SHA256 avec le secret du QR (`hmac`), vérifiée en temps constant | téléphone → desktop |
| Code d'association | 4 premiers octets de `SHA-256(clé du QR ‖ clé de l'appareil)`, en entier big-endian, modulo 10⁶, sur 6 chiffres | desktop + téléphone |
| Lien d'invitation | fragment = 16 premiers octets de `SHA-256(clé de l'invitant)` en base32 minuscule sans remplissage (26 caractères) ; code de sécurité = 4 groupes de 4 chiffres (chaque groupe : 4 octets de l'empreinte, modulo 10⁴) | desktop |
| Kit de récupération | graine Ed25519 (32 o) ‖ 2 octets de `SHA-256("tekboard-recovery-v1" ‖ graine)`, en base32 majuscule, préfixe `TKR1`, groupes de 4 | desktop |

Pas de crypto maison : uniquement des crates éprouvés (RustCrypto, dalek) et WebCrypto.

## Métadonnées visibles du serveur

- Les clés publiques des comptes, leurs empreintes, noms affichés et noms d'appareils.
- Le graphe social : demandes, amitiés, blocages, invitations (type, permissions, aperçu choisi, cible opaque, acceptations).
- La présence et les horaires de connexion ; l'adresse IP au niveau réseau (non journalisée par le serveur, visible de l'hébergeur).
- Pour Mobile Sync : quelles catégories existent, leur taille, leur version et leurs dates ; le nombre d'appareils associés. Jamais le contenu ni K.

## Limites de l'alpha

- Perdre la clé du desktop **et** le kit de récupération (sans autre desktop lié), c'est perdre le compte.
- Après une révocation, la nouvelle K n'est renvoyée qu'aux appareils associés **depuis ce desktop** (lui seul connaît leur W) ; les autres sont listés « à associer de nouveau ».
- Un desktop lié lit l'empreinte du compte sur le serveur à la liaison (confiance au premier usage) ; le premier desktop la calcule depuis sa propre clé.
- Le retour en arrière est refusé par catégorie (version dans l'AAD, dernière version vue), mais un serveur peut toujours **retenir** une copie (servir la dernière qu'il a, sans la nouvelle).
- Pas encore de client WebSocket de présence sur le desktop (B2) : la présence se lit par `GET /v1/presence`.
- Une PWA servie par un serveur compromis peut voler K (voir le modèle de menaces).
- SQLite sur un seul nœud ; pas de haute disponibilité.
- La jonction réelle à un espace ou un projet HUB invité passe encore par Connect (LAN) ; un relais Internet n'est pas prévu dans ce lot.

## Client desktop (phase B1)

Feature cargo `cloud`, absente des builds normaux (`default = []`, toutes ses crates sont optionnelles). Le test `alpha_guard` de `lib.rs` vérifie qu'un build normal n'enregistre aucune commande `cloud_*` et que `tauri.conf.json` ne déclare aucun lien profond ; l'interface détecte l'absence des commandes et dit « Non inclus ».

- `cloud/guard.rs` : **garde de sortie**. Chaque requête (chemin et corps JSON, chaque chaîne relue sans échappement) et chaque copie mobile avant chiffrement y passent. Refuse : le jeton MY en mémoire (étudiant et AER, entier ou par morceaux de JWT), le lien ICS (`calfeed::secret_pieces`), un cookie ou un en-tête d'autorisation, un JWT quelconque, un chemin local (dossier personnel, `/home/`, `C:\Users\`, `file://`, `~/`…). Les textes libres d'une copie mobile sont masqués champ par champ (`•••`, compté et affiché) au lieu de bloquer toute la catégorie.
- `cloud/client.rs` : le seul client HTTP (ureq) ; garde d'abord, aucune redirection suivie, `https` exigé sauf sur cet ordinateur, jeton seulement dans `Authorization`, erreurs sans URL. Un blob binaire n'est accepté que sous la forme `Sealed`, construite après le passage du garde.
- `cloud/crypto.rs` : formats ci-dessus (RustCrypto `aes-gcm`, `p256`, `hkdf`, `hmac`, `sha2` ; `ed25519-dalek`), aléa système refusé s'il est nul, K effacée de la mémoire (`zeroize`).
- `cloud/dto.rs` : DTO mobiles en liste blanche (`*_FIELDS`, testés objet par objet) : agenda (d'hier à +31 j, titre, jour, horaires, module, salle, drapeaux), projets (école : titre, module, rendu, état ; HUB : titre, maturité), tâches (titre, priorité, échéance, état, projet opaque), stats (4 nombres), présence (id et nom des amis). Jamais de chemin, de note, d'id MY, de lien ni de couleur ; les projets sont désignés par un hachage de leur clé locale.
- `cloud/store.rs` : `<données>/cloud/` en 0700 ; `state.json` (préférences, toutes désactivées par défaut, versions monotones, dates, appareils associés d'ici) et `secrets.json` (0600, comme `ai::secrets` : clé d'appareil TekConnect, distincte de Connect ; jeton ; K ; W de chaque appareil).
- `cloud/service.rs` : création du compte et kit, récupération, synchro (version = max(locale, serveur) + 1, nouvel essai sur 409), relecture avec refus du retour en arrière, désactivation avec suppression vérifiée (un `GET` suivant doit répondre 404), association (QR, MAC, code, confirmation, W gardée), liaison d'un deuxième desktop, révocation avec rotation de K et nouvel envoi, invitations (création avec le préfixe d'empreinte, ouverture vérifiée, acceptation), sortie et suppression du compte. Reconnexion automatique par défi quand la session a expiré.
- `cloud/invite.rs` : liens `https://<domaine>/i/<id>#<préfixe>`, `tekboard://invite/<id>[#<préfixe>]` et `…/m/pair#…` ; `check_inviter` recalcule l'empreinte depuis la clé reçue (jamais le champ du serveur) et refuse un préfixe différent.
- `commands_cloud.rs` : 21 commandes minces, synchro de fond toutes les 15 min seulement si une catégorie est active, lien profond `tekboard://invite/…` (`tauri-plugin-deep-link`, enregistré pour l'utilisateur ; `tauri.cloud.conf.json` le déclare pour un bundle `--config`).
- Interface : Réglages › Confidentialité (`PrivacyPanel.tsx`) en trois blocs : Local (ce qui ne part jamais), TekConnect (ce qui part et pourquoi, compte, code de sécurité, kit, invitations, sortie, suppression), Mobile (catégories avec ce qu'elles envoient et n'envoient jamais, dernière synchro, champs masqués, appareils, révocation, empreinte de la page web du téléphone, suppression des copies). Carte d'invitation (`features/cloud/InviteCard.tsx`), association et liaison (`PairDialog.tsx`), kit et récupération (`AccountDialogs.tsx`). Faux backend : `src/dev/cloudFixture.ts`.
- Test de bout en bout : `cloud/e2e.rs` (ignoré par défaut) contre le binaire `server/` sur 127.0.0.1.

## Phase B (reste à faire : B2)

- **PWA `mobile/`** (Vite + Preact, lecture seule) : Aujourd'hui, Agenda (jour, semaine), Projets, Organisation, TekConnect minimal (présence avec `presence_read`) ; bandeau de fraîcheur ; manifest, icônes, clair et sombre, CSP stricte, scripts sans `eval` ; service worker limité à la coquille. Côté crypto, reproduire en WebCrypto les formats du tableau ci-dessus (clé ECDH non extractible, W gardée non extractible dans IndexedDB, refus des versions et époques inférieures). Le serveur devra servir `/m/` avec sa propre CSP, et le desktop afficher la version et le SHA-256 de la coquille (`Status.shell`, `None` aujourd'hui).
- **Client WebSocket de présence** sur le desktop (battement 25 s, reconnexion 1 s → 60 s avec jitter complet) et affichage dans Connect.
- **`deploy/`** : Docker Compose, Caddy (TLS automatique, `tls internal` en local), réseau interne, image non-root, système de fichiers en lecture seule, `cap_drop: ALL`, sauvegardes `age` avec rotation, healthcheck, `.env.example` seulement (ajouter `!.env.example` au `.gitignore` racine), `DEPLOY.md` (rétention, suppression).
- **Tests de bout en bout** avec `docker compose up` en local (le test `cloud::e2e` tourne déjà contre le binaire), puis relecture finale `security-review`.

Interfaces : l'API ci-dessus est stable pour l'alpha ; `server/src/api.rs` regroupe les types de requête et de réponse, recopiés dans `src-tauri/src/cloud/service.rs`.
