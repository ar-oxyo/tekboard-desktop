# TekBoard sous Windows (aperçu)

État : Lot 4 de la « Next Evolution » (branche `evo/windows`). Le code compile pour Windows et
la CI `windows-latest` est prête. **Rien n'a encore tourné sur un vrai PC Windows** : ce
document dit précisément ce qui a été vérifié, ce que la CI testera et ce qui reste à faire à
la main.

## Ce qui marche, ce qui demande Linux

| Fonction | Sous Windows |
|---|---|
| Projets, git, fiches, planning, MY Epitech, agenda ICS, Stats, HUB, Brain Dump, tableaux blancs | prévu pour marcher tel quel |
| Connect, TekShare, TekSpace, TekLive | prévu pour marcher (pare-feu Windows à autoriser au premier lancement) |
| Artix (Claude Code, OpenRouter, Ollama) et ses outils TekBoard | oui : le pont MCP passe par un tube nommé au lieu d'une socket Unix |
| Commandes d'agent (moulinette d'Artix, génération de tests), Playground, Arena | **désactivés**. Le bac à sable bubblewrap n'existe que sous Linux, et TekBoard n'exécute jamais ces programmes sans isolation. Doctor et les écrans disent « Nécessite WSL/Linux ». |
| valgrind, Banana/epiclang, tests Criterion, moulinette, chaîne make/gcc d'Epitech | **Nécessite WSL/Linux** (Doctor détecte `wsl.exe` et le dit) |
| Musique du lecteur de l'ordinateur (MPRIS) | Linux seulement ; sous Windows, connecter le compte Spotify (API) |
| Raccourci global, icône dans la zone de notification | oui (natifs sous Windows) |
| Lancer le binaire d'un projet | seulement un `.exe` ; le programme est passé tel quel à la commande de terminal des Réglages (pas de `cmd /C`), sans la pause de fin de Linux |
| Mises à jour intégrées | oui, avec l'installateur signé par la clé de mise à jour |

## Ce qui change sous le capot (`src-tauri/src/platform.rs`)

Tout ce qui dépend du système est dans `platform.rs`. Le reste du backend n'a plus d'import
`std::os::unix` hors de branches `cfg(unix)`. Sous Unix, le comportement est **identique** à
avant (mêmes permissions, même arbre de processus, même IPC) : tous les tests Linux passent.

| Sujet | Unix | Windows |
|---|---|---|
| Dossier personnel | `$HOME` | dossier du profil (`dirs`) ; comparé sous sa forme canonique `\\?\C:\…` |
| Permissions | dossiers 0700, secrets 0600 | pas de modes POSIX : les dossiers sont dans le profil (`%APPDATA%`, `%LOCALAPPDATA%`), protégés par l'ACL du compte. Doctor le dit au lieu de vérifier des modes |
| Arbre de processus | groupe de processus, `kill -KILL -- -pgid` | nouveau groupe sans console, `taskkill /T /F /PID` (chemin complet dans System32) |
| Fenêtres de console | sans objet | `CREATE_NO_WINDOW` pour tout programme lancé par TekBoard |
| Ouvrir un lien ou un dossier | `xdg-open` | `ShellExecuteW` ; seulement `http(s)` pour un lien ; un fichier qui s'exécuterait (`.exe`, `.bat`, `.ps1`, `.lnk`, `.msi`…, plus `PATHEXT`) est **montré** dans l'Explorateur, jamais lancé |
| Aléa (jetons, PKCE, identifiants) | `/dev/urandom` | `getrandom` (BCryptGenRandom). Avant ce lot, Windows aurait donné des jetons nuls |
| Fichier de sortie d'un programme | créé puis supprimé aussitôt | `FILE_FLAG_DELETE_ON_CLOSE` (un fichier ouvert ne se supprime pas sous Windows) |
| Recherche des programmes (`toolenv`) | PATH, dossiers utilisateur, PATH du shell de connexion | PATH, dossiers utilisateur (+ npm, Scoop), extensions de `PATHEXT` (`git` → `git.exe`, `npm` → `npm.cmd`) ; pas de shell de connexion |
| IPC d'Artix (`ai/ipc.rs`, `ai/mcp.rs`) | socket Unix 0600 dans un dossier 0700 | tube nommé `\\.\pipe\tekboard-ipc-<pid>-<aléa>` (crate `interprocess`), ACL protégée `D:P(A;;GA;;;OW)(A;;GA;;;SY)` (propriétaire et système seulement), clients distants refusés. Le jeton par exécution reste exigé |
| Bac à sable (`ai/sandbox.rs`) | bubblewrap | `SUPPORTED = false` : `check`, `exec` et `wrap_argv` refusent avant de lancer quoi que ce soit (`sandbox_unsupported`) |

Dépendances ajoutées, compilées **seulement pour Windows** (`[target.'cfg(windows)'.dependencies]`) :
`dirs`, `interprocess`, `windows-sys` (Shell, Threading), `getrandom`, `widestring`. Rien ne
change dans la compilation Linux.

## Compiler sous Windows

Prérequis : Rust par rustup (chaîne MSVC), Visual Studio Build Tools (« Développement Desktop en
C++ »), Node 22, WebView2 (déjà présent sur Windows 10 et 11 à jour).

```powershell
npm ci
.\scripts\tauri.ps1 dev                   # l'appli avec rechargement à chaud
.\scripts\tauri.ps1 cargo test            # tests du backend
.\scripts\tauri.ps1 build --bundles nsis  # installateur dans src-tauri\target\release\bundle\nsis
```

Les scripts npm `app:dev`, `app:build` et `test:rust` passent par `tauri.sh` (bash) : sous
Windows, utiliser `scripts/tauri.ps1`, son équivalent.

## Installation

- Installateur NSIS **par utilisateur**, sans droits administrateur (`installMode: currentUser`) :
  le programme va dans `%LOCALAPPDATA%\TekBoard` (dossier par défaut de Tauri).
- WebView2 : s'il manque, l'installateur télécharge le bootstrapper de Microsoft (il faut
  Internet).
- Données : `%APPDATA%\dev.tekboard.app` (base, `secrets.json`, identité Connect) et cache
  `%LOCALAPPDATA%\dev.tekboard.app`.
- Désinstallation : les données sont **gardées par défaut**. La case « Supprimer les données de
  l'application » de l'uninstaller de Tauri efface ces deux dossiers.
- L'installateur n'est **pas signé Authenticode** : SmartScreen demande une confirmation au
  premier lancement. Les mises à jour, elles, sont vérifiées par la signature de la clé de
  mise à jour (`latest.json`, entrées `windows-x86_64` et `windows-x86_64-nsis`).

## Ce qui a été vérifié localement (sur Linux, sans Windows)

1. **Typage Rust pour Windows** : `cargo check --target x86_64-pc-windows-gnu --all-targets`
   (bibliothèque, binaire, tests, exemples) : 0 erreur, 0 avertissement. Avant le lot : 47
   erreurs. Limite importante : faute de compilateur mingw, les dépendances en C (SQLite de
   `rusqlite`, `ring`, `tree-sitter`) ont été « compilées » par un faux compilateur qui crée des
   fichiers vides. Seul le **Rust** a été vérifié ; rien n'a été lié ni exécuté, et la CI utilise
   la chaîne MSVC, pas GNU. Pour refaire la vérification : `rustup target add
   x86_64-pc-windows-gnu`, des scripts `x86_64-w64-mingw32-gcc`, `-ar` et `-windres` qui créent
   simplement leur fichier de sortie, mis en tête du `PATH` (jamais sous le nom `cc`, que rustc
   utilise pour lier les scripts de build de l'hôte), puis la commande ci-dessus.
2. **Linux inchangé** : `npm run typecheck`, `npm test`, `npm run test:rust` complet et
   `npm run build` passent (résultats dans `docs/SUIVI-EVOLUTION.md`, journal du Lot 4).
3. `tauri.conf.json` validé contre le schéma JSON de la CLI Tauri installée.
4. `scripts/release.mjs manifest` testé sur des fichiers factices : il ajoute bien
   `windows-x86_64` et `windows-x86_64-nsis` quand l'installateur signé est là.
5. `ci.yml` et `release.yml` lus sans erreur par un parseur YAML. Ni `actionlint` ni PowerShell
   ne sont installés ici : `scripts/tauri.ps1` n'a **pas** été exécuté.

## Ce que la CI teste (`.github/workflows/ci.yml`, job `windows-latest`)

La CI tourne sur un push de `main` ou de `feature/tekboard-evolution`, sur une PR, ou à la main
(`workflow_dispatch`). Le push d'evolution demande l'accord explicite de l'utilisateur.

Étapes bloquantes :
- `node scripts/release.mjs check`, `npm ci`, `npm run typecheck`, `npm test`, `npm run build` ;
- `cargo test --no-run` : tout le backend et **tous** ses tests compilent avec MSVC ;
- tests propres à Windows, exécutés : `platform::` (permissions sans modes, `.exe` reconnu,
  arbre de processus tué par `taskkill`, fichier temporaire supprimé à la fermeture, aléa),
  `ai::sandbox::` (rien ne s'exécute, aucun repli non isolé), `ai::mcp::` (aller-retour JSON-RPC
  par un vrai tube nommé), `toolenv::` (`tool` trouve `tool.cmd`, première ligne d'un `.cmd`),
  `doctor::` (rapport complet et anonyme, réparations) ;
- `npx tauri build --ci --bundles nsis` : l'installateur NSIS se construit (non signé). Il est
  gardé 14 jours comme artefact `tekboard-windows-nsis-unsigned`, pour la checklist ci-dessous.

Étape informative (`continue-on-error`) : `cargo test` complet. Beaucoup de tests d'origine
supposent un système POSIX (scripts `sh`, chemins `/`). Ceux qui l'exigent vraiment (liens
symboliques, modes, signaux, bubblewrap) sont réservés à Unix ; les échecs restants du premier
run donneront la liste à traiter, test par test, avant de rendre l'étape bloquante.

`release.yml` gagne un job `windows` (tests propres à Windows, installateur signé pour la mise à
jour) et un job `draft` qui fait le brouillon de release. Le brouillon exige les paquets Linux ;
l'installateur Windows s'y ajoute si son job a réussi, sinon la release reste Linux seulement.

## Checklist manuelle sur un vrai PC Windows 10 ou 11

Avec l'artefact de la CI (ou un build local), sur un compte **sans** droits administrateur si
possible :

1. Installer : pas de demande d'élévation ; raccourci « TekBoard » dans le menu Démarrer ;
   SmartScreen prévient (installateur non signé), c'est attendu.
2. Premier lancement sans WebView2 (machine virtuelle vierge) : le bootstrapper l'installe.
3. Fenêtre : aucune console noire ne s'ouvre, ni au démarrage, ni quand TekBoard lance git.
4. Réglages → Doctor :
   - git, gh et ssh vus (ou une commande `winget` proposée) ;
   - valgrind, make, gcc, epiclang/Banana marqués « Nécessite WSL/Linux », avec la mention
     de WSL présent ou absent ;
   - bac à sable « Pas de bac à sable sous Windows » ;
   - permissions « protégées par les droits de ton compte » ;
   - système « Windows · x86_64 » dans l'export.
5. Ajouter un dossier de projets (`C:\Users\<toi>\Documents\Epitech`) : les dépôts apparaissent,
   l'état git est juste, fetch et pull marchent ; un clone SSH fonctionne si l'agent OpenSSH
   tourne.
6. Ouvrir un dépôt dans le navigateur, une page d'aide, un lien de capture : le navigateur par
   défaut s'ouvre. « Ouvrir le dossier » ouvre l'Explorateur.
7. HUB : ajouter un fichier `.pdf` puis l'ouvrir (lecteur PDF) ; ajouter un `.bat` ou un `.exe`
   puis « Ouvrir » : l'Explorateur le **montre** sélectionné, rien ne s'exécute.
8. Lancer une tâche longue (build ou clone) puis l'annuler : le processus et ses enfants
   disparaissent du Gestionnaire des tâches.
9. Artix avec Claude Code installé : une question qui utilise un outil TekBoard (ex. « qu'ai-je
   aujourd'hui ? ») répond ; aucune commande d'agent n'est proposée ou elle est refusée avec
   « Nécessite WSL/Linux ».
10. Playground, Arena, moulinette : écran « Bac à sable indisponible » avec la raison, aucun
    programme lancé.
11. MY Epitech : connexion et synchronisation ; agenda ICS : ajout du lien et lecture.
12. Connect : activer, autoriser le pare-feu, appairer avec un Linux ; TekShare d'un fichier du
    profil (accepté) et d'un fichier hors du profil (refusé).
13. TekSpace musique : « Depuis le lecteur de cet ordinateur » dit de passer par Spotify ;
    le compte Spotify marche.
14. Zone de notification et raccourci global (Réglages) : l'icône apparaît, le raccourci
    ramène la fenêtre.
15. Mises à jour : installer une version N, publier N+1 en brouillon de test, vérifier que
    Réglages → Mises à jour l'installe sans mot de passe et redémarre.
16. Désinstaller sans cocher la case : `%APPDATA%\dev.tekboard.app` reste ; réinstaller : les
    données reviennent. Désinstaller en cochant la case : les deux dossiers disparaissent.
17. Exporter un tableau blanc ou une note HUB dans `Documents` : accepté ; ailleurs : refusé.

## Limites connues et suite

- `taskkill /T` suit les liens parent-enfant : un petit-enfant dont le parent est déjà mort
  n'est pas tué. Un Job Object (`windows-sys`) ferait mieux.
- Tests réservés à Unix (liens symboliques, modes, scripts `#!/bin/sh`) : `ai::fstools`
  (outils restés dans le projet), `datamgmt` (réinitialisation qui ne touche jamais un dépôt),
  `library`, `scanner`, `templates` (deux tests), tout `runner`, cinq tests de `toolenv`, le
  test de socket Unix de `ai::mcp` (remplacé sous Windows par celui du tube nommé). Leur
  équivalent Windows reste à écrire. Les tests de `jobs` lancent `sh -c` et ne sont pas
  réservés : sous Windows ils dépendent du `sh` de Git for Windows (étape informative).
- Les chemins canoniques Windows commencent par `\\?\` : à surveiller dans l'affichage et dans
  les comparaisons faites ailleurs que par `platform::home_canonical`.
- Dans une commande tapée, `\\` et `\"` restent des échappements : `C:\outils\x.exe` passe,
  `C:\\x` devient `C:\x`.
- Pas de signature Authenticode ; pas de version ARM64.
