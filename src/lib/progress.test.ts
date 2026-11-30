import { describe, expect, it } from "vitest";
import type { PlanEvent, WorkLog } from "./api";
import { isWorking, projectProgress, STATUSES, workedMinutes } from "./progress";

describe("projectProgress", () => {
  it("prefers the student's estimate, then tasks, then milestones", () => {
    const tasks = { done: 3, total: 8 };
    const milestones = { done: 1, total: 4 };
    expect(projectProgress({ manualPct: 60, tasks, milestones })).toMatchObject({ pct: 60, source: "manual", label: "estimé par toi" });
    expect(projectProgress({ manualPct: null, tasks, milestones })).toMatchObject({ pct: 38, source: "tasks", done: 3, total: 8, label: "3 tâches sur 8" });
    expect(projectProgress({ manualPct: null, tasks: null, milestones })).toMatchObject({ pct: 25, source: "milestones", label: "1 jalon sur 4" });
  });

  it("gives no percentage at all when nothing measures the work", () => {
    expect(projectProgress({ manualPct: null, tasks: null })).toBeNull();
    expect(projectProgress({ manualPct: null, tasks: { done: 0, total: 0 }, milestones: { done: 0, total: 0 } })).toBeNull();
  });

  it("keeps the figure between 0 and 100 and says a single task in the singular", () => {
    expect(projectProgress({ manualPct: 140, tasks: null })?.pct).toBe(100);
    expect(projectProgress({ manualPct: -5, tasks: null })?.pct).toBe(0);
    expect(projectProgress({ manualPct: 0, tasks: { done: 8, total: 8 } })).toMatchObject({ pct: 0, source: "manual" });
    expect(projectProgress({ manualPct: null, tasks: { done: 1, total: 1 } })).toMatchObject({ pct: 100, label: "1 tâche sur 1" });
    expect(projectProgress({ manualPct: null, tasks: { done: 0, total: 3 } })?.label).toBe("0 tâche sur 3");
  });
});

describe("statuses", () => {
  it("lists the five statuses and knows which ones are worked on", () => {
    expect(STATUSES).toEqual(["todo", "in_progress", "paused", "review", "done"]);
    expect(STATUSES.filter(isWorking)).toEqual(["in_progress", "review"]);
  });
});

describe("workedMinutes", () => {
  const ev = (id: number, start: number, end: number, done: boolean, project = "/p"): PlanEvent => ({ id, kind: "session", title: "s", start, end, allDay: false, project, taskId: null, color: null, notes: "", origin: "me", done, category: null });
  const log = (project: string, seconds: number): WorkLog => ({ id: 1, project, taskId: null, title: "", startedAt: 0, seconds });
  const now = 100_000 * 1000;

  it("counts logged focus time, or done sessions when they are more, never planned time", () => {
    const events = [ev(1, 1000, 1000 + 3600, true), ev(2, 90_000, 90_000 + 1800, false), ev(3, 200_000, 203_600, false)];
    expect(workedMinutes([log("/p", 1800)], events, "/p", now)).toBe(60);
    expect(workedMinutes([log("/p", 7200)], events, "/p", now)).toBe(120);
    expect(workedMinutes([log("/other", 7200)], [], "/p", now)).toBe(0);
  });
});
