import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { addDays, dueSoon, freshness, groupTasks, itemsOn, newest, nowAndNext, parseCopy, week, weekStart, type Agenda, type AgendaItem, type Projects, type Task } from "./data";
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
