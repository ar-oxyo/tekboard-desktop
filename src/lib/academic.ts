// The "Parcours" part of Stats, kept pure: MY Epitech marks read into module, kind and name,
// the filters they allow, grade counts and the presence trend. Nothing is guessed: what the
// site does not give stays null and the screen says so.
import type { Academic } from "./api";

type Mark = Academic["marks"][number];

/** A mark with its title split the way MY Epitech writes it: `G1 - Mathematics - Follow-up - 101pong`. */
export interface MarkView {
  key: string;
  /** The code that starts the title (`G1`, `B2`…), when there is one. */
  stage: string | null;
  module: string | null;
  /** `Follow-up`, `Defense`, `MCQ`… : the first part of the event title. */
  kind: string | null;
  /** What was marked (`101pong`), or null when the kind says it all (`MCQ`). */
  name: string | null;
  title: string;
  date: string | null;
  mark: number | null;
  evaluator: string | null;
  comment: string | null;
}

const STAGE = /^[A-Z]{1,3}\d{1,2}$/;
const SEP = " - ";

export function readMark(m: Mark, i = 0): MarkView {
  const base = { key: `${m.title}-${m.date ?? i}`, title: m.title, date: m.date, mark: m.mark, evaluator: m.evaluator, comment: m.comment };
  const event = m.event?.trim() || null;
  let prefix: string[];
  let kind: string | null = null;
  let name: string | null = null;
  if (event && (m.title === event || m.title.endsWith(SEP + event))) {
    // The event title is the end of the full title: what comes before it is the module.
    prefix = m.title === event ? [] : m.title.slice(0, -(event.length + SEP.length)).split(SEP);
    const [k, ...rest] = event.split(SEP);
    kind = k;
    name = rest.length > 0 ? rest.join(SEP) : null;
  } else {
    // No event to lean on: stage, module, kind, then the name.
    const parts = m.title.split(SEP);
    if (parts.length >= 4 || (parts.length === 3 && STAGE.test(parts[0]))) {
      name = parts.pop()!;
      if (parts.length >= 3) kind = parts.pop()!;
    } else {
      name = parts.pop()!;
    }
    prefix = parts;
  }
  const stage = prefix.length > 0 && STAGE.test(prefix[0]) ? prefix.shift()! : null;
  const module = prefix.join(SEP).trim() || null;
  return { ...base, stage, module, kind, name };
}

export interface MarkFilter {
  stage: string | null;
  module: string | null;
  kind: string | null;
  query: string;
}

export const NO_FILTER: MarkFilter = { stage: null, module: null, kind: null, query: "" };

/** The values each filter can take, sorted, from the marks themselves. */
export function markChoices(marks: MarkView[]) {
  const sorted = (xs: Array<string | null>) => [...new Set(xs.filter((x): x is string => !!x))].sort((a, b) => a.localeCompare(b));
  return { stages: sorted(marks.map((m) => m.stage)), modules: sorted(marks.map((m) => m.module)), kinds: sorted(marks.map((m) => m.kind)) };
}

export function filterMarks(marks: MarkView[], f: MarkFilter): MarkView[] {
  const q = f.query.trim().toLowerCase();
  return marks.filter(
    (m) =>
      (!f.stage || m.stage === f.stage) &&
      (!f.module || m.module === f.module) &&
      (!f.kind || m.kind === f.kind) &&
      (!q || [m.title, m.evaluator ?? "", m.comment ?? ""].some((s) => s.toLowerCase().includes(q))),
  );
}

export interface MarkGroup {
  /** null: marks whose title names no module. */
  module: string | null;
  stage: string | null;
  marks: MarkView[];
  latest: string | null;
}

/** Marks by module, the module marked most recently first; marks newest first inside a group. */
export function groupMarks(marks: MarkView[]): MarkGroup[] {
  const by = new Map<string, MarkGroup>();
  for (const m of marks) {
    const id = m.module ?? "";
    const g = by.get(id) ?? { module: m.module, stage: m.stage, marks: [], latest: null };
    g.marks.push(m);
    if (g.stage !== m.stage) g.stage = null;
    if (m.date && (!g.latest || m.date > g.latest)) g.latest = m.date;
    by.set(id, g);
  }
  const newest = (a: MarkView, b: MarkView) => (b.date ?? "").localeCompare(a.date ?? "");
  const groups = [...by.values()];
  for (const g of groups) g.marks.sort(newest);
  return groups.sort((a, b) => (a.module === null ? 1 : b.module === null ? -1 : (b.latest ?? "").localeCompare(a.latest ?? "") || a.module.localeCompare(b.module)));
}

/** The most recent marks that carry a value, newest first. */
export function latestMarks(marks: MarkView[], n = 1): MarkView[] {
  return marks
    .filter((m) => m.mark !== null && m.date)
    .sort((a, b) => b.date!.localeCompare(a.date!))
    .slice(0, n);
}

export interface PresenceTrend {
  /** Seconds logged over the last `days` days of the data. */
  current: number;
  /** The same over the days before, or null when the data does not go back that far. */
  previous: number | null;
  days: number;
  /** Last day of the data (YYYY-MM-DD). */
  until: string;
}

const dayNumber = (d: string) => Math.round(Date.parse(`${d}T12:00:00Z`) / 86_400_000);

/** Presence over the last `days` calendar days of the data against the `days` before. */
export function presenceTrend(logtime: Academic["logtime"], days = 7): PresenceTrend | null {
  if (logtime.length === 0) return null;
  const sorted = [...logtime].sort((a, b) => a.date.localeCompare(b.date));
  const until = sorted[sorted.length - 1].date;
  const end = dayNumber(until);
  const first = dayNumber(sorted[0].date);
  const sum = (from: number, to: number) => sorted.filter((d) => dayNumber(d.date) >= from && dayNumber(d.date) <= to).reduce((n, d) => n + d.mine, 0);
  const current = sum(end - days + 1, end);
  const previous = first <= end - 2 * days + 1 ? sum(end - 2 * days + 1, end - days) : null;
  return { current, previous, days, until };
}

/** Units with a final grade (anything but "in progress" or none), and how many of each. */
export function gradeCounts(units: Academic["units"]) {
  const graded = units.filter((u) => u.grade && u.grade !== "in progress");
  const counts = new Map<string, number>();
  for (const u of graded) counts.set(u.grade!, (counts.get(u.grade!) ?? 0) + 1);
  const order = (g: string) => (/^[A-F]$/.test(g) ? g.charCodeAt(0) : 100);
  return { graded: graded.length, total: units.length, counts: [...counts.entries()].sort((a, b) => order(a[0]) - order(b[0]) || a[0].localeCompare(b[0])) };
}
