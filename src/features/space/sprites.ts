// Pixel art drawn by code (no image files): floors, walls, furniture, plants and characters,
// at 16 px per tile. The pixel world keeps its own colours (DESIGN.md: TekSpace is one of the
// two exceptions to semantic tokens); walls and the space around the campus follow the light or
// dark mode, accents follow the active TekBoard theme.
import { DECO, H, MAP, roomOf, TABLES, TILE, W, type Dir, type Floor } from "./map";
import { ACCESSORIES, HAIR_COLORS, OUTFIT_COLORS, SKINS, type Look } from "./avatar";
import { walkPose } from "./motion";

export interface Palette {
  light: boolean;
  /** Around the campus (the page's panel colour). */
  void: string;
  accent: string;
  accentSoft: string;
  wall: string;
  wallTop: string;
  wood: [string, string];
  carpet: [string, string];
  tile: [string, string];
  library: [string, string];
  focus: [string, string];
  meeting: [string, string];
}

/** Colours read from the theme's CSS variables and the light/dark mode. */
export function paletteFromTheme(): Palette {
  const root = typeof document !== "undefined" ? document.documentElement : null;
  const css = root ? getComputedStyle(root) : null;
  const v = (name: string, fb: string) => css?.getPropertyValue(name).trim() || fb;
  const light = root?.dataset.mode === "light";
  const accent = v("--color-accent", "#4aa3e3");
  const common = { accent, accentSoft: v("--color-accent-soft", "rgb(74 163 227 / 0.16)"), void: v("--color-panel", light ? "#ebe6da" : "#121110") };
  return light
    ? { ...common, light, wall: "#a99c89", wallTop: "#c8bba6", wood: ["#c39a6b", "#b58c5e"], carpet: ["#8f98ad", "#868fa4"], tile: ["#ece6da", "#ddd5c6"], library: ["#a67c5b", "#9b7253"], focus: ["#6f8f86", "#68877e"], meeting: ["#a49cbc", "#9b93b3"] }
    : { ...common, light, wall: "#2a2633", wallTop: "#3a3446", wood: ["#8a5f3c", "#7c5434"], carpet: ["#4d5468", "#475063"], tile: ["#d8d0c2", "#c9c0b0"], library: ["#6b4d38", "#614532"], focus: ["#3f5e57", "#3a5751"], meeting: ["#5a5470", "#544e69"] };
}

function floorColors(p: Palette, f: Floor): [string, string] {
  return f === "wood" ? p.wood : f === "carpet" ? p.carpet : f === "tile" ? p.tile : f === "library" ? p.library : f === "focus" ? p.focus : f === "meeting" ? p.meeting : [p.wall, p.wall];
}

function rect(c: CanvasRenderingContext2D, x: number, y: number, w: number, h: number, color: string) {
  c.fillStyle = color;
  c.fillRect(x, y, w, h);
}

const BOOKS = ["#c0392b", "#2980b9", "#27ae60", "#f1c40f", "#8e44ad", "#e67e22"];
const NOTES = ["#ffd54f", "#81d4fa", "#f48fb1", "#a5d6a7"];

/**
 * The static campus (floors, walls, furniture), drawn once at 1 px per pixel and cached by the
 * engine: only the characters are drawn on top at each image. `lite` (the light mode) keeps the
 * rooms and their furniture and leaves out textures, books, notes and lighting.
 */
export function drawCampus(p: Palette, lite = false): HTMLCanvasElement {
  const cv = document.createElement("canvas");
  cv.width = W * TILE;
  cv.height = H * TILE;
  const c = cv.getContext("2d")!;
  for (let y = 0; y < H; y++)
    for (let x = 0; x < W; x++) {
      const f = MAP.floor[y][x];
      const px = x * TILE;
      const py = y * TILE;
      if (f === "wall") {
        rect(c, px, py, TILE, TILE, p.wall);
        // The wall face shows where a floor lies below it.
        if (y + 1 < H && MAP.floor[y + 1][x] !== "wall") {
          rect(c, px, py + 6, TILE, 10, p.wallTop);
          rect(c, px, py + 14, TILE, 2, "#00000040");
        }
        continue;
      }
      const [a, b] = floorColors(p, f);
      rect(c, px, py, TILE, TILE, a);
      if (lite) continue;
      if (f === "wood" || f === "library") {
        // Planks.
        rect(c, px, py + (x % 2) * 8, TILE, 1, b);
        rect(c, px + (y % 3) * 5, py, 1, TILE, b);
      } else if (f === "tile") {
        if ((x + y) % 2) rect(c, px, py, TILE, TILE, b);
      } else {
        for (let i = 0; i < 4; i++) rect(c, px + ((i * 5 + y * 3) % 15), py + ((i * 7 + x * 5) % 15), 1, 1, b);
      }
    }
  for (const d of DECO) drawDeco(c, p, d.kind, d.x * TILE, d.y * TILE, d.w * TILE, d.h * TILE, d.w, lite);
  for (const t of TABLES) {
    const px = t.x * TILE;
    const py = t.y * TILE;
    const w = t.w * TILE;
    const h = t.h * TILE;
    const round = t.zone === "cafe";
    rect(c, px + 1, py + 3, w - 2, h - 3, "#00000035");
    rect(c, px + 1, py + 1, w - 2, h - 4, round ? "#d7ccc8" : t.zone === "library" ? "#8d6e63" : "#a1887f");
    rect(c, px + 1, py + 1, w - 2, 2, round ? "#efebe9" : t.zone === "library" ? "#a1887f" : "#bcaaa4");
    if (round) {
      // Two cups.
      rect(c, px + 6, py + 8, 4, 4, "#ffffff");
      rect(c, px + 7, py + 9, 2, 2, "#6d4c41");
      rect(c, px + 20, py + 14, 4, 4, "#ffffff");
      rect(c, px + 21, py + 15, 2, 2, "#6d4c41");
    } else if (t.zone === "library") {
      // Reading lamps and open books.
      for (let i = 0; i < t.w / 2; i++) {
        const bx = px + 4 + i * 2 * TILE;
        rect(c, bx, py + 8, 10, 6, "#f5f0e6");
        rect(c, bx + 5, py + 8, 1, 6, "#bcaaa4");
        if (!lite) {
          rect(c, bx + 13, py + 3, 1, 8, "#455a64");
          rect(c, bx + 11, py + 2, 5, 3, "#ffd54f");
        }
      }
    } else {
      // A laptop per pair of seats on desks and meeting tables.
      for (let i = 0; i < Math.floor(t.w / 2); i++) {
        rect(c, px + 4 + i * 2 * TILE, py + 5, 9, 6, "#263238");
        rect(c, px + 5 + i * 2 * TILE, py + 6, 7, 4, "#4fc3f7");
      }
    }
    for (const s of t.seats) rect(c, s.x * TILE + 3, s.y * TILE + 4, 10, 9, "#5d4037");
  }
  if (!lite) lighting(c, p);
  return cv;
}

/** The focus room is dimmed, with warm pools of light over its table; the library's lamps glow. */
function lighting(c: CanvasRenderingContext2D, p: Palette) {
  for (const r of roomOf("focus")) {
    c.fillStyle = p.light ? "rgba(20, 28, 40, 0.22)" : "rgba(4, 6, 12, 0.38)";
    c.fillRect(r.x0 * TILE, r.y0 * TILE, (r.x1 - r.x0 + 1) * TILE, (r.y1 - r.y0 + 1) * TILE);
  }
  const pools: Array<[number, number, number]> = [];
  for (const t of TABLES) if (t.zone === "focus" || t.zone === "library") for (let i = 0; i < t.w / 2; i++) pools.push([(t.x + 1 + i * 2) * TILE, (t.y + 1) * TILE, t.zone === "focus" ? 30 : 22]);
  for (const d of DECO) if (d.kind === "lamp") pools.push([(d.x + 0.5) * TILE, (d.y + 0.3) * TILE, 26]);
  for (const [x, y, r] of pools) {
    const g = c.createRadialGradient(x, y, 2, x, y, r);
    g.addColorStop(0, "rgba(255, 214, 120, 0.30)");
    g.addColorStop(1, "rgba(255, 214, 120, 0)");
    c.fillStyle = g;
    c.fillRect(x - r, y - r, r * 2, r * 2);
  }
}

function drawDeco(c: CanvasRenderingContext2D, p: Palette, kind: (typeof DECO)[number]["kind"], px: number, py: number, w: number, h: number, tiles: number, lite: boolean) {
  switch (kind) {
    case "rug":
      rect(c, px + 2, py + 2, w - 4, h - 4, p.accentSoft);
      c.strokeStyle = p.accent;
      c.globalAlpha = 0.5;
      c.strokeRect(px + 4.5, py + 4.5, w - 9, h - 9);
      c.globalAlpha = 1;
      break;
    case "plant":
      rect(c, px + 5, py + 10, 6, 5, "#a0522d");
      rect(c, px + 4, py + 9, 8, 2, "#8b4513");
      for (const [lx, ly, lw, lh] of [[3, 3, 4, 6], [8, 1, 4, 8], [5, 0, 3, 5], [10, 4, 3, 5]]) rect(c, px + lx, py + ly, lw, lh, "#2f8f4e");
      rect(c, px + 7, py + 2, 2, 3, "#3fb36a");
      break;
    case "shelf":
      rect(c, px, py, w, h, "#5a3a22");
      if (!lite)
        for (let i = 0; i < tiles; i++) {
          for (let j = 0; j < 5; j++) rect(c, px + i * TILE + 1 + j * 3, py + 2, 2, 5 + ((i + j) % 3), BOOKS[(i * 5 + j) % BOOKS.length]);
          for (let j = 0; j < 5; j++) rect(c, px + i * TILE + 1 + j * 3, py + 9, 2, 5 - ((i + j) % 2), BOOKS[(i * 3 + j + 2) % BOOKS.length]);
        }
      rect(c, px, py + 7, w, 1, "#3e2716");
      break;
    case "counter":
      rect(c, px, py + 2, w, h - 2, "#6d4c3d");
      rect(c, px, py + 2, w, 3, "#a1887f");
      // The coffee machine, with its red light, then cups.
      rect(c, px + 4, py - 2, 7, 9, "#37474f");
      rect(c, px + 5, py - 1, 5, 2, "#90a4ae");
      rect(c, px + 6, py + 2, 2, 2, "#ef5350");
      for (let i = 2; i < tiles; i++) rect(c, px + i * TILE + 5, py + 4, 5, 4, "#eceff1");
      break;
    case "stool":
      rect(c, px + 7, py + 8, 2, 6, "#5d4037");
      rect(c, px + 4, py + 5, 8, 3, "#8d6e63");
      break;
    case "sofa":
      rect(c, px, py + 3, w, h - 3, p.accent);
      rect(c, px, py + 3, w, 4, "#00000030");
      rect(c, px - 1, py + 5, 3, h - 5, p.accent);
      rect(c, px + w - 2, py + 5, 3, h - 5, p.accent);
      break;
    case "armchair":
      rect(c, px + 2, py + 2, 12, 12, "#8d4f3a");
      rect(c, px + 2, py + 2, 4, 12, "#6d3b2b");
      rect(c, px + 6, py + 5, 7, 7, "#a5614a");
      break;
    case "cooler":
      rect(c, px + 4, py + 6, 8, 9, "#cfd8dc");
      rect(c, px + 5, py, 6, 7, "#81d4fa");
      rect(c, px + 6, py + 1, 2, 4, "#b3e5fc");
      rect(c, px + 7, py + 9, 2, 2, "#1e88e5");
      break;
    case "board":
      rect(c, px + 1, py + 2, w - 2, h - 4, "#f5f5f5");
      c.strokeStyle = "#90a4ae";
      c.strokeRect(px + 1.5, py + 2.5, w - 3, h - 5);
      rect(c, px + 5, py + 6, 10, 1, "#1e88e5");
      rect(c, px + 18, py + 8, 8, 1, "#e53935");
      break;
    case "lamp":
      rect(c, px + 7, py + 4, 2, 11, "#455a64");
      rect(c, px + 5, py + 14, 6, 1, "#455a64");
      rect(c, px + 4, py + 1, 8, 4, "#ffd54f");
      break;
    // On the wall's face (its lower 10 px, from py + 6).
    case "window":
      for (let i = 0; i < tiles; i++) {
        const x = px + i * TILE;
        rect(c, x + 2, py + 6, 12, 8, "#6d6455");
        rect(c, x + 3, py + 7, 10, 6, p.light ? "#bfe3f5" : "#2b4a6b");
        rect(c, x + 7, py + 7, 1, 6, "#6d6455");
        if (!lite) rect(c, x + 4, py + 8, 2, 1, p.light ? "#ffffff" : "#5d86ad");
      }
      break;
    case "wallboard":
      rect(c, px + 2, py + 6, w - 4, 8, "#f5f5f5");
      rect(c, px + 2, py + 13, w - 4, 1, "#b0bec5");
      if (!lite) {
        rect(c, px + 5, py + 8, 12, 1, p.accent);
        rect(c, px + 5, py + 10, 8, 1, "#90a4ae");
        for (let i = 0; i < 4; i++) rect(c, px + w - 26 + i * 5, py + 7 + (i % 2) * 3, 4, 3, NOTES[i]);
      }
      break;
    case "menu":
      rect(c, px + 2, py + 6, w - 4, 8, "#3e3a36");
      rect(c, px + 2, py + 6, w - 4, 1, "#8d6e63");
      if (!lite) for (let i = 0; i < 3; i++) rect(c, px + 5, py + 8 + i * 2, 10 + ((i * 7) % 12), 1, "#e0e0e0");
      break;
    case "screen":
      rect(c, px + 2, py + 5, w - 4, 9, "#1c1f26");
      rect(c, px + 3, py + 6, w - 6, 7, "#263548");
      if (!lite) {
        rect(c, px + 6, py + 9, 6, 3, "#4fc3f7");
        rect(c, px + 14, py + 8, 6, 4, "#81c784");
        rect(c, px + 22, py + 10, 4, 2, "#ffb74d");
      }
      break;
    case "sign":
      // A small moon: the quiet room.
      rect(c, px + 4, py + 6, 8, 8, "#3a3446");
      rect(c, px + 6, py + 8, 4, 4, "#ffe082");
      rect(c, px + 8, py + 8, 2, 2, "#3a3446");
      break;
    case "entrance":
      drawEntrance(c, px, py, false);
      break;
  }
}

/** The entrance door on its wall tile; `open` while someone steps out of it. */
export function drawEntrance(c: CanvasRenderingContext2D, px: number, py: number, open: boolean) {
  rect(c, px + 1, py + 3, 14, 13, "#3e2716");
  rect(c, px + 3, py + 5, 10, 11, open ? "#14110d" : "#8a5f3c");
  if (open) {
    rect(c, px + 3, py + 5, 3, 11, "#a0724a");
  } else {
    rect(c, px + 4, py + 6, 8, 4, "#9c6d45");
    rect(c, px + 10, py + 11, 2, 1, "#ffd54f");
  }
}

/** A musical note, 5 × 7 px. */
export function drawNote(c: CanvasRenderingContext2D, x: number, y: number, color: string) {
  rect(c, x, y + 4, 3, 3, color);
  rect(c, x + 2, y, 1, 5, color);
  rect(c, x + 3, y, 2, 1, color);
  rect(c, x + 4, y + 1, 1, 1, color);
}

export interface AvatarPose {
  /** Walking: the image of the four-image walk; absent when standing still. */
  walk?: number | null;
  /** Breathing at rest: 0 or 1 px. */
  breathe?: number;
  /** 0 standing, 1 crouching (sitting down or getting up), 2 seated. */
  sit?: 0 | 1 | 2;
}

const PANTS = "#2d3142";

/** A character, 16×16, facing `dir`. */
export function drawAvatar(c: CanvasRenderingContext2D, look: Look, x: number, y: number, dir: Dir, pose: AvatarPose = {}) {
  const skin = SKINS[look.skin];
  const hair = HAIR_COLORS[look.hairColor];
  const cloth = OUTFIT_COLORS[look.outfitColor];
  const sit = pose.sit ?? 0;
  const walking = pose.walk !== undefined && pose.walk !== null && sit === 0;
  const w = walking ? walkPose(pose.walk!) : { legs: [0, 0] as [number, number], bob: 0, arms: [0, 0] as [number, number] };
  // Everything above the legs moves with the walk's bob, the breath and the crouch.
  const dy = w.bob + (walking ? 0 : (pose.breathe ?? 0)) + (sit === 1 ? 1 : 0);
  // Shadow.
  c.fillStyle = "#00000040";
  c.fillRect(x + 4, y + 14, 8, 2);
  // Legs.
  if (sit === 2) rect(c, x + 5, y + 11, 6, 2, PANTS);
  else if (sit === 1) {
    rect(c, x + 5, y + 12, 2, 3, PANTS);
    rect(c, x + 9, y + 12, 2, 3, PANTS);
  } else {
    rect(c, x + 5, y + 11 + w.legs[0], 2, 4 - w.legs[0], PANTS);
    rect(c, x + 9, y + 11 + w.legs[1], 2, 4 - w.legs[1], PANTS);
  }
  const by = y + dy;
  // Body.
  const dress = look.outfit === 4;
  rect(c, x + 4, by + 7, 8, (dress ? 6 : 5) - Math.max(0, dy), cloth);
  if (look.outfit === 2) rect(c, x + 7, by + 7, 2, 4, "#ffffff");
  if (look.outfit === 3) {
    rect(c, x + 4, by + 7, 2, 5, "#00000040");
    rect(c, x + 10, by + 7, 2, 5, "#00000040");
  }
  if (look.outfit === 1) rect(c, x + 5, by + 10, 6, 1, "#00000030");
  // Arms (they swing while walking).
  rect(c, x + 3, by + 8 + w.arms[0], 1, 3, skin);
  rect(c, x + 12, by + 8 + w.arms[1], 1, 3, skin);
  // Head.
  rect(c, x + 4, by + 1, 8, 7, skin);
  // Eyes.
  c.fillStyle = "#1b1b1b";
  if (dir === "down") {
    c.fillRect(x + 6, by + 4, 1, 2);
    c.fillRect(x + 9, by + 4, 1, 2);
  } else if (dir === "left") c.fillRect(x + 5, by + 4, 1, 2);
  else if (dir === "right") c.fillRect(x + 10, by + 4, 1, 2);
  // Hair.
  switch (look.hair) {
    case 0:
      rect(c, x + 4, by, 8, 3, hair);
      break;
    case 1:
      rect(c, x + 3, by, 10, 3, hair);
      rect(c, x + 3, by + 3, 2, dir === "up" ? 6 : 5, hair);
      rect(c, x + 11, by + 3, 2, dir === "up" ? 6 : 5, hair);
      if (dir === "up") rect(c, x + 4, by + 3, 8, 5, hair);
      break;
    case 2:
      rect(c, x + 4, by, 8, 3, hair);
      rect(c, x + 6, by - 2, 4, 3, hair);
      break;
    case 3:
      for (let i = 0; i < 4; i++) rect(c, x + 4 + i * 2, by - 1 + (i % 2), 2, 3, hair);
      break;
    case 4:
      rect(c, x + 4, by + 1, 8, 1, hair);
      break;
    case 5:
      rect(c, x + 3, by, 10, 3, cloth);
      rect(c, dir === "left" ? x + 1 : x + 9, by + 2, 5, 1, cloth);
      break;
  }
  if (dir === "up" && look.hair !== 1 && look.hair !== 4) rect(c, x + 4, by + 2, 8, 4, hair);
  // Accessory.
  switch (ACCESSORIES[look.accessory] ? look.accessory : 0) {
    case 1:
      if (dir !== "up") {
        c.fillStyle = "#111111";
        c.fillRect(x + 5, by + 4, 6, 1);
      }
      break;
    case 2:
      rect(c, x + 3, by + 3, 1, 3, "#212121");
      rect(c, x + 12, by + 3, 1, 3, "#212121");
      rect(c, x + 4, by, 8, 1, "#212121");
      break;
    case 3:
      rect(c, x + 4, by + 7, 8, 2, "#e53935");
      break;
    case 4:
      rect(c, x + 3, by - 1, 10, 3, "#5e35b1");
      rect(c, x + 7, by - 2, 2, 1, "#ffffff");
      break;
  }
}
