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

import { mergeMessage, badgeText, connectPill, groupFriends, sendBlock, shouldToast, tickOf, totalUnread, untilFromHours, hoursFromUntil } from "./cloud";
import type { CloudFriend } from "./api";

const friend = (o: Partial<CloudFriend>): CloudFriend => ({ accountId: "x", displayName: "Zoé", avatar: "", status: "online", activity: null, statusText: "", fingerprint: "", verified: true, keyChanged: false, unread: 0, ...o });

describe("TekConnect remote: friends", () => {
  it("groups online and offline, unread first, then presence, then name", () => {
    const g = groupFriends([friend({ accountId: "1", displayName: "Zoé", status: "busy" }), friend({ accountId: "2", displayName: "Ana", status: "offline" }), friend({ accountId: "3", displayName: "Léo", status: "online" }), friend({ accountId: "4", displayName: "Bob", status: "away", unread: 2 }), friend({ accountId: "5", displayName: "Abel", status: "online" })]);
    expect(g.online.map((f) => f.accountId)).toEqual(["4", "5", "3", "1"]);
    expect(g.offline.map((f) => f.accountId)).toEqual(["2"]);
  });
  it("counts unread across friends and caps the badge", () => {
    expect(totalUnread([friend({ unread: 2 }), friend({ unread: 3 })])).toBe(5);
    expect(badgeText(4)).toBe("4");
    expect(badgeText(12)).toBe("9+");
  });
});

describe("TekConnect remote: ticks and sending", () => {
  it("maps a message state to its tick", () => {
    expect(tickOf({ mine: true, state: "queued" })).toBe("clock");
    expect(tickOf({ mine: true, state: "sent" })).toBe("sent");
    expect(tickOf({ mine: true, state: "delivered" })).toBe("delivered");
    expect(tickOf({ mine: true, state: "read" })).toBe("read");
    expect(tickOf({ mine: true, state: "failed" })).toBe("failed");
    expect(tickOf({ mine: false, state: "read" })).toBeNull();
  });
  it("blocks sending while the key changed, whatever the text", () => {
    expect(sendBlock({ keyChanged: true, displayName: "Inès" }, "salut")).toMatch(/Inès/);
    expect(sendBlock({ keyChanged: false, displayName: "Inès" }, "salut")).toBeNull();
    expect(sendBlock({ keyChanged: false, displayName: "Inès" }, "   ")).not.toBeNull();
    expect(sendBlock({ keyChanged: false, displayName: "Inès" }, "a".repeat(2001))).not.toBeNull();
    expect(sendBlock({ keyChanged: false, displayName: "Inès" }, "a".repeat(2000))).toBeNull();
    expect(sendBlock({ keyChanged: false, displayName: "Inès" }, "salut", { state: "disabled" })).not.toBeNull();
  });
});

describe("TekConnect remote: toasts, status, pill", () => {
  it("silences toasts in do-not-disturb or for a turned-off type", () => {
    expect(shouldToast("available", "message")).toBe(true);
    expect(shouldToast(null, "social")).toBe(true);
    expect(shouldToast("dnd", "message")).toBe(false);
    expect(shouldToast("dnd", "notification")).toBe(false);
    expect(shouldToast("coding", "message", new Set(["message"]))).toBe(false);
  });
  it("turns a duration into a deadline and back", () => {
    expect(untilFromHours(0, 1000)).toBeNull();
    expect(untilFromHours(4, 1000)).toBe(1000 + 4 * 3600);
    expect(hoursFromUntil(1000 + 3 * 3600 + 100, 1000)).toBe(4);
    expect(hoursFromUntil(null)).toBe(0);
  });
  it("words the pill", () => {
    const srv = { origin: "https://tek.example.org", kind: "own" as const };
    expect(connectPill({ state: "online", retryIn: null }, srv).text).toBe("En ligne · tek.example.org");
    expect(connectPill({ state: "offline", retryIn: 12 }, srv).text).toBe("Hors ligne, nouvel essai dans 12 s");
    expect(connectPill({ state: "disabled", retryIn: null }, srv).text).toBe("TekConnect désactivé");
  });
});

describe("TekConnect remote: conversation merge", () => {
  const base = { mine: true, kind: "text" as const, sentAt: 10, state: "queued" as const };
  it("updates a message by id and appends a new one in time order", () => {
    const list = [{ id: "a", ...base }, { id: "b", ...base, sentAt: 20 }];
    const read = mergeMessage(list, { id: "a", ...base, state: "read" });
    expect(read).toHaveLength(2);
    expect(read[0].state).toBe("read");
    const more = mergeMessage(list, { id: "c", ...base, sentAt: 15 });
    expect(more.map((m) => m.id)).toEqual(["a", "c", "b"]);
  });
});
