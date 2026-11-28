# Suivi : TekBoard « Next Evolution » (branche `feature/tekboard-evolution`)

Plan complet : `~/.claude/plans/sunny-jumping-lemon-of-438c06ec-107b-4abb-9fa8-3f764d137f25.md`.
Base : `main` 1.2.0 (3bcdc38). Pas de push ni de merge vers main sans accord explicite.

## Branches et worktrees (`.claude/worktrees/`)
| Worktree | Branche | Rôle |
|---|---|---|
| `evolution` | `feature/tekboard-evolution` | intégration stable (Lots 1 à 4) |
| `evo-<lot>` | `evo/<lot>` | lots stables en parallèle, fusionnés ici puis supprimés |
| `alpha-my` | `alpha/my-write-access` | Lot 5, local seulement |
| `alpha-cloud` | `alpha/tekconnect-cloud` | Lot 6, local seulement (créé après Lots 1 et 2) |

Garde-fou : `.git/hooks/pre-push` (local, hors Git) refuse toute ref `alpha/*`, et `branch.alpha/*.pushRemote = no-push`.
La copie principale (`redesign/tekboard-ui`), `experience-v2`, `productivity-hub` et `stash@{0}` ne sont pas touchés.
Migrations SQLite : chaque lot ajoute les siennes en fin de `db::MIGRATIONS` ; je les renumérote à la fusion.

## État des lots
- [x] 1a Agenda ICS (`evo/agenda`) : fusionné le 28/11 (migration `cal_feed_*` placée après `progress_pct`)
- [x] 1b Statuts, progression réelle, fluidité (`evo/daily`) : fusionné le 28/11
- [x] 1c Stats et TekShare (`evo/stats-share`) : fusionné le 28/11
- [ ] 2 HUB : passe 1 idées et constellation **fusionnée le 28/11** (migration `hub_*` placée après `cal_feed_*`) ; passe 2 espace projet, portfolio, tableaux, Pitch Studio **faite sur `evo/hub`**, à fusionner (migration `task_deps` / `hub_items.done_at` / étapes renommées, en fin de liste après `hub_*`)
- [ ] 3 TekSpace (`evo/space`)
- [x] 4 Windows (`evo/windows`) : fusionné le 28/11 ; CI Windows jamais lancée (push d'evolution sur accord), rien n'a encore tourné sur un vrai Windows (checklist dans `docs/WINDOWS.md`)
- [ ] 5 Alpha MY en écriture (`alpha/my-write-access`)
- [ ] 6 Alpha TekConnect Cloud (`alpha/tekconnect-cloud`)
- [ ] Finition : README Sécurité, ARCHITECTURE 1.3, CHANGELOG « Non publié », mémoires

## Décisions
- HUB devient une section (Ctrl+3) ; Réglages passe à Ctrl+, pour garder 9 raccourcis.
- Le lien ICS est un secret : `secrets.json`, jamais dans settings, sauvegardes, logs, Artix ou le serveur.
- Progression d'un projet = avancement manuel > tâches > jalons > rien (jamais déduite du temps).
- Windows : validation par CI `windows-latest` (push d'evolution sur accord le moment venu).
- Windows : pas de bac à sable, donc agents, moulinette, Playground et Arena désactivés (jamais sans isolation) ; IPC d'Artix en tube nommé ; données dans `%APPDATA%\dev.tekboard.app` (identifiant Tauri, pas `%APPDATA%\TekBoard` comme écrit dans le plan) ; `cargo test` complet sous Windows informatif tant que la liste d'échecs n'est pas traitée.
- Artix (polish après Windows) : fenêtre large, le panneau reste ancré et pousse la page (lire et parler à Artix en même temps), avec une transition de largeur courte au lieu d'un saut, coupée si les animations le sont ; fenêtre étroite, il passe par-dessus le contenu, sans reflow.
- Constellation : disposition par force maison, déterministe et sans dépendance (pas `d3-force`), pour une carte identique à chaque ouverture. La passe 2 règle le chevauchement des libellés : anticollision, troncature avec infobulle, libellés masqués aux faibles zooms sauf pour le nœud survolé ou choisi.

- HUB passe 2 (choix d'ergonomie délégués) :
  - Projets du HUB = portfolio de couvertures (cartes 16:10, plus avancés d'abord), étagère « Portfolio » pour les terminés, archives repliées ; le mode allégé garde des lignes.
  - Couverture : clic sur la vignette à côté du nom, sélecteur en place (4 motifs, 5 paires d'encres, « Par défaut »), pas de modale.
  - Maturité : 8 étapes cliquables dans n'importe quel ordre (Archivé reste dans le menu) ; chaque changement est daté pour la frise.
  - Création progressive : une seule carte « À préciser » à la fois, « Plus tard » passe à la suivante (rien n'est obligatoire) ; temps et crédits se remplissent dans la carte ; membres, échéances, dépôt, ressources ouvrent l'onglet concerné.
  - « Structurer avec Artix » : job dédié avec propositions champ par champ (Garder / Laisser), au lieu d'un message dans le panneau.
  - ADN du projet en trois phrases (Ambition, Public, Valeurs) en Inter : Archivo reste réservé au nom du projet (règle Narrow Voice).
  - Frise : verticale, un filet et une marque par événement (pleine = étape ou jalon atteint, anneau = décision ou fichier, anneau pâle = jalon à venir) ; pas de frise horizontale qui déborde.
  - Tâches : arbre tâche → sous-tâches dépliable, priorité et dépendances dans un seul menu par tâche, « attend n tâches » avec cadenas ; le menu ne propose jamais une dépendance qui ferait une boucle (Rust la refuse de toute façon).
  - Tableaux : grille des tableaux du projet, « Nouveau tableau » avec gabarits (Vide, Brainstorming, Architecture, Design, Parcours utilisateur, Roadmap, Pitch) dessinés par `boardSpec` ; ordre par « Avancer / Reculer » (pas de glisser-déposer) ; renommage en place.
  - Pitch Studio : « Répéter » est le seul bouton encre de l'écran ; pitch 30 s compté en direct (150 mots/min) avec sa place sur une piste 0–45 s ; répétition en modale ancrée en haut (chrono, prompteur qui suit le rythme, Espace).
  - Tampon de célébration en encre seule (ni bleu ni orange), jamais affiché si les animations sont coupées.
  - Intranet Innovation : étudié (SPA « Epitech Intranet Innovation » derrière la connexion Microsoft, pages `/project/<id>`, jetons d'API réservés aux administrateurs, aucune API étudiante) → lien collé + checklist + export, aucune synchro.
  - Constellation : libellés placés sans chevauchement en pixels écran (survolé et choisi d'abord, puis projets, puis idées par maturité), coupés à 24 caractères avec le titre complet en infobulle, masqués au zoom lointain sauf survol ou choix ; force maison conservée.

## Journal
- 27/11/2026 : worktrees et garde-fou en place.
- 27/11/2026 : vague A et une partie de la vague B lancées, interrompues en fin de session.
  - 1a : backend ICS commité dans `evo/agenda`, l'UI reste à faire.
  - 1b : statuts, avancement et fiche projet commités dans `evo/daily`, l'audit de fluidité reste à faire.
  - 1c : Stats commitées dans `evo/stats-share`, TekShare en cours.
  - HUB passe 1 : en cours, rien de commité.
  - Rien n'est encore fusionné ici. État détaillé et reprise : `.claude/REPRISE.md` (hors Git).
- 28/11/2026 : Lot 1b terminé. Audit de fluidité (Chromium `layout-shift` + échantillonnage WebKit image par image), constats et corrections :
  - fiche projet centrée qui grandissait en se recentrant (saut) : ancrée en haut, préchargée au survol, squelette à sa hauteur ; haut de la fiche fixe (63 px) du premier au dernier frame ;
  - palette Ctrl+K centrée qui remontait en filtrant (score 0,050) : ancrée en haut ;
  - pied de la barre latérale qui sautait de 33 px à l'arrivée de la ligne MY Epitech (0,0007) : hauteur réservée ;
  - Labo et HUB : spinner Suspense ~270 ms même module préchargé (React garde le repli ~300 ms) : préchargement au survol + rendu direct une fois chargé, 10 frames de spinner → 0 ; HUB avait un `lazy` sans `Suspense` propre (retombait sur celui de la racine) : corrigé ;
  - panneau Artix qui plantait à la fermeture (`destroy is not a function`, `scrollIntoView` renvoyé par un effet) : corrigé, même motif dans TekSpace ;
  - sans défaut : changement de mode (fond monotone, aucun flash), menus/Select/pastille de statut (une seule position), changements de page (aucune image vide).
- 28/11/2026 : Lot 1c terminé sur `evo/stats-share` (Parcours des Stats réorganisé ; feuille TekShare sans sélecteur système sauf pour un fichier de l'ordinateur, carte « Reçu », fichiers HUB envoyés par élément). Appairage, TLS, quarantaine et contrôles d'archive inchangés.
- 28/11/2026 : Lot 2 passe 1 sur `evo/hub` : idées, liens, groupes, positions (migration hub_ideas/hub_groups/hub_links/hub_places en fin de liste, à renuméroter à la fusion), section HUB Ctrl+3, pages Idées et Constellation, « Vers HUB » dans l'Inbox, suggestions de liens par Artix, section « l'atelier » de DESIGN.md. Disposition initiale calculée sans d3-force (force simple et déterministe dans `lib/hubIdeas.ts`, testée), pas de nouvelle dépendance.
- 28/11/2026 : Lot 4 sur `evo/windows` : `platform.rs` (dossier perso, permissions, arbre de processus, ouverture de liens, aléa, fichiers temporaires, WSL), bac à sable refusé sous Windows, IPC en tube nommé, toolenv avec PATHEXT, Doctor « Nécessite WSL/Linux », NSIS par utilisateur + mise à jour `nsis`, `tauri.ps1`, CI ubuntu + windows-latest, release avec job windows et brouillon commun, `docs/WINDOWS.md`. Vérifié : `cargo check --target x86_64-pc-windows-gnu --all-targets` 0 erreur 0 avertissement (47 erreurs avant ; dépendances C remplacées par un faux compilateur, donc Rust seul, rien de lié ni exécuté) ; Linux : typecheck, vitest 230/230, `test:rust` 422 passés 0 échec, build OK, `missing-en` 0. Rien n'a tourné sous Windows.
- 28/11/2026 : Artix sur `evo/artix` : panneau ancré dès 1280 px de fenêtre (largeur animée 200 ms, contenu à largeur fixe), en surimpression au bord en dessous (sans reflow de <main>, Échap ferme, le focus revient au déclencheur). Mesure WebKit : <main> sautait en 1 image (1276 → 876 px) ; il glisse maintenant sur plusieurs images, sans aucun changement à 1000 px. Coupé par le réglage d'animations, `prefers-reduced-motion` et le mode allégé. Typecheck, vitest 230/230, build, `missing-en` 0.

- 28/11/2026 : Lot 2 passe 2 sur `evo/hub` : maturité étendue (migration prep→concept, testing→final, `hub::stage_of` pour les copies d'un TekBoard 1.2), frise (items `stage`, `done_at` des jalons), champs ADN/pitch 30 s/valeur/résultats/lien Innovation, job Artix `hub-structure`, PDF du dossier sans dépendance (`textpdf.rs`), dépendances de tâches (`task_deps`, cycles refusés), espace projet (HubDetail/HubWork/HubBoards/PitchStudio), portfolio, `HubTransport`, libellés de la constellation. Vérifié : typecheck, vitest 242/242, `test:rust` 432 passés 0 échec (1 ignoré), build OK, `missing-en` 0, captures WebKit clair/sombre/allégé (constellation et Plan en allégé sombre compris).

## Points ouverts
- 2 : à la fusion, la migration HUB passe 2 reste après celle des idées (`hub_*`) ; une copie partagée par un TekBoard 1.2 reçoit `concept`/`final`… qu'elle lit comme `idea` (l'ancien client filtre les étapes inconnues) : sans perte côté propriétaire.
- 2 : le PDF du dossier n'utilise que les polices de base (WinAnsi) : un caractère hors Latin-1 devient « ? ». Les gabarits de tableaux sont posés à la première ouverture du tableau vide (pas de rendu de miniature avant).
- 2 : l'éditeur reçoit les propositions d'un contributeur par Connect (jalons, liens, journal) ; tâches, sous-tâches et dépendances restent locales au planning de chacun.
- 4 : premier run de la CI Windows à lancer (push d'evolution, accord requis) ; l'étape `cargo test` complète y est informative, ses échecs sont à traiter avant de la rendre bloquante.
- 4 : checklist manuelle de `docs/WINDOWS.md` sur un vrai PC ; installateur non signé Authenticode (SmartScreen) : à décider.
- 1b : l'ouverture d'Artix fait reflow `<main>` (le panneau est ancré, la mise en page suit la largeur) : voulu, à confirmer.
- 1b : une page lourde ouverte au clavier (sans survol) montre encore le repli ~300 ms la première fois.
