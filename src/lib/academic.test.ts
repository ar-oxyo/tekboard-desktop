import { describe, expect, it } from "vitest";
import { filterMarks, gradeCounts, groupMarks, latestMarks, markChoices, NO_FILTER, presenceTrend, readMark } from "./academic";

const mark = (title: string, event: string | null, date: string | null = null, value: number | null = null) => ({ title, event, date, mark: value, evaluator: null, comment: null });

describe("readMark", () => {
  it("splits a full title with the event part the site gives", () => {
    const m = readMark(mark("G1 - Mathematics - Follow-up - 101pong", "Follow-up - 101pong"));
    expect([m.stage, m.module, m.kind, m.name]).toEqual(["G1", "Mathematics", "Follow-up", "101pong"]);
  });

  it("keeps a module that itself contains the separator", () => {
    const m = readMark(mark("B1 - KYT/CAT - IT Fundamentals - Exam - Attempt 1/2", "Exam - Attempt 1/2"));
    expect([m.stage, m.module, m.kind, m.name]).toEqual(["B1", "KYT/CAT - IT Fundamentals", "Exam", "Attempt 1/2"]);
  });

  it("takes a single-word event as the kind, with no name", () => {
    const m = readMark(mark("G1 - Professional Communication - MCQ", "MCQ"));
    expect([m.stage, m.module, m.kind, m.name]).toEqual(["G1", "Professional Communication", "MCQ", null]);
  });

  it("falls back on the title alone without an event, and guesses nothing from a plain title", () => {
    expect(readMark(mark("G1 - Mathematics - Follow-up - 102architect", null))).toMatchObject({ stage: "G1", module: "Mathematics", kind: "Follow-up", name: "102architect" });
    expect(readMark(mark("my_ls", null))).toMatchObject({ stage: null, module: null, kind: null, name: "my_ls" });
    expect(readMark(mark("Review", "Review"))).toMatchObject({ stage: null, module: null, kind: "Review", name: null });
  });
});

describe("marks lists", () => {
  const marks = [
    mark("G1 - Mathematics - Follow-up - 101pong", "Follow-up - 101pong", "2026-11-02", 14),
    mark("G1 - Mathematics - Follow-up - 102architect", "Follow-up - 102architect", "2026-11-16", null),
    mark("G1 - English - TEPitech", "TEPitech", "2026-09-18", 735),
    mark("Lonely", null, null, 3),
  ].map((m, i) => readMark(m, i));

  it("offers only the values present", () => {
    expect(markChoices(marks)).toEqual({ stages: ["G1"], modules: ["English", "Mathematics"], kinds: ["Follow-up", "TEPitech"] });
  });

  it("filters by module, kind and text", () => {
    expect(filterMarks(marks, { ...NO_FILTER, module: "Mathematics" })).toHaveLength(2);
    expect(filterMarks(marks, { ...NO_FILTER, kind: "TEPitech" }).map((m) => m.module)).toEqual(["English"]);
    expect(filterMarks(marks, { ...NO_FILTER, query: "ARCHI" })).toHaveLength(1);
  });

  it("groups by module, most recent first, marks without module last", () => {
    const g = groupMarks(marks);
    expect(g.map((x) => x.module)).toEqual(["Mathematics", "English", null]);
    expect(g[0].marks.map((m) => m.name)).toEqual(["102architect", "101pong"]);
    expect(g[0].latest).toBe("2026-11-16");
  });

  it("the latest mark is the newest that has a value", () => {
    expect(latestMarks(marks).map((m) => m.name)).toEqual(["101pong"]);
  });
});

describe("presenceTrend", () => {
  const days = (n: number, secs: (i: number) => number) =>
    Array.from({ length: n }, (_, i) => ({ date: new Date(Date.UTC(2026, 10, 1 + i)).toISOString().slice(0, 10), mine: secs(i), promo: null }));

  it("compares the last seven days with the seven before", () => {
    const t = presenceTrend(days(14, (i) => (i < 7 ? 3600 : 7200)))!;
    expect([t.current, t.previous, t.until]).toEqual([7 * 7200, 7 * 3600, "2026-11-14"]);
  });

  it("says nothing about the past when the data is too short", () => {
    expect(presenceTrend(days(10, () => 3600))!.previous).toBeNull();
    expect(presenceTrend([])).toBeNull();
  });

  it("counts calendar days, not entries, when days are missing", () => {
    const sparse = days(14, () => 3600).filter((_, i) => i % 2 === 0);
    // Days 0, 2…12 kept: the last seven calendar days (6 to 12) hold four of them.
    expect(presenceTrend(sparse)!.current).toBe(4 * 3600);
  });
});

describe("gradeCounts", () => {
  it("counts final grades only, letters first", () => {
    const u = (grade: string | null) => ({ title: "x", grade, credits: null, validated: 0, total: 0, countsInGpa: null, alert: null, outcomes: [] });
    expect(gradeCounts([u("B"), u("A"), u("Acquis"), u("in progress"), u(null), u("A")])).toEqual({ graded: 4, total: 6, counts: [["A", 2], ["B", 1], ["Acquis", 1]] });
  });
});
