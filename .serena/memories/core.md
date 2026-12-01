# TekBoard desktop — carte du projet

Appli de bureau local-first pour étudiants Epitech, Linux (Windows en aperçu, voir `docs/WINDOWS.md`) : dépôts, rendus, planning et agenda ICS, logtime, MY Epitech, HUB (idées, constellation, espace projet, Pitch Studio), assistant IA « Artix », Labo, Connect (TekShare, TekSpace). Tauri 2 : backend Rust `src-tauri/`, UI React/TS `src/`.

## Arborescence
- `src-tauri/src/` : backend (≈60 modules plats + sous-dossiers `ai/`, `arena/`, `connect/`, `doctor/`, `teklive/`). Détails : `mem:backend/core`.
- `src/` : UI. `app/` (App, Sidebar, sections), `features/<domaine>/` (une page par dossier), `lib/` (api, sync, hooks, store, logique pure testée), `components/` (primitives UI partagées), `locales/en.ts`, `styles/index.css` (thèmes). Détails : `mem:frontend/core`.
- `src-tauri/builtin/` : modèles de projet fournis (`c-minimal`, `csfml`). `src-tauri/examples/` : vérifs bout-en-bout lancées à la main (`cargo run --example …`), hors CI.
- `scripts/` : `tauri.sh` (wrapper cargo/tauri ; `tauri.ps1` pour Windows), `release.mjs` (contrôle de versions/changelog), `install.sh` + `tests/install_test.sh`. `install.sh` racine = installateur public (curl | bash).
- `.github/workflows/` : `ci.yml` (push main/evolution/PR, matrice ubuntu + windows-latest), `release.yml` (tag `vX.Y.Z` → jobs linux + windows → `draft` : release brouillon signée .deb + AppImage, + installateur NSIS s'il a été construit). Windows = aperçu : `docs/WINDOWS.md`.
- Docs : `docs/ARCHITECTURE.md` = référence détaillée par version (modules, frontière de confiance, MY Epitech, IA/bac à sable, Connect, tableaux blancs, Brain Dump ; « 1.3 » regroupe la version en cours : schéma, statuts, agenda ICS, Stats/TekShare, HUB, TekSpace, Windows). La lire par section (`grep -n '^## '`) plutôt qu'en entier. `PRODUCT.md` (public, contexte, positionnement, principes produit et marque), `DESIGN.md` (système visuel Riso, jetons, composants ; + `.impeccable/design.json`), `CLAUDE.md` (règles de travail et d'outils), `README.md` (FR, utilisateur, avec une partie « Sécurité » : ce qui est protégé et ce qui ne l'est pas), `SECURITY.md` (signalement, où sont les données), `CHANGELOG.md` (une section par version, exigée par la release ; « Non publié » en tête pour la version en cours, sans numéro).

## Invariants transverses
- Règles de sécurité/confiance non négociables : `mem:invariants/safety`.
- Ajouter une fonctionnalité de bout en bout (commande Rust → api.ts → invalidation) : `mem:conventions`.
- Stack et versions : `mem:tech_stack`. Commandes : `mem:suggested_commands`. Fin de tâche : `mem:task_completion`.
- Version unique dans 3 fichiers : `package.json`, `src-tauri/Cargo.toml`, `src-tauri/tauri.conf.json` (`npm run release:check`).
- Dépôt GitHub privé `ar-oxyo/tekboard-desktop`. Ne jamais confondre avec l'ancien `ar-oxyo/TekBoard` (projet sans rapport).
