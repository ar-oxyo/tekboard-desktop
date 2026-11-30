// Generative covers for HUB projects, in the spirit of a Riso print: two inks printed in two
// passes, slightly out of register, one of them through a halftone screen, abstract shapes
// drawn from a seed (the project). The student may pick another pattern or pair of inks; the
// choice is kept in the project's `cover` field as `<pattern>:<inks>`. Pure and tested.
import { hash } from "./hubIdeas";
import { t } from "./i18n";

export const PATTERNS = [
  { id: "dots", label: t("Trame") },
  { id: "rings", label: t("Anneaux") },
  { id: "waves", label: t("Vagues") },
  { id: "blocks", label: t("Blocs") },
] as const;
export type Pattern = (typeof PATTERNS)[number]["id"];

/** Pairs of Riso inks. Blue and orange stay the app's meaning inks, never decoration. */
export const INK_PAIRS = [
  { id: "aqua-pink", a: "aqua", b: "pink", label: t("Aqua et rose fluo") },
  { id: "teal-sun", a: "teal", b: "sun", label: t("Sarcelle et tournesol") },
  { id: "green-red", a: "green", b: "red", label: t("Vert et rouge vif") },
  { id: "ink-sun", a: "ink", b: "sun", label: t("Noir et tournesol") },
  { id: "teal-pink", a: "teal", b: "pink", label: t("Sarcelle et rose fluo") },
] as const;
export type InkPair = (typeof INK_PAIRS)[number]["id"];

export interface CoverChoice {
  pattern: Pattern;
  inks: InkPair;
}

const isPattern = (s: string): s is Pattern => PATTERNS.some((p) => p.id === s);
const isInks = (s: string): s is InkPair => INK_PAIRS.some((p) => p.id === s);

/** The cover a seed gets when nothing was chosen. */
export function defaultCover(seed: string): CoverChoice {
  const h = hash(`cover:${seed}`);
  return { pattern: PATTERNS[h % PATTERNS.length].id, inks: INK_PAIRS[(h >>> 8) % INK_PAIRS.length].id };
}

/** The saved choice (`dots:teal-sun`), or the seed's own when it is absent or unknown. */
export function coverOf(saved: string | null | undefined, seed: string): CoverChoice {
  const d = defaultCover(seed);
  const [p, i] = (saved ?? "").split(":");
  return { pattern: p && isPattern(p) ? p : d.pattern, inks: i && isInks(i) ? i : d.inks };
}

export const coverValue = (c: CoverChoice) => `${c.pattern}:${c.inks}`;

export const inksOf = (id: InkPair) => INK_PAIRS.find((p) => p.id === id) ?? INK_PAIRS[0];

/** A small deterministic random source (mulberry32). */
export function rng(seed: number): () => number {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let x = Math.imul(a ^ (a >>> 15), 1 | a);
    x = (x + Math.imul(x ^ (x >>> 7), 61 | x)) ^ x;
    return ((x ^ (x >>> 14)) >>> 0) / 4294967296;
  };
}

export type Shape = { t: "circle"; cx: number; cy: number; r: number } | { t: "rect"; x: number; y: number; w: number; h: number; rx: number } | { t: "path"; d: string; stroke: number };

/** The two passes of a cover `w`×`h`: `a` is printed solid, `b` through the screen. */
export function coverShapes(seed: string, pattern: Pattern, w: number, h: number): { a: Shape[]; b: Shape[] } {
  const r = rng(hash(`shapes:${seed}`));
  const round = (n: number) => Math.round(n * 10) / 10;
  const a: Shape[] = [];
  const b: Shape[] = [];
  if (pattern === "dots") {
    // One big disc through the screen, two small solid ones off its edge.
    const R = h * (0.42 + r() * 0.18);
    b.push({ t: "circle", cx: round(w * (0.55 + r() * 0.25)), cy: round(h * (0.45 + r() * 0.2)), r: round(R) });
    for (let i = 0; i < 2; i++) a.push({ t: "circle", cx: round(w * (0.12 + r() * 0.5)), cy: round(h * (0.2 + r() * 0.6)), r: round(h * (0.08 + r() * 0.12)) });
  } else if (pattern === "rings") {
    const cx = w * (0.3 + r() * 0.4);
    const cy = h * (0.35 + r() * 0.3);
    for (let i = 0; i < 4; i++) {
      const rr = h * (0.18 + i * 0.16);
      a.push({ t: "path", d: `M${round(cx - rr)} ${round(cy)}a${round(rr)} ${round(rr)} 0 1 0 ${round(rr * 2)} 0a${round(rr)} ${round(rr)} 0 1 0 ${round(-rr * 2)} 0`, stroke: round(h * 0.035) });
    }
    b.push({ t: "circle", cx: round(cx + h * (0.15 + r() * 0.2)), cy: round(cy - h * 0.08), r: round(h * (0.3 + r() * 0.12)) });
  } else if (pattern === "waves") {
    const amp = h * (0.06 + r() * 0.06);
    const period = w / (1.5 + r() * 1.5);
    for (let i = 0; i < 4; i++) {
      const y = h * (0.22 + i * 0.19);
      let d = `M0 ${round(y)}`;
      for (let x = 0; x <= w; x += period / 2) d += `Q${round(x + period / 4)} ${round(y + (i % 2 ? amp : -amp))} ${round(x + period / 2)} ${round(y)}`;
      (i % 2 ? b : a).push({ t: "path", d, stroke: round(h * (i % 2 ? 0.14 : 0.05)) });
    }
  } else {
    // Blocks: a few stacked slabs, as on a poster's grid.
    let y = h * 0.12;
    for (let i = 0; i < 4 && y < h * 0.9; i++) {
      const bh = h * (0.12 + r() * 0.12);
      const x = w * r() * 0.35;
      const bw = w * (0.35 + r() * 0.45);
      (i % 2 ? b : a).push({ t: "rect", x: round(x), y: round(y), w: round(bw), h: round(bh), rx: 2 });
      y += bh + h * (0.04 + r() * 0.05);
    }
    b.push({ t: "rect", x: round(w * 0.55), y: round(h * 0.08), w: round(w * 0.38), h: round(h * 0.84), rx: 2 });
  }
  return { a, b };
}

/** How far the second pass is printed off register (px), from the seed: never zero. */
export function misregister(seed: string): { dx: number; dy: number } {
  const h = hash(`reg:${seed}`);
  return { dx: 1.5 + (h % 3) * 0.75, dy: ((h >>> 4) % 2 ? 1 : -1) * (1 + ((h >>> 8) % 2) * 0.75) };
}
