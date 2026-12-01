// HUB ideas, kept apart from the drawing: categories and the rules that guess one, the
// constellation's scene (nodes and edges from the graph), a stable layout for nodes that have
// no place yet, group envelopes, keyboard moves between nodes, filters. Pure and tested.
import type { HubGraph, Idea, IdeaCategory, IdeaKind, IdeaLink, IdeaMaturity, LinkSuggestion, NodeKind, NodeRef } from "./api";
import { t } from "./i18n";

export const CATEGORIES: Array<{ id: IdeaCategory; label: string }> = [
  { id: "idea", label: t("Idée") },
  { id: "problem", label: t("Problème") },
  { id: "improvement", label: t("Amélioration") },
  { id: "technology", label: t("Technologie") },
  { id: "inspiration", label: t("Inspiration") },
  { id: "concept", label: t("Concept") },
  { id: "phrase", label: t("Phrase") },
  { id: "reflection", label: t("Réflexion") },
];
export const categoryLabel = (c: string) => CATEGORIES.find((x) => x.id === c)?.label ?? c;

/** Every kind of node the constellation shows. */
export type NodeType = IdeaKind | "project" | "note" | "skill";
export const NODE_TYPES: Array<{ id: NodeType; label: string }> = [
  { id: "idea", label: t("Idées") },
  { id: "project", label: t("Projets HUB") },
  { id: "technology", label: t("Technologies") },
  { id: "note", label: t("Notes") },
  { id: "skill", label: t("Compétences") },
  { id: "research", label: t("Recherches") },
  { id: "objective", label: t("Objectifs") },
  { id: "resource", label: t("Ressources") },
];
export const typeLabel = (k: NodeType) =>
  ({ idea: t("Idée"), project: t("Projet HUB"), technology: t("Technologie"), note: t("Note"), skill: t("Compétence"), research: t("Recherche"), objective: t("Objectif"), resource: t("Ressource") })[k];
/** Free nodes created on the constellation besides ideas. */
export const FREE_KINDS: IdeaKind[] = ["idea", "technology", "research", "objective", "resource"];

export const MATURITY: Array<{ id: IdeaMaturity; label: string; hint: string }> = [
  { id: "raw", label: t("Brute"), hint: t("Notée telle quelle") },
  { id: "explored", label: t("Explorée"), hint: t("Tu l'as creusée un peu") },
  { id: "solid", label: t("Solide"), hint: t("Prête à devenir un projet") },
];
export const maturityLabel = (m: string) => MATURITY.find((x) => x.id === m)?.label ?? m;

// ───────────────────────────── guessing a category ─────────────────────────────

/** Lower case, no accents: what the rules compare. */
export const fold = (s: string) => s.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase();

const TECH = new Set(
  "rust react vue svelte angular python java kotlin swift golang ruby php c++ cpp csfml sfml sdl opengl vulkan unity godot unreal arduino raspberry esp32 docker kubernetes linux bash zsh tauri electron flutter node nodejs deno bun typescript javascript wasm webassembly sql sqlite postgres postgresql mysql mongodb redis graphql api rest grpc websocket firebase supabase llm ia ai gpt claude ollama ml tensorflow pytorch figma blender three.js threejs webgl nginx git github gitlab".split(" "),
);

/**
 * A category from simple rules, never from a model: a quotation is a phrase, a question or
 * "je me demande" a reflection, a complaint a problem, "améliorer…" an improvement, a short
 * name of a technology a technology, "vu sur…" an inspiration, "concept / principe" a concept.
 */
export function guessCategory(text: string): IdeaCategory {
  const raw = text.trim();
  if (!raw) return "idea";
  const s = fold(raw);
  const words = s.split(/[^a-z0-9+#.]+/).filter(Boolean);
  if (/^["«“].+["»”]$/.test(raw) || /^[-—]\s/.test(raw)) return "phrase";
  if (raw.endsWith("?") || /^(pourquoi|comment|est-ce)\b/.test(s) || /\b(je me demande|reflechir|peut-etre que|je pense que)\b/.test(s)) return "reflection";
  if (/\b(probleme|bug|galere|marre|impossible|pas moyen|trop lente?s?|penible|manque|on ne peut pas|n'arrive pas|personne ne|perd du temps|casse)\b/.test(s)) return "problem";
  if (/\b(ameliorer|amelioration|optimiser|plus rapide|mieux|corriger|simplifier|refaire|ajouter a)\b/.test(s)) return "improvement";
  if (/\b(inspire|inspiration|a la maniere de|comme dans|vu sur|vu dans|j'ai vu|decouvert)\b/.test(s)) return "inspiration";
  if (/\b(concept|principe|modele|paradigme|systeme de|mecanique)\b/.test(s)) return "concept";
  if (words.length > 0 && words.length <= 4 && words.some((w) => TECH.has(w.replace(/[.,]$/, "")))) return "technology";
  return "idea";
}

// ───────────────────────────── the scene ─────────────────────────────

export const nodeKey = (n: NodeRef) => `${n.kind}:${n.id}`;
export const refOf = (key: string): NodeRef => {
  const i = key.indexOf(":");
  return { kind: key.slice(0, i) as NodeKind, id: key.slice(i + 1) };
};

export interface SceneNode {
  key: string;
  ref: NodeRef;
  type: NodeType;
  label: string;
  body: string;
  category: IdeaCategory | null;
  maturity: IdeaMaturity | null;
  group: number | null;
  /** The saved place, when there is one. */
  x: number | null;
  y: number | null;
  idea?: Idea;
  /** A HUB project's cover choice and stage. */
  cover?: string | null;
  stage?: string;
  /** An idea that already became a project. */
  became?: number | null;
}

export interface SceneEdge {
  key: string;
  a: string;
  b: string;
  link?: IdeaLink;
  suggestion?: LinkSuggestion;
}

export interface Scene {
  nodes: SceneNode[];
  edges: SceneEdge[];
  byKey: Map<string, SceneNode>;
}

const pairKey = (a: string, b: string) => (a < b ? `${a}|${b}` : `${b}|${a}`);

/** Nodes and edges from the graph. Notes and skills appear when something links them; an
 * archived project only when it is linked. Suggestions already linked are dropped. */
export function scene(g: HubGraph, skillLabel: (id: string) => string | null, suggestions: LinkSuggestion[] = []): Scene {
  const linked = new Set(g.links.flatMap((l) => [nodeKey(l.a), nodeKey(l.b)]));
  const place = new Map(g.places.map((p) => [`${p.kind}:${p.id}`, p]));
  const nodes: SceneNode[] = [];
  for (const i of g.ideas) nodes.push({ key: `idea:${i.id}`, ref: { kind: "idea", id: String(i.id) }, type: i.kind, label: i.title, body: i.body, category: i.category, maturity: i.maturity, group: i.groupId, x: i.x, y: i.y, idea: i, became: i.projectId });
  for (const p of g.projects) {
    const key = `project:${p.id}`;
    if (p.stage === "archived" && !linked.has(key)) continue;
    const at = place.get(key);
    nodes.push({ key, ref: { kind: "project", id: String(p.id) }, type: "project", label: p.name, body: p.pitch ?? "", category: null, maturity: null, group: null, x: at?.x ?? null, y: at?.y ?? null, cover: p.cover, stage: p.stage });
  }
  for (const n of g.notes) {
    const key = `note:${n.id}`;
    const at = place.get(key);
    nodes.push({ key, ref: { kind: "note", id: String(n.id) }, type: "note", label: n.title, body: "", category: null, maturity: null, group: null, x: at?.x ?? null, y: at?.y ?? null });
  }
  const skills = new Set([...g.links.flatMap((l) => [l.a, l.b]), ...suggestions.flatMap((s) => [s.a, s.b])].filter((n) => n.kind === "skill").map((n) => n.id));
  for (const id of skills) {
    const key = `skill:${id}`;
    const at = place.get(key);
    nodes.push({ key, ref: { kind: "skill", id }, type: "skill", label: skillLabel(id) ?? id, body: "", category: null, maturity: null, group: null, x: at?.x ?? null, y: at?.y ?? null });
  }
  const byKey = new Map(nodes.map((n) => [n.key, n]));
  const edges: SceneEdge[] = [];
  const seen = new Set<string>();
  for (const l of g.links) {
    const a = nodeKey(l.a);
    const b = nodeKey(l.b);
    if (!byKey.has(a) || !byKey.has(b)) continue;
    seen.add(pairKey(a, b));
    edges.push({ key: `l${l.id}`, a, b, link: l });
  }
  for (const s of suggestions) {
    const a = nodeKey(s.a);
    const b = nodeKey(s.b);
    const k = pairKey(a, b);
    if (a === b || seen.has(k) || !byKey.has(a) || !byKey.has(b)) continue;
    seen.add(k);
    edges.push({ key: `s${k}`, a, b, suggestion: s });
  }
  return { nodes, edges, byKey };
}

/** Ideas still fresh: noted, not worked on yet, not a project. Newest first. */
export const fresh = (ideas: Idea[]) => ideas.filter((i) => i.maturity === "raw" && i.projectId === null).sort((a, b) => b.createdAt - a.createdAt || b.id - a.id);

/** Ideas being developed (explored or solid, not a project yet). Last touched first. */
export const developing = (ideas: Idea[]) => ideas.filter((i) => i.maturity !== "raw" && i.projectId === null).sort((a, b) => b.updatedAt - a.updatedAt || b.id - a.id);

/** Every node tied to `key` by a link (not a suggestion). */
export function neighbours(s: Scene, key: string): SceneNode[] {
  const out: SceneNode[] = [];
  for (const e of s.edges) {
    if (!e.link) continue;
    const other = e.a === key ? e.b : e.b === key ? e.a : null;
    const n = other ? s.byKey.get(other) : undefined;
    if (n) out.push(n);
  }
  return out;
}

// ───────────────────────────── layout ─────────────────────────────

export interface Point {
  x: number;
  y: number;
}

/** A small, stable hash of a string (FNV-1a). */
export function hash(s: string): number {
  let h = 0x811c9dc5;
  for (let i = 0; i < s.length; i++) {
    h ^= s.charCodeAt(i);
    h = Math.imul(h, 0x01000193);
  }
  return h >>> 0;
}

const GOLDEN = Math.PI * (3 - Math.sqrt(5));
export const SPACING = 150;

/**
 * Positions for every node. Nodes with a saved place stay exactly there; the others start
 * near what they are linked to (or their group, or on a spiral around what exists) and settle
 * with a few rounds of a simple force (repulsion between nodes, springs along links) that
 * only moves them. Deterministic: the same graph always gives the same picture.
 */
export function layout(nodes: SceneNode[], edges: SceneEdge[], rounds = 160): Map<string, Point> {
  const pos = new Map<string, Point>();
  const fixed = new Set<string>();
  for (const n of nodes) {
    if (n.x !== null && n.y !== null && Number.isFinite(n.x) && Number.isFinite(n.y)) {
      pos.set(n.key, { x: n.x, y: n.y });
      fixed.add(n.key);
    }
  }
  const adj = new Map<string, string[]>();
  for (const e of edges) {
    if (!e.link) continue;
    adj.set(e.a, [...(adj.get(e.a) ?? []), e.b]);
    adj.set(e.b, [...(adj.get(e.b) ?? []), e.a]);
  }
  const free = nodes.filter((n) => !fixed.has(n.key));
  if (!free.length) return pos;
  // Centre of what is already placed, to spiral the rest around it.
  let cx = 0, cy = 0;
  if (fixed.size) {
    for (const k of fixed) {
      cx += pos.get(k)!.x;
      cy += pos.get(k)!.y;
    }
    cx /= fixed.size;
    cy /= fixed.size;
  }
  const sums = new Map<number, { x: number; y: number; n: number }>();
  for (const n of nodes) {
    if (n.group === null || !fixed.has(n.key)) continue;
    const p = pos.get(n.key)!;
    const g = sums.get(n.group) ?? { x: 0, y: 0, n: 0 };
    sums.set(n.group, { x: g.x + p.x, y: g.y + p.y, n: g.n + 1 });
  }
  const groupCentre = new Map<number, Point>([...sums].map(([g, s]) => [g, { x: s.x / s.n, y: s.y / s.n }]));
  // Free nodes in a stable order: those tied to placed nodes first, then by key.
  const order = [...free].sort((a, b) => a.key.localeCompare(b.key));
  let spiral = fixed.size;
  const ring = Math.sqrt(fixed.size + free.length) * SPACING * 0.55;
  for (const n of order) {
    const h = hash(n.key);
    const angle = (h % 3600) / 3600 * Math.PI * 2;
    const near = (adj.get(n.key) ?? []).map((k) => pos.get(k)).filter((p): p is Point => !!p);
    if (near.length) {
      const mx = near.reduce((s, p) => s + p.x, 0) / near.length;
      const my = near.reduce((s, p) => s + p.y, 0) / near.length;
      pos.set(n.key, { x: mx + Math.cos(angle) * SPACING * 0.8, y: my + Math.sin(angle) * SPACING * 0.8 });
    } else if (n.group !== null && groupCentre.has(n.group)) {
      const g = groupCentre.get(n.group)!;
      pos.set(n.key, { x: g.x + Math.cos(angle) * SPACING * 0.7, y: g.y + Math.sin(angle) * SPACING * 0.7 });
    } else {
      const r = fixed.size ? ring + Math.sqrt(spiral - fixed.size + 1) * SPACING * 0.5 : Math.sqrt(spiral + 0.5) * SPACING * 0.62;
      const a = spiral * GOLDEN;
      spiral++;
      pos.set(n.key, { x: cx + Math.cos(a) * r, y: cy + Math.sin(a) * r });
    }
    if (n.group !== null && !groupCentre.has(n.group)) groupCentre.set(n.group, { ...pos.get(n.key)! });
  }
  // Settle the free nodes only.
  const all = nodes.map((n) => n.key);
  const groupOf = new Map(nodes.map((n) => [n.key, n.group]));
  for (let r = 0; r < rounds; r++) {
    const cool = 1 - r / rounds;
    for (const n of order) {
      const p = pos.get(n.key)!;
      let fx = 0, fy = 0;
      for (const k of all) {
        if (k === n.key) continue;
        const q = pos.get(k)!;
        let dx = p.x - q.x;
        let dy = p.y - q.y;
        let d2 = dx * dx + dy * dy;
        if (d2 < 1) {
          // Two nodes on the same spot: part them along a direction of their own.
          const a = (hash(n.key + k) % 360) * (Math.PI / 180);
          dx = Math.cos(a);
          dy = Math.sin(a);
          d2 = 1;
        }
        if (d2 > (SPACING * 2.4) ** 2) continue;
        const d = Math.sqrt(d2);
        const push = (SPACING * SPACING * 0.9) / d2;
        fx += (dx / d) * push;
        fy += (dy / d) * push;
      }
      for (const k of adj.get(n.key) ?? []) {
        const q = pos.get(k);
        if (!q) continue;
        const dx = q.x - p.x;
        const dy = q.y - p.y;
        const d = Math.max(1, Math.hypot(dx, dy));
        const pull = (d - SPACING) * 0.06;
        fx += (dx / d) * pull;
        fy += (dy / d) * pull;
      }
      const g = groupOf.get(n.key);
      if (g !== null && g !== undefined && groupCentre.has(g)) {
        const c = groupCentre.get(g)!;
        fx += (c.x - p.x) * 0.02;
        fy += (c.y - p.y) * 0.02;
      }
      const step = Math.hypot(fx, fy);
      const max = 30 * cool + 1;
      const s = step > max ? max / step : 1;
      pos.set(n.key, { x: p.x + fx * s, y: p.y + fy * s });
    }
  }
  for (const n of order) {
    const p = pos.get(n.key)!;
    pos.set(n.key, { x: Math.round(p.x), y: Math.round(p.y) });
  }
  return pos;
}

// ───────────────────────────── groups ─────────────────────────────

/** Convex hull, counter-clockwise (monotone chain). */
export function hull(points: Point[]): Point[] {
  const p = [...points].sort((a, b) => a.x - b.x || a.y - b.y);
  if (p.length <= 2) return p;
  const cross = (o: Point, a: Point, b: Point) => (a.x - o.x) * (b.y - o.y) - (a.y - o.y) * (b.x - o.x);
  const lower: Point[] = [];
  for (const q of p) {
    while (lower.length >= 2 && cross(lower[lower.length - 2], lower[lower.length - 1], q) <= 0) lower.pop();
    lower.push(q);
  }
  const upper: Point[] = [];
  for (let i = p.length - 1; i >= 0; i--) {
    const q = p[i];
    while (upper.length >= 2 && cross(upper[upper.length - 2], upper[upper.length - 1], q) <= 0) upper.pop();
    upper.push(q);
  }
  upper.pop();
  lower.pop();
  return lower.concat(upper);
}

/** The outline of a group: a hull drawn with a thick round stroke becomes a soft envelope. */
export function envelopePath(points: Point[]): string {
  const h = hull(points);
  if (!h.length) return "";
  if (h.length === 1) return `M${h[0].x} ${h[0].y}h0.01`;
  return `M${h.map((p) => `${p.x} ${p.y}`).join("L")}Z`;
}

// ───────────────────────────── moving and filtering ─────────────────────────────

export type Direction = "left" | "right" | "up" | "down";

/** The node a keyboard arrow leads to: the nearest one in that direction (a 120° cone). */
export function nearestInDirection(from: Point, candidates: Array<Point & { key: string }>, dir: Direction): string | null {
  const v = { left: [-1, 0], right: [1, 0], up: [0, -1], down: [0, 1] }[dir];
  let best: string | null = null;
  let score = Infinity;
  for (const c of candidates) {
    const dx = c.x - from.x;
    const dy = c.y - from.y;
    const d = Math.hypot(dx, dy);
    if (d < 0.5) continue;
    const cos = (dx * v[0] + dy * v[1]) / d;
    if (cos < 0.5) continue;
    const s = d * (2 - cos);
    if (s < score) {
      score = s;
      best = c.key;
    }
  }
  return best;
}

export interface Filters {
  query: string;
  categories: Set<IdeaCategory>;
  types: Set<NodeType>;
}
export const NO_FILTERS: Filters = { query: "", categories: new Set(), types: new Set() };
export const isFiltering = (f: Filters) => f.query.trim() !== "" || f.categories.size > 0 || f.types.size > 0;

/** A node shown by the filters (empty sets let everything through). */
export function shownBy(n: SceneNode, f: Filters): boolean {
  if (f.types.size && !f.types.has(n.type)) return false;
  if (f.categories.size && !(n.category && f.categories.has(n.category))) return false;
  const q = fold(f.query.trim());
  if (q && !fold(`${n.label} ${n.body}`).includes(q)) return false;
  return true;
}

/** The nodes whose centre lies in a rectangle (two corners, any order). */
export function inRect(pos: Map<string, Point>, a: Point, b: Point): string[] {
  const x0 = Math.min(a.x, b.x), x1 = Math.max(a.x, b.x), y0 = Math.min(a.y, b.y), y1 = Math.max(a.y, b.y);
  return [...pos].filter(([, p]) => p.x >= x0 && p.x <= x1 && p.y >= y0 && p.y <= y1).map(([k]) => k);
}

/** The plan view: ideas by group (groups in name order, then the ideas outside any group),
 * then the other nodes by type. */
export function planOf(s: Scene, groups: Array<{ id: number; name: string }>): Array<{ id: string; title: string; nodes: SceneNode[] }> {
  const out: Array<{ id: string; title: string; nodes: SceneNode[] }> = [];
  const byTitle = (a: SceneNode, b: SceneNode) => a.label.localeCompare(b.label);
  for (const g of groups) {
    const nodes = s.nodes.filter((n) => n.group === g.id).sort(byTitle);
    if (nodes.length) out.push({ id: `g${g.id}`, title: g.name, nodes });
  }
  const loose = s.nodes.filter((n) => n.ref.kind === "idea" && (n.group === null || !groups.some((g) => g.id === n.group))).sort(byTitle);
  if (loose.length) out.push({ id: "loose", title: t("Hors groupe"), nodes: loose });
  for (const type of ["project", "note", "skill"] as const) {
    const nodes = s.nodes.filter((n) => n.type === type).sort(byTitle);
    if (nodes.length) out.push({ id: type, title: NODE_TYPES.find((x) => x.id === type)!.label, nodes });
  }
  return out;
}

// ───────────────────────────── labels ─────────────────────────────

/** A label is at most this many characters on the map; the full title is its tooltip. */
export const LABEL_CHARS = 24;
export const shortLabel = (s: string) => (s.length > LABEL_CHARS ? `${s.slice(0, LABEL_CHARS - 1).trimEnd()}…` : s);

export interface LabelPlace {
  text: string;
  /** Under the mark (the default) or above it, when below is taken. */
  side: "below" | "above";
  /** The second line (category or kind) fits too. */
  sub: boolean;
}

/** Approximate width of a 12 px label, in screen pixels (Inter: about 0.56 em per character). */
const labelWidth = (s: string) => s.length * 6.7 + 6;

/**
 * Which labels the constellation prints, and where, so that none overlaps another: computed in
 * screen pixels (labels keep their size at any zoom). The hovered and chosen nodes come first
 * and are always shown; then projects, then ideas by how far they are worked on, then the rest.
 * A label that fits neither under nor above its mark is left out (its node keeps its tooltip).
 * Far out (`lod` "far"), only the hovered and chosen nodes keep a label.
 */
export function placeLabels(nodes: SceneNode[], pos: Map<string, Point>, k: number, radius: (n: SceneNode) => number, keep: ReadonlySet<string>, lod: "far" | "mid" | "near"): Map<string, LabelPlace> {
  const rank = (n: SceneNode) => (keep.has(n.key) ? 0 : n.type === "project" ? 1 : n.maturity === "solid" ? 2 : n.maturity === "explored" ? 3 : n.type === "idea" ? 4 : 5);
  const order = nodes.filter((n) => pos.has(n.key) && (lod !== "far" || keep.has(n.key))).sort((a, b) => rank(a) - rank(b) || a.key.localeCompare(b.key));
  const taken: Array<{ x0: number; y0: number; x1: number; y1: number }> = [];
  // Marks are obstacles too: a label never covers another node.
  for (const n of nodes) {
    const p = pos.get(n.key);
    if (!p) continue;
    const r = radius(n) * k;
    taken.push({ x0: p.x * k - r, y0: p.y * k - r, x1: p.x * k + r, y1: p.y * k + r });
  }
  const free = (b: { x0: number; y0: number; x1: number; y1: number }) => taken.every((o) => b.x1 <= o.x0 || b.x0 >= o.x1 || b.y1 <= o.y0 || b.y0 >= o.y1);
  const out = new Map<string, LabelPlace>();
  for (const n of order) {
    const p = pos.get(n.key)!;
    const text = shortLabel(n.label);
    const w = labelWidth(text);
    const r = radius(n) * k;
    const cx = p.x * k;
    const cy = p.y * k;
    const wantSub = lod === "near";
    const box = (side: "below" | "above", sub: boolean) => {
      const h = sub ? 30 : 16;
      return side === "below" ? { x0: cx - w / 2, y0: cy + r + 2, x1: cx + w / 2, y1: cy + r + 2 + h } : { x0: cx - w / 2, y0: cy - r - 2 - 16, x1: cx + w / 2, y1: cy - r - 2 };
    };
    const forced = keep.has(n.key);
    const tries: Array<["below" | "above", boolean]> = wantSub ? [["below", true], ["below", false], ["above", false]] : [["below", false], ["above", false]];
    let placed: LabelPlace | null = null;
    for (const [side, sub] of tries) {
      const b = box(side, sub);
      if (free(b)) {
        taken.push(b);
        placed = { text, side, sub };
        break;
      }
    }
    if (!placed && forced) {
      taken.push(box("below", false));
      placed = { text, side: "below", sub: false };
    }
    if (placed) out.set(n.key, placed);
  }
  return out;
}
