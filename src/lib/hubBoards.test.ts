import { describe, expect, it } from "vitest";
import type { BoardMeta } from "./api";
import { readSpec } from "./boardSpec";
import { moveBoard, orderBoards, setPendingShapes, takePendingShapes, templateShapes, templateSpec, TEMPLATES } from "./hubBoards";

const board = (id: string, position: number, updatedAt = 0): BoardMeta => ({ id, name: id, project: "hub:1", thumb: null, position, createdAt: 0, updatedAt, elements: 0 });

describe("HUB boards", () => {
  it("draws every template as a valid board document, with the project's name", () => {
    for (const tpl of TEMPLATES) {
      const spec = templateSpec(tpl.id, "Covoit'Tek");
      if (tpl.id === "blank") {
        expect(spec).toBeNull();
        continue;
      }
      expect(readSpec(spec), tpl.id).not.toBeNull();
      expect(templateShapes(tpl.id, "Covoit'Tek").length, tpl.id).toBeGreaterThan(2);
    }
    expect(JSON.stringify(templateSpec("brainstorm", "Covoit'Tek"))).toContain("Covoit'Tek");
  });

  it("hands the shapes to the editor once", () => {
    setPendingShapes("b1", templateShapes("roadmap", "x"));
    expect(takePendingShapes("b1")?.length).toBeGreaterThan(0);
    expect(takePendingShapes("b1")).toBeNull();
  });

  it("moves a board in the student's order", () => {
    const boards = [board("a", 0, 3), board("b", 0, 2), board("c", 0, 1)];
    expect(orderBoards(boards).map((b) => b.id)).toEqual(["a", "b", "c"]);
    const moves = moveBoard(boards, "c", -1);
    const after = orderBoards(boards.map((b) => ({ ...b, position: moves.find((m) => m.id === b.id)?.position ?? b.position })));
    expect(after.map((b) => b.id)).toEqual(["a", "c", "b"]);
    expect(moveBoard(boards, "a", -1)).toEqual([]);
  });
});
