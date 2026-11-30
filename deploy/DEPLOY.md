# Déployer TekConnect Cloud (alpha privée)

Ce dossier met en ligne le serveur `server/` et la page du téléphone `mobile/` derrière Caddy, sur un VPS à toi. TekBoard fonctionne entièrement sans lui : ne déploie que si tu veux TekConnect (amis, invitations) ou Mobile Sync (tes copies chiffrées sur le téléphone).

> **Rien de ce dossier n'a été lancé.** Docker n'a jamais tourné sur la machine de développement (voir « Ce qui n'a pas été testé » à la fin). La configuration a seulement été validée statiquement (`docker compose config`, `shellcheck`). Fais le premier lancement en sachant que tu essuies les plâtres.

## Ce qui tourne

| Service | Rôle | Durcissement |
|---|---|---|
| `caddy` | TLS automatique (Let's Encrypt), HTTP/2 et 3, en-têtes, proxy vers le serveur. Seul service exposé (80, 443). | `read_only`, `cap_drop: ALL` + `NET_BIND_SERVICE`, `no-new-privileges`, pas de journal d'accès |
| `tekconnect` | Le serveur (API, WebSocket de présence, page `/m/`, page d'invitation `/i/`). Image distroless, sans shell. | réseau `internal` seulement (aucun port publié, aucune sortie vers Internet), utilisateur 65532, `read_only`, `cap_drop: ALL`, `no-new-privileges`, 512 Mio, healthcheck |
| `backup` | Copie SQLite cohérente, chiffrée avec `age`, rotation. | `network_mode: none`, utilisateur 65532, `read_only`, `cap_drop: ALL`, la copie en clair vit en tmpfs |

Fichiers : `compose.yaml`, `Caddyfile`, `Dockerfile` (page + serveur + image finale), `backup/` (image et script), `.env.example`. Le seul fichier de configuration privé est `deploy/.env`, jamais versionné (le `.gitignore` n'autorise que `.env.example`). Il ne contient aucun secret : le serveur n'a pas de clé, et la clé `age` qu'on y met est la **publique**.

## 1. Préparer un VPS et un domaine

- Un VPS Linux récent (Debian 12 ou Ubuntu 24.04), 1 vCPU et 1 Go de RAM suffisent. La compilation Rust de l'image demande plus : compile ailleurs si le VPS est petit (voir « Mises à jour »).
- Accès SSH par clé seulement (`PasswordAuthentication no`, `PermitRootLogin no`), un utilisateur à toi dans le groupe `docker`.
- Pare-feu : n'ouvre que 22, 80 et 443 (TCP) et 443 (UDP, HTTP/3). Exemple avec `ufw` : `ufw default deny incoming && ufw allow 22/tcp && ufw allow 80/tcp && ufw allow 443 && ufw enable`. Attention : Docker publie ses ports en contournant `ufw` ; ici seul Caddy publie, et c'est voulu.
- Mises à jour de sécurité automatiques (`unattended-upgrades`).
- Docker Engine et le plugin Compose depuis le dépôt officiel de Docker.
- Un domaine (ou sous-domaine) dont les enregistrements A (et AAAA si IPv6) pointent vers le VPS. Caddy obtient le certificat tout seul au premier lancement, il faut donc que le DNS soit propagé avant.

## 2. La clé des sauvegardes (sur TON ordinateur, pas sur le VPS)

```sh
age-keygen -o tekconnect-backup.key     # garde ce fichier hors du serveur, et une copie hors ligne
age-keygen -y tekconnect-backup.key     # affiche la clé publique age1… à mettre dans deploy/.env
```

Le serveur ne peut que chiffrer les sauvegardes, jamais les relire. Sans ce fichier, les sauvegardes sont perdues.

## 3. Premier lancement

```sh
git clone <ton dépôt> tekboard && cd tekboard/deploy
cp .env.example .env && nano .env          # domaine, clé publique age
mkdir -p backups && sudo chown 65532:65532 backups && chmod 700 backups
docker compose build
docker compose up -d
docker compose ps                          # tekconnect doit être « healthy »
curl https://<ton-domaine>/healthz         # ok
```

Puis, dans TekBoard construit avec la feature `cloud` : Réglages › Confidentialité › TekConnect, adresse `https://<ton-domaine>`, « Créer mon compte » (garde le kit de récupération), puis « Tester la page servie » : la page du téléphone doit être **conforme**. Si elle ne l'est pas, c'est que l'image ne vient pas du même commit que ton TekBoard ; n'associe pas de téléphone tant que ce n'est pas expliqué.

## 4. Mises à jour

```sh
cd tekboard && git pull
cd deploy && docker compose build && docker compose up -d
docker image prune -f
```

- La page du téléphone change à chaque version (`mobile/shell.lock.json`) : mets à jour TekBoard sur l'ordinateur en même temps, sinon « Tester la page servie » signale une différence (c'est le but).
- Les migrations de la base s'appliquent seules au démarrage, et ne sont jamais réécrites. Fais une sauvegarde juste avant (`docker compose restart backup` en déclenche une).
- Sur un petit VPS, construis l'image ailleurs (`docker build -f deploy/Dockerfile -t tekconnect-server:alpha .` depuis la racine du dépôt), puis `docker save | ssh vps docker load`.

## 5. Sauvegarde et restauration

- Toutes les `BACKUP_INTERVAL_HOURS` (24 par défaut), `backup` fait `sqlite3 .backup` (cohérent avec le WAL), chiffre pour la clé publique `age` et écrit `backups/tekconnect-<date>.db.age`. Les fichiers de plus de `BACKUP_KEEP_DAYS` jours (14 par défaut) sont supprimés.
- Copie le dossier `backups/` hors du VPS régulièrement (`rsync` depuis ton ordinateur) : une sauvegarde sur la même machine ne protège pas contre la perte du VPS.

Restaurer :

```sh
# sur ton ordinateur
age -d -i tekconnect-backup.key -o tekconnect.db tekconnect-<date>.db.age
scp tekconnect.db vps:/tmp/
# sur le VPS
cd tekboard/deploy && docker compose stop tekconnect backup
docker run --rm -v tekconnect_data:/data -v /tmp:/in alpine sh -c \
  'rm -f /data/tekconnect.db-wal /data/tekconnect.db-shm && cp /in/tekconnect.db /data/ && chown 65532:65532 /data/tekconnect.db && chmod 600 /data/tekconnect.db'
shred -u /tmp/tekconnect.db
docker compose up -d
```

Une restauration ramène le serveur dans le passé : les copies Mobile Sync plus récentes que la sauvegarde manquent, et les téléphones refusent une version plus ancienne que la dernière vue (c'est la protection contre le retour en arrière). Il suffit de relancer une synchronisation depuis l'ordinateur, qui envoie une version plus haute.

## 6. Journaux et rétention

- Le serveur écrit une ligne par requête : méthode, route modèle (`/v1/invites/{id}`), statut, durée. Jamais l'URL brute, les en-têtes, le corps ni l'adresse IP ; une passe finale masque tout ce qui ressemble à un jeton ou une clé.
- Caddy n'a pas de journal d'accès (il écrirait les IP et les chemins). Ses journaux d'erreur et ceux des conteneurs sont limités par Docker à 3 fichiers de 10 Mo par service (`logging` dans `compose.yaml`), soit quelques jours à quelques semaines selon le trafic.
- Le serveur purge seul : défis et associations expirés, sessions finies, notifications de plus de 30 jours, invitations mortes et téléphones révoqués depuis plus de 30 jours.
- L'hébergeur voit malgré tout les adresses IP et les horaires au niveau réseau : rien dans ce dossier ne peut l'empêcher.

## 7. Suppression des données

- **Par l'utilisateur** : Réglages › Confidentialité › « Supprimer mon compte » efface tout sur le serveur (comptes, appareils, amitiés, invitations, journal des appareils, copies), puis compacte le WAL ; `secure_delete` écrase les pages libérées. « Supprimer les copies » n'efface que Mobile Sync, et le desktop vérifie que le serveur répond bien 404 ensuite.
- **Dans les sauvegardes** : une donnée supprimée reste dans les sauvegardes chiffrées jusqu'à leur rotation (`BACKUP_KEEP_DAYS`, 14 jours par défaut), puis disparaît. Dis-le aux personnes qui te le demandent ; pour une suppression immédiate, supprime aussi les fichiers `backups/*.age` concernés (et leurs copies hors du VPS).
- **À la demande de quelqu'un qui n'a plus son ordinateur** : son compte se retrouve par l'empreinte de sa clé (ou son `account_id`). Arrête `tekconnect`, puis `docker run --rm -it -v tekconnect_data:/data alpine sh -c 'apk add sqlite && sqlite3 /data/tekconnect.db "PRAGMA foreign_keys=ON; DELETE FROM accounts WHERE id = '"'"'<account_id>'"'"'; PRAGMA wal_checkpoint(TRUNCATE);"'`, puis relance. La cascade efface tout ce qui lui appartient.
- **Tout arrêter** : `docker compose down -v` efface les volumes (base, certificats). Supprime ensuite `backups/`.

## 8. Essai local

Le plus simple, et le seul chemin testé : le binaire sur `127.0.0.1`, sans Docker ni Caddy (voir `server/README.md` et la section « Alpha privée TekConnect Cloud » du README). Avec ce dossier, `TEKCONNECT_DOMAIN=localhost` et `TEKCONNECT_TLS_MODE=internal` donnent un certificat de l'autorité locale de Caddy : le navigateur et le client desktop le refusent tant que cette autorité n'est pas installée dans le magasin de confiance de la machine (`docker compose exec caddy caddy trust` ne suffit pas depuis un conteneur ; copie `caddy_data/caddy/pki/authorities/local/root.crt` et installe-le à la main).

## Ce qui n'a pas été testé

- **Aucune image n'a été construite ni lancée** (`docker build`, `docker compose up` interdits sur la machine de développement, qui manque de mémoire). Seuls `docker compose config` et `shellcheck` sont passés.
- L'obtention réelle d'un certificat Let's Encrypt, HTTP/3, et `tls internal`.
- Les versions exactes des images de base (`caddy:2.10-alpine`, `rust:1-bookworm`, `node:24-bookworm-slim`, `distroless/cc-debian12:nonroot`, `alpine:3.21`) : épingle-les par empreinte (`@sha256:…`) une fois testées.
- Le healthcheck dans le conteneur (`tekconnect-server healthcheck` a été écrit pour une image sans shell, il n'a tourné que hors conteneur), et les droits du volume `/data` à sa création.
- Le conteneur de sauvegarde (`sqlite3 .backup` pendant que le serveur écrit, `age`, la rotation) et la procédure de restauration ci-dessus.
- Le passage du WebSocket de présence à travers Caddy (pris en charge par `reverse_proxy` d'après sa documentation).
- Une charge réelle : SQLite sur un seul nœud, pas de haute disponibilité.
