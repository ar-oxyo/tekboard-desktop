import { describe, expect, it } from "vitest";
import type { Capture, HubItem, HubProject, PeerView, PromptDef, Transfer } from "./api";
import { audience, captureChoice, fileType, filterChoices, hubFileChoices, noteResource, offerOutcome, percent, PROMPT_DEFAULT, promptChoice, recipients, typesOf } from "./share";

const peer = (nick: string, p: Partial<PeerView>): PeerView => ({ fp: nick, short: "", profile: { nick, avatar: "", status: "available" }, online: true, discovered: true, trusted: true, blocked: false, addr: null, app: null, since: null, lastSeen: null, ...p });

describe("share helpers", () => {
  it("only paired, connected, unblocked people can receive", () => {
    const r = recipients([peer("Zed", {}), peer("Busy", { profile: { nick: "Busy", avatar: "", status: "dnd" } }), peer("Ann", {}), peer("Off", { online: false }), peer("Stranger", { trusted: false }), peer("Bad", { blocked: true })]);
    expect(r.map((p) => p.profile.nick)).toEqual(["Ann", "Zed", "Busy"]);
  });
  it("progress never passes 100 %", () => {
    expect(percent({ size: 200, progress: 50 } as Transfer)).toBe(25);
    expect(percent({ size: 0, progress: 0 } as Transfer)).toBe(0);
    expect(percent({ size: 10, progress: 30 } as Transfer)).toBe(100);
  });
});

describe("audience", () => {
  it("groups people as the sheet shows them; only the online group can receive, blocked people are left out", () => {
    const a = audience([peer("Zed", {}), peer("Off", { online: false }), peer("Near", { trusted: false }), peer("Gone", { trusted: false, discovered: false }), peer("Bad", { blocked: true })]);
    expect([a.online, a.nearby, a.offline].map((g) => g.map((p) => p.profile.nick))).toEqual([["Zed"], ["Near"], ["Off"]]);
  });
});

describe("file types", () => {
  it("names a type from the file name only", () => {
    expect([fileType("src/main.c"), fileType("my.h"), fileType("Makefile"), fileType("plan.PDF"), fileType("data.xyz"), fileType("README")]).toEqual(["C", "En-tête C", "Makefile", "PDF", "XYZ", "Fichier"]);
  });
  it("lists the most frequent types first", () => {
    expect(typesOf(["a.c", "b.c", "c.h", "Makefile", "notes.md"], 2)).toEqual(["C", "En-tête C"]);
  });
});

describe("share choices", () => {
  const capture = (p: Partial<Capture>): Capture => ({ id: 1, title: "Idée", text: "Idée\nsuite", project: null, kind: "note", ctype: "", tags: [], pinned: false, archivedAt: null, doneAt: null, createdAt: 0, updatedAt: null, ...p });

  it("a capture becomes a note, a code capture a snippet", () => {
    expect(captureChoice(capture({ tags: ["perf"] }))).toMatchObject({ source: "notes", title: "Idée", resource: { kind: "note", text: "Idée\nsuite" }, meta: "Note · #perf" });
    expect(captureChoice(capture({ kind: "snippet", text: "```c\nint x;\n```" })).resource.kind).toBe("snippet");
  });

  it("a prompt leaves in the version in use, or the default one", () => {
    const p = { id: "commit", title: "Commit", active: null } as unknown as PromptDef;
    expect(promptChoice(p).resource).toEqual({ kind: "prompt", id: "commit", preset: PROMPT_DEFAULT });
    expect(promptChoice({ ...p, active: "court" }).resource).toEqual({ kind: "prompt", id: "commit", preset: "court" });
  });

  it("only the files of a HUB project are offered, by item, never by path", () => {
    const item = (id: number, kind: string, path: string | null) => ({ id, kind, title: `i${id}`, path }) as HubItem;
    const c = hubFileChoices({ id: 1, name: "Covoit" } as HubProject, [item(1, "file", "plan.pdf"), item(2, "link", null), item(3, "file", null)]);
    expect(c.map((x) => [x.resource, x.meta])).toEqual([[{ kind: "hubFile", item: 1 }, "Covoit · PDF"]]);
  });

  it("filters on the title and the second line", () => {
    const list = [captureChoice(capture({ id: 1, title: "Segfault" })), captureChoice(capture({ id: 2, title: "Autre", project: "mysudo" }))];
    expect(filterChoices(list, "MYSUDO").map((c) => c.title)).toEqual(["Autre"]);
    expect(filterChoices(list, "  ")).toHaveLength(2);
  });

  it("a note written in the sheet takes its first line as title, and blank text is nothing", () => {
    expect(noteResource("  \n ")).toBeNull();
    expect(noteResource("Premier jet\nla suite")).toEqual({ kind: "note", title: "Premier jet", text: "Premier jet\nla suite" });
    expect(noteResource("x".repeat(80))?.kind === "note" && (noteResource("x".repeat(80)) as { title: string }).title.length).toBe(60);
  });
});

describe("offerOutcome", () => {
  it("says who got the offer and who did not", () => {
    expect(offerOutcome(["Léo"], [])).toMatchObject({ kind: "ok", title: "Proposé à Léo" });
    expect(offerOutcome(["Léo", "Inès"], []).title).toBe("Proposé à 2 personnes");
    expect(offerOutcome([], [["Léo", "hors ligne"]])).toMatchObject({ kind: "error", detail: "Léo : hors ligne" });
    expect(offerOutcome(["Inès"], [["Léo", "hors ligne"]])).toMatchObject({ kind: "info", title: "Proposé à Inès, pas à Léo" });
  });
});
