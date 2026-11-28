// A HUB project's organisation, without screens: its planning tasks (`hub:<id>`) as a tree
// of tasks and sub-tasks, what each one waits for, and which tasks can still be chosen as a
// dependency without closing a loop (the backend refuses cycles anyway: this only keeps the
// menu honest). Pure, tested in hubWork.test.ts.
import type { PlanTask, TaskDep } from "./api";

export interface TaskNode {
  task: PlanTask;
  subtasks: PlanTask[];
  /** Open tasks this one waits for. */
  blockedBy: PlanTask[];
  /** Every task it waits for, done or not. */
  waitsFor: PlanTask[];
}

/** Tasks of the project, top-level first by priority then date, each with its sub-tasks and dependencies. */
export function taskTree(all: PlanTask[], deps: TaskDep[], key: string): TaskNode[] {
  const mine = all.filter((x) => x.project === key && x.kind === "task");
  const byId = new Map(mine.map((x) => [x.id, x]));
  const top = mine.filter((x) => x.parentId === null || !byId.has(x.parentId));
  const order = (a: PlanTask, b: PlanTask) => Number(a.doneAt !== null) - Number(b.doneAt !== null) || b.priority - a.priority || (a.dueDay ?? "9999").localeCompare(b.dueDay ?? "9999") || a.id - b.id;
  return top.sort(order).map((task) => {
    const waitsFor = deps.filter((d) => d.taskId === task.id).map((d) => byId.get(d.dependsOn)).filter((x): x is PlanTask => !!x);
    return {
      task,
      subtasks: mine.filter((x) => x.parentId === task.id).sort((a, b) => a.id - b.id),
      waitsFor,
      blockedBy: waitsFor.filter((x) => x.doneAt === null),
    };
  });
}

/** Whether `task` waits, directly or not, for `other`. */
export function waitsOn(task: number, other: number, deps: TaskDep[]): boolean {
  const seen = new Set<number>();
  const stack = [task];
  while (stack.length) {
    const x = stack.pop()!;
    if (x === other && x !== task) return true;
    if (seen.has(x)) continue;
    seen.add(x);
    for (const d of deps) if (d.taskId === x) stack.push(d.dependsOn);
  }
  return false;
}

/** The tasks `task` may be made to wait for: not itself, not already, and not one that waits for it. */
export function dependencyChoices(task: PlanTask, candidates: PlanTask[], deps: TaskDep[]): PlanTask[] {
  return candidates.filter((c) => c.id !== task.id && !deps.some((d) => d.taskId === task.id && d.dependsOn === c.id) && !waitsOn(c.id, task.id, deps));
}

export const PRIORITIES = [0, 1, 2, 3] as const;
