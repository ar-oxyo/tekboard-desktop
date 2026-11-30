# TekConnect Cloud : modèle de menaces (alpha)

Branche `alpha/tekconnect-cloud`, local seulement, rien n'est déployé. Ce document guide le code du serveur `server/` (phase A) et du client desktop/mobile (phase B). Il est court à dessein : chaque menace donne ses catégories STRIDE (S usurpation, T falsification, R répudiation, I fuite d'information, D déni de service, E élévation de privilège), ce qui la contre et ce qui reste.

## Périmètre et hypothèses

- **À protéger** : le compte TekConnect (clé Ed25519 d'appareil), les sessions, le graphe social (amis, blocages), les invitations, les copies Mobile Sync (agenda, projets, tâches, stats essentielles) et, surtout, les secrets académiques qui ne doivent **jamais** quitter le poste : cookie et jeton MY Epitech, lien ICS, chemins locaux, clés API.
- **Acteurs** : un utilisateur légitime ; un autre utilisateur curieux ou malveillant ; un inconnu sur Internet ; un réseau hostile entre client et serveur ; l'hébergeur ou un attaquant qui prend la main sur le VPS.
- **Hypothèses** : TLS est terminé par Caddy devant le serveur (`deploy/`, écrit en phase B2 mais jamais lancé) ; le poste de l'utilisateur n'est pas compromis (un malware local lit tout, TekBoard n'y peut rien) ; TekBoard reste entièrement utilisable sans serveur.
- **Hors périmètre** : la sécurité de MY Epitech lui-même, le système d'exploitation, le fournisseur du VPS.

## Les 11 menaces

### 1. Vol ou rejeu d'un jeton de session (S, E)
- **Contre** : jeton opaque de 32 octets tirés par `getrandom`, montré une seule fois au client ; le serveur n'en garde que le SHA-256 (une fuite de la base ne donne aucun jeton utilisable). Expiration glissante (30 jours après le dernier usage, 90 jours au plus après la connexion, desktop comme téléphone), révocation à la déconnexion, à la révocation de l'appareil et à la suppression du compte. Le jeton passe dans l'en-tête `Authorization`, jamais dans une URL (le WebSocket l'envoie dans son premier message). Il n'est jamais journalisé.
- **Reste** : un jeton volé sur le poste reste valable jusqu'à sa révocation ; pas de liaison au canal TLS (pas de DPoP) en alpha.

### 2. Usurpation à la connexion : relais ou rejeu du défi, clé faible (S)
- **Contre** : défi-réponse Ed25519 (`ed25519-dalek`, `verify_strict`, clés faibles refusées). Le défi (nonce de 32 octets) est à usage unique et expire en 60 s. Le message signé est séparé par domaine (`TekConnect auth v1`) et contient l'origine publique du serveur : une signature obtenue par un faux serveur ne vaut rien sur le vrai. La clé TekConnect est distincte de l'identité LAN de Connect.
- **Reste** : sans mot de passe, la clé privée du poste **est** le compte ; elle est rangée en 0600 dans `<données>/cloud/secrets.json` (phase B1). Le kit de récupération (clé Ed25519 séparée, jamais écrite par TekBoard) ne sert qu'à remplacer cette clé et révoque alors tous les appareils.

### 3. Appareil perdu ou volé (S, I)
- **Contre** : liste des appareils, révocation immédiate d'un appareil (ses sessions tombent au même instant), téléphone en lecture seule. Après révocation, le desktop inscrit la révocation au journal des appareils, fait tourner la clé de données K et l'envoie (TKW2, signée) à chaque appareil dont l'entrée remonte à la clé du compte, quel que soit le desktop qui l'a associé (B2) ; l'ancien téléphone ne lit plus les nouvelles versions. La révocation est d'abord retenue sur l'ordinateur (`revoked`) : même si le serveur refuse l'entrée du journal, l'appareil ne reçoit plus jamais K de cet ordinateur (correctif de la relecture B2).
- **Reste** : ce qui a déjà été téléchargé et déchiffré sur l'appareil volé est perdu ; un desktop volé avec sa clé privée peut se connecter tant que l'utilisateur ne supprime pas le compte.

### 4. Accès d'un compte aux données d'un autre (I, E)
- **Contre** : toutes les permissions sont vérifiées côté serveur. Chaque requête SQL est filtrée par l'`account_id` de la session ; une ressource d'un autre compte répond 404 (comme une ressource inexistante, pas d'oracle). Le jeton d'un téléphone a la portée `sync_read` : il ne lit que les copies chiffrées et sa clé enveloppée ; la présence des amis demande en plus `presence_read`, que seul le desktop accorde (désactivée par défaut). Ids aléatoires de 128 bits, pas de compteur.
- **Reste** : un bogue de contrôle d'accès reste possible ; d'où les tests d'isolation systématiques (`server/tests/`).

### 5. Devinette, fuite ou réutilisation d'une invitation (S, I, E)
- **Contre** : id aléatoire de 128 bits ; expiration (7 jours par défaut, 30 au maximum) ; nombre d'utilisations maximal ; révocation par l'invitant ; acceptation idempotente par compte ; un compte bloqué par l'invitant ne peut pas l'utiliser (réponse indistinguable d'une invitation inexistante). La page `/i/<id>` ne montre que ce que l'invitant a choisi (titre, message, nom facultatif), sans script, avec une CSP `default-src 'none'`, `no-store`, `noindex`, `no-referrer`. Limitation de débit sur les routes publiques.
- **Reste** : un lien transféré à un tiers est utilisable par lui jusqu'à épuisement ou révocation ; c'est le prix d'un lien.

### 6. Usurpation de l'invitant : faux lien, serveur qui ment (S, T)
- **Contre** : le serveur renvoie la clé publique de l'invitant ; le client calcule l'empreinte et affiche un code de sécurité à comparer hors bande. Le lien porte un préfixe d'empreinte (16 octets, base32) dans le fragment (`#…`, jamais envoyé au serveur) ; le client recalcule l'empreinte de la clé reçue et refuse l'invitation si elles diffèrent (fait en B1, testé de bout en bout).
- **Reste** : un lien sans fragment (tapé à la main) n'est vérifiable que par le code ; l'interface le signale en orange.

### 7. Détournement de l'association du téléphone (S, T, I)
- **Contre** : `POST /v1/pair` donne un id à usage unique valable 5 minutes. Le QR porte `id.clé éphémère P-256.secret` dans le **fragment**, que le serveur ne voit jamais. Le téléphone envoie sa clé publique avec un HMAC calculé avec le secret ; une seule offre est acceptée par association. Le desktop vérifie le HMAC, affiche un code à 6 chiffres dérivé des deux clés, et l'utilisateur confirme. Le téléphone récupère son jeton avec un secret de réclamation reçu à l'offre (comparé en temps constant). K n'est jamais transmise en clair : elle est enveloppée par ECDH + HKDF + AES-GCM. Le QR ne contient ni cookie, ni clé permanente, ni donnée.
- **Reste** : quelqu'un qui photographie le QR et répond avant le téléphone gagne la course à l'offre ; il est arrêté par le code à 6 chiffres si l'utilisateur le compare vraiment.

### 8. Exfiltration de secrets académiques vers le cloud (I)
- **Contre** : côté desktop (phase B1, `src-tauri/src/cloud/guard.rs`), un seul client cloud avec un garde de sortie qui refuse tout envoi contenant le jeton MY en mémoire, le lien ICS, un motif de cookie, un JWT ou un chemin local (chemin, corps JSON relu chaîne par chaîne, copie mobile avant chiffrement) ; DTO mobiles en liste blanche, testés champ par champ ; un titre douteux est masqué dans la copie plutôt qu'envoyé. Côté serveur (phase A), les champs en clair (noms, aperçus d'invitation, noms d'appareils) passent par `guard::reject_secrets` (motifs de cookie, JWT, en-têtes d'autorisation, liens `webcal`/ICS, chemins locaux), et un blob Mobile Sync qui ressemble à du texte clair est refusé. Les tests vérifient que ni la base ni les journaux ne contiennent ces motifs.
- **Reste** : le contrôle serveur est une ceinture de sécurité, pas la protection principale ; le contenu chiffré ne peut pas être inspecté.

### 9. Serveur ou hébergeur compromis (I, T, E)
- **Contre** : le serveur ne voit que des blobs AES-256-GCM, leur catégorie, leur taille et leurs dates ; K reste sur les appareils de l'utilisateur. Pas de mot de passe à voler, jetons stockés hachés. Le desktop fonctionne sans serveur. Image non-root, système de fichiers en lecture seule, `cap_drop: ALL` (phase B).
- **Contre aussi (B2)** : un serveur ne peut ni ajouter un appareil qui recevrait K (le journal des appareils n'est cru que s'il remonte à l'empreinte du compte, connue hors du serveur ; un appareil injecté est ignoré et affiché), ni faire adopter une fausse K (TKW2 signé par un desktop du journal, époque croissante), ni raccourcir ou réécrire le journal (dernière tête retenue), ni substituer le compte à la liaison d'un desktop ou d'un téléphone (empreinte dans l'enveloppe chiffrée, comparée à celle du serveur). La page du téléphone est servie seulement si chaque fichier correspond à `shell.json`, et le desktop peut comparer la page servie à sa propre version (« Tester la page servie »).
- **Reste** : un serveur compromis peut supprimer ou retenir des copies ; il ne peut plus en rejouer une ancienne sans que le client la refuse (version dans l'AAD, dernière version vue), mentir sur la présence, lire le graphe social et, **surtout, servir une page de téléphone piégée** qui exfiltre K ou les copies déchiffrées. Le test depuis le desktop ne voit que ce que le serveur lui sert à ce moment : un serveur malveillant peut servir une autre page aux seuls téléphones (selon l'agent, l'heure, la session). La CSP, les clés non extractibles et l'absence d'`eval` ne protègent pas contre une page piégée, seulement contre une injection dans une page saine. C'est le risque résiduel principal du mobile web, accepté pour l'alpha ; une application installée (code signé) est la piste pour plus tard.
- **Reste aussi** : le serveur peut montrer à chaque appareil une vue différente du journal (« fourche ») tant que la tête qu'il montre prolonge celle que l'appareil a déjà vue : par exemple cacher à un desktop lié la révocation qu'un autre desktop a inscrite, pour qu'il continue d'envoyer K à l'appareil révoqué lors de sa propre rotation. Sans journal de transparence ni comparaison des têtes entre appareils, ce n'est pas détectable ; la révocation faite depuis un ordinateur vaut pour cet ordinateur dans tous les cas.

### 10. Abus social et déni de service (D)
- **Contre** : limitation de débit par IP (et par compte pour les écritures), taille maximale de chaque corps (16 Kio en JSON, 512 Kio par catégorie de synchro), `deny_unknown_fields`, longueurs maximales, plafonds (demandes d'ami en attente, invitations actives, notifications gardées, connexions WebSocket par compte), coupure du WebSocket sans battement après 60 s ou sans authentification après 5 s. Blocage : supprime l'amitié et les demandes, masque la présence, et les nouvelles demandes du bloqué sont ignorées sans le lui dire.
- **Reste** : un déni de service réseau volumétrique se traite chez l'hébergeur, pas dans le code.

### 11. Fuite par les journaux, les sauvegardes et les métadonnées (I, R)
- **Contre** : Caddy n'a pas de journal d'accès (`deploy/Caddyfile`) ; journaux des conteneurs limités à 3 × 10 Mo ; sauvegardes chiffrées pour une clé publique `age` dont la moitié privée n'est jamais sur le serveur, rotation à 14 jours. Journaux expurgés : la route est journalisée sous sa forme modèle (`/v1/invites/{id}`), jamais l'URL brute, la requête, les en-têtes ni le corps ; aucune adresse IP ; une dernière passe `redact` masque tout ce qui ressemble à un jeton, un cookie ou une clé. Purge périodique des défis, associations, sessions expirées, notifications de plus de 30 jours et invitations mortes. Sauvegardes chiffrées avec `age` (phase B). Suppression de compte complète, testée table par table.
- **Reste** : l'hébergeur voit les adresses IP au niveau réseau, les horaires de connexion, la taille des copies, qui est ami avec qui et qui invite qui. Les journaux ne servent pas de preuve (pas de non-répudiation recherchée).

## Relecture de sécurité finale (B2, 30/11/2026)

Relecture outillée de toute la branche (serveur, client cloud, page du téléphone, déploiement), avec la skill `security-review` : chaque route vérifiée pour le filtrage par compte, chaque flux du client tracé de bout en bout contre un serveur malveillant.

- **Trouvé et corrigé** : contournement de révocation. Une entrée `add` restée en attente (le serveur avait refusé de l'enregistrer) survivait à la révocation de l'appareil et était renvoyée à la synchro suivante, ce qui le rendait de nouveau digne de confiance au journal ; à la rotation suivante, un serveur malveillant pouvait lui faire envoyer la nouvelle K. Correctif : la révocation est retenue d'abord sur l'ordinateur (`CloudState::mark_revoked`), retire l'entrée en attente, et `plan_rotation` exclut les appareils révoqués quoi que disent le journal ou le serveur (tests `a_revoked_device_leaves_the_pending_log_and_never_comes_back` et `plan_rotation` avec une liste de révoqués).
- **Durci** : la page du téléphone refuse une opération ou un type du journal qui ne serait qu'une propriété héritée (`constructor`) ; sans effet exploitable (une signature de confiance restait exigée), mais la règle est maintenant exacte (`Object.hasOwn`).
- **Vérifié sans problème** : sessions hachées et liées à un appareil non révoqué ; défi à usage unique lié à la clé et à l'origine (le client signe sa propre origine) ; isolation par `account_id` et 404 sur toutes les routes ; portée `sync_read` limitée ; association (type fixé à la création, MAC sur toutes les clés, empreinte de l'enveloppe, portée vérifiée par le téléphone) ; AAD et nonces des formats `TKS1`, `TKP1`, `TKW2` ; mêmes règles du journal en Rust et en TypeScript ; `/m/` sans traversée de chemin, seulement les fichiers vérifiés ; `/i/` échappé sous `default-src 'none'` ; aucun `dangerouslySetInnerHTML` ni lien dynamique dans la page ; service worker limité à la coquille ; SQL entièrement paramétré ; client desktop sans redirection, `https` hors de cet ordinateur, jeton seulement dans `Authorization` ; déploiement : serveur sur un réseau interne, `X-Forwarded-For` réécrit par Caddy, conteneurs non-root en lecture seule.
- **Non corrigé, documenté** : la fourche du journal (menace 9) et la page piégée.

## Risques résiduels acceptés pour l'alpha

1. Une page de téléphone servie par un serveur compromis peut voler K ; « Tester la page servie » ne le voit que si le serveur sert la même page au desktop (menace 9).
2. Les métadonnées (graphe social, horaires, tailles) restent visibles du serveur (menace 11).
3. Un serveur peut retenir une copie (ne pas servir la plus récente) ; le retour à une version plus ancienne que celle déjà vue est, lui, refusé (menace 9).
4. Un jeton volé sur le poste vaut jusqu'à révocation (menace 1).
5. La sécurité de l'association repose sur la comparaison réelle du code à 6 chiffres (menace 7).
6. Un serveur peut présenter des vues divergentes du journal des appareils à deux appareils (fourche), par exemple cacher une révocation inscrite par un autre desktop (menace 9).
7. Le déploiement (`deploy/`) n'a jamais été lancé : durcissement des conteneurs, TLS, sauvegardes et restauration non éprouvés.
