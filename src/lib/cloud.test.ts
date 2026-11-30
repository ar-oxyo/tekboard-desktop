import { describe, expect, it } from "vitest";
import { CATEGORY_INFO, CATEGORY_ORDER, expiresIn, groupCode, isMissingCommand, looksLikeInvite, looksLikePairLink, recoveryRows, serverProblem } from "./cloud";

const ID = "0123456789abcdef0123456789abcdef";
const FP = "abcdefghijklmnopqrstuvwxyz";

describe("TekConnect Cloud helpers", () => {
  it("recognises a build without the cloud commands", () => {
    expect(isMissingCommand("Command cloud_status not found")).toBe(true);
    expect(isMissingCommand({ code: "cloud_network", message: "Connexion impossible" })).toBe(false);
  });

  it("covers every category the backend knows, each with what never leaves", () => {
    expect(CATEGORY_ORDER).toEqual(["agenda", "projects", "tasks", "stats", "presence"]);
    for (const c of CATEGORY_ORDER) expect(CATEGORY_INFO[c].never.length).toBeGreaterThan(10);
  });

  it("groups codes for reading aloud", () => {
    expect(groupCode("042137")).toBe("042 137");
    expect(groupCode("abc")).toBe("abc");
    expect(recoveryRows("TKR1-AAAA-BBBB-CCCC-DDDD-EEEE")).toEqual(["TKR1-AAAA-BBBB-CCCC", "DDDD-EEEE"]);
  });

  it("tells invitation and pairing links apart", () => {
    expect(looksLikeInvite(`https://cloud.example.org/i/${ID}#${FP}`)).toBe(true);
    expect(looksLikeInvite(`tekboard://invite/${ID}`)).toBe(true);
    expect(looksLikeInvite(`https://cloud.example.org/m/pair#${ID}.a.b`)).toBe(false);
    expect(looksLikePairLink(`https://cloud.example.org/m/pair#${ID}.BAbc-_.xyz`)).toBe(true);
    expect(looksLikePairLink(`tekboard://invite/${ID}`)).toBe(false);
  });

  it("asks for https except on this computer", () => {
    expect(serverProblem("https://cloud.example.org")).toBeNull();
    expect(serverProblem("http://127.0.0.1:8787")).toBeNull();
    expect(serverProblem("http://cloud.example.org")).toMatch(/https/);
    expect(serverProblem("https://cloud.example.org/path")).not.toBeNull();
    expect(serverProblem("")).not.toBeNull();
  });

  it("says when an invitation expires", () => {
    expect(expiresIn(1000, 2000)).toBe("expirée");
    expect(expiresIn(1000 + 3 * 86_400, 1000)).toBe("dans 3 j");
    expect(expiresIn(1000 + 2 * 3600, 1000)).toBe("dans 2 h");
  });
});

describe("live presence line", () => {
  it("says connected, connecting, offline with the next try, or stopped", async () => {
    const { liveLabel } = await import("./cloud");
    const base = { retryIn: null, friends: [], reason: null };
    expect(liveLabel({ ...base, state: "online", friends: [{ accountId: "a", status: "online" }, { accountId: "b", status: "offline" }] })).toEqual({ tone: "ok", text: "Connecté, 1 ami(s) en ligne" });
    expect(liveLabel({ ...base, state: "online" }).text).toBe("Connecté, aucun ami en ligne");
    expect(liveLabel({ ...base, state: "offline", retryIn: 8 })).toEqual({ tone: "warn", text: "Hors ligne, nouvel essai dans 8 s" });
    expect(liveLabel({ ...base, state: "connecting" }).tone).toBe("info");
    expect(liveLabel({ ...base, state: "off" }).text).toBe("Arrêtée");
  });
});
