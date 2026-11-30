// The copies as the desktop builds them (src-tauri/src/cloud/dto.rs, whitelisted fields),
// and the pure helpers the screens use. Tested in data.test.ts.
import { t } from "./i18n";

export interface AgendaItem {
  kind: "deadline" | "start" | "activity" | "event" | "holiday" | "plan";
  title: string;
  day: string;
  start: string | null;
  end: string | null;
  until: string | null;
  module: string | null;
  room: string | null;
  mine: boolean;
  mandatory: boolean;
  exam: boolean;
  cancelled: boolean;
  done: boolean;
}
export interface Agenda {
  schema: number;
  generatedAt: number;
  items: AgendaItem[];
}

export interface SchoolProject {
  id: string;
  title: string;
  module: string | null;
  day: string | null;
  at: string | null;
  state: "upcoming" | "today" | "overdue" | "unknown";
  starts: string | null;
}
export interface HubProject {
  id: string;
  title: string;
  stage: string;
}
export interface Projects {
  schema: number;
  generatedAt: number;
  school: SchoolProject[];
  hub: HubProject[];
}

export interface Task {
  id: number;
  title: string;
  priority: number;
  dueDay: string | null;
  done: boolean;
  project: string | null;
  parent: number | null;
}
export interface Tasks {
  schema: number;
  generatedAt: number;
  tasks: Task[];
}

export interface Stats {
  schema: number;
  generatedAt: number;
  todayMinutes: number;
  weekMinutes: number;
  tasksDoneWeek: number;
  tasksOpen: number;
}

export interface PresenceDirectory {
  schema: number;
  generatedAt: number;
  friends: Array<{ accountId: string; name: string }>;
}

export interface Copies {
  agenda?: Agenda;
  projects?: Projects;
  tasks?: Tasks;
  stats?: Stats;
  presence?: PresenceDirectory;
}

export type Category = keyof Copies;
export const CATEGORIES: Category[] = ["agenda", "projects", "tasks", "stats", "presence"];

// ───────────── dates ─────────────

/** `YYYY-MM-DD` of a local date. */
export function isoDay(d: Date): string {
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

export function parseDay(s: string): Date {
  const [y, m, d] = s.split("-").map(Number);
  return new Date(y, m - 1, d);
}

export function addDays(s: string, n: number): string {
  const d = parseDay(s);
  d.setDate(d.getDate() + n);
  return isoDay(d);
}

/** Monday of the week that holds `day`. */
export function weekStart(day: string): string {
  const d = parseDay(day);
  return addDays(day, -((d.getDay() + 6) % 7));
}

export function daysBetween(a: string, b: string): number {
  return Math.round((parseDay(b).getTime() - parseDay(a).getTime()) / 86_400_000);
}

export function hhmm(instant: string | null): string | null {
  if (!instant) return null;
  const d = new Date(instant);
  if (Number.isNaN(d.getTime())) return null;
  return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export function minutes(n: number): string {
  const h = Math.floor(n / 60);
  const m = n % 60;
  return h ? (m ? `${h} h ${String(m).padStart(2, "0")}` : `${h} h`) : `${m} min`;
}

// ───────────── freshness ─────────────

/** "il y a 3 h": how old the newest copy is, from the desktop's own clock. */
export function freshness(generatedAt: number | null, nowSec: number): { text: string; stale: boolean } {
  if (!generatedAt) return { text: t("Aucune copie reçue de ton ordinateur pour l'instant"), stale: true };
  const s = Math.max(0, nowSec - generatedAt);
  const ago =
    s < 90
      ? t("à l'instant")
      : s < 3600
        ? t("il y a {n} min", { n: Math.round(s / 60) })
        : s < 86_400
          ? t("il y a {n} h", { n: Math.round(s / 3600) })
          : t("il y a {n} j", { n: Math.round(s / 86_400) });
  return { text: t("Données de ton ordinateur, {ago}", { ago }), stale: s > 24 * 3600 };
}

export function newest(c: Copies): number | null {
  const all = CATEGORIES.map((k) => c[k]?.generatedAt).filter((x): x is number => typeof x === "number");
  return all.length ? Math.max(...all) : null;
}

// ───────────── agenda ─────────────

export function itemsOn(a: Agenda | undefined, day: string): AgendaItem[] {
  if (!a) return [];
  return a.items
    .filter((i) => i.day === day || (i.until !== null && i.day <= day && i.until >= day))
    .sort((x, y) => (x.start ?? "").localeCompare(y.start ?? "") || x.title.localeCompare(y.title));
}

/** What is going on now, else the next timed item of the day. */
export function nowAndNext(items: AgendaItem[], now: Date): { now: AgendaItem | null; next: AgendaItem | null } {
  const t0 = now.getTime();
  const timed = items.filter((i) => i.start && !i.cancelled);
  const current = timed.find((i) => new Date(i.start!).getTime() <= t0 && i.end !== null && new Date(i.end).getTime() > t0) ?? null;
  const next = timed.find((i) => new Date(i.start!).getTime() > t0) ?? null;
  return { now: current, next };
}

export function week(a: Agenda | undefined, monday: string): Array<{ day: string; items: AgendaItem[] }> {
  return Array.from({ length: 7 }, (_, i) => {
    const day = addDays(monday, i);
    return { day, items: itemsOn(a, day) };
  });
}

// ───────────── hand-ins ─────────────

export interface Due {
  title: string;
  module: string | null;
  day: string;
  inDays: number;
}

/** Hand-ins from the board and the school agenda, the next 14 days and the overdue ones. */
export function dueSoon(p: Projects | undefined, a: Agenda | undefined, today: string): Due[] {
  const seen = new Set<string>();
  const out: Due[] = [];
  for (const s of p?.school ?? []) {
    if (!s.day) continue;
    const n = daysBetween(today, s.day);
    if (n > 14 || (n < 0 && s.state !== "overdue")) continue;
    seen.add(`${s.title}|${s.day}`);
    if (s.module) seen.add(`${s.module}|${s.day}`);
    out.push({ title: s.title, module: s.module, day: s.day, inDays: n });
  }
  for (const i of a?.items ?? []) {
    // The same hand-in seen by the board and the school agenda: same title, or same module the same day.
    if (i.kind !== "deadline" || i.cancelled || seen.has(`${i.title}|${i.day}`) || (i.module && seen.has(`${i.module}|${i.day}`))) continue;
    const n = daysBetween(today, i.day);
    if (n < 0 || n > 14) continue;
    out.push({ title: i.title, module: i.module, day: i.day, inDays: n });
  }
  return out.sort((x, y) => x.inDays - y.inDays || x.title.localeCompare(y.title));
}

export function dueLabel(n: number): string {
  if (n < 0) return t("en retard de {n} j", { n: -n });
  if (n === 0) return t("aujourd'hui");
  if (n === 1) return t("demain");
  return t("dans {n} j", { n });
}

// ───────────── tasks ─────────────

export type TaskGroup = "late" | "today" | "week" | "later" | "someday" | "done";

export function groupTasks(list: Task[], today: string): Array<{ group: TaskGroup; tasks: Task[] }> {
  const groups: Record<TaskGroup, Task[]> = { late: [], today: [], week: [], later: [], someday: [], done: [] };
  for (const task of list) {
    if (task.done) groups.done.push(task);
    else if (!task.dueDay) groups.someday.push(task);
    else {
      const n = daysBetween(today, task.dueDay);
      groups[n < 0 ? "late" : n === 0 ? "today" : n <= 7 ? "week" : "later"].push(task);
    }
  }
  const order: TaskGroup[] = ["late", "today", "week", "later", "someday", "done"];
  return order
    .map((group) => ({ group, tasks: groups[group].sort((x, y) => (x.dueDay ?? "9").localeCompare(y.dueDay ?? "9") || y.priority - x.priority || x.title.localeCompare(y.title)) }))
    .filter((g) => g.tasks.length > 0);
}

export function projectNames(p: Projects | undefined): Map<string, string> {
  const m = new Map<string, string>();
  for (const s of p?.school ?? []) if (s.id) m.set(s.id, s.title);
  for (const h of p?.hub ?? []) m.set(h.id, h.title);
  return m;
}

/** A copy is accepted only with the shape the desktop sends (schema 1). */
export function parseCopy(category: Category, text: string): Copies[Category] {
  const v = JSON.parse(text) as { schema?: unknown; generatedAt?: unknown };
  if (v.schema !== 1 || typeof v.generatedAt !== "number") throw new Error(`copie « ${category} » d'un format inconnu`);
  const lists: Record<Category, string[]> = { agenda: ["items"], projects: ["school", "hub"], tasks: ["tasks"], stats: [], presence: ["friends"] };
  for (const k of lists[category]) if (!Array.isArray((v as Record<string, unknown>)[k])) throw new Error(`copie « ${category} » incomplète`);
  return v as Copies[Category];
}
