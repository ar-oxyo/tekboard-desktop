# Suivi : alpha privée « actions MY Epitech » (branche `alpha/my-write-access`)

Worktree : `.claude/worktrees/alpha-my`, branche **locale seulement** (jamais poussée, jamais fusionnée).
Voir l'écran : `npx vite --port 1445`, puis `?page=myepitech&mywrite=on` (réglage activé) ou
`&mywrite=armed` (envoi réel armé, simulé par le faux backend), onglet « Inscriptions (expérimental) ».
`?fail=my_write_status` montre l'écran d'un build normal (pas d'onglet). Étude : `docs/alpha/MY-WRITE.md` ;
détail technique : `docs/ARCHITECTURE.md`, dernière section.

## Terminé
- [x] Étude (`docs/alpha/MY-WRITE.md`) : faisable proprement, sous conditions, pour l'inscription et la
  désinscription simples à une séance, d'après l'OpenAPI publique du site (auth Bearer). Aucune requête
  authentifiée ni d'écriture pendant l'étude.
- [x] Backend : fonction Cargo `my-write` hors des builds normaux, `mywrite.rs` (transport simulable),
  aperçu + nonce à usage unique de 60 s, envoi réel à réarmer à chaque session, une écriture toutes les
  5 s, aucun lot, relecture de l'état réel, jeton masqué partout.
- [x] Interface : onglet « Inscriptions (expérimental) » visible seulement dans ce build, réglage désactivé
  par défaut, mode à blanc par défaut, modale de confirmation avec conséquences et requête exacte.
- [x] Faux backend (`src/dev/myWriteFixture.ts`), textes anglais, section README de l'alpha.

## Validation (28/11/2026)
- `npm run typecheck` : OK. `npm test` : 173 tests, 31 fichiers, OK. `missing-en` : 0.
- `npm run test:rust` (build normal) : 383 OK, 1 ignoré ; dont `alpha_guard` (la fonction n'est pas par
  défaut, aucune commande d'écriture enregistrée sans elle).
- `cargo test --features my-write` : 394 OK, 1 ignoré, dont 12 tests `mywrite` (sur transport simulé).
- `npm run build` : OK ; ni la fixture ni le texte « jeton masqué » dans `dist/`.
- Détecteur Impeccable (`--changed`) : 0 problème.
- Captures WebKit en clair, en sombre et `?lite=1` (onglet, modale, résultat), hors dépôt.

## Jamais fait, volontairement
- Aucune inscription ni désinscription réelle : aucune requête `POST`/`DELETE` vers MY Epitech pendant
  le développement. Le chemin d'envoi réel n'est testé qu'avec un transport simulé.

## À décider / limites connues
- Tester une fois l'envoi réel, avec ton compte, sur une séance sans enjeu, avant toute diffusion.
- Aucun accès officiel pour un client tiers et aucune condition d'utilisation publiée pour l'API :
  à confronter au règlement de l'école avant d'aller plus loin.
- Les messages d'erreur viennent des traductions publiques du site, mais les codes HTTP sont déduits
  (`[SUPPOSÉ]` dans l'étude) : le texte affiché
  peut être moins précis que prévu tant qu'il n'a pas été vu sur une vraie réponse.
- Séances à créneaux hors du prototype (renvoi vers le site).
- L'application Tauri complète (build `--features my-write`) n'a pas été lancée ; écrans vus avec le faux backend.
