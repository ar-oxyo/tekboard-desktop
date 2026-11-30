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

## Validation initiale (28/11/2026, avant la fusion)
- `npm run typecheck` : OK. `npm test` : 173 tests, 31 fichiers, OK. `missing-en` : 0.
- `npm run test:rust` (build normal) : 383 OK, 1 ignoré ; dont `alpha_guard` (la fonction n'est pas par
  défaut, aucune commande d'écriture enregistrée sans elle).
- `cargo test --features my-write` : 394 OK, 1 ignoré, dont 12 tests `mywrite` (sur transport simulé).
- `npm run build` : OK ; ni la fixture ni le texte « jeton masqué » dans `dist/`.
- Détecteur Impeccable (`--changed`) : 0 problème.
- Captures WebKit en clair, en sombre et `?lite=1` (onglet, modale, résultat), hors dépôt.

## Mise à jour sur evolution (30/11/2026)
- Fusion `--no-ff` de `feature/tekboard-evolution` (57ecc48) dans l'alpha : commit `d2e62f5`.
- Conflits : `src/dev/fixtures.ts` (imports et fixtures : ceux d'evolution, puis `myWriteFixtures`),
  `src/locales/en.ts` (textes d'evolution, puis ceux de l'alpha ; aucune clé en double),
  `docs/ARCHITECTURE.md` (section 1.3 d'evolution, puis la section alpha en fin de fichier).
  `lib.rs`, `Cargo.toml`, `api.ts` et `MyEpitechPage.tsx` fusionnés sans conflit, garde `my-write` intacte.
- Aucune migration SQLite dans l'alpha (le réglage passe par la table `settings`) ; `package-lock.json`
  inchangé, pas de `npm ci`.

## Relecture de sécurité et de code (30/11/2026)
Périmètre : `feature/tekboard-evolution..alpha/my-write-access`. Méthode `security-review` (filtre des faux
positifs, seuil de confiance 8/10) : **aucune vulnérabilité HAUTE ou MOYENNE**. Points tenus, relus dans le
code et couverts par les tests : fonction `my-write` absente par défaut et commandes toutes derrière elle
(`alpha_guard`) ; jeton en mémoire seulement (`Token` sans `Serialize`, `Debug` masqué, empreinte SHA-256
pour reconnaître la session) ; nonce à usage unique, 60 s, retiré sous verrou (deux validations simultanées
impossibles) ; à blanc par défaut, envoi réel armé pour la session (désarmé si le jeton change ou à la
fermeture) ; modale avec la requête exacte, jeton masqué, focus sur le panneau (Entrée ne confirme pas) ;
relecture `GET …/registrations/me` après l'écriture ; pas de redirection suivie ; Artix sans outil d'écriture.

Corrigé (commit `f0a88c9`, 5 tests Rust ajoutés) :
- **Relecture trop permissive** : tout objet avec une clé `id` valait « inscrit ». Désormais `id` numérique
  positif, et `eventId` identique à la séance quand le site le donne ; sinon état inconnu, jamais une
  confirmation.
- **Coupe avant expurgation** : le message serveur était coupé à 200 caractères puis expurgé, une coupe au
  milieu d'un JWT pouvait laisser son début. Le transport réel expurgait déjà tout le corps, donc pas de fuite
  en pratique ; l'ordre est maintenant expurger puis couper, testé avec un jeton à cheval sur la coupe.
- **Champs du site non bornés** : titre (200) et code de module (40) coupés, fin ignorée si ce n'est pas une
  date, nombre d'inscrits négatif ignoré.
- **Réseau en test** : le transport réel répond « réseau désactivé » sous `cfg(test)`, quoi que fasse un test.
- **Nonce sous Windows** : `/dev/urandom` n'existe pas sous Windows (pris en charge par evolution) ; `getrandom`
  y est utilisé, et un aléa absent ou nul refuse l'aperçu.
- **Interface** : sans la fonction, le statut n'est plus redemandé toutes les 5 s à une commande inexistante.

Risques résiduels :
- Une page compromise dans la WebView (XSS) pourrait appeler `my_write_prepare` puis `my_write_commit`
  sans la modale : le nonce protège des appels accidentels, pas d'un script hostile. Mitigé par React (aucun
  HTML injecté), la CSP de l'application, le réglage désactivé et l'envoi non armé par défaut.
- En mode armé, chaque aperçu fait un `GET` de relecture, sans limite propre (seules les écritures sont
  limitées à une toutes les 5 s).
- Le masque `<jeton masqué>` est en français même quand l'interface est en anglais.

## Validation (30/11/2026, après fusion et relecture)
- `npm run typecheck` : OK. `npm test` : 260 tests, 38 fichiers, OK. `missing-en` : 0. `npm run build` : OK ;
  ni la fixture ni « jeton masqué » dans `dist/`.
- `npm run test:rust` (build normal) : 444 OK, 1 ignoré, dont les 2 tests `alpha_guard`.
- `cargo test --features my-write` : 460 OK, 1 ignoré, dont 17 tests `mywrite` (transport simulé).
- Détecteur Impeccable sur les écrans de l'alpha : 0 problème. Captures WebKit (faux backend, envoi armé) en
  clair et en sombre : onglet et modale ; sans la fonction (`?fail=my_write_status`), aucun onglet.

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
