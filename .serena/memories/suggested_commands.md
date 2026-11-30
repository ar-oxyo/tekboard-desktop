# Commandes

Depuis la racine du dépôt :
- `npm run app:dev` : appli avec rechargement à chaud (Vite sur le port 1420 + build Rust debug).
- `npm test` : vitest. `npm run typecheck` : tsc. `npm run build` : tsc + vite build.
- `npm run test:rust` : `cargo test` dans `src-tauri` via `scripts/tauri.sh` (filtre : `npm run test:rust -- <motif>`).
- `./scripts/tauri.sh cargo <args>` : n'importe quelle commande cargo avec le bon PATH (ex. `cargo check`, `cargo run --example doctor_check`).
- `npm run app:build` : build release + bundles. Binaire seul : `./scripts/tauri.sh build --no-bundle`.
- `npm run release:check` : versions concordantes + section CHANGELOG.
- `shellcheck install.sh scripts/install.sh scripts/tests/install_test.sh && scripts/tests/install_test.sh` : si l'installateur change.

- Typage Rust pour Windows sans Windows : `rustup target add x86_64-pc-windows-gnu` + faux `x86_64-w64-mingw32-{gcc,ar,windres}` (créent leur sortie, jamais nommés `cc`) en tête du PATH, puis `cargo check --target x86_64-pc-windows-gnu --all-targets` (détail : `docs/WINDOWS.md`).

Pièges Linux/shell de cette machine :
- `ls` est un alias eza : utiliser `command ls` ou `find` dans les scripts.
- Ne pas imposer `make -j` / builds parallèles agressifs ; préfixer les builds longs par `nice`.
- Commandes lourdes (cargo, vitest, build, Playwright) : par `.claude/heavy.sh <commande>` de la copie principale (hors Git ; scope systemd plafonné à 4 Gio, nice 10, `CARGO_BUILD_JOBS=2`, `CARGO_TARGET_DIR` partagé `.claude/cargo-target`), une seule à la fois ; vitest avec `--maxWorkers=2` ; build release avec `CARGO_BUILD_JOBS=1`.
- Binaire release lançable avec liens profonds pour vérifier un écran : `<CARGO_TARGET_DIR ou src-tauri/target>/release/tekboard --page <page>` (`--sheet <dépôt>`, `--theme <thème>`, `--run <action>`). Données isolées OBLIGATOIRES pour une build plus récente que celle installée : `XDG_DATA_HOME`, `XDG_CONFIG_HOME` et `XDG_CACHE_HOME` temporaires (identifiant Tauri `dev.tekboard.app`), sinon une migration rend la base illisible pour la version installée (`db_newer`).
- Arrêter une instance de dev : tuer par PID (filtrer `pgrep -x tekboard` via `/proc/PID/exe`), jamais `pkill -x tekboard` (tue l'appli installée).
