// A project's real progress, written the same way on Today, in Projects and in the sheet: the
// figure with where it comes from ("3 tâches sur 8", "estimé par toi"), or the way to give one.
// Planned and worked time are never drawn as a bar: they are details, in words.
import { useQuery } from "@tanstack/react-query";
import { Gauge } from "lucide-react";
import { useCallback, type ReactNode } from "react";
import { Detail } from "../../components/lite";
import { Menu, MenuChoice, MenuItem, MenuLabel, MenuSeparator } from "../../components/Menu";
import { cn, Meter } from "../../components/ui";
import { api, type RepoInfo } from "../../lib/api";
import { useProjectActions } from "../../lib/hooks";
import { t } from "../../lib/i18n";
import { fmtDur, taskProgress } from "../../lib/plan";
import { PROGRESS_STEPS, projectProgress, type ProjectProgress } from "../../lib/progress";
import { planKey } from "../planning/usePlan";

/** The progress of each repository: its own estimate, its tasks, else the milestones of the HUB project tied to it. */
export function useProgressOf(): (repo: RepoInfo) => ProjectProgress | null {
  const plan = useQuery({ queryKey: planKey, queryFn: api.planState });
  // Same key as the HUB page, so both share one read.
  const hub = useQuery({ queryKey: ["hub", "list"], queryFn: api.hubList, staleTime: 60_000 });
  const tasks = plan.data?.tasks;
  const hubs = hub.data;
  return useCallback(
    (repo: RepoInfo) => {
      const linked = hubs?.find((h) => h.project.repoPath === repo.path);
      return projectProgress({
        manualPct: repo.meta.progressPct,
        tasks: taskProgress(tasks ?? [], repo.path),
        milestones: linked ? { done: linked.facts.milestonesDone, total: linked.facts.milestones } : null,
      });
    },
    [tasks, hubs],
  );
}

/** "Estimate my progress": five steps, and the way to forget the estimate. */
export function EstimateMenu({ repo, trigger }: { repo: RepoInfo; trigger?: ReactNode }) {
  const act = useProjectActions();
  const mine = repo.meta.progressPct;
  return (
    <Menu
      align="end"
      trigger={
        trigger ?? (
          <button type="button" className="inline-flex h-6 items-center gap-1.5 rounded-md px-1.5 -mx-1.5 text-xs text-accent-strong transition-colors duration-(--dur-fast) hover:bg-hover" title={t("Aucune tâche ni estimation : dis où tu en es, à vue d'œil.")}>
            <Gauge className="size-3.5" />
            {t("Estimer mon avancement")}
          </button>
        )
      }
    >
      <MenuLabel>{t("Où tu en es, à vue d'œil")}</MenuLabel>
      {PROGRESS_STEPS.map((p) => (
        <MenuChoice key={p} checked={mine === p} onSelect={() => act.progressPct.mutate({ repo, pct: p })}>
          <span className="font-mono">{p} %</span>
        </MenuChoice>
      ))}
      {mine !== null && (
        <>
          <MenuSeparator />
          <MenuItem onSelect={() => act.progressPct.mutate({ repo, pct: null })} title={t("Revient aux tâches faites, ou à rien si le projet n'en a pas")}>
            {t("Oublier mon estimation")}
          </MenuItem>
        </>
      )}
    </Menu>
  );
}

/**
 * The figure, its source and a 6px bar; without any source, the "estimate" action alone, in a
 * block of the same height so the card does not change size when one is given.
 */
export function ProgressLine({ repo, progress, lead, className }: { repo: RepoInfo; progress: ProjectProgress | null; lead?: ReactNode; className?: string }) {
  const label =
    progress?.source === "manual" ? (
      <EstimateMenu
        repo={repo}
        trigger={
          <button type="button" className="truncate rounded-sm text-muted underline decoration-dotted underline-offset-2 hover:text-fg" title={t("Ton estimation. Clique pour la changer.")}>
            {progress.label}
          </button>
        }
      />
    ) : (
      progress && <span className="truncate text-muted" title={progress.source === "tasks" ? t("Tâches faites sur le total des tâches de ce projet (Planning)") : t("Jalons atteints du projet HUB lié")}>{progress.label}</span>
    );
  return (
    <div className={cn("flex min-h-9 flex-col justify-end gap-1.5", className)}>
      <div className="flex min-w-0 items-center justify-between gap-3 text-xs">
        <span className="flex min-w-0 items-center">{lead}</span>
        {progress ? (
          <span className="flex min-w-0 items-baseline gap-2">
            {label}
            <span className="shrink-0 font-mono text-fg">{progress.pct} %</span>
          </span>
        ) : (
          <EstimateMenu repo={repo} />
        )}
      </div>
      {progress ? <Meter value={progress.pct} max={100} tone={progress.pct >= 100 ? "ok" : "accent"} label={t("Avancement : {p} %, {s}", { p: progress.pct, s: progress.label })} className="h-1" /> : <span aria-hidden className="block h-1" />}
    </div>
  );
}

/** Worked and planned time, in words: a detail under the progress, full mode only. */
export function TimeDetail({ worked, planned, className }: { worked: number; planned: number; className?: string }) {
  const parts = [worked > 0 ? t("{d} travaillées", { d: fmtDur(worked) }) : null, planned > 0 ? t("{d} planifiées", { d: fmtDur(planned) }) : null].filter(Boolean);
  if (parts.length === 0) return null;
  return (
    <Detail>
      <p className={cn("text-2xs text-faint", className)} title={t("Travaillé : sessions de focus enregistrées ou sessions faites. Planifié : sessions encore à venir dans ton planning. Aucun des deux n'est de l'avancement.")}>
        {parts.join(" · ")}
      </p>
    </Detail>
  );
}
