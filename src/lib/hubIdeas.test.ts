import { describe, expect, it } from "vitest";
import type { HubGraph, Idea } from "./api";
import { boundsOf, centreOn, mapWheel, toWorld, visibleBox, wheelAction, zoomAt } from "./camera";
import { coverOf, coverShapes, coverValue, defaultCover, misregister } from "./cover";
import { developing, envelopePath, fresh, guessCategory, hull, inRect, LABEL_CHARS, layout, nearestInDirection, neighbours, NO_FILTERS, placeLabels, planOf, refOf, scene, shortLabel, shownBy, SPACING, type SceneNode } from "./hubIdeas";

const idea = (id: number, extra: Partial<Idea> = {}): Idea => ({ id, kind: "idea", title: `Idée ${id}`, body: "", category: "idea", maturity: "raw", x: null, y: null, groupId: null, projectId: null, source: null, createdAt: id, updatedAt: id, ...extra });
const graph = (g: Partial<HubGraph>): HubGraph => ({ ideas: [], groups: [], links: [], places: [], projects: [], notes: [], ...g });
const link = (id: number, a: string, b: string) => {
  return { id, a: refOf(a), b: refOf(b), origin: "user" as const, reason: "", createdAt: 0 };
};

describe("guessing a category, by rules only", () => {
  it.each([
    ["« Le code est un brouillon qui marche »", "phrase"],
    ["Rust", "technology"],
    ["Raspberry Pi et Docker", "technology"],
    ["J'en ai marre de chercher une salle libre", "problem"],
    ["L'API des trajets est trop lente", "problem"],
    ["Améliorer le tri des captures", "improvement"],
    ["Vu sur Hacker News : un éditeur de Makefile visuel", "inspiration"],
    ["Le principe d'une file d'attente partagée", "concept"],
    ["Pourquoi personne ne fait de covoiturage au campus", "reflection"],
    ["Est-ce qu'un bot pourrait lire le sujet ?", "reflection"],
    ["Un bot Discord qui rappelle les rendus", "idea"],
    ["", "idea"],
  ])("%s → %s", (text, cat) => expect(guessCategory(text)).toBe(cat));
});

describe("the scene", () => {
  const g = graph({
    ideas: [idea(1, { groupId: 7, x: 0, y: 0 }), idea(2, { maturity: "explored", updatedAt: 50 }), idea(3, { projectId: 9 })],
    projects: [{ id: 9, name: "Covoit", stage: "dev", pitch: null, cover: null }, { id: 10, name: "Vieux", stage: "archived", pitch: null, cover: null }],
    notes: [{ id: 40, title: "Note", ctype: "info" }],
    links: [link(1, "idea:1", "idea:2"), link(2, "idea:3", "project:9"), link(3, "idea:1", "note:40"), link(4, "idea:2", "skill:c:tech/u1"), link(5, "idea:1", "note:999")],
    places: [{ kind: "project", id: "9", x: 300, y: 10 }],
  });
  const s = scene(g, (id) => (id === "c:tech/u1" ? "Pointeurs" : null), [{ a: { kind: "idea", id: "2" }, b: { kind: "idea", id: "1" }, reason: "déjà lié" }, { a: { kind: "idea", id: "2" }, b: { kind: "idea", id: "3" }, reason: "Même public" }]);
  it("has every idea, the live projects, the linked notes and skills", () => {
    expect(s.nodes.map((n) => n.key).sort()).toEqual(["idea:1", "idea:2", "idea:3", "note:40", "project:9", "skill:c:tech/u1"]);
    expect(s.byKey.get("skill:c:tech/u1")?.label).toBe("Pointeurs");
    expect(s.byKey.get("project:9")).toMatchObject({ x: 300, y: 10 });
  });
  it("drops links to missing nodes and suggestions already linked", () => {
    expect(s.edges.filter((e) => e.link).length).toBe(4);
    expect(s.edges.filter((e) => e.suggestion).map((e) => e.suggestion!.reason)).toEqual(["Même public"]);
    expect(neighbours(s, "idea:1").map((n) => n.key).sort()).toEqual(["idea:2", "note:40"]);
  });
  it("fresh ideas are raw and not projects; developing ones are worked on", () => {
    expect(fresh(g.ideas).map((i) => i.id)).toEqual([1]);
    expect(developing(g.ideas).map((i) => i.id)).toEqual([2]);
  });
  it("the plan lists groups, loose ideas, then the other nodes", () => {
    expect(planOf(s, [{ id: 7, name: "Campus" }]).map((p) => [p.title, p.nodes.length])).toEqual([["Campus", 1], ["Hors groupe", 2], ["Projets HUB", 1], ["Notes", 1], ["Compétences", 1]]);
  });
});

describe("layout", () => {
  const node = (key: string, x: number | null = null, y: number | null = null, group: number | null = null): SceneNode => ({ key, ref: { kind: "idea", id: key }, type: "idea", label: key, body: "", category: "idea", maturity: "raw", group, x, y });
  it("keeps saved places exactly and is deterministic", () => {
    const nodes = [node("idea:1", 10, 20), node("idea:2"), node("idea:3"), node("idea:4")];
    const edges = [{ key: "l1", a: "idea:1", b: "idea:2", link: link(1, "idea:1", "idea:2") }];
    const a = layout(nodes, edges);
    expect(a.get("idea:1")).toEqual({ x: 10, y: 20 });
    expect(layout(nodes, edges)).toEqual(a);
  });
  it("puts a new linked node near its neighbour and spreads nodes apart", () => {
    const nodes = [node("idea:1", 0, 0), node("idea:2", 2000, 2000), node("idea:3")];
    const edges = [{ key: "l1", a: "idea:1", b: "idea:3", link: link(1, "idea:1", "idea:3") }];
    const p = layout(nodes, edges).get("idea:3")!;
    expect(Math.hypot(p.x, p.y)).toBeLessThan(SPACING * 2);
    const many = Array.from({ length: 40 }, (_, i) => node(`idea:${i}`));
    const pos = [...layout(many, []).values()];
    let closest = Infinity;
    for (let i = 0; i < pos.length; i++) for (let j = i + 1; j < pos.length; j++) closest = Math.min(closest, Math.hypot(pos[i].x - pos[j].x, pos[i].y - pos[j].y));
    expect(closest).toBeGreaterThan(SPACING * 0.4);
  });
  it("handles 300 nodes quickly", () => {
    const many = Array.from({ length: 300 }, (_, i) => node(`idea:${i}`, i % 3 ? null : (i % 17) * 160, i % 3 ? null : Math.floor(i / 17) * 160));
    const t0 = performance.now();
    expect(layout(many, []).size).toBe(300);
    expect(performance.now() - t0).toBeLessThan(2000);
  });
});

describe("groups, keyboard and filters", () => {
  it("hulls and envelopes", () => {
    const h = hull([{ x: 0, y: 0 }, { x: 10, y: 0 }, { x: 5, y: 5 }, { x: 10, y: 10 }, { x: 0, y: 10 }]);
    expect(h.length).toBe(4);
    expect(envelopePath([{ x: 1, y: 2 }])).toBe("M1 2h0.01");
    expect(envelopePath([])).toBe("");
  });
  it("an arrow leads to the nearest node that way", () => {
    const c = [{ key: "r", x: 100, y: 5 }, { key: "far", x: 400, y: 0 }, { key: "up", x: 0, y: -80 }, { key: "diag", x: 60, y: 60 }];
    expect(nearestInDirection({ x: 0, y: 0 }, c, "right")).toBe("r");
    expect(nearestInDirection({ x: 0, y: 0 }, c, "up")).toBe("up");
    expect(nearestInDirection({ x: 0, y: 0 }, c, "left")).toBe(null);
  });
  it("filters by text without accents, type and category", () => {
    const n: SceneNode = { key: "idea:1", ref: { kind: "idea", id: "1" }, type: "idea", label: "Écran de réservation", body: "", category: "problem", maturity: "raw", group: null, x: null, y: null };
    expect(shownBy(n, NO_FILTERS)).toBe(true);
    expect(shownBy(n, { ...NO_FILTERS, query: "ecran" })).toBe(true);
    expect(shownBy(n, { ...NO_FILTERS, types: new Set(["project"]) })).toBe(false);
    expect(shownBy(n, { ...NO_FILTERS, categories: new Set(["problem"]) })).toBe(true);
  });
  it("a rectangle selects what it covers", () => {
    const pos = new Map([["a", { x: 0, y: 0 }], ["b", { x: 50, y: 50 }], ["c", { x: 200, y: 0 }]]);
    expect(inRect(pos, { x: 60, y: 60 }, { x: -10, y: -10 }).sort()).toEqual(["a", "b"]);
  });
});

describe("camera", () => {
  it("a plain wheel zooms the constellation, a sideways swipe pans it", () => {
    const z = mapWheel({ deltaX: 0, deltaY: 100, deltaMode: 0, ctrlKey: false, shiftKey: false });
    expect(z.kind).toBe("zoom");
    expect(z.kind === "zoom" && z.factor).toBeLessThan(1);
    expect(mapWheel({ deltaX: -40, deltaY: 3, deltaMode: 0, ctrlKey: false, shiftKey: false })).toEqual({ kind: "pan", dx: 40, dy: -3 });
    expect(mapWheel({ deltaX: 0, deltaY: -8, deltaMode: 0, ctrlKey: true, shiftKey: false }).kind).toBe("zoom");
    // The Skill Tree, inside a page, still leaves a plain wheel to the page.
    expect(wheelAction({ deltaX: 0, deltaY: 100, deltaMode: 0, ctrlKey: false, shiftKey: false })).toEqual({ kind: "none" });
  });
  it("zooming keeps the point under the pointer still", () => {
    const v = { x: 40, y: -10, k: 1.3 };
    const before = toWorld(v, 200, 150);
    const after = toWorld(zoomAt(v, 1.7, 200, 150), 200, 150);
    expect(after.x).toBeCloseTo(before.x);
    expect(after.y).toBeCloseTo(before.y);
  });
  it("centres and measures what is visible", () => {
    const v = centreOn(100, 50, 2, 800, 600);
    expect(toWorld(v, 400, 300)).toEqual({ x: 100, y: 50 });
    expect(visibleBox(v, 800, 600)).toEqual({ x: -100, y: -100, w: 400, h: 300 });
    expect(boundsOf([{ x: 1, y: 2 }, { x: 5, y: -2 }], 1)).toEqual({ x: 0, y: -3, w: 6, h: 6 });
  });
});

describe("covers", () => {
  it("are stable for a seed and follow a saved choice", () => {
    expect(defaultCover("hub:4")).toEqual(defaultCover("hub:4"));
    expect(coverOf("rings:teal-sun", "x")).toEqual({ pattern: "rings", inks: "teal-sun" });
    expect(coverOf("nonsense:also", "hub:4")).toEqual(defaultCover("hub:4"));
    expect(coverValue({ pattern: "waves", inks: "green-red" })).toBe("waves:green-red");
    expect(coverShapes("hub:4", "dots", 320, 120)).toEqual(coverShapes("hub:4", "dots", 320, 120));
    for (const p of ["dots", "rings", "waves", "blocks"] as const) {
      const s = coverShapes("hub:1", p, 320, 120);
      expect(s.a.length + s.b.length).toBeGreaterThan(0);
    }
    expect(misregister("hub:4").dx).toBeGreaterThan(0);
  });
});

describe("constellation labels", () => {
  const node = (key: string, label: string, over: Partial<SceneNode> = {}): SceneNode => ({ key, ref: { kind: "idea", id: key }, type: "idea", label, body: "", category: null, maturity: "raw", group: null, x: null, y: null, ...over });
  const r = () => 12;

  it("never prints two labels on top of each other, and keeps the chosen node's", () => {
    const nodes = [node("a", "Bot d'entraide pour la piscine"), node("b", "Covoiturage du soir"), node("c", "Lampe de bureau connectée")];
    // Three marks side by side, 40 px apart at zoom 1: their labels would collide.
    const pos = new Map([["a", { x: 0, y: 0 }], ["b", { x: 40, y: 0 }], ["c", { x: 80, y: 0 }]]);
    const free = placeLabels(nodes, pos, 1, r, new Set(), "mid");
    expect(free.size).toBeLessThan(3);
    const chosen = placeLabels(nodes, pos, 1, r, new Set(["b"]), "mid");
    expect(chosen.has("b")).toBe(true);
    // Spread out, every label fits, cut with an ellipsis past LABEL_CHARS.
    const wide = new Map([["a", { x: 0, y: 0 }], ["b", { x: 400, y: 0 }], ["c", { x: 800, y: 0 }]]);
    const all = placeLabels(nodes, wide, 1, r, new Set(), "near");
    expect(all.size).toBe(3);
    expect(all.get("a")!.text).toBe(shortLabel("Bot d'entraide pour la piscine"));
    expect(all.get("a")!.text.endsWith("…") && all.get("a")!.text.length <= LABEL_CHARS).toBe(true);
    expect(all.get("a")!.sub).toBe(true);
  });

  it("hides labels far out, except for the hovered or chosen node", () => {
    const nodes = [node("a", "Une idée"), node("p", "Projet", { type: "project" })];
    const pos = new Map([["a", { x: 0, y: 0 }], ["p", { x: 900, y: 0 }]]);
    expect([...placeLabels(nodes, pos, 0.3, r, new Set(), "far").keys()]).toEqual([]);
    expect([...placeLabels(nodes, pos, 0.3, r, new Set(["a"]), "far").keys()]).toEqual(["a"]);
  });
});
