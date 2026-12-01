import { describe, expect, it } from "vitest";
import { DEFAULT_LOGTIME_PLAN, planWorkDays } from "./logtimePlan";
import { DEFAULT_PREFS, freeSlots, isWorkDay } from "./plan";

describe("logtime plan as the planner sees it", () => {
  it("turns Monday-first days into weekdays from Sunday", () => {
    expect(planWorkDays(DEFAULT_LOGTIME_PLAN).workDays).toEqual([1, 2, 3, 4, 5]);
    expect(planWorkDays({ ...DEFAULT_LOGTIME_PLAN, days: [5, 6] }).workDays).toEqual([0, 6]);
  });
  it("lists absences and rest exceptions as dates, across a year change", () => {
    const plan = { ...DEFAULT_LOGTIME_PLAN, vacations: [{ from: "2026-12-30", to: "2027-01-02", label: null }], exceptions: [{ date: "2026-12-10", rest: true, goalHours: null }, { date: "2026-12-11", rest: false, goalHours: 3 }] };
    expect(planWorkDays(plan).offDates).toEqual(["2026-12-10", "2026-12-30", "2026-12-31", "2027-01-01", "2027-01-02"]);
  });
  it("keeps work off an absence", () => {
    const prefs = { ...DEFAULT_PREFS, workDays: [1, 2, 3, 4, 5], offDates: ["2026-11-25"] };
    const wed = new Date(2026, 10, 25).getTime();
    expect(isWorkDay(prefs, wed)).toBe(false);
    expect(isWorkDay(prefs, new Date(2026, 10, 26).getTime())).toBe(true);
    expect(freeSlots([], prefs, wed + 9 * 3600e3, wed + 18 * 3600e3)).toEqual([]);
  });
});
