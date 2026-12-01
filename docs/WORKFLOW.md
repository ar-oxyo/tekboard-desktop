# Développer TekBoard : Dev, Release et branches

Un seul code source, deux applications installables côte à côte.

| | TekBoard (Release) | TekBoard Dev |
|---|---|---|
| Pour qui | les étudiants | le développement quotidien |
| Identifiant | `dev.tekboard.app` | `dev.tekboard.dev` |
| Données, config, cache, logs | `~/.local/share/dev.tekboard.app`… | `~/.local/share/dev.tekboard.dev`… |
| Binaire, fenêtre, instance unique | `tekboard`, « TekBoard » | `tekboard-dev`, « TekBoard Dev » |
| Icône | anneau plein | même logo, en pointillés |
| Dossier d'exécution (TekLive, socket Artix) | `$XDG_RUNTIME_DIR/tekboard` | `$XDG_RUNTIME_DIR/tekboard-dev` |
| Service Connect sur le réseau local | `_tekboard._tcp` | `_tekboard-dev._tcp` |
| Liens profonds | `tekboard://` | `tekboard-dev://` |
| Port Vite | 1420 | 1421 |
| Mises à jour | releases GitHub signées | jamais (recompilé à la main) |
| Fonctions compilées | `cloud` (Phone, TekConnect distant), `my-write` (inscriptions MY), depuis la 1.6.0 | les mêmes, plus les expériences de Dev (salles TekSpace relayées) |

Dev, c'est la feature cargo `channel-dev` (voir `src-tauri/src/channel.rs`) plus `src-tauri/tauri.dev.conf.json`, fusionné par `--config` sur la configuration de la Release. L'interface lit le canal avec la commande `app_channel` (`src/lib/channel.ts` : `useIsDev()`, `useFeature("cloud")`). Une expérimentation dans Dev ne peut donc ni lire ni écrire les données de la Release. Un test (`channel::tests`) vérifie que les deux n'ont aucun nom en commun.

## Commandes

| Commande | Effet |
|---|---|
| `npm run dev:app` | TekBoard Dev avec rechargement à chaud |
| `npm run dev:build` | compile TekBoard Dev, sans paquet |
| `npm run dev:install` | compile, puis installe « TekBoard Dev » dans le menu Applications (`~/.local/opt/tekboard-dev`) |
| `npm run dev:seed` | copie une fois les données de TekBoard dans Dev (l'original est ouvert en lecture seule ; `connect/` et `cloud/` ne sont pas copiés) |
| `npm run check` | typecheck, tests front, tests Rust (Release et Dev), build, tests du serveur et du mobile |
| `npm run release:build` | compile et empaquette la Release (deb, AppImage ; NSIS sous Windows) |
| `npm run release:prepare X.Y.Z` | met la version dans les trois fichiers et transforme « Non publié » du CHANGELOG en section X.Y.Z |
| `npx vite --port 1420` puis `?channel=dev` | l'interface avec le faux backend, vue comme dans Dev |

Désinstaller Dev : `scripts/channel.sh uninstall-dev`. Ses données sont gardées.

## Branches

- `main` : la dernière Release publiée. On n'y commite jamais directement.
- `develop` : la branche d'intégration. TekBoard Dev se compile depuis elle.
- `feat/<sujet>` : une fonctionnalité, tirée de `develop` et souvent dans un worktree (`git worktree add ../f-<sujet> -b feat/<sujet> develop`). Elle revient dans `develop` par `git merge --no-ff`.
- `release/X.Y.Z` : une Release candidate, tirée de `develop`. On y fait seulement des corrections, puis elle est fusionnée dans `main` et dans `develop`.

### Faire passer une fonctionnalité de Dev à la Release

Ce qui n'est pas prêt reste derrière une feature cargo, donc absent de la Release. Pour retirer cette barrière, la fonctionnalité doit d'abord :
1. fonctionner réellement, et pas seulement sur le faux backend ;
2. avoir une interface finie, en clair, en sombre et en mode allégé ;
3. traiter ses erreurs ;
4. protéger ses données et vérifier ses permissions ;
5. ne dégrader ni les performances ni l'existant ;
6. avoir ses tests verts.

Pour les fonctions serveur ou d'écriture MY Epitech, il faut en plus revoir les risques de sécurité et les règles du service concerné.

### Publier

1. Créer la branche : `git switch -c release/X.Y.Z develop`.
2. Préparer la version : `npm run release:prepare X.Y.Z`, puis relire `CHANGELOG.md`.
3. Vérifier : `npm run check`, puis `npm run release:build`. Tester le binaire avec des dossiers temporaires :
   ```sh
   T=$(mktemp -d); XDG_DATA_HOME=$T XDG_CONFIG_HOME=$T XDG_CACHE_HOME=$T <binaire>
   ```
4. Fusionner dans `main`, poser le tag `vX.Y.Z` et pousser. La CI construit et signe les paquets, puis crée une release en **brouillon**, que l'on publie à la main.

Le hook local `pre-push` refuse de pousser `develop`, `feat/*`, `release/*` et `alpha/*`. Pour une exception volontaire : `TEKBOARD_ALLOW_PUSH=1 git push …`.
