// The personal logtime plan: defaults, small editing helpers and what the planner takes from it.
// The spreading of the week itself is computed by the backend (`logplan::plan_week`).
import type { LogtimePlan } from "./api";

export const DEFAULT_LOGTIME_PLAN: LogtimePlan = { days: [0, 1, 2, 3, 4], weekGoalHours: 30, dayGoalHours: [null, null, null, null, null, null, null], periods: [], exceptions: [], vacations: [] };

const DAY_MS = 86_400_000;

/** Every ISO date from `from` to `to` (bounded), at noon to stay clear of daylight-saving shifts. */
function datesBetween(from: string, to: string, cap = 400): string[] {
  const out: string[] = [];
  const end = new Date(`${to}T12:00`).getTime();
  for (let t = new Date(`${from}T12:00`).getTime(); t <= end && out.length < cap; t += DAY_MS) out.push(new Date(t).toLocaleDateString("sv-SE"));
  return out;
}

/** The planner's view of a plan: working weekdays (0 = Sunday) and the dates with nothing to plan. */
export function planWorkDays(plan: LogtimePlan): { workDays: number[]; offDates: string[] } {
  const off = new Set<string>();
  for (const v of plan.vacations) for (const d of datesBetween(v.from, v.to)) off.add(d);
  for (const e of plan.exceptions) if (e.rest) off.add(e.date);
  return { workDays: plan.days.map((d) => (d + 1) % 7).sort(), offDates: [...off].sort() };
}
