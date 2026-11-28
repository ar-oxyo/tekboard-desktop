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

## Décisions (orchestrateur, 28/11/2026, choix délégué par l'utilisateur)

1. **Compte et perte de clé** : à la création, un **kit de récupération** est généré. C'est une seconde clé Ed25519 de récupération, montrée une seule fois sous forme de code à imprimer ou à copier, et jamais stockée sur le disque. Le serveur ne garde que sa clé publique. Elle sert seulement à enregistrer une nouvelle clé d'appareil desktop et à révoquer l'ancienne. Sans le kit, l'utilisateur crée un nouveau compte. Un deuxième desktop se lie par le même parcours qu'un téléphone (QR + code à 6 chiffres), avec une portée `full`.
2. **Sessions** : renouvellement glissant. Chaque usage repousse l'expiration à 30 jours, mais une session vit au plus 90 jours. Ensuite, le desktop se reconnecte seul par défi-réponse ; le téléphone doit être réassocié. La révocation reste immédiate.
3. **Lien d'invitation** : oui, on met un préfixe d'empreinte de l'invitant (16 octets, en base32) dans le fragment `/i/<id>#<fp>`. Le fragment n'est jamais envoyé au serveur. Le client compare cette empreinte à celle que renvoie le serveur et refuse si elles diffèrent : un serveur compromis ne peut pas substituer l'invitant. Le code de sécurité reste affiché.
4. **Présence sur le téléphone** : on la garde, mais comme une **catégorie à part, désactivée par défaut** (« Présence de mes amis »), activable dans Réglages › Confidentialité › Mobile. Sans elle, le jeton du téléphone n'a pas accès à `GET /v1/presence`, et la portée `sync_read` est séparée de `presence_read`.
5. **Retour en arrière** : oui. Un compteur de version monotone par catégorie est inclus dans l'AAD d'AES-GCM. Le client mémorise la dernière version vue et refuse une version inférieure, en affichant un message clair.
6. **PWA et serveur compromis** : le risque est accepté pour l'alpha et documenté en clair. Il est atténué par une CSP stricte, des scripts sans `eval`, une version de la coquille et son empreinte SHA-256 affichées sur le desktop pour comparaison, et la clé K non extractible côté WebCrypto. Une application installée est notée comme piste pour plus tard.

## Journal

- 2026-11-28 : modèle de menaces et architecture ; serveur complet de la phase A et ses tests (42 verts) ; démarrage local réel testé (`/healthz`, en-têtes, journaux expurgés, base 0600 dans un dossier 0700, arrêt propre). Clippy non installé sur la machine : non lancé.
