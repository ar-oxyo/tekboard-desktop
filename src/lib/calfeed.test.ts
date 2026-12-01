import { describe, expect, it } from "vitest";
import type { AgendaItem, CalFeedStatus } from "./api";
import { changesTitle, configured, feedLines, freshness, lastRead, linkLabel, linkProblem } from "./calfeed";

const NOW = new Date("2026-11-28T12:00:00Z");
const S = NOW.getTime() / 1000;

const feed = (over: Partial<CalFeedStatus> = {}): CalFeedStatus => ({ account: "student", configured: true, host: "agenda.example.org", tail: "••••a1b2", fetchedAt: S - 240, okAt: S - 240, error: null, failures: 0, events: 12, canFetch: true, available: true, ...over });

describe("agenda subscription feeds", () => {
  it("says nothing until a feed is set up", () => {
    expect(freshness(undefined, NOW)).toBeNull();
    expect(freshness([feed({ configured: false, okAt: null })], NOW)).toBeNull();
    expect(configured([feed(), feed({ account: "aer", configured: false })]).map((f) => f.account)).toEqual(["student"]);
  });
  it("tells when the agenda was last read, from the freshest feed", () => {
    expect(lastRead([feed({ okAt: S - 3600 }), feed({ account: "aer", okAt: S - 240 })])).toBe(S - 240);
    expect(freshness([feed()], NOW)).toEqual({ text: "Agenda actualisé il y a 4 min", warn: false, detail: null });
  });
  it("warns about a failing read and keeps the last good one", () => {
    expect(freshness([feed({ error: "HTTP 503" })], NOW)).toEqual({ text: "Agenda actualisé il y a 4 min", warn: true, detail: "HTTP 503" });
    expect(freshness([feed({ okAt: null, error: "HTTP 404" })], NOW)).toEqual({ text: "Agenda non lu", warn: true, detail: "HTTP 404" });
    expect(freshness([feed({ okAt: null })], NOW)?.text).toBe("Agenda pas encore lu");
  });
  it("shows the link's host and masked end only", () => {
    expect(linkLabel(feed())).toBe("agenda.example.org · ••••a1b2");
  });
  it("counts the changes in words", () => {
    expect([changesTitle(1), changesTitle(3)]).toEqual(["1 changement d'agenda", "3 changements d'agenda"]);
  });
  it("adds the room, the change and the source to a session's details", () => {
    const a = { room: "Salle 204", cancelled: false, changed: "moved", feed: true } as AgendaItem;
    expect(feedLines(a)).toEqual(["Salle : Salle 204", "Horaire changé", "Lu dans l'abonnement agenda"]);
    expect(feedLines({ ...a, cancelled: true, changed: "cancelled" })).toEqual(["Salle : Salle 204", "Annulée dans l'agenda", "Lu dans l'abonnement agenda"]);
    expect(feedLines({ room: null, cancelled: false, changed: null, feed: false } as AgendaItem)).toEqual([]);
    expect(feedLines(undefined)).toEqual([]);
  });
  it("refuses a pasted link the backend would refuse, before sending it", () => {
    expect(linkProblem("")).toMatch(/Colle/);
    expect(linkProblem("http://agenda.example.org/feed.ics")).toMatch(/http:\/\/ refusé/);
    expect(linkProblem("agenda.example.org/feed")).toMatch(/pas une adresse/);
    expect(linkProblem("https://agenda.example.org/a b")).toMatch(/pas une adresse/);
    expect(linkProblem(" webcal://agenda.example.org/feed.ics ")).toBeNull();
    expect(linkProblem("https://agenda.example.org/feed.ics")).toBeNull();
  });
});
