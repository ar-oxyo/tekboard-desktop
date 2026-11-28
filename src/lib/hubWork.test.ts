import { describe, expect, it } from "vitest";
import type { PlanTask } from "./api";
import { dependencyChoices, taskTree, waitsOn } from "./hubWork";

const task = (id: number, over: Partial<PlanTask> = {}): PlanTask => ({ id, title: `T${id}`, notes: "", project: "hub:1", parentId: null, kind: "task", priority: 0, estimateMin: null, dueDay: null, doneAt: null, createdAt: 0, ...over });

describe("HUB organisation", () => {
  it("builds the tree with sub-tasks and what each task still waits for", () => {
    const tasks = [task(1, { title: "Maquette", doneAt: 5 }), task(2, { title: "API", priority: 3 }), task(3, { title: "Interface" }), task(4, { parentId: 3, title: "Écran d'accueil" }), task(9, { project: "/other" })];
    const tree = taskTree(tasks, [{ taskId: 3, dependsOn: 1 }, { taskId: 3, dependsOn: 2 }], "hub:1");
    expect(tree.map((n) => n.task.id)).toEqual([2, 3, 1]);
    const ui = tree.find((n) => n.task.id === 3)!;
    expect(ui.subtasks.map((x) => x.id)).toEqual([4]);
    expect(ui.waitsFor.map((x) => x.id)).toEqual([1, 2]);
    expect(ui.blockedBy.map((x) => x.id), "a done task no longer blocks").toEqual([2]);
  });

  it("never offers a dependency that would close a loop", () => {
    const deps = [{ taskId: 3, dependsOn: 2 }, { taskId: 2, dependsOn: 1 }];
    expect(waitsOn(3, 1, deps)).toBe(true);
    expect(waitsOn(1, 3, deps)).toBe(false);
    const all = [task(1), task(2), task(3), task(4)];
    expect(dependencyChoices(all[0], all, deps).map((x) => x.id)).toEqual([4]);
    expect(dependencyChoices(all[2], all, deps).map((x) => x.id)).toEqual([1, 4]);
  });
});
