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
  /** Optional, added later by the desktop: the logtime rhythm of the week. */
  rhythm?: unknown;
}

/** Logtime of the week (Mon..Sun, minutes) and its goal; absent until the desktop sends it. */
export interface Rhythm {
  weekGoalMinutes: number;
  dayMinutes: number[];
}

/** Reads `stats.rhythm` defensively: anything off the agreed shape is ignored, never an error. */
export function rhythmOf(s: Stats | undefined): Rhythm | null {
  const r = s?.rhythm as Partial<Rhythm> | undefined;
  if (!r || typeof r !== "object") return null;
  const ok = (n: unknown): n is number => typeof n === "number" && Number.isFinite(n) && n >= 0;
  if (!ok(r.weekGoalMinutes) || r.weekGoalMinutes === 0 || !Array.isArray(r.dayMinutes) || r.dayMinutes.length !== 7 || !r.dayMinutes.every(ok)) return null;
  return { weekGoalMinutes: r.weekGoalMinutes, dayMinutes: r.dayMinutes };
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

/** "il y a 3 h": how long ago, from a number of seconds. */
export function ago(s: number): string {
  return s < 90 ? t("à l'instant") : s < 3600 ? t("il y a {n} min", { n: Math.round(s / 60) }) : s < 86_400 ? t("il y a {n} h", { n: Math.round(s / 3600) }) : t("il y a {n} j", { n: Math.round(s / 86_400) });
}

/** How old the newest copy is, from the desktop's own clock. */
export function freshness(generatedAt: number | null, nowSec: number): { text: string; stale: boolean } {
  if (!generatedAt) return { text: t("Aucune copie reçue de ton ordinateur pour l'instant"), stale: true };
  const s = Math.max(0, nowSec - generatedAt);
  return { text: t("Données de ton ordinateur, {ago}", { ago: ago(s) }), stale: s > 24 * 3600 };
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

// ───────────── the moment of the day ─────────────

export type Moment = "morning" | "day" | "evening";

/** 05:00-11:59 morning, 12:00-17:59 day, otherwise evening. */
export function momentOf(now: Date): Moment {
  const h = now.getHours();
  return h >= 5 && h < 12 ? "morning" : h >= 12 && h < 18 ? "day" : "evening";
}

export type Focus = "day" | "now" | "tomorrow";

/** What Today puts forward: the day ahead in the morning, the next event in the day (tomorrow
 *  once nothing is left), tomorrow in the evening. */
export function focusOf(todayItems: AgendaItem[], now: Date): Focus {
  const m = momentOf(now);
  if (m === "morning") return "day";
  if (m === "evening") return "tomorrow";
  const { now: current, next } = nowAndNext(todayItems, now);
  return current || next ? "now" : "tomorrow";
}

export function minutesUntil(iso: string, now: Date): number {
  return Math.ceil((new Date(iso).getTime() - now.getTime()) / 60_000);
}

// ───────────── the day, laid out ─────────────

const minOfDay = (iso: string) => {
  const d = new Date(iso);
  return d.getHours() * 60 + d.getMinutes();
};

/** Timed items that start that day, apart from what lasts the whole day (holidays, events over several days). */
export function splitDay(items: AgendaItem[], day: string): { allDay: AgendaItem[]; timed: AgendaItem[] } {
  const timed: AgendaItem[] = [];
  const allDay: AgendaItem[] = [];
  for (const i of items) {
    const ok = i.start && !Number.isNaN(new Date(i.start).getTime()) && isoDay(new Date(i.start)) === day && !(i.until && i.until > day);
    (ok ? timed : allDay).push(i);
  }
  return { allDay, timed };
}

export interface Placed {
  item: AgendaItem;
  /** Minutes from midnight. */
  start: number;
  end: number;
  col: number;
  cols: number;
}

/** Shortest slot a box takes on the timeline, so that a short item stays tappable. */
export const MIN_SLOT = 40;

/** Simultaneous items side by side: a cluster is a run of overlapping items, each gets a column, all share the cluster's width. */
export function placeDay(timed: AgendaItem[]): Placed[] {
  const list = timed
    .map((item) => {
      const start = minOfDay(item.start!);
      let end = item.end ? minOfDay(item.end) : start + 30;
      if (end <= start) end = start + 30;
      return { item, start, end };
    })
    .sort((a, b) => a.start - b.start || b.end - a.end);
  const out: Placed[] = [];
  let cluster: Placed[] = [];
  let colEnds: number[] = [];
  let clusterEnd = -1;
  const flush = () => {
    for (const p of cluster) p.cols = colEnds.length;
    out.push(...cluster);
    cluster = [];
    colEnds = [];
    clusterEnd = -1;
  };
  for (const b of list) {
    if (cluster.length && b.start >= clusterEnd) flush();
    const slotEnd = Math.max(b.end, b.start + MIN_SLOT);
    let col = colEnds.findIndex((e) => e <= b.start);
    if (col < 0) col = colEnds.push(slotEnd) - 1;
    else colEnds[col] = slotEnd;
    cluster.push({ ...b, col, cols: 0 });
    clusterEnd = Math.max(clusterEnd, slotEnd);
  }
  flush();
  return out;
}

/** Hours the timeline shows: 08-18 at least, wider when the day is. */
export function hourRange(placed: Placed[], nowMin?: number): { from: number; to: number } {
  let from = 8;
  let to = 18;
  for (const p of placed) {
    from = Math.min(from, Math.floor(p.start / 60));
    to = Math.max(to, Math.ceil(Math.max(p.end, p.start + MIN_SLOT) / 60));
  }
  if (nowMin !== undefined) {
    from = Math.min(from, Math.floor(nowMin / 60));
    to = Math.max(to, Math.ceil(nowMin / 60));
  }
  return { from: Math.max(0, from), to: Math.min(24, to) };
}

export function nowMinutes(now: Date): number {
  return now.getHours() * 60 + now.getMinutes();
}

// ───────────── Organisation ─────────────

export type Bucket = "today" | "tomorrow" | "soon" | "priority" | "later" | "done";

const byUrgency = (x: Task, y: Task) => (x.dueDay ?? "9").localeCompare(y.dueDay ?? "9") || y.priority - x.priority || x.title.localeCompare(y.title);

/** Late and due today first, then tomorrow, the next two weeks, the priorities with no near date,
 *  the rest, and what was done. Each task appears once; empty buckets are left out. */
export function organise(list: Task[], today: string): Array<{ bucket: Bucket; tasks: Task[] }> {
  const g: Record<Bucket, Task[]> = { today: [], tomorrow: [], soon: [], priority: [], later: [], done: [] };
  for (const task of list) {
    if (task.done) g.done.push(task);
    else if (task.dueDay) {
      const n = daysBetween(today, task.dueDay);
      if (n <= 0) g.today.push(task);
      else if (n === 1) g.tomorrow.push(task);
      else if (n <= 14) g.soon.push(task);
      else (task.priority >= 2 ? g.priority : g.later).push(task);
    } else (task.priority >= 2 ? g.priority : g.later).push(task);
  }
  g.priority.sort((x, y) => y.priority - x.priority || byUrgency(x, y));
  for (const k of ["today", "tomorrow", "soon", "later"] as const) g[k].sort(byUrgency);
  g.done.sort((x, y) => (y.dueDay ?? "").localeCompare(x.dueDay ?? "") || x.title.localeCompare(y.title));
  const order: Bucket[] = ["today", "tomorrow", "soon", "priority", "later", "done"];
  return order.map((bucket) => ({ bucket, tasks: g[bucket] })).filter((b) => b.tasks.length > 0);
}

/** The few tasks worth a glance on Today: late first, then today, then the high priorities and what is due tomorrow. */
export function topTasks(list: Task[], today: string, n = 3): Task[] {
  const score = (task: Task) => {
    const d = task.dueDay ? daysBetween(today, task.dueDay) : null;
    if (d !== null && d < 0) return 4;
    if (d === 0) return 3;
    if (task.priority >= 2 && (d === null || d <= 7)) return 2;
    if (d === 1) return 1;
    return 0;
  };
  return list
    .filter((task) => !task.done && score(task) > 0)
    .sort((x, y) => score(y) - score(x) || y.priority - x.priority || byUrgency(x, y))
    .slice(0, n);
}

// ───────────── projects ─────────────

export interface ProjectLine {
  id: string;
  title: string;
  module: string | null;
  day: string | null;
  inDays: number | null;
  late: boolean;
  /** Hub stage, for a personal project. */
  stage: string | null;
  /** Tasks of the project: done and all. */
  done: number;
  total: number;
}

const STAGE_ORDER = ["idea", "concept", "prototype", "mvp", "dev", "final", "pitch", "done"];

/** Active projects (school ones by deadline, personal ones by stage), those in their final review, and those finished. */
export function projectsOverview(p: Projects | undefined, tasks: Task[] | undefined, today: string): { active: ProjectLine[]; review: ProjectLine[]; finished: ProjectLine[] } {
  const progress = (id: string) => {
    const mine = (tasks ?? []).filter((x) => x.project === id);
    return { done: mine.filter((x) => x.done).length, total: mine.length };
  };
  const active: ProjectLine[] = [];
  const review: ProjectLine[] = [];
  const finished: ProjectLine[] = [];
  for (const s of p?.school ?? []) {
    const n = s.day ? daysBetween(today, s.day) : null;
    const late = s.state === "overdue";
    const line: ProjectLine = { id: s.id, title: s.title, module: s.module, day: s.day, inDays: n, late, stage: null, ...progress(s.id) };
    if (!late && n !== null && n < 0) finished.push(line);
    else active.push(line);
  }
  for (const h of p?.hub ?? []) {
    const line: ProjectLine = { id: h.id, title: h.title, module: null, day: null, inDays: null, late: false, stage: h.stage, ...progress(h.id) };
    (h.stage === "final" ? review : h.stage === "done" ? finished : active).push(line);
  }
  const rank = (l: ProjectLine) => (l.late ? -1 : l.inDays !== null ? l.inDays : 1000 + STAGE_ORDER.indexOf(l.stage ?? ""));
  active.sort((a, b) => rank(a) - rank(b) || a.title.localeCompare(b.title));
  return { active, review, finished: finished.slice(0, 5) };
}
