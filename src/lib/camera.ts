// Camera of the zoomable maps (Skill Tree, HUB constellation): a view is a translation and a
// zoom (`screen = world * k + (x, y)`). Pure, shared, tested.

export interface Box {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface View {
  x: number;
  y: number;
  k: number;
}

export const ZOOM = { min: 0.08, max: 6 } as const;

export const clampK = (k: number, min: number = ZOOM.min, max: number = ZOOM.max) => Math.min(max, Math.max(min, k));

/** Zoom and offset that show `box` whole and centred in a `w`×`h` viewport. */
export function fitBox(box: Box, w: number, h: number, margin = 32, maxK: number = ZOOM.max): View {
  if (box.w <= 0 || box.h <= 0 || w <= 0 || h <= 0) return { x: w / 2, y: h / 2, k: 1 };
  const k = clampK(Math.min(maxK, (w - margin * 2) / box.w, (h - margin * 2) / box.h));
  return { k, x: w / 2 - (box.x + box.w / 2) * k, y: h / 2 - (box.y + box.h / 2) * k };
}

/** Zoom by `factor` keeping the screen point (px, py) still. */
export function zoomAt(v: View, factor: number, px: number, py: number, min: number = ZOOM.min, max: number = ZOOM.max): View {
  const k = clampK(v.k * factor, min, max);
  const r = k / v.k;
  return { k, x: px - (px - v.x) * r, y: py - (py - v.y) * r };
}

/** The view `p` of the way from `a` to `b` (0…1): the centre glides, the zoom changes evenly. */
export function between(a: View, b: View, p: number, w: number, h: number): View {
  const ca = { x: (w / 2 - a.x) / a.k, y: (h / 2 - a.y) / a.k };
  const cb = { x: (w / 2 - b.x) / b.k, y: (h / 2 - b.y) / b.k };
  const k = a.k * Math.pow(b.k / a.k, p);
  const cx = ca.x + (cb.x - ca.x) * p;
  const cy = ca.y + (cb.y - ca.y) * p;
  return { k, x: w / 2 - cx * k, y: h / 2 - cy * k };
}

/** The view centred on a world point at zoom `k`. */
export const centreOn = (px: number, py: number, k: number, w: number, h: number): View => ({ k, x: w / 2 - px * k, y: h / 2 - py * k });

/** A screen point in world coordinates. */
export const toWorld = (v: View, sx: number, sy: number) => ({ x: (sx - v.x) / v.k, y: (sy - v.y) / v.k });

/** The part of the world a `w`×`h` viewport shows. */
export const visibleBox = (v: View, w: number, h: number): Box => ({ x: -v.x / v.k, y: -v.y / v.k, w: w / v.k, h: h / v.k });

/** The box around points, `pad` added on each side. */
export function boundsOf(points: Array<{ x: number; y: number }>, pad = 0): Box {
  if (!points.length) return { x: -pad, y: -pad, w: pad * 2, h: pad * 2 };
  let x0 = Infinity, y0 = Infinity, x1 = -Infinity, y1 = -Infinity;
  for (const p of points) {
    x0 = Math.min(x0, p.x);
    y0 = Math.min(y0, p.y);
    x1 = Math.max(x1, p.x);
    y1 = Math.max(y1, p.y);
  }
  return { x: x0 - pad, y: y0 - pad, w: x1 - x0 + pad * 2, h: y1 - y0 + pad * 2 };
}

type Wheel = { deltaX: number; deltaY: number; deltaMode: number; ctrlKey: boolean; shiftKey: boolean };
export type WheelMove = { kind: "zoom"; factor: number } | { kind: "pan"; dx: number; dy: number } | { kind: "none" };

const pixels = (e: Wheel) => {
  const unit = e.deltaMode === 1 ? 16 : e.deltaMode === 2 ? 400 : 1;
  return { dx: e.deltaX * unit, dy: e.deltaY * unit };
};
const zoomFactor = (dy: number, rate: number) => Math.exp(-Math.max(-120, Math.min(120, dy)) * rate);

/**
 * A wheel event on a map that sits inside a scrolling page (the Skill Tree). A pinch
 * (ctrl+wheel) zooms; a two-finger swipe sideways or shift+wheel pans; a plain wheel is left to
 * the page, which keeps scrolling.
 */
export function wheelAction(e: Wheel): WheelMove {
  const { dx, dy } = pixels(e);
  if (e.ctrlKey) return { kind: "zoom", factor: zoomFactor(dy, 0.01) };
  if (e.shiftKey) return { kind: "pan", dx: -(dx || dy), dy: 0 };
  if (dx !== 0) return { kind: "pan", dx: -dx, dy: -dy };
  return { kind: "none" };
}

/**
 * A wheel event on a map that fills its screen (the HUB constellation): nothing else scrolls,
 * so a plain wheel zooms around the pointer. A pinch (ctrl+wheel) zooms too, a little faster
 * to follow the fingers; a swipe that is mostly sideways, or shift+wheel, pans.
 */
export function mapWheel(e: Wheel): WheelMove {
  const { dx, dy } = pixels(e);
  if (e.ctrlKey) return { kind: "zoom", factor: zoomFactor(dy, 0.012) };
  if (e.shiftKey) return { kind: "pan", dx: -(dx || dy), dy: 0 };
  if (Math.abs(dx) > Math.abs(dy)) return { kind: "pan", dx: -dx, dy: -dy };
  if (dy === 0) return { kind: "none" };
  return { kind: "zoom", factor: zoomFactor(dy, 0.0022) };
}
