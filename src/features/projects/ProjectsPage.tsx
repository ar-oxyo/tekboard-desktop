import { useQuery, useQueryClient } from "@tanstack/react-query";
import { ArrowDownUp, ChevronRight, Eye, EyeOff, FolderGit2, GraduationCap, Play, Plus, RefreshCw, Search } from "lucide-react";
import { useMemo, useState } from "react";
import { useLite } from "../../components/lite";
import { Menu, MenuChoice, MenuLabel } from "../../components/Menu";
import { Select } from "../../components/Select";
import { Button, cn, Count, EmptyState, ErrorNote, IconButton, Input, PageHeader, Spinner, Tag } from "../../components/ui";
import { api, asAppError, type RepoInfo } from "../../lib/api";
import { timeAgo } from "../../lib/format";
import { keys, useNow, usePref, usePrefetchSheet, useProjectActions, useRepos, useSettings } from "../../lib/hooks";
import { attention, displayName, filterRepos, groupRepos, lastActivity, moduleOf, modulesOf, SORTS, sortRepos, type RepoFilter, type RepoGroup, type SortKey } from "../../lib/repos";
import { useUi } from "../../lib/store";
import { BranchLabel, DueBadge, FavoriteButton, ProgressPicker, RepoMenu, StatusChips } from "./RepoBits";
import { plural, t } from "../../lib/i18n";

const FILTERS: Array<{ id: RepoFilter; label: string; title: string }> = [
  { id: "active", label: t("Actifs"), title: t("Tout ce qui n'est pas terminé : ni marqué par toi, ni clos sur MY Epitech") },
  { id: "in_progress", label: t("En cours"), title: t("En développement ou en review finale") },
  { id: "todo", label: t("À commencer"), title: t("Pas encore commencé") },
  { id: "paused", label: t("En pause"), title: t("Mis de côté pour l'instant") },
  { id: "done", label: t("Terminés"), title: t("Marqués terminés par toi, ou clos sur MY Epitech. Terminé ici n'est ni un rendu ni une validation. Leur statut peut être changé ici.") },
  { id: "changes", label: t("À regarder"), title: t("Travail non commité, commits à envoyer ou à récupérer, conflits") },
  { id: "favorites", label: t("Favoris"), title: t("Marqués d'une étoile") },
  { id: "archived", label: t("Archivés"), title: t("Sortis des listes de tous les jours. Leur dossier n'a pas bougé.") },
];

export function ProjectsPage() {
  const settings = useSettings();
  const hasRoots = (settings.data?.roots.length ?? 0) > 0;
  const repos = useRepos(hasRoots, { all: true });
  const qc = useQueryClient();
  const openLauncher = useUi((s) => s.openLauncher);
  const setPage = useUi((s) => s.setPage);
  const now = useNow();
  const [query, setQuery] = useState("");
  // Remembered between sessions.
  const [filter, setFilter] = usePref<RepoFilter>("projects.filter", "active");
  const [sort, setSort] = usePref<SortKey>("projects.sort", "smart");
  // "Epitech Projects Only" is the setting of the whole app (Settings → General), switched here too.
  const epitechOnly = settings.data?.epitechOnly ?? true;
  const setEpitechOnly = (v: boolean) => {
    if (!settings.data) return;
    void api.saveSettings({ ...settings.data, epitechOnly: v }).then((saved) => {
      qc.setQueryData(keys.settings, saved);
      void qc.invalidateQueries({ queryKey: keys.repos });
    });
  };
  const hidden = useQuery({ queryKey: ["hidden-repos"], queryFn: api.hiddenRepos, enabled: hasRoots });
  const [showHidden, setShowHidden] = useState(false);
  const [module, setModule] = usePref<string>("projects.module", "");
  // Light mode: the smart order already groups "in progress" and "to do"; those two filters
  // step back (still there when chosen), the module picker only shows once one is used.
  const lite = useLite();

  const all = repos.data ?? [];
  const modules = useMemo(() => modulesOf(all), [all]);
  // A remembered module that no longer exists must not hide everything.
  const activeModule = modules.some((m) => m.code === module) ? module : "";
  const options = { epitechOnly, module: activeModule || null };
  const shown = useMemo(() => sortRepos(filterRepos(all, query, filter, options), sort, now), [all, query, filter, epitechOnly, activeModule, sort, now]);
  const counts = useMemo(() => Object.fromEntries(FILTERS.map((f) => [f.id, filterRepos(all, "", f.id, options).length])), [all, epitechOnly, activeModule]);
  const school = all.filter((r) => r.kind === "epitech").length;
  const sortLabel = SORTS.find((s) => s.id === sort)?.label ?? "Smart";
  // The smart order reads as groups: what is due soon, in progress, to come, closed recently, old.
  // A list filtered on one status does not repeat it on every row.
  const showStatus = filter !== "todo" && filter !== "paused" && filter !== "done";
  const grouped = sort === "smart" && !query && filter !== "archived" && filter !== "done";
  // The working list keeps what the student finished at its foot, folded: out of the way, one click away.
  const finished = useMemo(() => (grouped && filter === "active" ? sortRepos(filterRepos(all, "", "done", options).filter((r) => !r.progressInferred), sort, now) : []), [grouped, filter, all, epitechOnly, activeModule, sort, now]);
  const listed = finished.length > 0 ? [...shown, ...finished] : shown;
  // Four filters stay on screen; the rest fold into "Plus" (the one in use always shows).
  const usable = FILTERS.filter((f) => filter === f.id || ((!lite || (f.id !== "in_progress" && f.id !== "todo")) && (f.id !== "paused" || counts.paused > 0)));
  const MAIN = ["active", "in_progress", "todo", "done"];
  const visibleFilters = usable.filter((f) => MAIN.includes(f.id));
  const moreFilters = usable.filter((f) => !MAIN.includes(f.id));

  return (
    <>
      <PageHeader
        title={t("Projets")}
        subtitle={hasRoots ? `${plural(all.length, "{n} dépôt", "{n} dépôts")} · ${school} Epitech` : undefined}
        actions={
          hasRoots && (
            <>
              <Button variant="ghost" icon={<RefreshCw className="size-3.5" />} busy={repos.isFetching} onClick={() => void qc.invalidateQueries({ queryKey: keys.repos })}>
                {t("Relire")}
              </Button>
              <Button variant="primary" icon={<Plus className="size-4" />} onClick={() => openLauncher({ mode: "new" })}>
                {t("Nouveau projet")}
              </Button>
            </>
          )
        }
      />
      {!hasRoots ? (
        <EmptyState seed="projects" icon={<FolderGit2 className="size-6" />} title={t("Pas encore de dossier de projets")} action={<Button onClick={() => setPage("overview")}>{t("Configurer")}</Button>}>
          {t("Dis à TekBoard où sont tes dépôts.")}
        </EmptyState>
      ) : repos.isLoading ? (
        <p className="flex items-center gap-2 py-16 text-muted">
          <Spinner /> {t("Lecture…")}
        </p>
      ) : repos.error ? (
        <ErrorNote title={t("Impossible de parcourir tes projets")}>{asAppError(repos.error).message}</ErrorNote>
      ) : (
        <>
          <div className="mb-3 flex flex-wrap items-center gap-x-3 gap-y-2">
            <div className="relative w-44">
              <Search className="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-faint" />
              <Input className="pl-8" aria-label={t("Chercher par nom, module ou branche")} placeholder={t("Rechercher")} value={query} onChange={(e) => setQuery(e.target.value)} />
            </div>
            <div className="flex items-center gap-0.5" role="tablist" aria-label={t("Filtre de statut")}>
              {visibleFilters.map((f) => (
                <button
                  key={f.id}
                  type="button"
                  role="tab"
                  title={f.title}
                  aria-selected={filter === f.id}
                  onClick={() => setFilter(f.id)}
                  className={cn("flex h-7 items-center gap-1.5 rounded-(--btn-radius) px-2 text-sm transition-colors duration-(--dur-fast)", filter === f.id ? "bg-ink/7 font-medium text-fg" : "text-muted hover:bg-ink/4 hover:text-fg")}
                >
                  {f.label}
                  <span className="overflow-hidden font-mono text-2xs text-faint">
                    <Count value={counts[f.id]} />
                  </span>
                </button>
              ))}
            </div>
            {moreFilters.length > 0 && (
              <Menu
                label={t("Plus de filtres")}
                trigger={
                  <button type="button" title={t("Plus de filtres")} className={cn("flex h-7 items-center gap-1 rounded-(--btn-radius) px-2 text-sm transition-colors duration-(--dur-fast)", moreFilters.some((f) => f.id === filter) ? "bg-ink/7 font-medium text-fg" : "text-muted hover:bg-ink/4 hover:text-fg")}>
                    {t("Plus")}
                  </button>
                }
                align="start"
              >
                {moreFilters.map((f) => (
                  <MenuChoice key={f.id} checked={filter === f.id} onSelect={() => setFilter(f.id)} hint={String(counts[f.id])}>
                    {f.label}
                  </MenuChoice>
                ))}
              </Menu>
            )}
            <div className="ml-auto flex items-center gap-2">
              <button
                type="button"
                role="switch"
                aria-checked={epitechOnly}
                title={t("Masque les dépôts personnels et ce qui n'est pas du cursus. Le classement d'un dépôt se corrige depuis son menu ⋯.")}
                onClick={() => setEpitechOnly(!epitechOnly)}
                className={cn("flex h-7 items-center gap-1.5 rounded-(--btn-radius) border px-2.5 text-xs transition-colors duration-(--dur-fast)", epitechOnly ? "border-transparent bg-accent-soft text-accent-strong" : "border-line text-muted hover:border-line-strong hover:text-fg")}
              >
                <GraduationCap className="size-3.5" />
                Epitech Projects Only
              </button>
              {modules.length > 1 && (!lite || activeModule) && (
                <Select
                  size="sm"
                  mono
                  className="w-36"
                  label={t("Module")}
                  value={activeModule}
                  onChange={setModule}
                  options={[{ value: "", label: t("Tous les modules") }, ...modules.map((m) => ({ value: m.code, label: m.code, hint: m.name ? `${m.name} · ${m.count}` : String(m.count) }))]}
                />
              )}
              <Menu
                trigger={
                  <button type="button" title={t("Trier : {s}", { s: sortLabel })} className="flex h-7 items-center gap-1.5 rounded-(--btn-radius) border border-line px-2 text-xs text-muted transition-colors duration-(--dur-fast) hover:border-line-strong hover:text-fg">
                    <ArrowDownUp className="size-3.5" />
                    <span className="hidden 2xl:inline">{sortLabel}</span>
                  </button>
                }
              >
                <MenuLabel>{t("Trier par")}</MenuLabel>
                {SORTS.map((s) => (
                  <MenuChoice key={s.id} checked={sort === s.id} onSelect={() => setSort(s.id)} hint={s.hint}>
                    {s.label}
                  </MenuChoice>
                ))}
              </Menu>
            </div>
          </div>
          <div>
            {listed.length === 0 ? (
              <EmptyState title={all.length === 0 ? t("Aucun dépôt trouvé") : t("Rien ne correspond")}>
                {all.length === 0 ? t("Tes dossiers de projets ne contiennent encore aucun dépôt git.") : epitechOnly || activeModule ? t("Essaie une autre recherche, ou désactive « Epitech Projects Only » et le filtre de module.") : t("Essaie une autre recherche ou un autre filtre.")}
              </EmptyState>
            ) : (
              <ul>
                <li aria-hidden className="flex h-7 items-center gap-3 border-b border-line pr-1 pl-1 text-2xs text-faint">
                  <span className="w-7 shrink-0" />
                  <span className="min-w-36 flex-[2]">{t("Projet")}</span>
                  <span className="w-32 shrink-0">{t("Rendu")}</span>
                  <span className="min-w-0 flex-[1.6]">{lite ? "" : "Git"}</span>
                  <span className={cn("shrink-0", showStatus ? "w-36" : "w-6")}>{showStatus ? t("Statut") : ""}</span>
                  {!lite && <span className="hidden w-24 shrink-0 text-right @4xl:block">{t("Activité")}</span>}
                  <span className="w-14 shrink-0" />
                </li>
                {grouped ? (
                  groupRepos(listed, now).map((g) => (
                    <RepoGroupRows key={g.id} group={g} now={now} showStatus={showStatus} />
                  ))
                ) : (
                  shown.map((repo) => <RepoRow key={repo.path} repo={repo} now={now} showStatus={showStatus} />)
                )}
              </ul>
            )}
          </div>
          {(hidden.data?.length ?? 0) > 0 && (
            <div className="mt-3">
              <button type="button" onClick={() => setShowHidden(!showHidden)} className="flex items-center gap-1.5 text-xs text-faint hover:text-muted">
                <EyeOff className="size-3.5" />
                {plural(hidden.data!.length, "{n} projet masqué", "{n} projets masqués")}
              </button>
              {showHidden && (
                <ul className="mt-2 border-t border-line">
                  {hidden.data!.map((r) => (
                    <HiddenRow key={r.path} repo={r} />
                  ))}
                </ul>
              )}
            </div>
          )}
        </>
      )}
    </>
  );
}

/** One group of the smart order, with its heading; old work stays folded until opened. */
function RepoGroupRows({ group, now, showStatus }: { group: RepoGroup; now: Date; showStatus: boolean }) {
  const [open, setOpen] = useState(!group.folded);
  if (group.id === "done") return <FinishedGroup group={group} now={now} showStatus={showStatus} />;
  return (
    <>
      <li className="flex h-8 items-end gap-2 border-b border-line px-1 pb-1">
        {group.folded ? (
          <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex items-center gap-1 text-xs text-faint hover:text-muted">
            <ChevronRight className={cn("size-3.5 transition-transform duration-(--dur-fast)", open && "rotate-90")} />
            {group.label}
          </button>
        ) : (
          <span className="text-xs text-faint">{group.label}</span>
        )}
        <span className="font-mono text-2xs text-faint">{group.repos.length}</span>
      </li>
      {open && group.repos.map((repo) => <RepoRow key={repo.path} repo={repo} now={now} showStatus={showStatus} />)}
    </>
  );
}

/**
 * What the student marked finished: folded at the foot of the list, on a dashed sheet so it reads
 * as put away, never as handed in. Each row opens and its status can be changed back.
 */
function FinishedGroup({ group, now, showStatus }: { group: RepoGroup; now: Date; showStatus: boolean }) {
  const [open, setOpen] = useState(false);
  return (
    <li className="pt-4">
      <button type="button" aria-expanded={open} onClick={() => setOpen(!open)} className="flex h-8 items-center gap-1.5 px-1 text-xs text-muted hover:text-fg" title={t("Projets que tu as marqués terminés. Ce n'est ni un rendu ni une validation : MY Epitech reste la source.")}>
        <ChevronRight className={cn("size-3.5 transition-transform duration-(--dur-fast)", open && "rotate-90")} />
        {t("Terminés")}
        <span className="font-mono text-2xs text-faint">
          (<Count value={group.repos.length} />)
        </span>
      </button>
      {open && (
        <ul className="anim-fade mt-1 rounded-xl border border-dashed border-line-strong px-2 [&>li:last-child]:border-b-0">
          {group.repos.map((repo) => (
            <RepoRow key={repo.path} repo={repo} now={now} showStatus={showStatus} />
          ))}
        </ul>
      )}
    </li>
  );
}

/** A hidden project: where it is, and the way back. */
function HiddenRow({ repo }: { repo: RepoInfo }) {
  const act = useProjectActions();
  return (
    <li className="flex h-10 items-center gap-3 border-b border-line px-1 text-sm">
      <span className="min-w-0 flex-1 truncate text-muted">{displayName(repo)}</span>
      <span className="selectable min-w-0 flex-[2] truncate font-mono text-2xs text-faint">{repo.path}</span>
      <Button size="sm" variant="ghost" icon={<Eye className="size-3.5" />} busy={act.visibility.isPending} onClick={() => act.visibility.mutate({ repo, visibility: null })}>
        {t("Restaurer")}
      </Button>
    </li>
  );
}

/** One line per repository. Only what differs from row to row is written out: the default branch, a clean tree and the status the list is already filtered on stay silent. */
function RepoRow({ repo, now, showStatus }: { repo: RepoInfo; now: Date; showStatus: boolean }) {
  const act = useProjectActions();
  // Light mode: what needs you (hand-in, uncommitted work, status), not the branch nor the last activity.
  const lite = useLite();
  const openSheet = useUi((s) => s.openSheet);
  const prefetch = usePrefetchSheet();
  const mod = moduleOf(repo);
  const active = lastActivity(repo);
  const clean = !repo.error && attention(repo).length === 0;
  return (
    <li className={cn("group ink-row flex h-11 items-center gap-3 rounded-none border-b border-line pr-1 pl-1", repo.progress === "done" && "text-muted")}>
      <FavoriteButton repo={repo} />
      <button type="button" onPointerEnter={() => prefetch(repo.path)} onPointerDown={() => prefetch(repo.path)} onFocus={() => prefetch(repo.path)} onClick={() => openSheet(repo.path)} className="flex min-w-36 flex-[2] items-baseline gap-2.5 text-left" title={`${repo.path}\n${repo.kind === "epitech" ? "Epitech" : t("Personnel")} : ${repo.kindReason}${repo.status?.branch ? `\n${t("Branche {b}", { b: repo.status.branch })}` : ""}`}>
        <span className="truncate text-sm font-medium">{displayName(repo)}</span>
        {mod ? <Tag title={repo.my?.unitName ?? undefined}>{mod}</Tag> : repo.group && <span className="shrink-0 text-xs text-faint">{repo.group}</span>}
        {repo.duplicateOf && (
          <span className="shrink-0 rounded border border-warn/40 px-1.5 text-2xs text-warn" title={t("Même projet que {p}. Si ce dossier est une copie, masque-le depuis son menu ⋯ : rien n'est supprimé.", { p: repo.duplicateOf })}>
            {t("copie")}
          </span>
        )}
      </button>
      <span className="flex w-32 shrink-0">
        <DueBadge repo={repo} now={now} />
      </span>
      <span className="flex min-w-0 flex-[1.6] items-center gap-3 overflow-hidden">
        {!lite && <BranchLabel repo={repo} quiet />}
        {!clean && <StatusChips repo={repo} max={lite ? 1 : 2} />}
      </span>
      <span className={cn("flex min-w-0 shrink-0", showStatus ? "w-36" : "w-6")}>
        <ProgressPicker repo={repo} compact={!showStatus} />
      </span>
      {!lite && (
        <span className="hidden w-24 shrink-0 text-right text-xs text-faint @3xl:block" title={repo.lastCommit?.subject}>
          {active > 0 ? timeAgo(Math.floor(active / 1000)) : t("aucun commit")}
        </span>
      )}
      <span className="flex shrink-0 items-center opacity-0 transition-opacity duration-(--dur-fast) group-focus-within:opacity-100 group-hover:opacity-100">
        <IconButton label={t("Ouvrir l'espace de travail (IDE + terminal)")} className="hover:text-accent-strong" onClick={() => act.workspace.mutate(repo)}>
          <Play className="size-4" />
        </IconButton>
        <RepoMenu repo={repo} />
      </span>
    </li>
  );
}
