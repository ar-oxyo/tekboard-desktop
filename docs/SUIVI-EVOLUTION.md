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
- [x] 2 HUB (`evo/hub`) : passe 1 (idées, constellation) et passe 2 (espace projet, portfolio, tableaux, Pitch Studio) fusionnées le 28/11
- [x] 3 TekSpace (`evo/space`) : fusionné le 28/11 (migration `space_invites` placée après celle du HUB passe 2)
- [x] 4 Windows (`evo/windows`) : fusionné le 28/11 ; CI Windows jamais lancée (push d'evolution sur accord), rien n'a encore tourné sur un vrai Windows (checklist dans `docs/WINDOWS.md`)
- [ ] 5 Alpha MY en écriture (`alpha/my-write-access`)
- [ ] 6 Alpha TekConnect Cloud (`alpha/tekconnect-cloud`)
- [x] Finition (30/11) : README Sécurité et nouveautés, ARCHITECTURE 1.3, CHANGELOG « Non publié », mémoires, petits défauts, relecture, vérification complète
- [ ] CI Windows : premier run (push d'evolution, accord requis)

## Décisions
- HUB devient une section (Ctrl+3) ; Réglages passe à Ctrl+, pour garder 9 raccourcis.
- Le lien ICS est un secret : `secrets.json`, jamais dans settings, sauvegardes, logs, Artix ou le serveur.
- Progression d'un projet = avancement manuel > tâches > jalons > rien (jamais déduite du temps).
- Windows : validation par CI `windows-latest` (push d'evolution sur accord le moment venu).
- Windows : pas de bac à sable, donc agents, moulinette, Playground et Arena désactivés (jamais sans isolation) ; IPC d'Artix en tube nommé ; données dans `%APPDATA%\dev.tekboard.app` (identifiant Tauri, pas `%APPDATA%\TekBoard` comme écrit dans le plan) ; `cargo test` complet sous Windows informatif tant que la liste d'échecs n'est pas traitée.
- Artix (polish après Windows) : fenêtre large, le panneau reste ancré et pousse la page (lire et parler à Artix en même temps), avec une transition de largeur courte au lieu d'un saut, coupée si les animations le sont ; fenêtre étroite, il passe par-dessus le contenu, sans reflow.
- Constellation : disposition par force maison, déterministe et sans dépendance (pas `d3-force`), pour une carte identique à chaque ouverture. La passe 2 règle le chevauchement des libellés : anticollision, troncature avec infobulle, libellés masqués aux faibles zooms sauf pour le nœud survolé ou choisi.
- TekSpace, protocole v2 : le plan du campus change (meubles, murs décorés, entrée), donc `SPACE_VERSION` passe à 2 ; une TekBoard 1.2 et une 1.3 ne se rejoignent pas, l'écran le dit (« mettez-vous à jour ») plutôt que de laisser les deux cartes diverger.
- TekSpace, personnages : marche en 4 images, respiration d'un pixel au repos (cycle 2,4 s, décalé par personne), s'asseoir en 3 images, arrivée par une porte d'entrée dans le mur du couloir (nouveau point d'apparition juste dessous). Bulle de statut à chaque changement (pastille qui « pop » + bulle 2,6 s), réactions qui montent et s'estompent, notes de musique au-dessus d'une table où une Jam tourne.
- TekSpace, salles : on reconnaît chaque salle par son mobilier (tableaux blancs au mur et fontaine au coworking ; étagères, fenêtres hautes, coin lecture avec fauteuils et lampes à la bibliothèque ; comptoir, machine, menu, tabourets au café ; lumière tamisée et halos de lampe en concentration ; écran mural en réunion) et par une petite plaque au nom de la salle près de sa porte. Les murs et le fond suivent le mode clair ou sombre, l'accent suit le thème ; le reste garde ses couleurs pixel art (exception déjà prévue par DESIGN.md).
- TekSpace, menu sur un personnage : un clic sur quelqu'un (ou sur sa ligne dans « Présents », pour le clavier) ouvre le menu habituel de TekBoard à l'endroit du clic : Saluer, Proposer un café, On bosse ensemble ?, Besoin d'aide. Le signe ne va qu'à cette personne (relayé par l'hôte, limité : un toutes les 3 s, le même une fois par minute ; refusé si elle est en « Ne pas déranger », et l'envoyeur le sait). Elle le reçoit en carte en haut du panneau, avec « J'arrive » (son personnage marche vers l'autre, ou vers le café pour un café) ou « Plus tard », et une marque orange sur le campus ; ailleurs dans TekBoard, un toast. Un salut se voit aussi de tous (la réaction habituelle).
- TekSpace, minuteur focus partagé : déjà présent, désormais daté de son début (`startedAt`) et lu sur l'horloge de l'hôte (chaque état porte l'heure de l'hôte ; on garde le plus grand écart récent, celui du message le moins retardé). Toute la table voit la même seconde, même arrivée en retard ou si l'onglet de l'hôte ralentit ses minuteries. Barre d'avancement de la phase, « lancé par », durées 25/5, 50/10, 90/15 en un clic, petit carillon au changement de phase (suit le volume et le muet).
- TekSpace, invitations aux absents : le menu Inviter montre les contacts appairés absents ; l'invitation est gardée en SQLite (`space_invites`) et remise dès la reconnexion de l'appareil, tant que l'invitant reste dans l'espace (effacée quand il le quitte, après 12 h, et au démarrage puisqu'un espace ne survit jamais à un redémarrage). Elle ne contient que des noms et l'empreinte publique de l'hôte ; seulement pour un contact appairé non bloqué ; envoyée par Connect (mTLS épinglé), rien d'autre. Une invitation venant d'un invité de l'espace désigne l'hôte, et la carte dit si on n'est pas appairé avec lui.
- TekSpace, performances : campus statique en cache (redessiné seulement si le thème, le mode ou le mode allégé changent), au plus 30 images/s en mouvement, au repos une image toutes les 300 ms (respiration) ou 100 ms (notes d'une Jam), rien du tout avec les animations coupées. Le mode allégé retire textures, livres, notes, éclairages, respiration et notes de musique, et garde salles, meubles et plaques.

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
- 28/11/2026 : Lot 3 sur `evo/space` : personnages plus expressifs, salles reconnaissables, menu sur un personnage (signes), minuteur focus sur l'horloge de l'hôte, invitations aux absents en SQLite remises à la reconnexion (`connect/invites.rs`, commandes `space_invite*`), protocole v2. Mesures WebKit (faux backend, `?space=demo`, comptage des copies du campus) : en marche 72 images en 3 s (24/s, plafond 30) ; au repos avec une Jam 36 en 3 s (notes à 10/s) ; animations coupées 0 en 3 s ; mode allégé 1 en 3 s. Typecheck, vitest 239/239, `test:rust` 426 passés 0 échec, build, `missing-en` 0, détecteur : 4 avis sur les couleurs pixel art déjà présentes.

- 28/11/2026 : Lot 2 passe 2 sur `evo/hub` : maturité étendue (migration prep→concept, testing→final, `hub::stage_of` pour les copies d'un TekBoard 1.2), frise (items `stage`, `done_at` des jalons), champs ADN/pitch 30 s/valeur/résultats/lien Innovation, job Artix `hub-structure`, PDF du dossier sans dépendance (`textpdf.rs`), dépendances de tâches (`task_deps`, cycles refusés), espace projet (HubDetail/HubWork/HubBoards/PitchStudio), portfolio, `HubTransport`, libellés de la constellation. Vérifié : typecheck, vitest 242/242, `test:rust` 432 passés 0 échec (1 ignoré), build OK, `missing-en` 0, captures WebKit clair/sombre/allégé (constellation et Plan en allégé sombre compris).

- 30/11/2026 : Finition.
  - Documentation : partie « Sécurité » du README (vérifiée dans le code) et nouveautés 1.3, ligne `secrets.json` dans SECURITY.md, section « 1.3 » unique d'ARCHITECTURE (schéma, protocoles, statuts, agenda et jalons, Stats/TekShare, HUB, TekSpace, Windows), CHANGELOG « Non publié », mémoires Serena, design.json + DESIGN.md (atelier du HUB, campus TekSpace).
  - Petits défauts corrigés : titre de la palette et `timeAgo` traduits ; Réglages sans mise à jour du store pendant le rendu ; pages lourdes préchargées au focus et attendues (250 ms au plus) à l'ouverture au clavier (mesure WebKit : 0 image de repli, palette → Arena) ; test `jobs::…stdin…` 10/10 seul et 10/10 avec tout `jobs::`, durée mesurée au meilleur de trois essais ; jalons HUB ouverts dans le calendrier et sur Aujourd'hui ; PDF du dossier qui écrit au plus proche ce que WinAnsi n'a pas ; clés React en double du graphique mensuel (faux backend).
  - Relecture (`code-review` + lecture ciblée) corrigée : lien ICS relu sous le verrou (un agenda retiré pouvait revenir), séances d'une série entrant dans la fenêtre plus marquées « nouvelles », total de séances borné par flux ; annuler la suppression d'une idée ne la rattache plus à un projet ayant repris l'identifiant ; exports refusés si le dossier personnel est inconnu ou via un lien symbolique, dossier personnel résolu par ses liens ; TekShare refuse noms de périphérique et flux sous Windows ; invitations effacées au blocage ou à l'oubli d'un contact, remplacement hors quota ; coupure du PDF enfin signalée.
  - Vérifié : typecheck OK, vitest 252/252, `test:rust` 442 passés 0 échec 1 ignoré, build OK, `release:check` OK (1.2.0), `missing-en` 0, détecteur 0 avis sur les lignes ajoutées, captures WebKit clair/sombre/allégé de 11 écrans regardées (aucune erreur console après correction), décalages : tout à 0 sauf palette et Artix « après saisie » (voulu), build release `--no-bundle` en 7 min 46 (CARGO_BUILD_JOBS=1, 24 612 912 octets), persistance : deux lancements XDG temporaires sous Xvfb et bus D-Bus privé (`--page hub` puis `--page planning`), schéma 24, identité Connect, projet et jalon HUB conservés, invitation en attente vidée au démarrage comme prévu, base réelle de l'utilisateur restée au schéma 19. Branches : 0 commit propre des alpha dans evolution, hook pre-push : `--dry-run` sur `alpha/my-write-access` refusé.

## Points ouverts
- 2 : à la fusion, la migration HUB passe 2 reste après celle des idées (`hub_*`) ; une copie partagée par un TekBoard 1.2 reçoit `concept`/`final`… qu'elle lit comme `idea` (l'ancien client filtre les étapes inconnues) : sans perte côté propriétaire.
- 2 : le PDF du dossier n'utilise que les polices de base (WinAnsi) ; depuis la finition, les lettres latines accentuées hors Latin-1, flèches, tirets et espaces sont écrits au plus proche, mais un emoji ou une autre écriture (cyrillique, CJK) devient encore « ? » (il faudrait embarquer une police Unicode). Les gabarits de tableaux sont posés à la première ouverture du tableau vide (pas de rendu de miniature avant).
- 2 : l'éditeur reçoit les propositions d'un contributeur par Connect (jalons, liens, journal) ; tâches, sous-tâches et dépendances restent locales au planning de chacun.
- 4 : premier run de la CI Windows à lancer (push d'evolution, accord requis) ; l'étape `cargo test` complète y est informative, ses échecs sont à traiter avant de la rendre bloquante.
- 4 : checklist manuelle de `docs/WINDOWS.md` sur un vrai PC ; installateur non signé Authenticode (SmartScreen) : à décider.
- 1b : l'ouverture d'Artix fait reflow `<main>` (le panneau est ancré, la mise en page suit la largeur) : voulu, à confirmer.
- 3 : TekSpace v2 refuse les TekBoard 1.2 (version de protocole) : voulu, à confirmer. Pas encore essayé entre deux vraies machines (signes, remise d'invitation à la reconnexion) : à faire au moment de la fusion.
- Finition, relecture (non corrigé) : une invitation TekSpace peut venir d'un invité de l'espace et désigner l'hôte (voulu) ; un contact appairé pourrait donc désigner un autre hôte que lui. La carte dit si l'on n'est pas appairé avec cet hôte, et le rejoindre passe toujours par Connect (mTLS épinglé). À durcir si besoin (n'accepter que `host === from` ou un invité présent).
- Finition, relecture (non corrigé) : une séance que l'agenda ICS déplace au-delà de l'horizon de 90 jours disparaît de la fenêtre et se lit comme annulée (impossible de la distinguer d'une suppression sans lire au-delà de la fenêtre).
- Finition, relecture (non corrigé) : le coût d'expansion des règles RRULE d'un flux ICS reste borné par flux (20 000 événements, 2 000 instances par série, 50 000 séances en tout), mais une règle très dense lointaine peut faire travailler le fil de fond quelques secondes. Le flux est le lien de l'étudiant lui-même.
- Finition : le build front signale des morceaux de plus de 800 ko (déjà le cas en 1.2 : éditeur de code, tableaux blancs).
- Finition : le détecteur Impeccable donne 90 avis « advisory » sur les fichiers UI touchés par la branche, tous sur des lignes héritées de main (thèmes d'`index.css`, aperçus d'ambiances des Réglages) ; aucun sur les lignes ajoutées.
