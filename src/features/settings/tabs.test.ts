// @vitest-environment happy-dom
import { describe, expect, it } from "vitest";
import { useUi } from "../../lib/store";
import { resolveTab, visibleTabs } from "./tabs";

describe("settings tabs", () => {
  it("sends the ids of the former layout to their new tab", () => {
    expect(resolveTab("doctor", false)).toBe("tools");
    expect(resolveTab("updates", false)).toBe("about");
    expect(resolveTab("my", false)).toBe("accounts");
    expect(resolveTab("ai", false)).toBe("ai");
  });

  it("keeps the developer tab hidden outside the developer mode", () => {
    expect(resolveTab("developer", false)).toBeNull();
    expect(resolveTab("developer", true)).toBe("developer");
    expect(visibleTabs(false).some((x) => x.id === "developer")).toBe(false);
  });

  it("has a privacy tab for what stays local and what leaves", () => {
    expect(resolveTab("privacy", false)).toBe("privacy");
  });

  it("holds Prompts for everyone and Cozy Fox in developer mode only: one level of tabs", () => {
    expect(resolveTab("prompts", false)).toBe("prompts");
    expect(resolveTab("cozy", false)).toBeNull();
    expect(resolveTab("cozy", true)).toBe("cozy");
  });

  it("ignores unknown ids", () => {
    expect(resolveTab("nope", true)).toBeNull();
    expect(resolveTab(null, true)).toBeNull();
  });

  it("opens the Prompts tab of Settings when asked for the former Prompts page", () => {
    useUi.getState().setPage("prompts");
    expect(useUi.getState().page).toBe("settings");
    expect(useUi.getState().settingsTab).toBe("prompts");
  });
});
