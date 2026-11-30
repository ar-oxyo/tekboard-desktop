# Déployer TekConnect Cloud (alpha privée)

Ce dossier contient la pile Docker du serveur : `compose.yaml`, `Caddyfile`, `Dockerfile` (page du téléphone, serveur, image finale), `backup/` (sauvegardes chiffrées) et `.env.example`. On ne le lance normalement pas à la main.

- **Installer et administrer** : [`server/INSTALL.md`](../server/INSTALL.md) (une page) ; le script `server/install.sh` génère `deploy/.env`, la clé des sauvegardes, l'image et démarre, puis `server/tekboard-server` administre.
- **Tout le reste** (architecture, variables, volumes, conservation et suppression des données, sauvegardes, mises à jour, durcissement, limites, ce qui n'a pas été testé) : [`docs/server/TECHNICAL.md`](../docs/server/TECHNICAL.md).
- **Menaces et risques résiduels** : [`docs/alpha/THREAT-MODEL.md`](../docs/alpha/THREAT-MODEL.md).

Le seul fichier de configuration privé est `deploy/.env` (0600, jamais versionné). Ne lance jamais cette pile sur la machine de développement.
