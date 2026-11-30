<p align="center"><img src="public/tekboard.svg" width="96" alt="" /></p>

<h1 align="center">TekBoard</h1>

<p align="center">L'espace de travail de l'étudiant Epitech, sur Linux.<br/>Projets, rendus, planning, école, projets HUB et entraide, au même endroit.</p>

<p align="center"><a href="https://github.com/ar-oxyo/tekboard-desktop/releases/latest"><b>Télécharger la dernière version</b></a> · <a href="docs/GUIDE.md">Guide</a> · <a href="CHANGELOG.md">Nouveautés</a></p>

> **Projet personnel, non officiel.** TekBoard est développé seul par Thibault Eininger, étudiant à Epitech. Il n'est ni produit, ni validé, ni soutenu par Epitech. « Epitech », « MY Epitech » et les noms des modules appartiennent à leurs propriétaires ; TekBoard lit seulement, avec ton accord, les données de ton propre compte.

![Aujourd'hui, en Riso sombre](docs/screenshots/today.png)

## Pour qui, pour quoi

Pour les étudiants Epitech qui veulent voir en un coup d'œil ce qui compte aujourd'hui, et travailler sans jongler entre dix outils.

- **Aujourd'hui** : ce qu'il faut faire maintenant, le logtime, les crédits, le prochain rendu.
- **Projets** : tous tes dépôts, leur état git et leurs rendus ; un rendu passé clôt le projet au lieu de le laisser « en retard ».
- **Projet HUB** : de l'idée à la présentation, avec jalons, tâches, ressources, journal, équipe et estimation de crédits.
- **Planning** : tes sessions de travail placées avec des pauses autour des cours, planifiables en groupe, agendas Student et AER réunis.
- **École** : MY Epitech en un bouton, logtime, simulateur de crédits, Skill Tree, sujets.
- **Artix** : un assistant qui organise, décompose et dessine sur les tableaux blancs, avec Claude Code, OpenRouter ou une IA locale, ou sans IA.
- **Labo et Connect** : Playground C, Arena, tableaux blancs, et TekSpace pour travailler à plusieurs sur le même réseau.

Le **mode allégé** et la **taille de l'interface** (Réglages → Apparence) adaptent TekBoard à ta façon de travailler. Tout reste sur ton ordinateur : pas de compte, pas de serveur, pas de télémétrie.

![Les ambiances : Riso, Sauge, Ardoise, Prune et Sumi, en clair et en sombre](docs/screenshots/ambiances.png)

| | |
| --- | --- |
| ![Projet HUB](docs/screenshots/hub.png) | ![Planning](docs/screenshots/planning.png) |
| ![Projets](docs/screenshots/projects.png) | ![TekSpace](docs/screenshots/space.png) |

## Installer

```sh
curl -fsSL https://raw.githubusercontent.com/ar-oxyo/tekboard-desktop/main/install.sh | bash
```

Le script installe TekBoard (`.deb` sur Ubuntu/Debian, AppImage ailleurs) après avoir vérifié son empreinte, propose les outils utiles un par un et se relance sans risque. Installation à la main, systèmes compatibles et options : [guide d'installation](docs/GUIDE.md#installation).

## Lancer

Depuis le menu des applications, ou `tekboard` dans un terminal. Un court assistant te guide au premier lancement : langue et ambiance, outils, MY Epitech, dossiers de projets, IA. Chaque étape se passe.

## Documentation

- [Guide](docs/GUIDE.md) : prérequis, Connect, GitHub, IA, mises à jour, problèmes fréquents, tes données.
- [Architecture](docs/ARCHITECTURE.md) : modules, frontière de confiance, choix techniques.
- [Développer](docs/GUIDE.md#développer) : compiler, lancer les tests, publier une version.
- [Nouveautés](CHANGELOG.md) · [Sécurité](SECURITY.md)

## Alpha privée TekConnect Cloud

> Branche `alpha/tekconnect-cloud`, locale, jamais publiée. Rien n'est déployé et les builds normaux de TekBoard n'en contiennent rien : tout est derrière la feature cargo `cloud`.

**Ce que c'est.** Deux services facultatifs, sur un serveur à toi :
- **TekConnect** : un compte sans mot de passe (une clé Ed25519 de l'ordinateur, plus un kit de récupération montré une fois), des amis, la présence en direct, des invitations par lien vérifiées par l'empreinte de l'invitant.
- **Mobile Sync** : une copie de ton agenda, de tes projets, de tes tâches et de quelques stats, lisible sur ton téléphone dans une page web en lecture seule (`mobile/`, servie sous `/m/`). Chaque catégorie est désactivée par défaut.

**Ce qui est chiffré.** Les copies sont chiffrées sur l'ordinateur (AES-256-GCM, catégorie et version authentifiées) avec une clé de données K qui ne quitte que tes appareils. Le téléphone reçoit K à l'association (QR à usage unique, échange ECDH, code à 6 chiffres à comparer), et après chaque révocation K change et n'est renvoyée qu'aux appareils inscrits dans le journal des appareils, signé par tes ordinateurs. Un garde de sortie refuse tout envoi qui contiendrait ton jeton MY Epitech, ton lien d'agenda, un cookie ou un chemin local.

**Ce que le serveur voit.** Les clés publiques et les empreintes, ton nom affiché et ceux de tes appareils, qui est ami avec qui, les invitations et leur aperçu, ta présence et tes horaires de connexion, et pour Mobile Sync : quelles catégories existent, leur taille, leur version et leurs dates. Jamais le contenu des copies ni K. L'hébergeur voit en plus les adresses IP. Détails : [architecture](docs/alpha/TEKCONNECT.md), [modèle de menaces](docs/alpha/THREAT-MODEL.md).

**L'essayer sur cet ordinateur** (sans Docker, rien ne sort de la machine) :

```sh
cd mobile && npm ci && npm run build && cd ..                               # la page du téléphone
cd server && TEKCONNECT_SHELL_DIR=../mobile/dist cargo run --release        # 127.0.0.1:8787
./scripts/tauri.sh dev --features cloud                                     # dans un autre terminal
```

Puis Réglages › Confidentialité › TekConnect, serveur `http://127.0.0.1:8787` (le `http` n'est accepté que vers cet ordinateur), « Créer mon compte ». Pour voir le téléphone sans téléphone : « Associer un téléphone », copie le lien du QR et ouvre-le dans un navigateur de cet ordinateur (un vrai téléphone ne joint pas `127.0.0.1`, et WebCrypto exige `https` ailleurs). Le test de bout en bout rejoue tout le parcours contre le binaire : `TEKCONNECT_E2E=http://127.0.0.1:8787 TEKCONNECT_E2E_DB=server/data/tekconnect.db ./scripts/tauri.sh cargo test --features cloud --lib cloud::e2e -- --ignored --nocapture`. Pour la page du téléphone seule, avec des données de démonstration : `cd mobile && npx vite` puis `http://localhost:1451/m/?demo=1`.

**Avant un vrai déploiement** (voir [deploy/DEPLOY.md](deploy/DEPLOY.md)) :
- construire et lancer au moins une fois l'image Docker et le Compose (jamais fait ici), épingler les images de base par empreinte ;
- obtenir un vrai certificat, tester le WebSocket de présence à travers Caddy, les sauvegardes `age` et une restauration ;
- tester l'association sur de vrais téléphones (iOS Safari, Android Chrome), et l'installation de la page sur l'écran d'accueil ;
- relire le risque principal accepté pour l'alpha : un serveur compromis peut servir une page de téléphone piégée qui vole K. « Tester la page servie », dans Réglages, compare la page servie avec celle de ta version de TekBoard, mais seulement au moment où tu le demandes ;
- décider d'une politique de rétention et d'une adresse de contact pour les demandes de suppression.

## English

TekBoard is an independent personal project by an Epitech student, not affiliated with or endorsed by Epitech. It is a local-first desktop workspace for Epitech students on Linux: repositories and hand-ins, planning, MY Epitech sync (Student and AER accounts), a credits simulator, HUB projects, whiteboards, peer collaboration on the local network, and Artix, an AI assistant working through controlled tools (Claude Code, OpenRouter, Ollama, or no AI). Install it with the command above or from the [latest release](https://github.com/ar-oxyo/tekboard-desktop/releases/latest); the interface can be switched to English.

## Licence

[GPL-3.0](LICENSE) © 2026 Thibault Eininger.
