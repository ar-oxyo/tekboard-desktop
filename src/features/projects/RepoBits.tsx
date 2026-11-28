// Pieces used wherever a repository is shown: status chips, the progress picker and the action menu.
import { Archive, ArchiveRestore, CircleCheck, CircleDashed, CirclePause, EyeOff, CircleDot, SearchCheck, Code2, Copy, FlaskConical, FolderOpen, GitBranch, Globe, GraduationCap, LayoutTemplate, NotebookPen, MonitorPlay, Rocket, Share2, Star, SquareTerminal, User, Wand2 } from "lucide-react";
import type { ReactNode } from "react";
import { Menu, MenuChoice, MenuItem, MenuLabel, MenuMore, MenuSeparator, SubMenu } from "../../components/Menu";
import { cn, Dot, IconButton } from "../../components/ui";
import type { Progress, RepoInfo } from "../../lib/api";
import { useProjectActions } from "../../lib/hooks";
import { STATUS_LABEL } from "../../lib/progress";
import { attention, dueOf, PHASE_LABEL, phaseOf } from "../../lib/repos";
import { useUi } from "../../lib/store";
import { t } from "../../lib/i18n";

/** `quiet` hides the default branch: on a list, "main" forty times says nothing. */
export function BranchLabel({ repo, quiet }: { repo: RepoInfo; quiet?: boolean }) {
  const s = repo.status;
  if (!s) return null;
  if (quiet && (s.branch === "main" || s.branch === "master")) return null;
  return (
    <span className="inline-flex min-w-0 items-center gap-1 font-mono text-xs text-muted" title={s.upstream ? t("Suit {u}", { u: s.upstream }) : t("Pas de branche distante suivie")}>
      <GitBranch className="size-3 shrink-0 text-faint" />
      <span className="truncate">{s.branch ?? t("détachée")}</span>
    </span>
  );
}

export function StatusChips({ repo, max = 3 }: { repo: RepoInfo; max?: number }) {
  const items = attention(repo);
  if (repo.error) {
    return (
      <Dot tone="danger" ink title={repo.error}>
        {t("Illisible")}
      </Dot>
    );
  }
  if (items.length === 0) return <span className="text-xs text-faint">{t("Propre")}</span>;
  const rest = items.slice(max);
  return (
    <span className="flex min-w-0 items-center gap-3">
      {items.slice(0, max).map((a) => (
        <Dot key={a.label} tone={a.level} ink={a.level === "danger"}>
          {a.label}
        </Dot>
      ))}
      {rest.length > 0 && (
        <span className="text-xs text-faint" title={rest.map((a) => a.label).join("\n")}>
          +{rest.length}
        </span>
      )}
    </span>
  );
}

/** The hand-in countdown, written the same way on every screen: a dot that goes from neutral to amber to red, and monospace figures. */
export function Countdown({ tone, children, title }: { tone: "neutral" | "warn" | "danger"; children: ReactNode; title?: string }) {
  return (
    <Dot tone={tone} ink mono title={title}>
      {children}
    </Dot>
  );
}

/** Hand-in countdown of a repository: "in 9 days", "today 19:42", "3 h late". Nothing when no date is known. */
export function DueBadge({ repo, now }: { repo: RepoInfo; now?: Date }) {
  if (repo.progress === "done" || !repo.meta.deadline) return null;
  const d = dueOf(repo, now);
  if (d.state === "unknown") return null;
  const origin = repo.meta.deadlineSource === "my" ? t("depuis MY Epitech") : repo.meta.deadlineSource === "manual" ? t("saisi par toi") : t("enregistré plus tôt");
  // A closed hand-in says where the project stands (awaiting results, evaluated), never "late".
  const phase = d.state === "closed" ? PHASE_LABEL[phaseOf(repo, now)] : null;
  return (
    <Countdown tone={d.tone} title={`${t("Rendu le {d}", { d: repo.meta.deadline })}${d.time ? ` ${d.time}` : ""} (${origin})${phase ? ` · ${phase}` : ""}`}>
      {d.label}
    </Countdown>
  );
}

/** The student's statuses, in the order of a project's life. Personal: none of them is a hand-in. */
export const PROGRESS: Array<{ id: Progress; label: string; icon: ReactNode; tone: string }> = [
  { id: "todo", label: STATUS_LABEL.todo, icon: <CircleDashed className="size-3.5" />, tone: "text-muted" },
  { id: "in_progress", label: STATUS_LABEL.in_progress, icon: <CircleDot className="size-3.5" />, tone: "text-accent-strong" },
  { id: "paused", label: STATUS_LABEL.paused, icon: <CirclePause className="size-3.5" />, tone: "text-muted" },
  { id: "review", label: STATUS_LABEL.review, icon: <SearchCheck className="size-3.5" />, tone: "text-accent-strong" },
  { id: "done", label: STATUS_LABEL.done, icon: <CircleCheck className="size-3.5" />, tone: "text-ok" },
];

/** What the pill says. A "done" TekBoard only inferred from a passed MY date reads "Clos", not "Terminé". */
function statusOf(repo: RepoInfo) {
  const cur = PROGRESS.find((p) => p.id === repo.progress) ?? PROGRESS[0];
  if (repo.progressInferred && repo.progress === "done") {
    return { ...cur, label: t("Clos"), tone: "text-muted", title: t("Clos : la date de fin sur MY Epitech est passée. Ce n'est pas un statut que tu as choisi, ni une preuve de rendu. Clique pour choisir le tien.") };
  }
  const title = repo.progressInferred ? t("{s}, déduit de ton activité récente. Clique pour choisir ton statut.", { s: cur.label }) : t("{s} : ton statut, pour toi seul. Clique pour le changer.", { s: cur.label });
  return { ...cur, title };
}

/**
 * The status as a pill that opens its menu: one click to see, one to change, from anywhere (a
 * finished project included). `compact` keeps only the icon.
 */
export function ProgressPicker({ repo, compact, className }: { repo: RepoInfo; compact?: boolean; className?: string }) {
  const act = useProjectActions();
  const cur = statusOf(repo);
  return (
    <Menu
      align="start"
      trigger={
        <button
          type="button"
          title={cur.title}
          aria-label={t("Statut : {s}. Changer", { s: cur.label })}
          className={cn("-mx-1.5 inline-flex h-6 min-w-0 shrink-0 items-center gap-1.5 rounded-md px-1.5 text-xs transition-colors duration-(--dur-fast) hover:bg-hover", cur.tone, className)}
        >
          <span className="shrink-0">{cur.icon}</span>
          {!compact && <span className={cn("truncate", repo.progressInferred && "text-muted")}>{cur.label}</span>}
        </button>
      }
    >
      <StatusChoices repo={repo} onPick={(status) => act.progress.mutate({ repo, status })} />
    </Menu>
  );
}

/** The five statuses, and what they do not say. Shared by the pill and the ⋯ menu. */
function StatusChoices({ repo, onPick }: { repo: RepoInfo; onPick: (s: Progress) => void }) {
  return (
    <>
      <MenuLabel>{t("Ton statut")}</MenuLabel>
      {PROGRESS.map((p) => (
        <MenuChoice key={p.id} checked={p.id === repo.progress && !repo.progressInferred} icon={<span className={p.tone}>{p.icon}</span>} onSelect={() => onPick(p.id)} hint={p.id === repo.progress && repo.progressInferred ? t("déduit") : undefined}>
          {p.label}
        </MenuChoice>
      ))}
      <MenuSeparator />
      <p className="max-w-60 px-2 py-1.5 text-2xs leading-snug text-faint">{t("Pour toi seul. « Terminé » ne veut dire ni rendu ni validé : MY Epitech reste la source du rendu et de la note.")}</p>
    </>
  );
}

/** Everything that is not the main action of a row or a sheet. */
export function RepoMenu({ repo, sheet = true }: { repo: RepoInfo; sheet?: boolean }) {
  const act = useProjectActions();
  const openSheet = useUi((s) => s.openSheet);
  const openGit = useUi((s) => s.openGit);
  const openTesting = useUi((s) => s.openTesting);
  const openShare = useUi((s) => s.openShare);
  const openLauncher = useUi((s) => s.openLauncher);
  const hasRemote = repo.remoteUrl !== null;
  return (
    // Ordered by use: open it, work on it, then organise it. What is occasional (online
    // copy, sharing, templates, classification, hiding) is grouped under "Plus" in light mode.
    <Menu label={t("Autres actions pour {n}", { n: repo.name })}>
      {sheet && (
        <MenuItem icon={<NotebookPen className="size-4" />} onSelect={() => openSheet(repo.path)}>
          {t("Fiche du projet")}
        </MenuItem>
      )}
      <MenuItem icon={<Code2 className="size-4" />} onSelect={() => act.ide.mutate(repo)}>
        {t("Ouvrir dans l'IDE")}
      </MenuItem>
      <MenuItem icon={<SquareTerminal className="size-4" />} onSelect={() => act.terminal.mutate(repo)}>
        {t("Ouvrir un terminal ici")}
      </MenuItem>
      <MenuItem icon={<FolderOpen className="size-4" />} onSelect={() => act.files.mutate(repo)}>
        {t("Afficher dans Fichiers")}
      </MenuItem>
      <MenuSeparator />
      <MenuItem icon={<GitBranch className="size-4" />} onSelect={() => openGit(repo.path)}>
        Git
      </MenuItem>
      <MenuItem icon={<FlaskConical className="size-4" />} onSelect={() => openTesting(repo.path)}>
        Tests
      </MenuItem>
      <MenuItem icon={<Rocket className="size-4" />} onSelect={() => act.launch.mutate(repo)} title={t("Lance le programme que ce projet compile, dans un terminal")}>
        {t("Lancer le binaire")}
      </MenuItem>
      <MenuSeparator />
      <SubMenu icon={<CircleDot className="size-4" />} label={t("Statut")}>
        <StatusChoices repo={repo} onPick={(status) => act.progress.mutate({ repo, status })} />
      </SubMenu>
      {repo.meta.visibility === "archived" ? (
        <MenuItem icon={<ArchiveRestore className="size-4" />} onSelect={() => act.visibility.mutate({ repo, visibility: null })}>
          {t("Désarchiver")}
        </MenuItem>
      ) : (
        <MenuItem icon={<Archive className="size-4" />} onSelect={() => act.visibility.mutate({ repo, visibility: "archived" })} title={t("Sort le projet des listes de tous les jours. Il reste dans Projets → Archivés.")}>
          {t("Archiver")}
        </MenuItem>
      )}
      <MenuSeparator />
      <MenuMore>
        <MenuItem icon={<Globe className="size-4" />} disabled={!hasRemote} onSelect={() => act.remote.mutate(repo)} hint={hasRemote ? "Firefox" : t("pas de dépôt distant")} title={hasRemote ? (repo.remoteUrl ?? undefined) : t("Ce dépôt n'a pas de dépôt distant")}>
          {t("Ouvrir sur GitHub")}
        </MenuItem>
        <MenuItem icon={<Copy className="size-4" />} disabled={!hasRemote} onSelect={() => act.copyUrl(repo)}>
          {t("Copier l'URL distante")}
        </MenuItem>
        <MenuItem icon={<MonitorPlay className="size-4" />} onSelect={() => useUi.getState().openLive(repo.path)} title={t("Coder à plusieurs dans VS Code avec P2P Live Share")}>
          {t("Collaborer (TekLive)…")}
        </MenuItem>
        <SubMenu icon={<Share2 className="size-4" />} label={t("Partager (TekShare)")}>
          <MenuItem onSelect={() => openShare({ kind: "patch", repo: repo.path })}>{t("Mes modifications non commitées (patch)…")}</MenuItem>
          <MenuItem onSelect={() => openShare({ kind: "tests", repo: repo.path })}>{t("Le dossier tests/…")}</MenuItem>
        </SubMenu>
        <MenuItem icon={<LayoutTemplate className="size-4" />} onSelect={() => openLauncher({ mode: "existing", path: repo.path })}>
          {t("Appliquer un modèle…")}
        </MenuItem>
        <SubMenu icon={repo.kind === "epitech" ? <GraduationCap className="size-4" /> : <User className="size-4" />} label={t("Classement")}>
          <MenuLabel>{repo.kind === "epitech" ? "Epitech" : t("Personnel")} — {repo.kindReason}</MenuLabel>
          <MenuChoice checked={repo.meta.kindOverride === "epitech"} icon={<GraduationCap className="size-4" />} onSelect={() => act.kind.mutate({ repo, kind: "epitech" })}>
            Epitech
          </MenuChoice>
          <MenuChoice checked={repo.meta.kindOverride === "personal"} icon={<User className="size-4" />} onSelect={() => act.kind.mutate({ repo, kind: "personal" })}>
            {t("Personnel")}
          </MenuChoice>
          <MenuChoice checked={repo.meta.kindOverride === null} icon={<Wand2 className="size-4" />} onSelect={() => act.kind.mutate({ repo, kind: null })}>
            {t("Automatique")}
          </MenuChoice>
        </SubMenu>
        <MenuItem icon={<EyeOff className="size-4" />} onSelect={() => act.visibility.mutate({ repo, visibility: "hidden" })} hint={repo.duplicateOf ? t("copie") : undefined} title={t("Pour une copie ou un dossier fantôme : TekBoard l'ignore partout (listes, planning, MY Epitech). Le dossier n'est jamais supprimé.")}>
          {t("Masquer")}
        </MenuItem>
      </MenuMore>
    </Menu>
  );
}

export function FavoriteButton({ repo }: { repo: RepoInfo }) {
  const act = useProjectActions();
  return (
    <IconButton label={repo.meta.favorite ? t("Retirer des favoris") : t("Ajouter aux favoris")} active={repo.meta.favorite} className={cn(!repo.meta.favorite && "opacity-0 group-hover:opacity-100 focus-visible:opacity-100")} onClick={() => act.favorite.mutate(repo)}>
      <Star className="size-4" fill={repo.meta.favorite ? "currentColor" : "none"} />
    </IconButton>
  );
}
