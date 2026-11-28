// How the TekSpace characters move, as pure functions of time (tested in space.test.ts).
// The engine asks them what to draw; nothing here touches the canvas.

/** Durations (ms). */
export const SIT_MS = 240;
export const ARRIVE_MS = 900;
export const BUBBLE_MS = 2600;
export const REACT_MS = 3500;
/** The idle animation advances on this beat: a few redraws a second, not 30. */
export const IDLE_BEAT = 300;
/** Floating notes over a table where a Jam runs: 10 images a second. */
export const NOTE_BEAT = 100;

export interface Pose {
  /** Each leg's lift in px (0 = on the ground). */
  legs: [number, number];
  /** Body offset in px (negative = up). */
  bob: number;
  /** Arm swing in px, opposite to the legs. */
  arms: [number, number];
}

/** A walk in four images: contact, passing, other contact, passing. */
export function walkPose(step: number): Pose {
  switch (((step % 4) + 4) % 4) {
    case 0:
      return { legs: [0, 1], bob: 0, arms: [1, 0] };
    case 1:
      return { legs: [0, 0], bob: -1, arms: [0, 0] };
    case 2:
      return { legs: [1, 0], bob: 0, arms: [0, 1] };
    default:
      return { legs: [0, 0], bob: -1, arms: [0, 0] };
  }
}

/** A stable small number from a fingerprint, so people do not all breathe together. */
export function seedOf(fp: string): number {
  let h = 0;
  for (let i = 0; i < fp.length; i++) h = (h * 31 + fp.charCodeAt(i)) >>> 0;
  return h % 8;
}

/** Breathing at rest: the shoulders drop by one pixel for half of a 2.4 s cycle. */
export function breath(now: number, seed: number): number {
  const beat = Math.floor(now / IDLE_BEAT) + seed;
  return Math.floor(beat / 4) % 2;
}

/** When the breathing image changes next (to sleep until then). */
export function nextBeat(now: number, beat = IDLE_BEAT): number {
  return (Math.floor(now / beat) + 1) * beat;
}

/** 0 → 1 over `ms` from `since`; 1 when there is no transition or motion is off. */
export function progress(since: number | undefined, now: number, ms: number, still = false): number {
  if (since === undefined || still) return 1;
  return Math.min(1, Math.max(0, (now - since) / ms));
}

/** Sitting down in three images: standing, crouching, seated. Standing up runs it back. */
export function sitStage(seated: boolean, p: number): 0 | 1 | 2 {
  const s = seated ? p : 1 - p;
  return s < 0.34 ? 0 : s < 0.67 ? 1 : 2;
}

/** Ease-out (quick start, soft landing). */
export const easeOut = (p: number) => 1 - (1 - p) ** 3;

/**
 * Arrival through the entrance: the door opens, the character steps out of it to where the
 * host placed them. Returns the drawn position, its opacity, and whether the door is open.
 */
export function arrival(p: number, door: { x: number; y: number }, to: { x: number; y: number }): { x: number; y: number; alpha: number; door: boolean; walking: boolean } {
  if (p >= 1) return { ...to, alpha: 1, door: false, walking: false };
  // The first quarter: the door opens and they appear in it.
  const walk = easeOut(Math.max(0, (p - 0.25) / 0.75));
  return { x: door.x + (to.x - door.x) * walk, y: door.y + (to.y - door.y) * walk, alpha: Math.min(1, p / 0.25), door: p < 0.85, walking: p > 0.25 };
}

/** A bubble pops in (scale), stays, then fades out over its last 400 ms. */
export function bubble(p: number, ms: number): { scale: number; alpha: number; rise: number } {
  const t = p * ms;
  const scale = t < 160 ? 0.6 + 0.4 * easeOut(t / 160) : 1;
  const alpha = t > ms - 400 ? Math.max(0, (ms - t) / 400) : Math.min(1, t / 120);
  return { scale, alpha, rise: Math.round(6 * easeOut(Math.min(1, t / 250))) };
}

/** Floating notes over a table: three of them, each rising 14 px and fading, staggered. */
export function notes(now: number, seed: number, still = false): Array<{ dx: number; dy: number; alpha: number }> {
  if (still) return [{ dx: 0, dy: -6, alpha: 0.9 }];
  const period = 2400;
  return [0, 1, 2].map((i) => {
    const p = (((now + seed * 300 + i * (period / 3)) % period) + period) % period / period;
    return { dx: Math.round(Math.sin(p * Math.PI * 2 + i) * 3 + (i - 1) * 5), dy: -Math.round(p * 14), alpha: p < 0.15 ? p / 0.15 : 1 - Math.max(0, (p - 0.6) / 0.4) };
  });
}
