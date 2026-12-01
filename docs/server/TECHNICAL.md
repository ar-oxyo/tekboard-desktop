# TekBoard Server : documentation technique

Pour installer : [`server/INSTALL.md`](../../server/INSTALL.md). Architecture du protocole : [`docs/alpha/TEKCONNECT.md`](../alpha/TEKCONNECT.md). Menaces : [`docs/alpha/THREAT-MODEL.md`](../alpha/THREAT-MODEL.md). Le serveur officiel et les serveurs personnels sont la même installation ; seul `deploy/.env` change.

> Statut : lancé de bout en bout avec Docker en local (domaine `tekboard.localhost`, `tls internal`, ports 18080/18443, binaire `--prebuilt`) : installation, relance, sauvegarde chiffrée, restauration, mise à jour, retour arrière, désinstallation et purge. Le certificat réel (ACME) reste à valider sur un VPS (voir « Ce qui n'a pas été testé »). Les scripts sont testés avec de faux `docker`, `age` et `curl` (`server/tests/install_dry_run.sh`) ; `docker compose config` et `shellcheck` passent.

## Version

`GET /v1/version` répond `{"service":"tekconnect","version":"…","api":1}` sans compte. Le test de connexion de TekBoard (Phone › Mon serveur) s'en sert pour reconnaître un serveur TekConnect, puis lit `/m/shell.json` pour savoir si la page du téléphone est publiée.

## Architecture

```
Internet ──80/443──> Caddy ──réseau interne──> tekconnect (axum, :8787) ──> SQLite (volume data)
                       │                              ├─ /v1/*   API
                       │                              ├─ /v1/ws  WebSocket de présence
                       │                              ├─ /v1/rooms/{id}/ws  salles relayées (Dev)
                       │                              ├─ /m/     page du téléphone (PWA)
                       │                              └─ /i/     page d'invitation
                  certificats                  backup (sans réseau) ──> deploy/backups/*.age
```

| Service | Rôle | Limites |
|---|---|---|
| `caddy` | TLS (Let's Encrypt), HTTP/2 et 3, en-têtes de sécurité, proxy, WebSocket. Seul service qui publie des ports (80, 443 TCP, 443 UDP). Pas de journal d'accès. | 128 Mo, `read_only`, `cap_drop: ALL` + `NET_BIND_SERVICE` |
| `tekconnect` | Serveur Rust (axum), SQLite en WAL. Image distroless, sans shell. | 512 Mo, réseau interne seulement, uid 65532, `read_only` |
| `backup` | Toutes les `BACKUP_INTERVAL_HOURS` : `sqlite3 .backup` (cohérent avec le WAL), puis `age` pour la clé publique. | 128 Mo, `network_mode: none`, uid 65532 |

Tous : `restart: unless-stopped`, `healthcheck`, journaux `json-file` (3 fichiers de 10 Mo), `no-new-privileges`. Caddy proxifie le WebSocket sans réglage particulier (`reverse_proxy` transmet l'en-tête `Upgrade`) ; le serveur coupe un socket sans battement après 60 s.

## Fichiers

| Fichier | Rôle |
|---|---|
| `server/install.sh` | Installation guidée, idempotente (`--dry-run`, `--yes`, `--prebuilt`). |
| `server/tekboard-server` | Administration : status, logs, restart, update, backup, restore, rollback, uninstall, doctor. |
| `server/lib/common.sh` | Fonctions communes. |
| `deploy/compose.yaml`, `Caddyfile`, `Dockerfile`, `backup/` | La pile. |
| `deploy/.env` | Configuration (0600, jamais versionnée). |
| `deploy/.release` | Tag courant et précédent (écrit par les scripts, jamais à la main). |
| `deploy/.prebuilt/` | Binaire fourni par `--prebuilt`. |

## Variables

Lues par le **serveur** (toutes sans secret ; il n'a pas de clé) : `TEKCONNECT_BIND`, `TEKCONNECT_DB`, `TEKCONNECT_PUBLIC_URL` (https obligatoire hors localhost), `TEKCONNECT_TRUST_PROXY`, `TEKCONNECT_SHELL_DIR`. Dans l'image, le Dockerfile fixe bind, base, dossier de la page et proxy ; `compose.yaml` fixe l'URL publique à partir du domaine.

Lot 4 (TekConnect distant), facultatives :

| Variable | Défaut | Sens |
|---|---|---|
| `TEKCONNECT_SHARE_TOTAL_MAX` | `2147483648` (2 Gio) | Octets de fichiers partagés que tout le serveur garde au plus (tailles déclarées). Au-delà, un nouveau partage reçoit 507 `storage_full`. Un nombre d'octets ; une valeur illisible empêche le démarrage. |
| `TEKCONNECT_DB_MAX_BYTES` | `8589934592` (8 Gio) | Taille maximale de la base (SQLite `max_page_count`) : au-delà, une écriture qui demande de la place reçoit 507 `storage_full` ; lectures, suppressions et purge continuent. 16 Mio au moins ; une valeur illisible empêche le démarrage. |
| `TEKCONNECT_ROOMS` | absent | `1` ou `true` : ouvre les salles TekSpace relayées (canal Dev). Sinon, tout `/v1/rooms*` répond 404. Les tables existent dans tous les cas. |

Débit : par compte, toutes ses requêtes authentifiées (rafale de 120, puis 300 par minute, tous ses appareils ensemble) et ses écritures à part (rafale de 60, puis 120 par minute) ; par adresse (un /64 en IPv6), 300 par minute sans jeton et 3000 avec un jeton (une école entière derrière un NAT), 20 par minute pour la connexion, l'offre d'association et la page d'invitation. Le `claim` d'association, que le téléphone interroge toutes les 2 s, et le renouvellement de session n'ont que la limite générale (un secret de 256 bits, rien à deviner). Plafonds par compte : 10 appareils actifs (409 `too_many_devices`), 5 sessions par appareil, 3 jetons d'accès et 100 jetons de renouvellement usés par téléphone, 100 invitations mortes gardées ; 2 connexions de présence par appareil et 8 par compte.

Limites fixes du Lot 4 : seaux par compte `msg` (rafale de 30, puis 60 messages par minute) et `chunk` (rafale de 20, puis 120 morceaux par minute, envoi et téléchargement) ; 128 Kio par envoi de message, 8 appareils et 12 Kio par élément scellé, 1000 éléments en attente par appareil (429 `mailbox_full`) ; partages de 25 Mio au plus, 100 Mio en cours, 10 ouverts et 3 par ami par expéditeur (413 `quota_exceeded`) ; salles : 2 par compte, 15 membres, trames de 64 Kio, 20 trames/s (rafale 40) par membre, 200/s pour l'hôte, 1 Mio/s par salle, file de 64 trames par lecteur.

**À régler dans Caddy** : `request_body { max_size 1MB }` (le `deploy/Caddyfile` actuel) coupe les morceaux de partage, qui font 1 Mio + 16 octets (1 048 592 octets, au-dessus de 1 000 000). Il faut au moins `max_size 2MB` (ou une règle propre à `/v1/shares/*`) avant d'ouvrir TekShare par le serveur.

Lues par **`deploy/.env`** (compose et scripts) :

| Variable | Défaut | Sens |
|---|---|---|
| `TEKCONNECT_DOMAIN` | (obligatoire) | Domaine public. |
| `TEKCONNECT_TLS_MODE` | `auto` | `auto` : Let's Encrypt. `internal` : autorité locale de Caddy, essai local seulement. |
| `TEKCONNECT_CONTACT` | (obligatoire) | Adresse de contact, donnée à l'autorité de certification. |
| `AGE_RECIPIENT` | (obligatoire) | Clé publique `age1…` des sauvegardes. |
| `BACKUP_KEEP_DAYS` | `14` | Durée de conservation des sauvegardes. |
| `BACKUP_INTERVAL_HOURS` | `24` | Intervalle. |
| `BACKUP_HOST_DIR` | `./backups` | Dossier des sauvegardes sur l'hôte. |
| `TEKBOARD_MODE` | `personal` | `official` ou `personal`, lu par les scripts seulement ; le mode officiel exige un certificat réel. |

Variables internes des scripts (jamais à écrire dans `.env`) : `TEKCONNECT_TAG` et `TEKCONNECT_SERVER_SOURCE` (`build` ou `prebuilt`), exportées depuis `deploy/.release`. Lancer `docker compose` à la main sans elles retombe sur le tag `alpha` : passe par `tekboard-server`.

## Volumes et données

- `tekconnect_data` : la base SQLite (0600) : clés publiques (dont la clé de preuve de chaque téléphone), SHA-256 des jetons d'accès et de renouvellement (jamais un jeton en clair), délai d'inactivité des téléphones, noms affichés, graphe social (demandes, amitiés, blocages, invitations), présence et horaires, copies Mobile Sync **chiffrées** (le serveur ne voit que des blobs, leur catégorie, taille et dates), journal des appareils.
- Lot 4 (migrations 5 et 6) : profil (`accounts.avatar`, descripteur sans image ; `status_text` et `status_until`, **en clair**, visibles des amis non bloqués seulement) ; clés de messagerie publiques des desktops (`msg_keys`, TKK1 signées) ; boîte aux lettres (`mailbox` : expéditeur, appareils, `msg_id`, dates et une enveloppe TKM1 **chiffrée** par appareil destinataire ; ni le contenu ni le type du message) ; partages (`shares`, `share_chunks` : expéditeur, destinataire, taille, nombre de morceaux, dates et morceaux **chiffrés** ; la clé du fichier ne passe que dans un message scellé) ; salles (`rooms`, `room_members` : propriétaire, membres, dates). L'activité (`coding`, `dnd`…) reste en mémoire, comme la présence ; les trames des salles ne sont jamais écrites.
- `tekconnect_caddy_data` : certificats et clé du compte ACME. `tekconnect_caddy_config` : configuration automatique de Caddy.
- `deploy/backups/` (hôte) : sauvegardes chiffrées `tekconnect-<date>.db.age`, dossier 2750 appartenant à 65532, groupe de l'utilisateur de l'hôte (setgid), fichiers 0640 : lisibles sans `sudo`, et chiffrés par `age` de toute façon.
- Pas de journal d'accès Caddy. Journal du serveur : méthode, route modèle, statut, durée ; ni IP, ni URL brute, ni en-têtes, ni corps.

## Conservation et suppression (RGPD)

- Purge automatique du serveur : défis et associations expirés, sessions finies (le jeton d'accès expiré d'un téléphone : après un jour), nonces de preuve après 6 min, familles de renouvellement d'un téléphone inactif au-delà du délai du compte ou closes depuis 30 jours, jetons de renouvellement dépensés depuis 30 jours, notifications de plus de 30 jours, invitations mortes et téléphones révoqués depuis plus de 30 jours.
- Purge du Lot 4, à la même minute (horloge injectée dans les tests) : élément de boîte aux lettres après **14 jours** (sinon dès l'accusé `POST /v1/mailbox/ack`) ; boîte et clés d'un desktop révoqué (effacées dès la révocation, et la purge rattrape le reste) ; clé de messagerie **15 jours** après son `not_after` ; partage après **7 jours** (sinon dès la suppression par le destinataire), téléversement abandonné après **24 h** ; salle inutilisée depuis **12 h**. Un texte de statut échu n'est plus montré (filtré à la lecture). Retirer ou bloquer un ami efface aussitôt la boîte entre les deux comptes, leurs partages, les appartenances croisées aux salles et les notifications `message`, `share` et `room` qui les nomment.
- **Suppression par l'utilisateur** : « Supprimer mon compte » efface en cascade comptes, appareils, amitiés, invitations, journal et copies, et avec le Lot 4 profil, clés de messagerie, boîte aux lettres dans les deux sens, partages et leurs morceaux, salles possédées et appartenances ; ses connexions de salle sont fermées ; puis le WAL est compacté (`secure_delete` écrase les pages libérées).
- **Dans les sauvegardes** : la donnée reste dans les sauvegardes chiffrées jusqu'à leur rotation, soit 14 jours au plus (`BACKUP_KEEP_DAYS`). Dis-le aux personnes qui demandent la suppression. Pour une suppression immédiate : supprime aussi les `backups/*.age` concernés et leurs copies hors du VPS.
- **Utilisateur qui a perdu son ordinateur** : trouve son compte par l'empreinte de sa clé ou son `account_id`, arrête `tekconnect`, puis dans un conteneur éphémère : `PRAGMA foreign_keys=ON; DELETE FROM accounts WHERE id='<account_id>'; PRAGMA wal_checkpoint(TRUNCATE);` sur `/data/tekconnect.db` (volume `tekconnect_data`), et relance. La cascade efface tout ce qui lui appartient.
- **Tout effacer** : `tekboard-server uninstall --purge` (volumes), puis supprime `deploy/backups/` à la main.
- L'hébergeur voit les IP et les horaires au niveau réseau : rien ici ne peut l'empêcher.

## Sauvegardes et restauration

- La clé `age` : l'installation génère la paire hors de `deploy/` (`~/.config/tekboard-server/`) et refuse de la placer dans `deploy/` ou à côté des sauvegardes. La clé publique seule est dans `.env`. Garde la privée hors du VPS, avec une copie hors ligne : sans elle, les sauvegardes sont perdues.
- `tekboard-server backup` relance le service `backup`, qui sauvegarde au démarrage, et attend le fichier. Copie `deploy/backups/` hors du VPS régulièrement.
- `tekboard-server restore FICHIER --key CLE` : confirmation, déchiffrement dans un dossier temporaire 0700 (effacé ensuite), arrêt de `tekconnect` et `backup`, `PRAGMA integrity_check` puis remplacement de la base dans le volume (via un conteneur éphémère, sans réseau), relance et test de santé. Si la sauvegarde est corrompue, la base actuelle reste intacte.
- Une restauration ramène le serveur dans le passé : les copies Mobile Sync plus récentes manquent, et les téléphones refusent une version plus ancienne que la dernière vue. Une synchronisation depuis l'ordinateur règle cela.

## Mises à jour et retour arrière

- Chaque version a un tag `tekconnect-server:v<version>-<empreinte des sources>` (ou `-pre<empreinte du binaire>` avec `--prebuilt`) ; `deploy/.release` garde le courant et le précédent.
- `tekboard-server update` : `git pull --ff-only` (si c'est un clone), sauvegarde, reconstruction, relance, test de santé. En cas d'échec de santé, retour automatique au tag précédent. Les migrations de la base ne se défont pas : une ancienne version peut refuser une base migrée, d'où la sauvegarde préalable ; `restore` ramène l'état d'avant.
- `tekboard-server rollback` échange le courant et le précédent.
- La page du téléphone change à chaque version (`mobile/shell.lock.json`) : mets à jour TekBoard sur l'ordinateur en même temps, sinon « Tester la page servie » signale une différence.
- Sur un petit VPS : `--prebuilt` (install ou update) copie un binaire déjà compilé au lieu de lancer `cargo`.

## Durcissement conseillé, non appliqué automatiquement

Les scripts ne touchent ni au pare-feu, ni à SSH, ni aux paquets du système. À faire toi-même :

- SSH par clé seulement (`PasswordAuthentication no`, `PermitRootLogin no`).
- Pare-feu : n'ouvre que 22, 80, 443/tcp et 443/udp. Docker publie ses ports en contournant `ufw` ; ici seul Caddy publie.
- Mises à jour de sécurité automatiques (`unattended-upgrades`).
- Copie hors du VPS de `deploy/backups/`, et épingle les images par empreinte (`@sha256:…`) une fois testées.
- Surveille `tekboard-server doctor` (par exemple depuis un `cron` qui t'envoie un courriel en cas de code de sortie non nul).

## Limites

- **Un seul nœud**, SQLite, pas de haute disponibilité ni de fédération : un serveur officiel et des serveurs personnels existent côte à côte, sans se parler.
- Sans fédération, un compte n'existe que sur le serveur où il a été créé.
- Un déni de service volumétrique se traite chez l'hébergeur.

## Risques résiduels

Ils sont détaillés dans [`THREAT-MODEL.md`](../alpha/THREAT-MODEL.md) ; à retenir :

- **Pas de chiffrement de bout en bout pour tout.** Les copies Mobile Sync, les messages (TKM1), les fichiers partagés et les trames des salles (TKR1) sont chiffrés de bout en bout. La **présence**, l'**activité**, l'**avatar**, le **texte de statut** et le **graphe social** (amis, invitations, horaires, qui écrit à qui et quand, tailles, appartenance aux salles) sont traités en clair par le serveur.
- Le serveur peut retenir ou supprimer des messages et des partages ; il ne peut ni les lire ni les forger pour un desktop qui vérifie le journal des appareils depuis l'empreinte épinglée. Il contrôle la signature d'une clé de messagerie avec la clé de l'appareil de la session, mais ce n'est qu'une ceinture : la confiance vient du journal.
- Salles (canal Dev) : un membre peut inonder l'hôte jusqu'à la limite de débit, et l'hôte voit tout ce que lui envoient les membres.
- Un serveur compromis peut servir une page de téléphone piégée qui exfiltre la clé des copies : « Tester la page servie » ne le voit que s'il sert la même page au desktop.
- Un serveur peut retenir une copie ou montrer des vues divergentes du journal des appareils.
- Sessions des téléphones (`POST /v1/session/refresh`, migration 4) : jeton d'accès de 15 min, jeton de renouvellement en rotation lié à une clé non extractible du téléphone, fin après 30, 90 ou 180 jours sans usage (90 par défaut, réglé dans TekBoard › Phone). Un téléphone perdu et non révoqué lit les copies jusque-là : révoque-le. Une réutilisation de jeton révoque la session et apparaît dans les notifications (`device_reuse`). Détails dans [`TEKCONNECT.md`](../alpha/TEKCONNECT.md).
- Le renouvellement exige une horloge à ± 2 minutes sur le téléphone (corrigée une fois depuis l'en-tête `Date` du serveur) : garde l'heure du VPS synchronisée (NTP).
- Les sauvegardes gardent 14 jours des données supprimées.

## Ce qui n'a pas été testé

- Sur un vrai VPS : l'obtention du certificat réel (ACME, ports 80/443 ouverts, DNS), HTTP/3 (UDP 443), le `email` global du Caddyfile avec Let's Encrypt, et la mise à jour avec `git pull` (le test local n'était pas un clone git). Le reste a été joué en local : installation, healthchecks, WebSocket à travers Caddy (101, en HTTP/1.1 : un client HTTP/2 reçoit 400), `restore`, `rollback`, retour automatique, droits de `/data` et de `backups/`. Compiler Rust dans Docker n'a pas été essayé (binaire `--prebuilt`).
- Mesures locales : images `tekconnect-server` 45 Mo, `tekconnect-backup` 27 Mo, `caddy` 83 Mo ; au repos, serveur 2 Mio, sauvegarde 1 Mio, Caddy 14 Mio.
- Options de test : `TEKCONNECT_HTTP_PORT` et `TEKCONNECT_HTTPS_PORT` (`deploy/.env`, 80 et 443 par défaut) ne servent qu'à un essai local ; `alt-svc` annonce toujours 443 pour HTTP/3.
- Les versions exactes des images de base (`caddy:2.10-alpine`, `rust:1-bookworm`, `node:24-bookworm-slim`, `debian:bookworm-slim`, `distroless/cc-debian12:nonroot`, `alpine:3.21`) : à épingler.
- Sous charge réelle.
