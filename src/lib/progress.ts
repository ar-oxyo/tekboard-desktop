// How far along a project is, and where that figure comes from. Three things are kept apart and
// never passed off as one another:
//   - progress (`projectProgress`): what is done, from the student's own estimate, the tasks, or
//     the milestones of a HUB project; nothing when none of them exists;
//   - planned time (`projectLoad` in plan.ts): sessions still ahead in the calendar;
//   - time actually worked (`workedMinutes`): focus sessions logged, or planned sessions marked done.
// The status (`STATUSES`) is the student's own, never a hand-in, a validation or a grade.
import type { PlanEvent, PlanTask, Progress, WorkLog } from "./api";
import { plural, t } from "./i18n";

/** The student's statuses, in the order of a project's life. */
export const STATUSES: Progress[] = ["todo", "in_progress", "paused", "review", "done"];

/** Labels of the statuses. Personal: "Terminé" never means handed in or validated. */
export const STATUS_LABEL: Record<Progress, string> = {
  todo: t("À commencer"),
  in_progress: t("En développement"),
  paused: t("En pause"),
  review: t("Review finale"),
  done: t("Terminé"),
};

/** Worked on right now (development or the final review). */
export const isWorking = (s: Progress) => s === "in_progress" || s === "review";

/** Steps of the "estimate my progress" picker. */
export const PROGRESS_STEPS = [0, 25, 50, 75, 100] as const;

export type ProgressSource = "manual" | "tasks" | "milestones";

export interface ProjectProgress {
  /** 0 to 100, rounded. */
  pct: number;
  source: ProgressSource;
  /** Counted sources only: what is done and the total. */
  done: number | null;
  total: number | null;
  /** Where the figure comes from, in a few words: "3 tâches sur 8", "estimé par toi". */
  label: string;
}

export interface ProgressInput {
  /** What the student typed (0 to 100), or null. */
  manualPct: number | null;
  /** Tasks done / total (`taskProgress`), or null when the project has none. */
  tasks: { done: number; total: number } | null;
  /** Milestones reached / total of a HUB project, or null. */
  milestones?: { done: number; total: number } | null;
}

const ratio = (done: number, total: number) => Math.round((Math.max(0, Math.min(done, total)) / total) * 100);

/**
 * The progress to show, by priority: the student's own estimate, then tasks done, then milestones
 * reached. `null` when none of them exists: no percentage is made up from planned time.
 */
export function projectProgress({ manualPct, tasks, milestones = null }: ProgressInput): ProjectProgress | null {
  if (manualPct !== null && Number.isFinite(manualPct)) {
    return { pct: Math.round(Math.max(0, Math.min(100, manualPct))), source: "manual", done: null, total: null, label: t("estimé par toi") };
  }
  if (tasks && tasks.total > 0) {
    return { pct: ratio(tasks.done, tasks.total), source: "tasks", done: tasks.done, total: tasks.total, label: plural(tasks.done, "{n} tâche sur {total}", "{n} tâches sur {total}").replace("{total}", String(tasks.total)) };
  }
  if (milestones && milestones.total > 0) {
    return { pct: ratio(milestones.done, milestones.total), source: "milestones", done: milestones.done, total: milestones.total, label: plural(milestones.done, "{n} jalon sur {total}", "{n} jalons sur {total}").replace("{total}", String(milestones.total)) };
  }
  return null;
}

const isWork = (e: PlanEvent) => e.kind === "session" || e.kind === "task";

/**
 * Minutes really spent on a project: the focus sessions logged, or the planned sessions marked
 * done if that is more (the same hour is not counted twice). Same rule as `hub::facts`.
 */
export function workedMinutes(log: WorkLog[], events: PlanEvent[], key: string, now: number): number {
  const logged = log.filter((l) => l.project === key).reduce((s, l) => s + l.seconds, 0);
  const sessions = events.filter((e) => isWork(e) && e.project === key && e.done && e.end * 1000 <= now).reduce((s, e) => s + (e.end - e.start), 0);
  return Math.round(Math.max(logged, sessions) / 60);
}

/** Open tasks of a project, top level only, for the hint under the progress. */
export const openTaskCount = (tasks: PlanTask[], key: string) => tasks.filter((x) => x.project === key && x.kind === "task" && x.doneAt === null).length;
