import { describe, expect, it } from "vitest";
import { sectionForKey, sectionKey, sectionOf, SECTIONS } from "./sections";

describe("sections and their shortcuts", () => {
  it("HUB comes right after Projects and opens with Ctrl+3", () => {
    expect(SECTIONS.map((s) => s.id).slice(0, 3)).toEqual(["today", "projects", "hub"]);
    expect(sectionForKey("3")?.id).toBe("hub");
  });
  it("Settings left the numbers for Ctrl+,", () => {
    expect(sectionForKey(",")?.id).toBe("settings");
    expect(SECTIONS.filter((s) => sectionKey(s) !== null && sectionKey(s) !== ",").length).toBe(9);
    expect(new Set(SECTIONS.map(sectionKey)).size).toBe(SECTIONS.length);
  });
  it("a saved HUB page from 1.2 lands in the HUB section, not in Projects", () => {
    expect(sectionOf("hub").id).toBe("hub");
    expect(SECTIONS.find((s) => s.id === "projects")!.pages.some((p) => p.page === "hub")).toBe(false);
  });
});
