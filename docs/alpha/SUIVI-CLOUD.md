# Suivi du Lot 6 : alpha TekConnect Cloud

Branche `alpha/tekconnect-cloud` (locale, jamais poussée, tirée de `feature/tekboard-evolution` 08facdb). Rien n'est déployé.

## État

| Phase | Contenu | État |
|---|---|---|
| A | `docs/alpha/THREAT-MODEL.md` (11 menaces, STRIDE court) | fait |
| A | `docs/alpha/TEKCONNECT.md` (architecture, API, crypto, métadonnées, limites, phase B) | fait |
| A | Serveur `server/` : comptes par clé Ed25519, sessions, présence, relations, notifications, invitations, page `/i/<id>`, magasin Mobile Sync, association du téléphone, limites, journaux expurgés, purge | fait |
| A | Tests serveur (`cargo test` dans `server/`) : 15 unitaires + 24 HTTP + 3 WebSocket | verts |
| B1 | Serveur : kit de récupération, deuxième desktop par association, sessions glissantes 30 j / 90 j, `presence_read` séparé de `sync_read`, version des copies choisie par le desktop et monotone, catégorie `presence` | fait |
| B1 | Tests serveur : 17 unitaires + 24 HTTP + 9 phase B + 3 WebSocket (53) | verts |
| B1 | Client desktop derrière la feature `cloud` : garde de sortie, client unique, clé d'appareil 0600, DTO en liste blanche, Mobile Sync chiffré (AES-256-GCM, version dans l'AAD, refus du retour en arrière), association (QR, HMAC, code, ECDH+HKDF), deuxième desktop, révocation et rotation de K, invitations vérifiées par empreinte, lien profond, test garde « aucune commande sans la feature » | fait |
| B1 | Réglages › Confidentialité (Local, TekConnect, Mobile), carte d'invitation, association, kit ; faux backend ; captures clair et sombre | fait |
| B1 | Test de bout en bout local (binaire `server/` sur 127.0.0.1 + client Rust) | vert |
| B2 | Décisions du 29/11 : journal des appareils signé en ajout seul (serveur + desktop), rotation pour toute chaîne valide (TKW2), empreinte du compte dans l'enveloppe d'association (TKP1), `recovery_pubkey` obligatoire ; un test par point, dont l'appareil injecté par le serveur | fait |
| B2 | Client WebSocket de présence sur le desktop (battement 25 s, jitter complet 1 → 60 s, hors ligne, renouvellement de session) et ligne d'état dans Réglages | fait |
| B2 | PWA `mobile/` (cinq onglets, association WebCrypto, coquille empreintée, service worker, clair et sombre, FR et EN), servie sous `/m/` par le serveur, vecteurs croisés Rust → vitest, « Tester la page servie » sur le desktop | fait |
| B2 | `deploy/` (Compose, Caddy, image distroless non-root, sauvegardes `age`, `DEPLOY.md`, `!.env.example`) | écrit, validé statiquement ; **jamais lancé** (docker interdit ici) |
| B2 | Relecture de sécurité finale | voir le journal |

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

## Décisions (phase B1)

- **Présence** : permission par appareil (`devices.presence_read`), pas une nouvelle valeur de `sessions.scope` (contrainte CHECK de la migration 1, qu'on n'édite pas) ; la session calcule ses portées à chaque requête, donc l'activation et la désactivation s'appliquent tout de suite.
- **Version des copies** : choisie par le desktop (`X-Sync-Version`, aussi dans l'AAD) et strictement croissante côté serveur (409 sinon). Le compteur local ne redescend jamais, même après une suppression de la copie ou un nouveau compte.
- **K enveloppée** : clé d'enveloppe W par appareil dérivée à l'association (ECDH P-256 + HKDF), gardée des deux côtés ; une rotation renvoie K sous W avec une époque croissante (`TKW1`), authentifiée sans nouvel échange. Conséquence assumée : seul le desktop qui a associé un appareil peut lui renvoyer K ; les autres appareils sont listés « à associer de nouveau ».
- **Récupération** : révoque tous les appareils (le desktop perdu détenait K), supprime associations et copies, remplace la clé du compte (l'empreinte change, amis et invitations restent). La clé de récupération ne se connecte jamais (403) et ne peut pas être une clé d'appareil.
- **Deuxième desktop** : `kind` fixé à `POST /v1/pair` par le desktop ; le MAC de l'offre couvre aussi sa clé Ed25519 ; une clé déjà connue est refusée (409). L'empreinte du compte d'un desktop lié vient du serveur (confiance au premier usage, documentée).
- **Signature de connexion** : le client signe l'origine qu'il a saisie, jamais celle que le serveur annonce (refus si elles diffèrent).
- **Garde de sortie** : relit chaque chaîne d'un JSON sans échappement (un `\\` ou un `\u002f` ne cache rien) ; ne bloque ni `tkc_` ni les longues suites aléatoires dans les champs de protocole (clés, signatures en base64url) ; les longues suites sont en revanche masquées dans les textes libres des copies, champ par champ.
- **QR** : `qrcodegen` (crate optionnel de la feature), rendu en un chemin SVG ; toujours sombre sur clair, même en mode sombre (les caméras lisent mal un code inversé).
- **Lien profond** : enregistré à l'exécution pour l'utilisateur (`register("tekboard")`) ; `tauri.cloud.conf.json` le déclare pour un bundle construit avec `--config`, jamais dans `tauri.conf.json`.
- **Interface** : un nouvel onglet « Confidentialité » dans Réglages ; un seul bouton encre par état (« Créer mon compte » sans compte, « Associer un téléphone » avec) ; désactiver une catégorie ouvre sur place le choix « Arrêter et supprimer la copie » / « Arrêter seulement » ; la coquille web du téléphone est annoncée « pas encore publiée » (aucune empreinte inventée).

## Décisions (orchestrateur, 29/11/2026, points ouverts de B1)

1. **Trousseau partagé entre desktops** : oui. Chaque clé d'enveloppe d'appareil est **signée par le desktop qui l'a associée**. Les desktops liés se signent mutuellement au moment de la liaison. Le serveur garde ce journal des appareils en ajout seul. Lors d'une rotation, le desktop enveloppe la nouvelle K pour **tous** les appareils du compte dont la chaîne de signatures remonte à un desktop qu'il connaît. Il ignore et signale tout appareil sans chaîne valide, ce qui protège contre un serveur qui injecterait un faux appareil.
2. **Empreinte du compte sur un desktop lié** : la recevoir du serveur au premier usage, puis la croire (TOFU), **n'est pas acceptable**. L'empreinte voyage dans l'enveloppe chiffrée de l'association, authentifiée par ECDH et confirmée par le code à 6 chiffres. Le desktop lié refuse si le serveur annonce une autre empreinte.
3. **`recovery_pubkey`** : **obligatoire** pour tout nouveau compte. Les tests de la phase A sont mis à jour pour en fournir une.

## Décisions (phase B2)

- **Clés de réception** : chaque appareil a une clé P-256 de réception, celle qu'il a donnée à l'association (téléphone : non extractible dans IndexedDB ; desktop lié : sa clé de l'offre, gardée dans `secrets.json` ; premier desktop : générée à la création du journal). C'est elle que signe l'entrée `add`, et c'est vers elle que part K (TKW2). W ne sert plus qu'à l'enveloppe d'association et n'est plus gardée.
- **Signature de K** : un TKW2 est signé Ed25519 par le desktop qui l'envoie ; sans cela, un serveur qui connaît la clé publique du téléphone pourrait lui faire adopter une K à lui et lui servir de fausses copies.
- **Contre-signature** (`vouch`) : un desktop lié ne signe pour les autres qu'après avoir contre-signé celui qui l'a ajouté (preuve qu'il tient sa clé, et liaison dans les deux sens comme demandé).
- **Journal et rollback** : chaque client garde la dernière tête vue (`seq`, hachage) et refuse un journal plus court ou réécrit, comme pour les versions des copies.
- **Page du téléphone servie par le serveur** (`TEKCONNECT_SHELL_DIR`) plutôt que par Caddy : une seule origine, la CSP et les en-têtes viennent du code testé, et le serveur refuse de démarrer si un fichier ne correspond pas à `shell.json`. Caddy ne fait que TLS et proxy.
- **Empreinte de la coquille** : `mobile/shell.lock.json`, réécrit par le build (reproductible) et versionné, est inclus dans le desktop ; « Tester la page servie » compare fichier par fichier. Cela ne protège qu'au moment du test (risque résiduel accepté, voir le modèle de menaces).
- **Polices** : Archivo (OFL, 88 Ko) pour les titres seulement, polices système pour le reste : la page reste légère (56 Ko de JS).
- **Healthcheck** : sous-commande `tekconnect-server healthcheck`, l'image distroless n'ayant ni shell ni curl.

## Décisions (orchestrateur, 30/11/2026, points ouverts de B2)

1. **Sauvegardes** : 14 jours de rétention par défaut, réglable dans `.env`. L'adresse de contact pour les demandes de suppression reste un champ à remplir par l'utilisateur dans `.env` (`CONTACT_EMAIL`). Aucune adresse réelle n'est versionnée.
2. **Application installée plutôt qu'une page web** : c'est la piste suivante, notée dans THREAT-MODEL.md comme la seule vraie parade au risque de page piégée. On ne la fait pas dans l'alpha.
3. **Présence des amis dans Connect** : oui, à faire quand l'alpha reprendra. Ce sera une ligne discrète « En ligne via TekConnect » dans la liste des contacts de Connect, en plus des deux chiffres déjà affichés dans Réglages.
4. **Archivo sur la page du téléphone** : on la garde, pour garder le même caractère que le desktop. À réduire à un sous-ensemble latin quand l'alpha reprendra.

## Journal

- 2026-11-28 : modèle de menaces et architecture ; serveur complet de la phase A et ses tests (42 verts) ; démarrage local réel testé (`/healthz`, en-têtes, journaux expurgés, base 0600 dans un dossier 0700, arrêt propre). Clippy non installé sur la machine : non lancé.
- 2026-11-29 : phase B1. Serveur : migration 2, récupération, deuxième desktop, sessions glissantes, `presence_read`, versions monotones (53 tests verts). Desktop : feature `cloud` (client, garde, crypto, DTO, synchro, association, invitations, lien profond) avec 41 tests unitaires, le test garde de build et le test de bout en bout (ignoré par défaut) ; Réglages › Confidentialité, carte d'invitation, association, kit, faux backend, captures clair et sombre regardées, détecteur Impeccable sans alerte sur les fichiers touchés, `missing-en` vide. Bout en bout local vert (compte → synchro chiffrée de « tasks » → base et blob du serveur sans clair → téléphone simulé qui déchiffre → présence 403 puis 200 → deuxième desktop → révocation et rotation → invitation vérifiée et lien falsifié refusé → suppression vérifiée → suppression du compte). Reste B2 : PWA, client WebSocket de présence, `deploy/` et `DEPLOY.md`, `!.env.example`, `security-review`.
- 2026-11-29/30 : phase B2. Serveur : migration 3 (journal des appareils en ajout seul), `recovery_pubkey` obligatoire, page du téléphone sous `/m/` (fichiers vérifiés par SHA-256, CSP stricte), sous-commande `healthcheck` (59 tests verts : 19 unitaires + 24 HTTP + 9 phase B + 4 phase B2 + 3 WebSocket). Desktop : trousseau partagé (TKP1 avec l'empreinte du compte, TKW2 signé, `vouch`, rotation pour toute chaîne valide), client WebSocket de présence, « Tester la page servie », ligne de présence et appareils ignorés dans Réglages ; `npm run test:rust` 438 verts, `--features cloud` 492 verts (2 ignorés dont le bout en bout), `npm test` 259 verts, typecheck et build verts, `missing-en` vide, détecteur Impeccable sans alerte. PWA `mobile/` : 20 tests vitest (dont les vecteurs croisés produits par Rust), build reproductible (56 Ko de JS), captures iPhone et Android en clair et en sombre regardées, page servie testée sous la vraie CSP dans WebKit. Bout en bout local vert, avec en plus : empreinte dans l'enveloppe, contre-signature du desktop lié, téléphone de B réalimenté par la rotation de A, appareil injecté par le serveur ignoré et jamais servi de K, page servie conforme. `deploy/` écrit et validé par `docker compose config` et `shellcheck`, jamais lancé. Relecture de sécurité : un contournement de révocation corrigé (révocation retenue localement), un durcissement de la page, deux risques résiduels documentés (page piégée, fourche du journal).
