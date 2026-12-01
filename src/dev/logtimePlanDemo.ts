// Dev-only (never in production builds): a small mirror of the backend's `logplan::plan_week`
// (periods left out), so the demo's Logtime page reacts to the editor with realistic figures.
import type { DayKind, LogtimePlan, WeekPlan } from "../lib/api";

const H = 3600;
const TOL = 900;
const addDays = (iso: string, n: number) => new Date(new Date(`${iso}T12:00`).getTime() + n * 86_400_000).toLocaleDateString("sv-SE");

export function demoWeek(plan: LogtimePlan, doneHours: number[], monday: string, t: number): WeekPlan {
  const dates = Array.from({ length: 7 }, (_, i) => addDays(monday, i));
  const done = doneHours.map((h) => h * H);
  const kind = (i: number): DayKind => {
    const d = dates[i];
    if (plan.vacations.some((v) => v.from <= d && d <= v.to)) return "vacation";
    const e = plan.exceptions.find((x) => x.date === d);
    if (e) return e.rest ? "off" : "work";
    return plan.days.includes(i) ? "work" : "rest";
  };
  const kinds = dates.map((_, i) => kind(i));
  const given = plan.days.map((d) => plan.dayGoalHours[d]).filter((g): g is number => g != null);
  const mean = given.length ? given.reduce((a, b) => a + b, 0) / given.length : 1;
  const weight = (i: number) => plan.dayGoalHours[i] ?? mean;
  const total = plan.days.reduce((a, d) => a + weight(d), 0);
  const share = dates.map((d, i) => {
    if (kinds[i] === "vacation") return 0;
    const e = plan.exceptions.find((x) => x.date === d);
    if (e && !e.rest && e.goalHours) return e.goalHours * H;
    return plan.days.includes(i) && total > 0 ? (plan.weekGoalHours * H * weight(i)) / total : 0;
  });
  const due = kinds.map((k) => k === "work");
  const allOff = !due.some(Boolean);
  const goal = allOff ? 0 : share.reduce((a, b) => a + b, 0);
  const dueShares = share.reduce((a, s, i) => a + (due[i] ? s : 0), 0);
  const planned = share.map((s, i) => (!due[i] ? 0 : dueShares > 0 ? (goal * s) / dueShares : goal / due.filter(Boolean).length));
  const doneTotal = done.reduce((a, b) => a + b, 0);
  const remaining = Math.max(0, goal - doneTotal);
  const ahead = [0, 1, 2, 3, 4, 5, 6].filter((i) => i >= t && due[i]);
  const aw = ahead.reduce((a, i) => a + (dueShares > 0 ? share[i] : 1), 0);
  const spread = (i: number) => (remaining > 0 && aw > 0 && ahead.includes(i) ? (remaining * (dueShares > 0 ? share[i] : 1)) / aw : 0);
  const before = planned.slice(0, t).reduce((a, b) => a + b, 0);
  const through = before + planned[t];
  const reached = goal > 0 && doneTotal >= goal;
  const pace = allOff || goal <= 0 ? "none" : doneTotal < before - TOL ? "behind" : doneTotal > through + TOL ? "ahead" : "on_track";
  return {
    start: monday,
    end: addDays(monday, 6),
    doneSeconds: doneTotal,
    goalSeconds: goal,
    remainingSeconds: remaining,
    reached,
    allOff,
    expectedBeforeToday: before,
    expectedThroughToday: through,
    deltaSeconds: doneTotal - before,
    pace,
    todayLeftSeconds: spread(t),
    daysLeft: ahead.length,
    unallocated: remaining > 0 && ahead.length === 0,
    days: dates.map((date, i) => ({
      date,
      weekday: i,
      kind: kinds[i],
      due: due[i],
      done: done[i],
      expected: i < t ? planned[i] : i === t && due[i] ? done[i] + spread(i) : spread(i),
      late: due[i] && i < t && !reached && done[i] < planned[i] - TOL,
      today: i === t,
      future: i > t,
      exception: plan.exceptions.some((e) => e.date === date),
      period: false,
    })),
  };
}
