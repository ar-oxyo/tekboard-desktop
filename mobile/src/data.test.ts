import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import {
  addDays,
  dueSoon,
  focusOf,
  freshness,
  groupTasks,
  hourRange,
  itemsOn,
  minutesUntil,
  momentOf,
  newest,
  nowAndNext,
  organise,
  parseCopy,
  placeDay,
  projectsOverview,
  rhythmOf,
  splitDay,
  topTasks,
  week,
  weekStart,
  type Agenda,
  type AgendaItem,
  type Projects,
  type Stats,
  type Task,
} from "./data";
import { en } from "./en";

const item = (o: Partial<AgendaItem>): AgendaItem => ({ kind: "activity", title: "x", day: "2026-11-30", start: null, end: null, until: null, module: null, room: null, mine: true, mandatory: false, exam: false, cancelled: false, done: false, ...o });

describe("freshness", () => {
  it("says how old the newest copy is, and when it is stale", () => {
    const now = 1_790_000_000;
    expect(freshness(now - 3 * 3600, now)).toEqual({ text: "Données de ton ordinateur, il y a 3 h", stale: false });
    expect(freshness(now - 20, now).text).toContain("à l'instant");
    expect(freshness(now - 25 * 60, now).text).toContain("il y a 25 min");
    expect(freshness(now - 2 * 86_400, now)).toEqual({ text: "Données de ton ordinateur, il y a 2 j", stale: true });
    expect(freshness(null, now).stale).toBe(true);
    expect(newest({ stats: { schema: 1, generatedAt: 5, todayMinutes: 0, weekMinutes: 0, tasksDoneWeek: 0, tasksOpen: 0 }, tasks: { schema: 1, generatedAt: 9, tasks: [] } })).toBe(9);
  });
});

describe("agenda", () => {
  const a: Agenda = {
    schema: 1,
    generatedAt: 1,
    items: [
      item({ title: "B", start: "2026-11-30T14:00:00+01:00", end: "2026-11-30T15:00:00+01:00" }),
      item({ title: "A", start: "2026-11-30T09:00:00+01:00", end: "2026-11-30T10:30:00+01:00" }),
      item({ title: "Hackathon", kind: "event", day: "2026-11-29", until: "2026-12-01" }),
      item({ title: "Autre jour", day: "2026-12-02" }),
    ],
  };
  it("lists a day in order, with the items that span it", () => {
    expect(itemsOn(a, "2026-11-30").map((i) => i.title)).toEqual(["Hackathon", "A", "B"]);
    expect(itemsOn(a, "2026-12-01").map((i) => i.title)).toEqual(["Hackathon"]);
  });
  it("finds what is on now and what comes next", () => {
    const day = itemsOn(a, "2026-11-30");
    expect(nowAndNext(day, new Date("2026-11-30T09:30:00+01:00")).now?.title).toBe("A");
    expect(nowAndNext(day, new Date("2026-11-30T11:00:00+01:00"))).toMatchObject({ now: null, next: { title: "B" } });
  });
  it("builds a week from Monday", () => {
    expect(weekStart("2026-12-03")).toBe("2026-11-30");
    expect(weekStart("2026-11-30")).toBe("2026-11-30");
    expect(weekStart("2026-12-06")).toBe("2026-11-30");
    const w = week(a, "2026-11-30");
    expect(w.map((d) => d.day)).toEqual(["2026-11-30", "2026-12-01", "2026-12-02", "2026-12-03", "2026-12-04", "2026-12-05", "2026-12-06"]);
    expect(w[2].items.map((i) => i.title)).toEqual(["Autre jour"]);
    expect(addDays("2026-12-31", 1)).toBe("2027-01-01");
  });
});

describe("hand-ins and tasks", () => {
  it("merges the board and the agenda's deadlines, soonest first, without duplicates", () => {
    const p: Projects = {
      schema: 1,
      generatedAt: 1,
      school: [
        { id: "1", title: "Minishell", module: "PSU", day: "2026-12-01", at: null, state: "upcoming", starts: null },
        { id: "2", title: "Radar", module: null, day: "2026-11-28", at: null, state: "overdue", starts: null },
        { id: "3", title: "Loin", module: null, day: "2027-02-01", at: null, state: "upcoming", starts: null },
      ],
      hub: [],
    };
    const a: Agenda = { schema: 1, generatedAt: 1, items: [item({ kind: "deadline", title: "Minishell", day: "2026-12-01" }), item({ kind: "deadline", title: "Rendu Minishell", module: "PSU", day: "2026-12-01" }), item({ kind: "deadline", title: "Quiz", day: "2026-12-05" })] };
    expect(dueSoon(p, a, "2026-11-30").map((d) => [d.title, d.inDays])).toEqual([
      ["Radar", -2],
      ["Minishell", 1],
      ["Quiz", 5],
    ]);
  });
  it("groups tasks by when they are due", () => {
    const tk = (id: number, dueDay: string | null, done = false): Task => ({ id, title: `t${id}`, priority: 1, dueDay, done, project: null, parent: null });
    const g = groupTasks([tk(1, "2026-11-29"), tk(2, "2026-11-30"), tk(3, "2026-12-04"), tk(4, "2026-12-20"), tk(5, null), tk(6, "2026-11-30", true)], "2026-11-30");
    expect(g.map((x) => [x.group, x.tasks.map((t) => t.id)])).toEqual([
      ["late", [1]],
      ["today", [2]],
      ["week", [3]],
      ["later", [4]],
      ["someday", [5]],
      ["done", [6]],
    ]);
  });
});

describe("copies", () => {
  it("accepts only the shape the desktop sends", () => {
    expect(parseCopy("tasks", '{"schema":1,"generatedAt":3,"tasks":[]}')).toMatchObject({ generatedAt: 3 });
    expect(() => parseCopy("tasks", '{"schema":2,"generatedAt":3,"tasks":[]}')).toThrow();
    expect(() => parseCopy("agenda", '{"schema":1,"generatedAt":3}')).toThrow();
    expect(() => parseCopy("stats", "pas du json")).toThrow();
  });
});

const at = (h: number, m = 0, day = 30) => new Date(2026, 10, day, h, m).toISOString();
const tk = (id: number, o: Partial<Task> = {}): Task => ({ id, title: `t${id}`, priority: 0, dueDay: null, done: false, project: null, parent: null, ...o });

describe("moment of the day", () => {
  it("cuts the day into morning, day and evening", () => {
    expect(momentOf(new Date(2026, 10, 30, 4, 59))).toBe("evening");
    expect(momentOf(new Date(2026, 10, 30, 5, 0))).toBe("morning");
    expect(momentOf(new Date(2026, 10, 30, 11, 59))).toBe("morning");
    expect(momentOf(new Date(2026, 10, 30, 12, 0))).toBe("day");
    expect(momentOf(new Date(2026, 10, 30, 17, 59))).toBe("day");
    expect(momentOf(new Date(2026, 10, 30, 18, 0))).toBe("evening");
  });
  it("puts forward the day, the next event or tomorrow", () => {
    const day = [item({ start: at(14), end: at(16) })];
    expect(focusOf(day, new Date(2026, 10, 30, 8))).toBe("day");
    expect(focusOf(day, new Date(2026, 10, 30, 13))).toBe("now");
    expect(focusOf(day, new Date(2026, 10, 30, 15))).toBe("now");
    expect(focusOf(day, new Date(2026, 10, 30, 16, 30))).toBe("tomorrow");
    expect(focusOf(day, new Date(2026, 10, 30, 20))).toBe("tomorrow");
  });
  it("counts the minutes before an event", () => {
    expect(minutesUntil(at(14), new Date(2026, 10, 30, 13, 25))).toBe(35);
  });
});

describe("day layout", () => {
  it("sets apart what lasts all day", () => {
    const { allDay, timed } = splitDay([item({ title: "a", start: at(9), end: at(10) }), item({ title: "h", kind: "event", start: null }), item({ title: "multi", kind: "event", day: "2026-11-29", start: at(9, 0, 29), until: "2026-12-01" })], "2026-11-30");
    expect(timed.map((i) => i.title)).toEqual(["a"]);
    expect(allDay.map((i) => i.title)).toEqual(["h", "multi"]);
  });
  it("puts simultaneous items side by side and leaves the others full width", () => {
    const p = placeDay([
      item({ title: "A", start: at(9), end: at(10, 30) }),
      item({ title: "B", start: at(10), end: at(11) }),
      item({ title: "C", start: at(10, 15), end: at(10, 45) }),
      item({ title: "D", start: at(14), end: at(15) }),
    ]);
    const by = Object.fromEntries(p.map((x) => [x.item.title, [x.col, x.cols]]));
    expect(by).toEqual({ A: [0, 3], B: [1, 3], C: [2, 3], D: [0, 1] });
  });
  it("reuses a column once its item is over, and gives a point item a slot", () => {
    const p = placeDay([item({ title: "A", start: at(9), end: at(11) }), item({ title: "B", start: at(9, 30), end: at(10, 15) }), item({ title: "C", start: at(10, 15), end: at(11) }), item({ kind: "deadline", title: "Rendu", start: at(23, 42) })]);
    const by = Object.fromEntries(p.map((x) => [x.item.title, [x.col, x.cols, x.end - x.start]]));
    expect(by.A).toEqual([0, 2, 120]);
    expect(by.B).toEqual([1, 2, 45]);
    expect(by.C).toEqual([1, 2, 45]);
    expect(by.Rendu).toEqual([0, 1, 30]);
  });
  it("widens the timeline for early and late items", () => {
    expect(hourRange(placeDay([item({ start: at(10), end: at(11) })]))).toEqual({ from: 8, to: 18 });
    expect(hourRange(placeDay([item({ start: at(6, 30), end: at(7) }), item({ start: at(20), end: at(21, 15) })]))).toEqual({ from: 6, to: 22 });
    expect(hourRange([], 23 * 60)).toEqual({ from: 8, to: 23 });
  });
});

describe("Organisation", () => {
  it("files each task once, late and today first", () => {
    const g = organise(
      [
        tk(1, { dueDay: "2026-11-28" }),
        tk(2, { dueDay: "2026-11-30", priority: 3 }),
        tk(3, { dueDay: "2026-12-01" }),
        tk(4, { dueDay: "2026-12-10" }),
        tk(5, { dueDay: "2027-02-01", priority: 3 }),
        tk(6, { priority: 2 }),
        tk(7, { priority: 1 }),
        tk(8, { done: true, dueDay: "2026-11-29" }),
      ],
      "2026-11-30",
    );
    expect(g.map((x) => [x.bucket, x.tasks.map((t) => t.id)])).toEqual([
      ["today", [1, 2]],
      ["tomorrow", [3]],
      ["soon", [4]],
      ["priority", [5, 6]],
      ["later", [7]],
      ["done", [8]],
    ]);
  });
  it("picks at most three tasks for Today, the most pressing first", () => {
    const top = topTasks([tk(1, { dueDay: "2026-11-30" }), tk(2, { dueDay: "2026-11-29" }), tk(3, { priority: 3 }), tk(4, { dueDay: "2026-12-01" }), tk(5, { priority: 1, dueDay: "2026-12-20" }), tk(6, { done: true, dueDay: "2026-11-29" })], "2026-11-30");
    expect(top.map((x) => x.id)).toEqual([2, 1, 3]);
  });
});

describe("projects", () => {
  const p: Projects = {
    schema: 1,
    generatedAt: 1,
    school: [
      { id: "a", title: "A", module: "M", day: "2026-12-05", at: null, state: "upcoming", starts: null },
      { id: "b", title: "B", module: null, day: "2026-11-28", at: null, state: "overdue", starts: null },
      { id: "c", title: "C", module: null, day: "2026-11-01", at: null, state: "unknown", starts: null },
    ],
    hub: [
      { id: "h1", title: "H1", stage: "prototype" },
      { id: "h2", title: "H2", stage: "final" },
      { id: "h3", title: "H3", stage: "done" },
    ],
  };
  it("sorts active, in final review and finished, with the real progress", () => {
    const o = projectsOverview(p, [tk(1, { project: "a", done: true }), tk(2, { project: "a" }), tk(3, { project: "a" })], "2026-11-30");
    expect(o.active.map((x) => x.id)).toEqual(["b", "a", "h1"]);
    expect(o.active.find((x) => x.id === "a")).toMatchObject({ done: 1, total: 3, inDays: 5 });
    expect(o.active[0].late).toBe(true);
    expect(o.review.map((x) => x.id)).toEqual(["h2"]);
    expect(o.finished.map((x) => x.id)).toEqual(["c", "h3"]);
  });
});

describe("rhythm (optional field of the stats copy)", () => {
  const base: Stats = { schema: 1, generatedAt: 1, todayMinutes: 0, weekMinutes: 0, tasksDoneWeek: 0, tasksOpen: 0 };
  it("is read only when it has the agreed shape", () => {
    expect(rhythmOf(undefined)).toBeNull();
    expect(rhythmOf(base)).toBeNull();
    expect(rhythmOf({ ...base, rhythm: { weekGoalMinutes: 2100, dayMinutes: [60, 0, 0, 0, 0, 0, 0] } })).toEqual({ weekGoalMinutes: 2100, dayMinutes: [60, 0, 0, 0, 0, 0, 0] });
    expect(rhythmOf({ ...base, rhythm: { weekGoalMinutes: 0, dayMinutes: [1, 2, 3, 4, 5, 6, 7] } })).toBeNull();
    expect(rhythmOf({ ...base, rhythm: { weekGoalMinutes: 10, dayMinutes: [1, 2] } })).toBeNull();
    expect(rhythmOf({ ...base, rhythm: "x" })).toBeNull();
  });
});

describe("English", () => {
  it("has every French text of the page", () => {
    const missing: string[] = [];
    const dir = join(__dirname);
    for (const f of readdirSync(dir).filter((f) => /\.tsx?$/.test(f) && !f.endsWith(".test.ts"))) {
      for (const m of readFileSync(join(dir, f), "utf8").matchAll(/\bt\("((?:[^"\\]|\\.)*)"/g)) if (!(m[1] in en)) missing.push(`${f}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });
});
