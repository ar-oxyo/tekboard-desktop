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

## Alpha privée : actions MY Epitech (branche `alpha/my-write-access`)

Cette branche, locale et non publiée, teste une seule écriture : t'inscrire à une séance MY Epitech, ou t'en désinscrire, depuis TekBoard. Rien de cela n'existe dans les versions publiées.

- **Absente par défaut.** Le code n'est compilé qu'avec la fonction Cargo `my-write` (`./scripts/tauri.sh cargo build --features my-write`). Une fois compilé, le réglage « Expérimental : actions MY » reste désactivé jusqu'à ce que tu l'actives, dans l'onglet « Inscriptions (expérimental) » de MY Epitech.
- **À blanc par défaut.** Chaque action montre d'abord un aperçu : la séance, les conséquences et la requête exacte, jeton masqué. Sans « Envoi réel pendant cette session », rien ne part. Cet envoi réel se désarme quand tu quittes TekBoard ou quand ta session MY Epitech change.
- **Une action à la fois, toujours confirmée.** L'aperçu porte un code à usage unique valable 60 secondes ; l'envoi n'a lieu qu'après la fenêtre de confirmation, une fois toutes les 5 secondes au plus, sans lot. Ensuite TekBoard relit l'état sur le site et ne dit « fait » que si la relecture le confirme.
- **Les règles restent celles du site.** Places, délais, prérequis et examens sont vérifiés par MY Epitech, et son refus s'affiche tel quel. Les séances à créneaux restent sur le site.
- **Ta session ne sort pas.** Le jeton reste en mémoire ; il n'apparaît ni dans les journaux, ni dans les erreurs, ni dans l'aperçu, ni chez Artix, qui n'a aucun outil d'écriture.

Ce n'est pas un usage prévu par l'école : aucun accès officiel n'existe pour un client tiers, et l'API peut changer sans préavis. Vérifie le règlement de ton école avant d'activer l'envoi réel. Étude complète : [docs/alpha/MY-WRITE.md](docs/alpha/MY-WRITE.md) ; suivi : [docs/alpha/SUIVI.md](docs/alpha/SUIVI.md).

## English

TekBoard is an independent personal project by an Epitech student, not affiliated with or endorsed by Epitech. It is a local-first desktop workspace for Epitech students on Linux: repositories and hand-ins, planning, MY Epitech sync (Student and AER accounts), a credits simulator, HUB projects, whiteboards, peer collaboration on the local network, and Artix, an AI assistant working through controlled tools (Claude Code, OpenRouter, Ollama, or no AI). Install it with the command above or from the [latest release](https://github.com/ar-oxyo/tekboard-desktop/releases/latest); the interface can be switched to English.

## Licence

[GPL-3.0](LICENSE) © 2026 Thibault Eininger.
