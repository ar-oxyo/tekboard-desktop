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
- [ ] 1a Agenda ICS (`evo/agenda`)
- [ ] 1b Statuts, progression réelle, fluidité (`evo/daily`)
- [x] 1c Stats et TekShare (`evo/stats-share`) : fait sur la branche, à fusionner
- [ ] 2 HUB : passe 1 idées et constellation, passe 2 espace projet et pitch (`evo/hub`)
- [ ] 3 TekSpace (`evo/space`)
- [ ] 4 Windows (`evo/windows`)
- [ ] 5 Alpha MY en écriture (`alpha/my-write-access`)
- [ ] 6 Alpha TekConnect Cloud (`alpha/tekconnect-cloud`)
- [ ] Finition : README Sécurité, ARCHITECTURE 1.3, CHANGELOG « Non publié », mémoires

## Décisions
- HUB devient une section (Ctrl+3) ; Réglages passe à Ctrl+, pour garder 9 raccourcis.
- Le lien ICS est un secret : `secrets.json`, jamais dans settings, sauvegardes, logs, Artix ou le serveur.
- Progression d'un projet = avancement manuel > tâches > jalons > rien (jamais déduite du temps).
- Windows : validation par CI `windows-latest` (push d'evolution sur accord le moment venu).

## Journal
- 27/11/2026 : worktrees et garde-fou en place.
- 28/11/2026 : Lot 1c terminé sur `evo/stats-share` (Parcours des Stats réorganisé ; feuille TekShare sans sélecteur système sauf pour un fichier de l'ordinateur, carte « Reçu », fichiers HUB envoyés par élément). Appairage, TLS, quarantaine et contrôles d'archive inchangés.

## Points ouverts
