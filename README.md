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

- **Local d'abord.** Pas de compte TekBoard, pas de serveur TekBoard imposé (TekConnect et Mobile Sync, dans TekBoard Dev seulement, sont facultatifs), pas de télémétrie ni de statistiques d'usage. TekBoard ne se connecte qu'aux services que tu utilises (MY Epitech, ton agenda par abonnement, ton fournisseur d'IA, GitHub, Spotify) et, une fois par jour, à GitHub pour chercher une mise à jour (désactivable dans les Réglages). Les mises à jour sont signées et refusées si la signature ne correspond pas.
- **Fichiers à toi seul.** Sous Linux, les dossiers de données et de cache sont en `0700` (toi seul y entres) et les secrets en `0600`. Les secrets (clés d'API, lien d'agenda, jeton Spotify) vivent dans `secrets.json`, jamais dans les réglages, les sauvegardes ou les journaux, et les messages d'erreur en sont nettoyés.
- **Le cookie MY, le lien ICS et les chemins ne quittent jamais ton ordinateur.** Ni vers un serveur TekBoard, ni vers Artix, ni dans une sauvegarde ou un journal.
- **MY Epitech.** Tu te connectes sur le vrai site, dans une fenêtre à part qui n'a accès à aucune commande de TekBoard : TekBoard ne voit jamais ton mot de passe. Le jeton reste en mémoire et disparaît à la fermeture. La synchronisation ne fait que lire ton propre compte (requêtes GET espacées) ; elle n'écrit jamais rien sur MY Epitech.
- **Lien d'agenda (ICS).** Ce lien ouvre ton emploi du temps à qui le possède : TekBoard le traite comme un mot de passe. Il est rangé avec les secrets, la fenêtre n'en montre que le site et une fin masquée, et il ne va ni en base, ni dans les sauvegardes, ni dans les journaux, ni à Artix. Seul `https` est accepté.
- **Connect, TekShare et TekSpace.** Désactivé par défaut, limité au réseau local (pas d'ouverture sur Internet, pas d'UPnP). Les appareils se reconnaissent par TLS mutuel, après un code à 6 chiffres comparé des deux côtés, puis par l'empreinte épinglée de leur certificat. Rien de reçu ne s'exécute. Un envoi TekShare arrive en quarantaine, est vérifié (taille, SHA-256) et attend que tu choisisses où le ranger ; l'extraction refuse les chemins absolus, les `..`, les liens et les archives suspectes, et un envoi contenant un secret ou un fichier sensible est bloqué au départ. Les invitations TekSpace ne contiennent que des noms et l'empreinte publique de l'hôte.
- **Artix.** Les commandes que lancent ses agents tournent dans un bac à sable (bubblewrap) sans réseau, et jamais sans lui. Artix lit tes données TekBoard ; ses petites actions (créer une tâche, retenir un souvenir) sont notées dans un journal et annulables ; ce qui supprime, change beaucoup de choses d'un coup ou écrit dans tes fichiers attend ton clic. Dans le HUB, ses suggestions ne reçoivent que des textes nettoyés (sans chemin, adresse ni clé) et rien n'est enregistré sans ton accord.
- **Windows.** Sans bac à sable disponible, les agents d'Artix, la moulinette, le Playground et l'Arena y sont désactivés plutôt que lancés sans isolation. Les fichiers sont protégés par les droits de ton profil Windows.
- **Les sessions du téléphone.** Un téléphone associé ne reste pas connecté pour toujours et n'est pas non plus déconnecté sans raison. Il reçoit un accès de 15 minutes, gardé en mémoire seulement, et un jeton de renouvellement à usage unique. Chaque renouvellement doit être signé par une clé du téléphone qui ne peut pas être extraite : voler le jeton ne suffit donc pas. Un jeton rejoué coupe toute la session et te prévient. Tu peux révoquer un téléphone à tout moment, et choisir au bout de combien d'inactivité (30, 90 ou 180 jours) il doit être réassocié.
- **Mobile Sync, de bout en bout.** Si tu l'actives, la copie de ton agenda, de tes projets, de tes tâches et de quelques stats est chiffrée sur ton ordinateur (AES-256-GCM) avant de partir. La clé ne quitte que tes appareils : le serveur ne lit jamais le contenu. Chaque catégorie est désactivée par défaut, et un garde de sortie refuse tout envoi qui contiendrait ton cookie MY, ton lien d'agenda, un jeton ou un chemin local.
- **Ce que voit un serveur TekConnect.** Un serveur (le tien ou celui d'un autre) voit des métadonnées : tes clés publiques, ton nom affiché et ceux de tes appareils, qui est ami avec qui (le graphe social), ta présence et tes heures de connexion, ainsi que, pour Mobile Sync, les catégories existantes, leur taille et leurs dates. Son hébergeur voit aussi les adresses IP. Il ne voit jamais le contenu des copies. Tout cela est facultatif et désactivé tant que tu ne crées pas de compte.
- **Requêtes MY transparentes.** Les actions qui écrivent sur MY Epitech n'existent que dans TekBoard Dev. Chacune montre d'abord un aperçu avec la requête exacte (jeton masqué) et n'est envoyée qu'après ta confirmation. Seule exception : une préinscription automatique, que tu autorises explicitement pour une activité donnée (révocable à tout moment) et qui ne part que si l'envoi réel est armé pour la session en cours ; tu es notifié du résultat. Chaque envoi est relu sur le site et inscrit dans un journal que tu peux consulter. Le cookie MY reste en mémoire, sur ton ordinateur.

**Ce que TekBoard ne protège pas**

- Un logiciel malveillant qui tourne déjà sous ton compte : il lit ce que tu peux lire, y compris `secrets.json` et la session MY Epitech.
- Un compte de l'ordinateur partagé avec quelqu'un d'autre, ou une session laissée ouverte : les droits `0700`/`0600` protègent des autres comptes, pas du tien.
- Un ordinateur volé dont le disque n'est pas chiffré : les secrets sont des fichiers ordinaires. Active le chiffrement du disque.
- Ce que tu envoies toi-même : un fichier partagé avec TekShare, ou un texte confié à un fournisseur d'IA en ligne (Claude, OpenRouter), suit ensuite les règles de celui qui le reçoit. Avec une IA locale (Ollama), rien ne sort de ta machine.
- Un appareil que tu as appairé et qui te veut du mal : il ne peut rien exécuter chez toi, mais il peut t'envoyer n'importe quel fichier. N'appaire que des gens que tu connais.
- Les services tiers eux-mêmes (MY Epitech, Microsoft, GitHub, Spotify, ton fournisseur d'IA).
- **Une page de téléphone servie par un serveur compromis.** Le chiffrement de bout en bout protège le contenu, mais la page du téléphone est servie par le serveur : s'il était piraté, il pourrait servir une page piégée qui volerait la clé. « Tester la page servie » (Phone › Avancé) compare cette page à celle de ta version de TekBoard, mais seulement quand tu le demandes. Choisis un serveur auquel tu fais confiance, ou héberge le tien.
- **Les métadonnées d'un serveur TekConnect** (qui est ami avec qui, quand tu es en ligne) : elles ne sont pas chiffrées, voir plus haut.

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
- [Développer avec Dev et Release](docs/WORKFLOW.md) · [Héberger un serveur](server/INSTALL.md)
- [Nouveautés](CHANGELOG.md) · [Sécurité](SECURITY.md)

## TekBoard et TekBoard Dev

Un seul code source, deux applications installables côte à côte. **TekBoard** est la version des étudiants : stable, mise à jour par releases signées. **TekBoard Dev** (icône en pointillés) sert à essayer des expériences sans toucher à tes données : ses dossiers, son identifiant et son réseau local sont séparés, et il ne se met jamais à jour. Une expérience passe de Dev à TekBoard seulement quand elle a été testée pour de vrai. Détails et critères : [docs/WORKFLOW.md](docs/WORKFLOW.md).

## Phone, TekConnect distant et inscriptions MY

Depuis la 1.6.0, ces fonctions sont dans TekBoard. Elles sont récentes : signale tout souci. Suivi : [docs/SUIVI-CONNECTED.md](docs/SUIVI-CONNECTED.md).

- **Phone et Mobile Sync**. Une copie chiffrée de bout en bout de ton agenda et de tes projets, lisible sur ton téléphone dans une page web en lecture seule. Serveur officiel `tekboard.eu`, ton propre serveur, ou rien du tout. Documentation : [docs/alpha/TEKCONNECT.md](docs/alpha/TEKCONNECT.md).
- **TekConnect distant**. Un compte sans mot de passe, des amis, la présence, des messages chiffrés de bout en bout, TekShare et TekSpace, à travers le serveur. Documentation : [docs/alpha/TEKCONNECT.md](docs/alpha/TEKCONNECT.md) et [modèle de menaces](docs/alpha/THREAT-MODEL.md).
- **Inscriptions et préinscriptions MY**. S'inscrire à une séance ou à un créneau, ou s'en désinscrire, depuis TekBoard ; une préinscription peut t'inscrire quand une place se libère, avec ton accord donné activité par activité. À blanc par défaut, une action à la fois, relue sur le site, avec un journal. Vérifie le règlement de ton école avant d'armer l'envoi réel. Documentation : [docs/alpha/MY-WRITE.md](docs/alpha/MY-WRITE.md).

TekSpace s'ouvre aussi en ligne, dans une salle relayée par le serveur (il voit qui est dans la salle, pas ce qui s'y dit). TekLive et l'invitation à un projet HUB restent sur le réseau local.

## Héberger un serveur TekBoard

TekBoard n'a besoin d'aucun serveur. Si tu veux TekConnect et Mobile Sync, tu peux héberger le tien sur un petit VPS Linux avec Docker.

- Un script pose quelques questions, génère la configuration, construit et teste le serveur ; `--dry-run` montre ce qu'il ferait sans rien modifier.
- Il n'installe rien à ta place et ne touche ni au pare-feu ni à SSH.
- Les sauvegardes sont chiffrées avec une clé que tu gardes toi-même.
- Le serveur officiel est `https://tekboard.eu` ; héberger le tien reste possible.
- Pas à pas : [server/INSTALL.md](server/INSTALL.md) ; technique et limites : [docs/server/TECHNICAL.md](docs/server/TECHNICAL.md).

## English

TekBoard is an independent personal project by an Epitech student, not affiliated with or endorsed by Epitech. It is a local-first desktop workspace for Epitech students on Linux (Windows as a preview): repositories and hand-ins with your own statuses, planning with your agenda's ICS subscription, MY Epitech sync (Student and AER accounts), a credits simulator, HUB (ideas, a constellation map, project spaces, a Pitch Studio), whiteboards, TekShare and TekSpace for working with peers on the local network, and Artix, an AI assistant working through controlled tools (Claude Code, OpenRouter, Ollama, or no AI). No account, no telemetry; see the Sécurité section above for what is protected and what is not. Install it with the command above or from the [latest release](https://github.com/ar-oxyo/tekboard-desktop/releases/latest); the interface can be switched to English.

Since 1.6.0 TekBoard includes a phone companion with end-to-end encrypted sync, remote TekConnect (friends, end-to-end encrypted messages, TekShare) through the official server `tekboard.eu` or your own (see `server/INSTALL.md`), and MY Epitech registrations. TekBoard Dev is a separate install where experiments live until they are tested. The Sécurité section is honest about limits, notably a compromised server serving a trapped phone page and the metadata a TekConnect server sees. See `docs/WORKFLOW.md`.

## Licence

[GPL-3.0](LICENSE) © 2026 Thibault Eininger.
