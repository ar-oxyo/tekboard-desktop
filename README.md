<p align="center"><img src="public/tekboard.svg" width="96" alt="" /></p>

<h1 align="center">TekBoard</h1>

<p align="center">L'espace de travail de l'étudiant Epitech, sur Linux (Windows en aperçu).<br/>Projets, rendus, planning, école, projets HUB et entraide, au même endroit.</p>

<p align="center"><a href="https://github.com/ar-oxyo/tekboard-desktop/releases/latest"><b>Télécharger la dernière version</b></a> · <a href="docs/GUIDE.md">Guide</a> · <a href="CHANGELOG.md">Nouveautés</a></p>

> **Projet personnel, non officiel.** TekBoard est développé seul par Thibault Eininger, étudiant à Epitech. Il n'est ni produit, ni validé, ni soutenu par Epitech. « Epitech », « MY Epitech » et les noms des modules appartiennent à leurs propriétaires ; TekBoard lit seulement, avec ton accord, les données de ton propre compte.

![Aujourd'hui, en Riso sombre](docs/screenshots/today.png)

## Pour qui, pour quoi

Pour les étudiants Epitech qui veulent voir en un coup d'œil ce qui compte aujourd'hui, et travailler sans jongler entre dix outils.

- **Aujourd'hui** : ce qu'il faut faire maintenant, le logtime, les crédits, le prochain rendu, et les jalons de tes projets HUB.
- **Projets** : tous tes dépôts, leur état git et leurs rendus. Tu choisis leur statut en un clic (à commencer, en développement, en pause, review finale, terminé) ; l'avancement affiché est le tien, ou celui de tes tâches et jalons, jamais déduit du temps passé. Un rendu passé clôt le projet au lieu de le laisser « en retard ».
- **HUB** : une section à part (Ctrl+3) pour aller de l'idée au projet. Tes **idées** se notent en un geste et se relient sur une **constellation** ; une idée devient un projet avec son **espace** (couverture, maturité, ADN, frise, jalons, tâches et sous-tâches, tableaux, équipe) et son **Pitch Studio** (pitch de 30 s chronométré, répétition avec prompteur, dossier en Markdown ou PDF).
- **Planning** : tes sessions de travail placées avec des pauses autour des cours, planifiables en groupe, agendas Student et AER réunis. Ton **agenda par abonnement** (lien ICS) apporte salles, horaires déplacés et annulations même quand la session MY Epitech a expiré.
- **École et Stats** : MY Epitech en un bouton, logtime, simulateur de crédits, Skill Tree, sujets, et un Parcours qui range tes notes par module sans rien inventer.
- **Artix** : un assistant qui organise, décompose et dessine sur les tableaux blancs, avec Claude Code, OpenRouter ou une IA locale, ou sans IA.
- **Labo et Connect** : Playground C, Arena, tableaux blancs ; **TekShare** pour envoyer un fichier, une capture ou un modèle à un appareil appairé ; **TekSpace**, un campus en pixel art pour travailler à plusieurs sur le même réseau (signes, minuteur focus partagé, invitations aux absents).
- **Windows (aperçu)** : TekBoard se construit pour Windows, sans les fonctions qui demandent un bac à sable Linux (agents d'Artix, moulinette, Playground, Arena). Il n'a pas encore été essayé sur un vrai PC Windows.

Le **mode allégé** et la **taille de l'interface** (Réglages → Apparence) adaptent TekBoard à ta façon de travailler. Tout reste sur ton ordinateur : pas de compte, pas de serveur, pas de télémétrie.

![Les ambiances : Riso, Sauge, Ardoise, Prune et Sumi, en clair et en sombre](docs/screenshots/ambiances.png)

| | |
| --- | --- |
| ![Projet HUB](docs/screenshots/hub.png) | ![Planning](docs/screenshots/planning.png) |
| ![Projets](docs/screenshots/projects.png) | ![TekSpace](docs/screenshots/space.png) |

## Sécurité

TekBoard garde tes données sur ton ordinateur et ne fait rien dans ton dos. Voici ce qui est en place, et aussi ce qui ne l'est pas : aucun logiciel n'est sûr à 100 %, TekBoard réduit les risques sans les supprimer. Pour signaler une faille : [SECURITY.md](SECURITY.md).

**Ce que TekBoard fait**

- **Local d'abord.** Pas de compte TekBoard, pas de serveur TekBoard, pas de télémétrie ni de statistiques d'usage. TekBoard ne se connecte qu'aux services que tu utilises (MY Epitech, ton agenda par abonnement, ton fournisseur d'IA, GitHub, Spotify) et, une fois par jour, à GitHub pour chercher une mise à jour (désactivable dans les Réglages). Les mises à jour sont signées et refusées si la signature ne correspond pas.
- **Fichiers à toi seul.** Sous Linux, les dossiers de données et de cache sont en `0700` (toi seul y entres) et les secrets en `0600`. Les secrets (clés d'API, lien d'agenda, jeton Spotify) vivent dans `secrets.json`, jamais dans les réglages, les sauvegardes ou les journaux, et les messages d'erreur en sont nettoyés.
- **MY Epitech.** Tu te connectes sur le vrai site, dans une fenêtre à part qui n'a accès à aucune commande de TekBoard : TekBoard ne voit jamais ton mot de passe. Le jeton reste en mémoire et disparaît à la fermeture. La synchronisation ne fait que lire ton propre compte (requêtes GET espacées) ; elle n'écrit jamais rien sur MY Epitech.
- **Lien d'agenda (ICS).** Ce lien ouvre ton emploi du temps à qui le possède : TekBoard le traite comme un mot de passe. Il est rangé avec les secrets, la fenêtre n'en montre que le site et une fin masquée, et il ne va ni en base, ni dans les sauvegardes, ni dans les journaux, ni à Artix. Seul `https` est accepté.
- **Connect, TekShare et TekSpace.** Désactivé par défaut, limité au réseau local (pas d'ouverture sur Internet, pas d'UPnP). Les appareils se reconnaissent par TLS mutuel, après un code à 6 chiffres comparé des deux côtés, puis par l'empreinte épinglée de leur certificat. Rien de reçu ne s'exécute. Un envoi TekShare arrive en quarantaine, est vérifié (taille, SHA-256) et attend que tu choisisses où le ranger ; l'extraction refuse les chemins absolus, les `..`, les liens et les archives suspectes, et un envoi contenant un secret ou un fichier sensible est bloqué au départ. Les invitations TekSpace ne contiennent que des noms et l'empreinte publique de l'hôte.
- **Artix.** Les commandes que lancent ses agents tournent dans un bac à sable (bubblewrap) sans réseau, et jamais sans lui. Artix lit tes données TekBoard ; ses petites actions (créer une tâche, retenir un souvenir) sont notées dans un journal et annulables ; ce qui supprime, change beaucoup de choses d'un coup ou écrit dans tes fichiers attend ton clic. Dans le HUB, ses suggestions ne reçoivent que des textes nettoyés (sans chemin, adresse ni clé) et rien n'est enregistré sans ton accord.
- **Windows.** Sans bac à sable disponible, les agents d'Artix, la moulinette, le Playground et l'Arena y sont désactivés plutôt que lancés sans isolation. Les fichiers sont protégés par les droits de ton profil Windows.

**Ce que TekBoard ne protège pas**

- Un logiciel malveillant qui tourne déjà sous ton compte : il lit ce que tu peux lire, y compris `secrets.json` et la session MY Epitech.
- Un compte de l'ordinateur partagé avec quelqu'un d'autre, ou une session laissée ouverte : les droits `0700`/`0600` protègent des autres comptes, pas du tien.
- Un ordinateur volé dont le disque n'est pas chiffré : les secrets sont des fichiers ordinaires. Active le chiffrement du disque.
- Ce que tu envoies toi-même : un fichier partagé avec TekShare, ou un texte confié à un fournisseur d'IA en ligne (Claude, OpenRouter), suit ensuite les règles de celui qui le reçoit. Avec une IA locale (Ollama), rien ne sort de ta machine.
- Un appareil que tu as appairé et qui te veut du mal : il ne peut rien exécuter chez toi, mais il peut t'envoyer n'importe quel fichier. N'appaire que des gens que tu connais.
- Les services tiers eux-mêmes (MY Epitech, Microsoft, GitHub, Spotify, ton fournisseur d'IA).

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

## Alpha privée : actions MY Epitech (branche `alpha/my-write-access`)

Cette branche, locale et non publiée, teste une seule écriture : t'inscrire à une séance MY Epitech, ou t'en désinscrire, depuis TekBoard. Rien de cela n'existe dans les versions publiées.

- **Absente par défaut.** Le code n'est compilé qu'avec la fonction Cargo `my-write` (`./scripts/tauri.sh cargo build --features my-write`). Une fois compilé, le réglage « Expérimental : actions MY » reste désactivé jusqu'à ce que tu l'actives, dans l'onglet « Inscriptions (expérimental) » de MY Epitech.
- **À blanc par défaut.** Chaque action montre d'abord un aperçu : la séance, les conséquences et la requête exacte, jeton masqué. Sans « Envoi réel pendant cette session », rien ne part. Cet envoi réel se désarme quand tu quittes TekBoard ou quand ta session MY Epitech change.
- **Une action à la fois, toujours confirmée.** L'aperçu porte un code à usage unique valable 60 secondes ; l'envoi n'a lieu qu'après la fenêtre de confirmation, une fois toutes les 5 secondes au plus, sans lot. Ensuite TekBoard relit l'état sur le site et ne dit « fait » que si la relecture le confirme.
- **Les règles restent celles du site.** Places, délais, prérequis et examens sont vérifiés par MY Epitech, et son refus s'affiche tel quel. Les séances à créneaux restent sur le site.
- **Ta session ne sort pas.** Le jeton reste en mémoire ; il n'apparaît ni dans les journaux, ni dans les erreurs, ni dans l'aperçu, ni chez Artix, qui n'a aucun outil d'écriture.

Ce n'est pas un usage prévu par l'école : aucun accès officiel n'existe pour un client tiers, et l'API peut changer sans préavis. Vérifie le règlement de ton école avant d'activer l'envoi réel. Étude complète : [docs/alpha/MY-WRITE.md](docs/alpha/MY-WRITE.md) ; suivi : [docs/alpha/SUIVI.md](docs/alpha/SUIVI.md).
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

TekBoard is an independent personal project by an Epitech student, not affiliated with or endorsed by Epitech. It is a local-first desktop workspace for Epitech students on Linux (Windows as a preview): repositories and hand-ins with your own statuses, planning with your agenda's ICS subscription, MY Epitech sync (Student and AER accounts), a credits simulator, HUB (ideas, a constellation map, project spaces, a Pitch Studio), whiteboards, TekShare and TekSpace for working with peers on the local network, and Artix, an AI assistant working through controlled tools (Claude Code, OpenRouter, Ollama, or no AI). No account, no telemetry; see the Sécurité section above for what is protected and what is not. Install it with the command above or from the [latest release](https://github.com/ar-oxyo/tekboard-desktop/releases/latest); the interface can be switched to English.

## Licence

[GPL-3.0](LICENSE) © 2026 Thibault Eininger.
