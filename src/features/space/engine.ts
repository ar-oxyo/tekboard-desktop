// Draws the campus and moves your character. Light by design:
// - the static campus is drawn once into a cached canvas (again only when the theme, the light
//   or dark mode or the light mode change); each image is one copy of it plus the characters;
// - at most 30 images a second while something moves or a short transition runs;
// - at rest, only the idle animation (breathing, notes over a Jam) runs, a few images a second,
//   and not at all with animations off (`data-motion=off` or the system's reduced motion);
// - the loop stops when nothing changes, and whenever the window or the screen is hidden.
import { ENTRANCE, free, TABLES, tableNear, TILE, W, H, type Dir, type Seat, type TableDef } from "./map";
import { findPath } from "./path";
import { decodeLook } from "./avatar";
import { drawAvatar, drawCampus, drawEntrance, drawNote, paletteFromTheme, type AvatarPose } from "./sprites";
import { focusAt, REACTIONS, type Player, type SpaceState } from "./protocol";
import { ARRIVE_MS, arrival, breath, bubble, BUBBLE_MS, IDLE_BEAT, nextBeat, NOTE_BEAT, notes, progress, REACT_MS, seedOf, SIT_MS, sitStage } from "./motion";
import { STATUS } from "../../lib/connect";
import { t } from "../../lib/i18n";

const SPEED = 4; // tiles per second
const FRAME_MS = 33; // ≤ 30 images a second

export interface EngineHooks {
  me: string;
  state: () => SpaceState | null;
  onMove: (x: number, y: number, dir: Dir, moving: boolean) => void;
  /** Reached a seat after a click on a table. */
  onSit: (seat: Seat) => void;
  onStand: () => void;
  onTable: (table: TableDef | null) => void;
  /** A click on someone's character: where, in CSS px from the canvas' top-left corner. */
  onAvatar?: (fp: string, at: { x: number; y: number }) => void;
  /** The host's clock (shared timers are dated by the host). */
  clock?: () => number;
}

interface Shown {
  x: number;
  y: number;
}

/** What the engine remembers of each character to animate its changes. */
interface Life {
  seenAt: number;
  /** Arrived after we were already here: steps out of the entrance. */
  arriving: boolean;
  seat: string | null;
  seatAt?: number;
  status: string;
  statusAt?: number;
  /** A small mark over someone who just nudged you. */
  markAt?: number;
}

const STATUS_DOT: Record<string, string> = { available: "#4caf50", coding: "#9486ff", session: "#29b6f6", dnd: "#ef5350", helping: "#ffb300", invisible: "#9e9e9e", break: "#d7a86e" };

export class SpaceEngine {
  private ctx: CanvasRenderingContext2D;
  private campus: HTMLCanvasElement;
  private raf = 0;
  private last = 0;
  private keys = new Set<string>();
  private path: Array<{ x: number; y: number }> = [];
  private goal: Seat | null = null;
  private shown = new Map<string, Shown>();
  private life = new Map<string, Life>();
  /** Marks asked before the character was first drawn. */
  private marks = new Map<string, number>();
  private started = 0;
  private step = 0;
  private stepClock = 0;
  private hover: TableDef | null = null;
  private hoverFp: string | null = null;
  private zoom = 3;
  private cam = { x: 0, y: 0 };
  private wasMoving = false;
  private cleanup: Array<() => void> = [];
  private still = false;
  private lite = false;

  constructor(private canvas: HTMLCanvasElement, private hooks: EngineHooks) {
    this.ctx = canvas.getContext("2d")!;
    this.readLook();
    this.campus = drawCampus(paletteFromTheme(), this.lite);
    const onKey = (e: KeyboardEvent, down: boolean) => {
      const tgt = e.target as HTMLElement | null;
      if (tgt && (tgt.tagName === "INPUT" || tgt.tagName === "TEXTAREA" || tgt.isContentEditable)) return;
      const k = KEYMAP[e.code];
      if (!k) return;
      e.preventDefault();
      if (down) this.keys.add(k);
      else this.keys.delete(k);
      if (down) {
        this.path = [];
        this.goal = null;
        const me = this.me();
        if (me?.seat) this.hooks.onStand();
      }
      this.wake();
    };
    const kd = (e: KeyboardEvent) => onKey(e, true);
    const ku = (e: KeyboardEvent) => onKey(e, false);
    const blur = () => {
      this.keys.clear();
      this.wake();
    };
    const vis = () => (document.hidden ? this.stop() : this.wake());
    const click = (e: MouseEvent) => this.click(e);
    const move = (e: MouseEvent) => {
      const fp = this.avatarAt(e);
      const tile = fp ? null : this.tileAt(e);
      const t = tile ? tableNear(tile.x, tile.y) : null;
      if (t !== this.hover || fp !== this.hoverFp) {
        this.hover = t;
        this.hoverFp = fp;
        this.canvas.style.cursor = t || fp ? "pointer" : "default";
        this.wake();
      }
    };
    const resize = new ResizeObserver(() => this.wake());
    resize.observe(canvas);
    // The campus follows the theme, the light/dark mode and the light mode.
    const look = new MutationObserver(() => {
      this.readLook();
      this.campus = drawCampus(paletteFromTheme(), this.lite);
      this.wake();
    });
    look.observe(document.documentElement, { attributes: true, attributeFilter: ["data-mode", "data-theme", "data-lite", "data-motion", "style"] });
    window.addEventListener("keydown", kd);
    window.addEventListener("keyup", ku);
    window.addEventListener("blur", blur);
    document.addEventListener("visibilitychange", vis);
    canvas.addEventListener("click", click);
    canvas.addEventListener("mousemove", move);
    this.cleanup.push(() => {
      window.removeEventListener("keydown", kd);
      window.removeEventListener("keyup", ku);
      window.removeEventListener("blur", blur);
      document.removeEventListener("visibilitychange", vis);
      canvas.removeEventListener("click", click);
      canvas.removeEventListener("mousemove", move);
      resize.disconnect();
      look.disconnect();
    });
    this.wake();
  }

  private readLook() {
    const d = document.documentElement.dataset;
    this.still = d.motion === "off" || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    this.lite = d.lite === "on";
  }

  destroy() {
    this.stop();
    window.clearTimeout(this.wakeTimer);
    this.cleanup.forEach((f) => f());
  }

  /** Something changed (network, input, size): draw again, and keep going while it moves. */
  wake() {
    if (!this.raf && !document.hidden) this.raf = requestAnimationFrame((t) => this.frame(t));
  }

  private stop() {
    if (this.raf) cancelAnimationFrame(this.raf);
    this.raf = 0;
  }

  /** Walks to the nearest free seat of a table, then sits. */
  goSit(table: TableDef) {
    const st = this.hooks.state();
    const me = this.me();
    if (!st || !me) return;
    const taken = new Set(Object.values(st.players).filter((p) => p.seat && p.fp !== this.hooks.me).map((p) => p.seat));
    const options = table.seats.filter((s) => !taken.has(s.id)).map((s) => ({ s, p: findPath(me, s) })).filter((o) => o.p !== null).sort((a, b) => a.p!.length - b.p!.length);
    if (!options.length) return;
    if (me.seat) this.hooks.onStand();
    this.goal = options[0].s;
    this.path = options[0].p!;
    this.wake();
  }

  /** Walks next to someone (an answer to their nudge). */
  goTo(fp: string) {
    const st = this.hooks.state();
    const me = this.me();
    const p = st?.players[fp];
    if (!st || !me || !p) return;
    if (p.seat) {
      const table = TABLES.find((t) => t.seats.some((s) => s.id === p.seat));
      if (table) return this.goSit(table);
    }
    const around = [[1, 0], [-1, 0], [0, 1], [0, -1]].map(([dx, dy]) => ({ x: Math.round(p.x) + dx, y: Math.round(p.y) + dy })).map((t) => findPath(me, t)).filter((x): x is NonNullable<typeof x> => x !== null).sort((a, b) => a.length - b.length);
    if (!around.length) return;
    if (me.seat) this.hooks.onStand();
    this.goal = null;
    this.path = around[0];
    this.wake();
  }

  /** Marks someone for a few seconds (they just nudged you). */
  mark(fp: string) {
    const l = this.life.get(fp);
    if (l) l.markAt = performance.now();
    else this.marks.set(fp, performance.now());
    this.wake();
  }

  private me(): Player | null {
    return this.hooks.state()?.players[this.hooks.me] ?? null;
  }

  private world(e: MouseEvent): { px: number; py: number } {
    const r = this.canvas.getBoundingClientRect();
    return { px: (e.clientX - r.left) / this.zoom + this.cam.x, py: (e.clientY - r.top) / this.zoom + this.cam.y };
  }

  private tileAt(e: MouseEvent): { x: number; y: number } | null {
    const { px, py } = this.world(e);
    const x = Math.floor(px / TILE);
    const y = Math.floor(py / TILE);
    return x >= 0 && y >= 0 && x < W && y < H ? { x, y } : null;
  }

  /** The character under the pointer (others only; the front-most when they overlap). */
  private avatarAt(e: MouseEvent): string | null {
    const { px, py } = this.world(e);
    let best: { fp: string; y: number } | null = null;
    for (const p of Object.values(this.hooks.state()?.players ?? {})) {
      if (p.fp === this.hooks.me) continue;
      const s = this.shown.get(p.fp) ?? p;
      const x0 = s.x * TILE + 2;
      const y0 = s.y * TILE - 6;
      if (px >= x0 && px <= x0 + 12 && py >= y0 && py <= y0 + 18 && (!best || s.y > best.y)) best = { fp: p.fp, y: s.y };
    }
    return best?.fp ?? null;
  }

  private click(e: MouseEvent) {
    const fp = this.avatarAt(e);
    if (fp && this.hooks.onAvatar) {
      const r = this.canvas.getBoundingClientRect();
      this.hooks.onAvatar(fp, { x: e.clientX - r.left, y: e.clientY - r.top });
      return;
    }
    const tile = this.tileAt(e);
    if (!tile) return;
    const table = tableNear(tile.x, tile.y);
    if (table) {
      this.hooks.onTable(table);
      this.goSit(table);
      return;
    }
    const me = this.me();
    if (!me) return;
    const p = findPath(me, tile);
    if (p) {
      if (me.seat) this.hooks.onStand();
      this.goal = null;
      this.path = p;
      this.wake();
    }
  }

  private frame(t: number) {
    this.raf = 0;
    if (t - this.last < FRAME_MS) {
      this.raf = requestAnimationFrame((n) => this.frame(n));
      return;
    }
    const dt = Math.min(0.1, (t - (this.last || t)) / 1000);
    this.last = t;
    const busy = this.update(dt, t);
    const animating = this.draw(t);
    if (busy || animating) this.raf = requestAnimationFrame((n) => this.frame(n));
    else this.last = 0;
  }

  /** Returns whether anything is still moving (another image is needed). */
  private update(dt: number, now: number): boolean {
    const me = this.me();
    let moving = false;
    if (me && !me.seat) {
      let dx = 0;
      let dy = 0;
      if (this.keys.has("left")) dx -= 1;
      if (this.keys.has("right")) dx += 1;
      if (this.keys.has("up")) dy -= 1;
      if (this.keys.has("down")) dy += 1;
      if (!dx && !dy && this.path.length) {
        const n = this.path[0];
        const ddx = n.x - me.x;
        const ddy = n.y - me.y;
        const d = Math.hypot(ddx, ddy);
        if (d < 0.08) {
          me.x = n.x;
          me.y = n.y;
          this.path.shift();
          if (!this.path.length && this.goal) {
            this.hooks.onSit(this.goal);
            this.goal = null;
          }
        } else {
          dx = ddx / d;
          dy = ddy / d;
        }
      }
      if (dx || dy) {
        const len = Math.hypot(dx, dy);
        const step = SPEED * dt;
        const nx = me.x + (dx / len) * step;
        const ny = me.y + (dy / len) * step;
        // Slide along walls: try each axis on its own.
        if (free(nx, me.y)) me.x = nx;
        if (free(me.x, ny)) me.y = ny;
        me.dir = Math.abs(dx) > Math.abs(dy) ? (dx > 0 ? "right" : "left") : dy > 0 ? "down" : "up";
        moving = true;
      }
      if (moving || this.wasMoving) this.hooks.onMove(me.x, me.y, me.dir, moving);
    }
    this.wasMoving = moving;
    // Four walking images, about 7 steps a second.
    this.stepClock += dt;
    if (this.stepClock > 0.14) {
      this.step++;
      this.stepClock = 0;
    }
    // Others glide to where the host last put them.
    let gliding = false;
    const st = this.hooks.state();
    if (!this.started) this.started = now;
    for (const p of Object.values(st?.players ?? {})) {
      const s = this.shown.get(p.fp) ?? { x: p.x, y: p.y };
      if (p.fp === this.hooks.me) {
        s.x = p.x;
        s.y = p.y;
      } else {
        const k = Math.min(1, dt * 12);
        s.x += (p.x - s.x) * k;
        s.y += (p.y - s.y) * k;
        if (Math.hypot(p.x - s.x, p.y - s.y) > 0.02) gliding = true;
        else {
          s.x = p.x;
          s.y = p.y;
        }
      }
      this.shown.set(p.fp, s);
      this.remember(p, now);
    }
    for (const fp of [...this.shown.keys()]) if (!st?.players[fp]) this.shown.delete(fp);
    for (const fp of [...this.life.keys()]) if (!st?.players[fp]) this.life.delete(fp);
    return moving || gliding || this.path.length > 0 || Object.values(st?.players ?? {}).some((p) => p.moving && p.fp !== this.hooks.me);
  }

  /** Notes the changes to animate: an arrival, sitting down or getting up, a new status. */
  private remember(p: Player, now: number) {
    const l = this.life.get(p.fp);
    if (!l) {
      // Those already here when we came in are just there; later arrivals (and we) come in by the door.
      const arriving = !this.still && (p.fp === this.hooks.me || now - this.started > 500) && !p.seat;
      this.life.set(p.fp, { seenAt: now, arriving, seat: p.seat, status: p.status, markAt: this.marks.get(p.fp) });
      this.marks.delete(p.fp);
      return;
    }
    if (l.seat !== p.seat) {
      l.seatAt = (l.seat === null) !== (p.seat === null) ? now : undefined;
      l.seat = p.seat;
    }
    if (l.status !== p.status) {
      l.statusAt = now;
      l.status = p.status;
    }
  }

  /** Draws one image; returns whether a short transition still runs (another image soon). */
  private draw(now: number): boolean {
    const cv = this.canvas;
    const dpr = window.devicePixelRatio || 1;
    const cw = cv.clientWidth;
    const ch = cv.clientHeight;
    if (cv.width !== Math.round(cw * dpr) || cv.height !== Math.round(ch * dpr)) {
      cv.width = Math.round(cw * dpr);
      cv.height = Math.round(ch * dpr);
    }
    const c = this.ctx;
    c.setTransform(dpr, 0, 0, dpr, 0, 0);
    c.imageSmoothingEnabled = false;
    this.zoom = Math.max(2, Math.min(4, Math.floor(Math.min(ch / (13 * TILE), cw / (20 * TILE)))));
    const z = this.zoom;
    const me = this.me();
    const vw = cw / z;
    const vh = ch / z;
    const target = me ? { x: (me.x + 0.5) * TILE - vw / 2, y: (me.y + 0.5) * TILE - vh / 2 } : { x: 0, y: 0 };
    this.cam.x = Math.round(Math.max(Math.min(target.x, W * TILE - vw), Math.min(0, (W * TILE - vw) / 2)));
    this.cam.y = Math.round(Math.max(Math.min(target.y, H * TILE - vh), Math.min(0, (H * TILE - vh) / 2)));
    c.fillStyle = paletteVoid(this.campus);
    c.fillRect(0, 0, cw, ch);
    c.save();
    c.scale(z, z);
    c.translate(-this.cam.x, -this.cam.y);
    c.drawImage(this.campus, 0, 0);
    let transition = false;
    let idle = false;
    const st = this.hooks.state();
    // Notes rise over the tables where a Jam runs.
    for (const def of TABLES) {
      if (!st?.tables[def.id]?.jam || this.lite) continue;
      idle = idle || !this.still;
      const cx = (def.x + def.w / 2) * TILE;
      const cy = def.y * TILE - 2;
      for (const n of notes(now, def.x, this.still)) {
        c.globalAlpha = n.alpha;
        drawNote(c, Math.round(cx - 2 + n.dx), Math.round(cy - 6 + n.dy), "#1ed760");
      }
      c.globalAlpha = 1;
    }
    if (this.hover) {
      c.strokeStyle = "rgba(255,255,255,0.6)";
      c.lineWidth = 1;
      c.strokeRect(this.hover.x * TILE - 0.5, this.hover.y * TILE - 0.5, this.hover.w * TILE + 1, this.hover.h * TILE + 1);
    }
    const players = Object.values(st?.players ?? {}).sort((a, b) => (this.shown.get(a.fp)?.y ?? a.y) - (this.shown.get(b.fp)?.y ?? b.y));
    const drawnAt = new Map<string, Shown>();
    let doorOpen = false;
    for (const p of players) {
      let s = this.shown.get(p.fp) ?? p;
      const l = this.life.get(p.fp);
      let alpha = 1;
      let walking = p.moving;
      if (l?.arriving) {
        const a = arrival(progress(l.seenAt, now, ARRIVE_MS, this.still), { x: ENTRANCE.x, y: ENTRANCE.y + 0.35 }, s);
        if (a.alpha < 1 || a.door || a.walking) transition = true;
        if (progress(l.seenAt, now, ARRIVE_MS) >= 1) l.arriving = false;
        s = { x: a.x, y: a.y };
        alpha = a.alpha;
        walking = walking || a.walking;
        doorOpen = doorOpen || a.door;
      }
      drawnAt.set(p.fp, s);
      const sitP = progress(l?.seatAt, now, SIT_MS, this.still);
      if (sitP < 1) transition = true;
      const pose: AvatarPose = { walk: walking ? this.step + seedOf(p.fp) : null, sit: sitStage(!!p.seat, sitP), breathe: this.still || this.lite ? 0 : breath(now, seedOf(p.fp)) };
      if (!walking && !this.still && !this.lite) idle = true;
      c.globalAlpha = alpha;
      drawAvatar(c, decodeLook(p.avatar, p.fp), Math.round(s.x * TILE), Math.round(s.y * TILE) - 4, p.dir, pose);
      c.globalAlpha = 1;
    }
    if (doorOpen) drawEntrance(c, ENTRANCE.x * TILE, ENTRANCE.y * TILE, true);
    c.restore();
    // Names, crisp at screen resolution.
    c.font = "500 11px Inter Variable, sans-serif";
    c.textAlign = "center";
    for (const p of players) {
      const s = drawnAt.get(p.fp) ?? p;
      const l = this.life.get(p.fp);
      const sx = ((s.x + 0.5) * TILE - this.cam.x) * z;
      const sy = (s.y * TILE - 4 - this.cam.y) * z - 4;
      const label = p.nick;
      const w = c.measureText(label).width + 16;
      c.fillStyle = p.fp === this.hooks.me ? "rgba(0,107,171,0.9)" : p.fp === this.hoverFp ? "rgba(15,15,20,0.92)" : "rgba(15,15,20,0.75)";
      c.beginPath();
      c.roundRect(sx - w / 2, sy - 14, w, 16, 8);
      c.fill();
      // The status dot pops when the status changes.
      const sp = progress(l?.statusAt, now, 400, this.still);
      if (sp < 1) transition = true;
      const pop = sp < 1 ? 1 + 0.6 * Math.sin(sp * Math.PI) : 1;
      c.fillStyle = STATUS_DOT[p.status] ?? "#9e9e9e";
      if (p.status === "break") {
        // On a break: two small pause bars instead of the dot.
        c.fillRect(sx - w / 2 + 5.5, sy - 9, 2, 6);
        c.fillRect(sx - w / 2 + 8.5, sy - 9, 2, 6);
      } else {
        c.beginPath();
        c.arc(sx - w / 2 + 8, sy - 6, 3 * pop, 0, Math.PI * 2);
        c.fill();
      }
      c.fillStyle = "#ffffff";
      c.fillText(label, sx + 4, sy - 2);
      let above = sy - 20;
      // A new status: a small bubble saying it, for a moment.
      const bp = progress(l?.statusAt, now, BUBBLE_MS, this.still);
      if (l?.statusAt !== undefined && bp < 1) {
        transition = transition || !this.still;
        const b = bubble(bp, BUBBLE_MS);
        const text = STATUS[p.status as keyof typeof STATUS]?.label ?? p.status;
        this.pill(c, sx, above - b.rise, text, STATUS_DOT[p.status] ?? "#9e9e9e", b.alpha, b.scale);
        above -= 22;
      }
      // A reaction floats up above the name for a few seconds.
      const r = p.react;
      if (r && Date.now() - r.at < REACT_MS) {
        const b = bubble(Math.min(1, (Date.now() - r.at) / REACT_MS), REACT_MS);
        if (!this.still && (b.alpha < 1 || b.scale < 1 || b.rise < 6)) transition = true;
        c.globalAlpha = this.still ? 1 : b.alpha;
        c.font = "18px sans-serif";
        c.fillText(REACTIONS.find((x) => x.id === r.e)?.emoji ?? "", sx, above - (this.still ? 0 : b.rise));
        c.font = "500 11px Inter Variable, sans-serif";
        c.globalAlpha = 1;
        this.wakeAt(r.at + REACT_MS + 50);
      }
      // Someone who nudged you: a small ring for a few seconds.
      const mp = progress(l?.markAt, now, BUBBLE_MS, false);
      if (l?.markAt !== undefined && mp < 1) {
        transition = true;
        c.strokeStyle = `rgba(255, 108, 47, ${1 - mp})`;
        c.lineWidth = 2;
        c.beginPath();
        c.arc(sx, sy + 4 + 8 * z, 10 * z * (0.6 + 0.4 * mp), 0, Math.PI * 2);
        c.stroke();
      }
    }
    this.drawTables(c, z);
    this.drawSigns(c, z);
    // At rest, the next idle image (breathing, notes) comes on its own beat.
    if (idle && !transition) {
      const jam = TABLES.some((d) => st?.tables[d.id]?.jam) && !this.lite;
      this.wakeAt(nextBeat(now, jam ? NOTE_BEAT : IDLE_BEAT) - now + Date.now());
    }
    return transition;
  }

  private pill(c: CanvasRenderingContext2D, x: number, y: number, text: string, dot: string, alpha: number, scale: number) {
    c.save();
    c.globalAlpha = alpha;
    c.translate(x, y);
    c.scale(scale, scale);
    c.font = "500 10px Inter Variable, sans-serif";
    const w = c.measureText(text).width + 20;
    c.fillStyle = "rgba(15,15,20,0.85)";
    c.beginPath();
    c.roundRect(-w / 2, -14, w, 17, 8);
    c.fill();
    // The bubble's tail.
    c.beginPath();
    c.moveTo(-3, 3);
    c.lineTo(3, 3);
    c.lineTo(0, 7);
    c.fill();
    c.fillStyle = dot;
    c.beginPath();
    c.arc(-w / 2 + 8, -5.5, 2.5, 0, Math.PI * 2);
    c.fill();
    c.fillStyle = "#ffffff";
    c.textAlign = "left";
    c.fillText(text, -w / 2 + 14, -2);
    c.restore();
  }

  /** Small plaques by each room's door, so a room is known before you walk in. */
  private drawSigns(c: CanvasRenderingContext2D, z: number) {
    c.font = "500 10px Inter Variable, sans-serif";
    c.textAlign = "center";
    for (const s of SIGNS) {
      const x = ((s.x + 0.5) * TILE - this.cam.x) * z;
      const y = (s.y * TILE + 9 - this.cam.y) * z;
      const w = c.measureText(s.name).width + 10;
      c.fillStyle = "rgba(15,15,20,0.62)";
      c.beginPath();
      c.roundRect(x - w / 2, y - 8, w, 14, 4);
      c.fill();
      c.fillStyle = "rgba(255,255,255,0.88)";
      c.fillText(s.name, x, y + 2.5);
    }
  }

  /** Above each table: its shared focus and what is being listened to there, as small labels. */
  private drawTables(c: CanvasRenderingContext2D, z: number) {
    const st = this.hooks.state();
    if (!st) return;
    const hostNow = this.hooks.clock?.() ?? Date.now();
    c.font = "500 10px Inter Variable, sans-serif";
    c.textAlign = "left";
    for (const def of TABLES) {
      const tb = st.tables[def.id];
      if (!tb) continue;
      const parts: Array<{ text: string; color: string; art?: string | null }> = [];
      if (tb.focus) {
        const f = focusAt(tb.focus, hostNow);
        parts.push({ text: f.phase === "work" ? `● Focus · ${Math.max(0, Math.ceil((f.endsAt - hostNow) / 60_000))} min` : "● Pause", color: f.phase === "work" ? "#ffb74d" : "#81c784" });
      }
      if (tb.jam) parts.push({ text: "♫ Jam Spotify", color: "#1ed760" });
      const m = tb.music;
      if (m && Date.now() - m.at < 120_000) parts.push({ text: `♪ ${m.title.length > 22 ? `${m.title.slice(0, 21)}…` : m.title}${m.playing ? "" : " (pause)"}`, color: "#e0e0e0", art: m.art });
      if (!parts.length) continue;
      // On the desk itself, centred: the seats around it keep their names visible.
      let y = ((def.y + def.h / 2) * TILE - this.cam.y) * z + (parts.length * 21) / 2 + 2;
      const cx = ((def.x + def.w / 2) * TILE - this.cam.x) * z;
      for (const part of parts.reverse()) {
        const img = part.art ? this.image(part.art) : null;
        const pad = img ? 22 : 8;
        const w = c.measureText(part.text).width + pad + 8;
        c.fillStyle = "rgba(15,15,20,0.8)";
        c.beginPath();
        c.roundRect(cx - w / 2, y - 16, w, 18, 9);
        c.fill();
        if (img) c.drawImage(img, cx - w / 2 + 3, y - 14, 14, 14);
        c.fillStyle = part.color;
        c.fillText(part.text, cx - w / 2 + pad, y - 3);
        y -= 21;
      }
    }
    // Focus minutes change: one image when the next minute (or phase) starts.
    let next = Infinity;
    for (const x of Object.values(st.tables)) {
      if (!x.focus) continue;
      const f = focusAt(x.focus, hostNow);
      const left = f.endsAt - hostNow;
      next = Math.min(next, left > 0 ? ((left - 1) % 60_000) + 1 : 1000);
    }
    if (next < Infinity) this.wakeAt(Date.now() + next + 20);
  }

  private images = new Map<string, HTMLImageElement>();
  private image(src: string): HTMLImageElement | null {
    let img = this.images.get(src);
    if (!img) {
      if (this.images.size > 20) this.images.clear();
      img = new Image();
      img.onload = () => this.wake();
      img.src = src;
      this.images.set(src, img);
    }
    return img.complete && img.naturalWidth > 0 ? img : null;
  }

  private wakeTimer = 0;
  private wakeDue = Infinity;
  /** One more image at `at` (Date.now() time) without a running loop; the earliest asked wins. */
  private wakeAt(at: number) {
    if (this.wakeTimer && at >= this.wakeDue) return;
    window.clearTimeout(this.wakeTimer);
    this.wakeDue = at;
    this.wakeTimer = window.setTimeout(() => {
      this.wakeTimer = 0;
      this.wakeDue = Infinity;
      this.wake();
    }, Math.max(16, at - Date.now()));
  }
}

/** The colour around the campus, read once per campus drawing. */
const voids = new WeakMap<HTMLCanvasElement, string>();
function paletteVoid(campus: HTMLCanvasElement): string {
  let v = voids.get(campus);
  if (!v) {
    v = paletteFromTheme().void;
    voids.set(campus, v);
  }
  return v;
}

/** Room plaques: by the door, on the corridor's wall. */
const SIGNS: Array<{ name: string; x: number; y: number }> = [
  { name: t("Coworking"), x: 8.5, y: 10 },
  { name: t("Bibliothèque"), x: 28.5, y: 10 },
  { name: t("Café"), x: 4.5, y: 13 },
  { name: t("Concentration"), x: 16, y: 13 },
  { name: t("Réunion 1"), x: 29.5, y: 13 },
  { name: t("Réunion 2"), x: 36.5, y: 13 },
];

const KEYMAP: Record<string, string> = {
  KeyW: "up",
  ArrowUp: "up",
  KeyS: "down",
  ArrowDown: "down",
  KeyA: "left",
  ArrowLeft: "left",
  KeyD: "right",
  ArrowRight: "right",
};
