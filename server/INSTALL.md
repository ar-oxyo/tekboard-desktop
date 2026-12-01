# Installer TekBoard Server sur un VPS

TekBoard fonctionne sans serveur. Celui-ci ajoute TekConnect (amis, présence, invitations) et la copie chiffrée pour le téléphone. Même installation pour le serveur officiel et pour le tien : seule la configuration change.

## Il te faut

- Un VPS Linux (Debian 12 ou Ubuntu 24.04 conviennent), 1 Go de RAM, 5 Go de disque, processeur x86_64 ou arm64.
- Docker avec Compose v2, `openssl`, `curl` et `age` (pour les sauvegardes). Le script **n'installe rien** : s'il manque quelque chose, il affiche la commande à lancer toi-même.
- Les ports 80 et 443 libres, et ouverts chez ton hébergeur. Le script ne touche jamais au pare-feu ni à SSH. (Pour un simple essai local à côté d'un autre service : `TEKCONNECT_HTTP_PORT=18080 TEKCONNECT_HTTPS_PORT=18443 server/install.sh …` avec un domaine en `.localhost` ; les ports sont notés dans `deploy/.env`. Un vrai certificat exige les ports 80 et 443.)
- Un nom de domaine dont l'enregistrement **A** (et **AAAA** en IPv6) pointe vers le VPS, déjà propagé : sans lui, pas de certificat.
- Une adresse de contact (certificat, demandes de suppression de données).

## Installer

```sh
git clone <dépôt TekBoard> tekboard && cd tekboard
server/install.sh --dry-run     # pour voir ce qui sera fait, sans rien modifier
server/install.sh
```

Le script pose quelques questions (domaine, contact, officiel ou personnel), génère `deploy/.env` et la clé des sauvegardes, construit l'image, démarre, puis teste `https://<domaine>/`. Tu peux le relancer : il n'écrase rien.

- **Clé des sauvegardes.** Il crée une clé `age` dans `~/.config/tekboard-server/backup-age.key`. C'est la **clé privée** : sans elle, aucune sauvegarde ne se relit. Copie-la sur ton ordinateur et dans ton gestionnaire de mots de passe, jamais dans le dossier des sauvegardes. Le serveur n'a besoin que de la clé publique (dans `deploy/.env`) ; tu peux retirer la privée du VPS (`shred -u`), tu la ramèneras pour restaurer.
- **Petit VPS (moins de 2 Go).** Compiler Rust y est trop lourd : compile le binaire ailleurs (Linux, même architecture) et passe-le avec `server/install.sh --prebuilt chemin/tekconnect-server`.

## Brancher TekBoard

À la fin, le script affiche l'adresse et l'empreinte de la page du téléphone. Dans TekBoard : Réglages > Confidentialité > TekConnect, saisis `https://<domaine>`, « Créer mon compte » (garde le kit de récupération), puis « Tester la page servie » : elle doit être conforme.

## Administrer

```sh
server/tekboard-server status            # état, version, dernière sauvegarde
server/tekboard-server logs -f           # journaux
server/tekboard-server doctor            # DNS, certificat, santé, disque, sauvegarde
server/tekboard-server backup            # sauvegarde chiffrée tout de suite
server/tekboard-server update            # git pull, reconstruction ; retour automatique si ça échoue
server/tekboard-server rollback          # revient à la version précédente
server/tekboard-server restore FICHIER --key CLE_PRIVEE
server/tekboard-server uninstall         # retire conteneurs et images, garde les données
server/tekboard-server uninstall --purge # efface aussi les données (il faut taper le domaine)
```

Les sauvegardes sont dans `deploy/backups/` (une par jour, 14 jours gardés ; dossier à l'identifiant 65532, groupe de ton utilisateur, lisible sans `sudo`). L'installation prépare ce dossier toute seule, via Docker (pas de `sudo`). Une mise à jour supprime les images plus anciennes que la version précédente. Copie ce dossier hors du VPS de temps en temps.

## En cas de problème

1. `server/tekboard-server doctor` dit ce qui ne va pas.
2. Le certificat n'arrive pas : le DNS ne pointe pas encore vers le VPS, ou le port 80 est fermé. Attends la propagation, puis `server/tekboard-server restart`.
3. Une mise à jour casse quelque chose : `server/tekboard-server rollback`. Si la base a changé de forme, `restore` d'une sauvegarde.
4. Tout reste en erreur : `server/tekboard-server logs`, puis ouvre un ticket sans y coller de clé.

Détails, limites et risques : [`docs/server/TECHNICAL.md`](../docs/server/TECHNICAL.md). Le serveur voit la présence et le graphe d'amis (rien n'y est chiffré de bout en bout) : lis le [modèle de menaces](../docs/alpha/THREAT-MODEL.md) avant d'héberger d'autres personnes.
