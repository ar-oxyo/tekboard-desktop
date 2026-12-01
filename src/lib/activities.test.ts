import { describe, expect, it } from "vitest";
import type { MyActivity, MySlot } from "./api";
import { dayKey, facets, groupByDay, journalOutcome, NO_FILTERS, preregMeta, preregResult, relative, requestText, rowAction, seatsText, sentDataText, slotMeta, stateMeta, togglePreferred } from "./activities";
import { holdsNoToken } from "./mywrite";

const base: MyActivity = {
  id: 1,
  activityId: 1,
  title: "Kick-off",
  module: "G-PSU-100",
  moduleName: null,
  kind: "kickoff",
  start: "2026-12-03T09:00:00.000Z",
  end: "2026-12-03T10:00:00.000Z",
  rooms: [],
  registrations: 12,
  capacity: 30,
  seatsLeft: 18,
  state: "open",
  closesAt: 0,
  deadlineHours: null,
  slots: false,
  slotsCount: null,
  registered: false,
  mySlotStart: null,
  mySlotEnd: null,
  exam: false,
  eligible: true,
};
const a = (x: Partial<MyActivity>): MyActivity => ({ ...base, ...x });

describe("activities", () => {
  it("groups by local day in order and filters by module, type and free seats", () => {
    const list = [
      a({ id: 1 }),
      a({ id: 2, module: "G-CPE-110", kind: "review" }),
      a({
        id: 3,
        start: "2026-12-05T09:00:00.000Z",
        state: "full",
        seatsLeft: 0,
      }),
    ];
    const g = groupByDay(list, NO_FILTERS);
    expect(g.map((d) => d.items.map((x) => x.id))).toEqual([[1, 2], [3]]);
    expect(g[0].day).toBe(dayKey(list[0].start));
    expect(groupByDay(list, { ...NO_FILTERS, module: "G-CPE-110" }).flatMap((d) => d.items.map((x) => x.id))).toEqual([2]);
    expect(groupByDay(list, { ...NO_FILTERS, kind: "review" }).flatMap((d) => d.items.map((x) => x.id))).toEqual([2]);
    expect(groupByDay(list, { ...NO_FILTERS, free: true }).flatMap((d) => d.items.map((x) => x.id))).toEqual([1, 2]);
    expect(facets(list)).toEqual({
      modules: ["G-CPE-110", "G-PSU-100"],
      kinds: ["kickoff", "review"],
    });
  });

  it("says seats as 12/30 and keeps orange for what closes soon", () => {
    expect(seatsText(base)).toBe("12/30");
    expect(seatsText(a({ capacity: null }))).toBeNull();
    expect(stateMeta(a({ state: "soon" })).tone).toBe("warn");
    expect(stateMeta(a({ state: "full" })).label).toBe("Complet");
    expect(stateMeta(a({ state: "closed" })).label).toBe("Fermé");
    expect(stateMeta(a({ registered: true })).tone).toBe("accent");
  });

  it("offers only what the session allows", () => {
    expect(rowAction(base)).toBe("register");
    expect(rowAction(a({ state: "full" }))).toBe("prereg");
    expect(rowAction(a({ state: "closed" }))).toBeNull();
    expect(rowAction(a({ registered: true }))).toBe("unregister");
    expect(rowAction(a({ registered: true, state: "closed" }))).toBeNull();
    expect(rowAction(a({ slots: true }))).toBe("slots");
    expect(rowAction(a({ slots: true, state: "closed" }))).toBeNull();
  });

  it("words slots and keeps the order of preference", () => {
    const s: MySlot = {
      id: 1,
      start: "2026-12-03T09:00:00.000Z",
      end: null,
      taken: false,
      mine: false,
      closesAt: 2_000_000_000,
      open: true,
    };
    expect(slotMeta(s, 0).label).toBe("Libre");
    expect(slotMeta({ ...s, taken: true }, 0).label).toBe("Pris");
    expect(slotMeta({ ...s, mine: true }, 0).label).toBe("Ton créneau");
    expect(slotMeta(s, 2_000_000_001_000).label).toBe("Fermé");
    expect(togglePreferred([], 4)).toEqual([4]);
    expect(togglePreferred([4, 2], 4)).toEqual([2]);
    expect(togglePreferred([1, 2, 3, 4, 5], 6)).toEqual([1, 2, 3, 4, 5]);
  });

  it("gives every pre-registration state a word and a tone", () => {
    for (const s of ["waiting", "available", "registering", "registered", "full", "expired", "failed", "cancelled"] as const) expect(preregMeta(s).label.length).toBeGreaterThan(2);
    expect(preregMeta("failed").tone).toBe("danger");
    expect(preregResult({ result: "seat_free", state: "available", auto: true })).toMatch(/pas armé/);
    expect(preregResult({ result: "weird", state: "failed", auto: false })).toMatch(/weird/);
    expect(journalOutcome("confirmed").tone).toBe("ok");
    expect(journalOutcome("forbidden").tone).toBe("danger");
    expect(relative(1000, 1000_000 + 5 * 60_000)).toMatch(/il y a 5 min/);
  });

  it("shows the session as bullets, never the token", () => {
    const text = requestText({
      method: "POST",
      url: "https://my.epitech.eu/api/events/1/slots/2/registrations",
      headers: [
        ["Authorization", "Bearer <jeton masqué>"],
        ["Accept", "application/json"],
      ],
      body: null,
    });
    expect(text).toContain("Authorization: Bearer ••••••••••••");
    expect(holdsNoToken(text)).toBe(true);
    expect(sentDataText("token")).toMatch(/masquée/);
  });
});
