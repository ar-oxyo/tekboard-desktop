# Suivi du Lot 6 : alpha TekConnect Cloud

Branche `alpha/tekconnect-cloud` (locale, jamais poussée, tirée de `feature/tekboard-evolution` 08facdb). Rien n'est déployé.

## État

| Phase | Contenu | État |
|---|---|---|
| A | `docs/alpha/THREAT-MODEL.md` (11 menaces, STRIDE court) | fait |
| A | `docs/alpha/TEKCONNECT.md` (architecture, API, crypto, métadonnées, limites, phase B) | fait |
| A | Serveur `server/` : comptes par clé Ed25519, sessions, présence, relations, notifications, invitations, page `/i/<id>`, magasin Mobile Sync, association du téléphone, limites, journaux expurgés, purge | fait |
| A | Tests serveur (`cargo test` dans `server/`) : 15 unitaires + 24 HTTP + 3 WebSocket | verts |
| B | Client desktop : garde de sortie, connexion, WebSocket avec reconnexion, Mobile Sync chiffré, association (QR, ECDH, code), carte d'invitation, lien profond, Réglages › Confidentialité | à faire |
| B | PWA `mobile/` | à faire |
| B | `deploy/` (Compose, Caddy, sauvegardes `age`, `DEPLOY.md`) ; test de bout en bout `docker compose up` en local | à faire |
| B | Relecture finale `security-review` | à faire |

## Décisions (phase A)

- **Crate séparé** `server/` avec son propre `[workspace]` : aucune dépendance ajoutée au desktop, `src-tauri/` et `src/` non touchés.
- **Crates** : axum 0.8 (`ws`), tokio, rusqlite 0.37 `bundled` (déjà celui du desktop), ed25519-dalek 2.2 (`verify_strict`, clés faibles refusées), sha2, subtle, getrandom 0.3, base64, hex, futures-util. Tests : tower, http-body-util, tempfile, tokio-tungstenite.
- **Limiteur de débit maison** au lieu de `tower_governor` (écart avec le plan) : seaux à jetons pilotés par l'horloge injectée (tests déterministes), proxy de confiance explicite, mémoire bornée. Pas de cryptographie maison.
- **Jeton de session** : `tkc_` + 32 octets aléatoires ; SHA-256 simple en base (256 bits d'entropie, pas besoin d'un hachage lent) ; recherche par hachage ; 30 jours.
- **Signature de connexion** liée à l'origine publique du serveur et séparée par domaine (`TekConnect auth v1`).
- **Jeton du téléphone créé à la réclamation**, pas à la confirmation : aucun jeton en clair n'est jamais stocké, même 5 minutes.
- **Blocage jamais révélé** : demande d'ami d'un compte bloqué = « pending » sans rien stocker ; invitation = 404 comme une inexistante.
- **WebSocket** : authentification par le premier message (pas de jeton dans l'URL), session revérifiée à chaque battement, fermeture immédiate à la déconnexion ou la révocation. Seule une session `full` ouvre la présence temps réel.
- **Blob Mobile Sync** : en-tête `TKS1` ‖ nonce ‖ chiffré ; un corps qui ressemble à du texte clair est refusé (ceinture, pas garantie).
- **Suppression du compte** : cascade, défis de la clé, notifications d'autres comptes qui le nomment, `wal_checkpoint(TRUNCATE)`, `secure_delete`.
- **Journaux** : route modèle, statut, durée ; jamais URL brute, en-têtes, corps ni IP ; passe `redact` finale.
- La config serveur ne contient **aucun secret** : pas de `.env` nécessaire en phase A (le `.gitignore` racine exclut `.env.*`, il faudra `!.env.example` en phase B).

## Points à décider

1. Un seul desktop par compte en alpha : faut-il lier un deuxième desktop (et comment récupérer un compte si la clé est perdue) ?
2. Durée des sessions (30 jours, desktop et téléphone) et renouvellement glissant ou non.
3. Préfixe d'empreinte de l'invitant dans le fragment du lien `/i/<id>#…` (proposé, phase B).
4. Le téléphone peut lire la présence des amis (`GET /v1/presence`) : à garder pour l'onglet TekConnect minimal, ou à retirer pour que Mobile Sync reste strictement séparé.
5. Protection contre le retour en arrière des copies : version dans l'AAD et mémoire de la dernière version vue côté client (proposé, phase B).
6. Le risque d'une PWA servie par un serveur compromis : accepter pour l'alpha, ou viser une application installée plus tard.

## Journal

- 2026-11-28 : modèle de menaces et architecture ; serveur complet de la phase A et ses tests (42 verts) ; démarrage local réel testé (`/healthz`, en-têtes, journaux expurgés, base 0600 dans un dossier 0700, arrêt propre). Clippy non installé sur la machine : non lancé.
