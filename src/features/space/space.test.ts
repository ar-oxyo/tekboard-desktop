import { describe, expect, it } from "vitest";
import { decodeLook, encodeLook, lookFromSeed } from "./avatar";
import { DECO, ENTRANCE, free, MAP, SPAWN, TABLES, walkable, zoneAt } from "./map";
import { findPath } from "./path";
import { focusAt, readClient, readInvite, SPACE_VERSION, validJam, type Focus, type HostMsg, type Player } from "./protocol";
import { SpaceHost } from "./host";
import { HostClock } from "./clock";
import { OnlineRoute, relayable, type RoomInfo } from "./online";
import { arrival, breath, bubble, IDLE_BEAT, nextBeat, notes, progress, sitStage, walkPose } from "./motion";

const me = (fp: string): Player => ({ fp, nick: fp, avatar: "", status: "available", x: 0, y: 0, dir: "down", moving: false, seat: null });

function host(now = { t: 1_000_000 }) {
  const sent: Array<[string, HostMsg]> = [];
  const h = new SpaceHost("sp1", "Campus", me("H"), { send: (fp, m) => sent.push([fp, m]), broadcast: (m) => sent.push(["*", m]) }, () => now.t);
  return { h, sent, now };
}

describe("campus map", () => {
  it("has reachable rooms, solid furniture and free seats", () => {
    expect(walkable(SPAWN.x, SPAWN.y)).toBe(true);
    expect(MAP.solid[0][0]).toBe(true);
    for (const t of TABLES) {
      expect(walkable(t.x, t.y)).toBe(false);
      for (const s of t.seats) {
        expect(walkable(s.x, s.y), `${s.id}`).toBe(true);
        expect(findPath(SPAWN, s), `path to ${s.id}`).not.toBeNull();
      }
    }
    expect(zoneAt(18, 17 - 1)).toBe("focus");
    expect(free(SPAWN.x, SPAWN.y)).toBe(true);
    expect(free(0, 0)).toBe(false);
  });

  it("finds the shortest route around walls", () => {
    const p = findPath({ x: 20, y: 12 }, { x: 20, y: 11 })!;
    expect(p).toEqual([{ x: 20, y: 11 }]);
    expect(findPath(SPAWN, { x: 0, y: 0 })).toBeNull();
    const into = findPath(SPAWN, { x: 5, y: 5 })!;
    expect(into.length).toBeGreaterThan(8);
    expect(into.every((c) => walkable(c.x, c.y))).toBe(true);
  });
});

describe("avatars", () => {
  it("round-trip and fall back on a stable look", () => {
    const l = { skin: 2, hair: 3, hairColor: 1, outfit: 4, outfitColor: 6, accessory: 2 };
    expect(decodeLook(encodeLook(l))).toEqual(l);
    expect(decodeLook("", "abc")).toEqual(lookFromSeed("abc"));
    expect(decodeLook("s99h1", "x").skin).toBe(lookFromSeed("x").skin);
  });
});

describe("messages", () => {
  it("are checked and cleaned", () => {
    expect(readClient({ t: "space.move", space: "s", x: 1, y: 2, dir: "left", moving: true })).toEqual({ t: "space.move", space: "s", x: 1, y: 2, dir: "left", moving: true });
    expect(readClient({ t: "space.move", space: "s", x: "1", y: 2, dir: "left" })).toBeNull();
    expect(readClient({ t: "space.move", space: "s", x: 1, y: 2, dir: "diag" })).toBeNull();
    expect(readClient({ t: "space.hack", space: "s" })).toBeNull();
    expect(readClient({ t: "space.ambience", space: "s", table: "x", sound: "techno" })).toBeNull();
    const table = readClient({ t: "space.table", space: "s", table: "cowork-a", jam: "https://evil.example/x" });
    expect(table && "jam" in table && table.jam).toBeFalsy();
    expect(validJam("https://open.spotify.com/socialsession/abc123")).toBe(true);
    expect(validJam("https://spotify.link/AbCd")).toBe(true);
    expect(validJam("http://open.spotify.com/socialsession/abc")).toBe(false);
    expect(validJam("https://open.spotify.com/track/abc")).toBe(false);
    const join = readClient({ t: "space.join", space: "s", v: SPACE_VERSION, nick: "a\u0007b".repeat(20), avatar: "s1" });
    expect(join && join.t === "space.join" && join.nick.length).toBe(24);
  });
});

describe("host", () => {
  it("welcomes, refuses other versions and moves within the rules", () => {
    const { h, sent, now } = host();
    expect(h.handle("A", { t: "space.join", space: "sp1", v: 99, nick: "A", avatar: "", status: "" })).toBe(false);
    expect(sent.at(-1)?.[1].t).toBe("space.bye");
    expect(h.handle("A", { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: "A", avatar: "", status: "" })).toBe(true);
    expect(sent.some(([fp, m]) => fp === "A" && m.t === "space.welcome")).toBe(true);
    now.t += 200;
    expect(h.handle("A", { t: "space.move", space: "sp1", x: SPAWN.x + 1, y: SPAWN.y, dir: "right", moving: true })).toBe(true);
    now.t += 200;
    expect(h.handle("A", { t: "space.move", space: "sp1", x: SPAWN.x + 15, y: SPAWN.y, dir: "right", moving: true }), "teleport").toBe(false);
    now.t += 200;
    expect(h.handle("A", { t: "space.move", space: "sp1", x: SPAWN.x + 1, y: 10, dir: "up", moving: true }), "wall").toBe(false);
    expect(h.flushTicks().map((x) => x[0])).toEqual(["A"]);
    expect(h.handle("Z", { t: "space.move", space: "sp1", x: 1, y: 1, dir: "up", moving: true }), "not joined").toBe(false);
  });

  it("seats people, keeps reserved tables, shares goals, focus and ambience", () => {
    const { h, now } = host();
    for (const fp of ["A", "B"]) h.handle(fp, { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: fp, avatar: "", status: "" });
    const table = TABLES.find((t) => t.id === "focus-a")!;
    const [s0, s1, s2] = table.seats;
    // Walk next to the table first: sitting from across the map is refused.
    expect(h.handle("A", { t: "space.sit", space: "sp1", seat: s0.id })).toBe(false);
    h.state.players.A.x = s0.x;
    h.state.players.A.y = s0.y + 0.5;
    h.state.players.B.x = s1.x;
    h.state.players.B.y = s1.y;
    expect(h.handle("A", { t: "space.sit", space: "sp1", seat: s0.id })).toBe(true);
    expect(h.state.tables["focus-a"].owner).toBe("A");
    expect(h.handle("B", { t: "space.sit", space: "sp1", seat: s0.id }), "taken").toBe(false);
    expect(h.handle("A", { t: "space.table", space: "sp1", table: "focus-a", privacy: "reserved", topic: "my_ls" })).toBe(true);
    expect(h.handle("B", { t: "space.sit", space: "sp1", seat: s1.id }), "reserved").toBe(false);
    h.handle("A", { t: "space.table", space: "sp1", table: "focus-a", members: ["B"] });
    expect(h.handle("B", { t: "space.sit", space: "sp1", seat: s1.id })).toBe(true);
    expect(h.handle("B", { t: "space.table", space: "sp1", table: "focus-a", topic: "x" }), "not the owner").toBe(false);
    expect(h.handle("B", { t: "space.goal", space: "sp1", table: "focus-a", text: "finir le parsing", done: false })).toBe(true);
    expect(h.handle("B", { t: "space.focus", space: "sp1", table: "focus-a", action: "start", workMin: 25, breakMin: 5 })).toBe(true);
    expect(h.handle("A", { t: "space.ambience", space: "sp1", table: "focus-a", sound: "rain" })).toBe(true);
    expect(h.handle("A", { t: "space.goal", space: "sp1", table: "cowork-a", text: "x", done: false }), "other table").toBe(false);
    now.t += 25 * 60_000;
    h.tick();
    expect(h.state.tables["focus-a"].focus?.phase).toBe("break");
    now.t += 5 * 60_000;
    h.tick();
    expect(h.state.tables["focus-a"].focus).toMatchObject({ phase: "work", cycle: 2 });
    expect(s2).toBeDefined();
    // The table's board: opened by B, only B (or the owner) closes it, and it ends when B leaves.
    expect(h.handle("B", { t: "space.board", space: "sp1", table: "focus-a", board: { session: "b1@abc", name: "Archi" } })).toBe(true);
    expect(h.state.tables["focus-a"].board).toMatchObject({ host: "B", hostNick: "B", session: "b1@abc" });
    expect(h.handle("A", { t: "space.board", space: "sp1", table: "focus-a", board: { session: "b2@def", name: "x" } })).toBe(true);
    expect(h.state.tables["focus-a"].board?.host, "the owner may replace it").toBe("A");
    expect(h.handle("B", { t: "space.board", space: "sp1", table: "focus-a", board: null }), "not B's anymore").toBe(false);
    expect(readClient({ t: "space.board", space: "sp1", table: "focus-a", board: { session: "../x", name: "x" } }), "bad session").toBeNull();
    h.remove("A");
    expect(h.state.tables["focus-a"].board).toBeNull();
    h.handle("A", { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: "A", avatar: "", status: "" });
    // Everyone leaves: the table is free again.
    h.remove("A");
    h.remove("B");
    expect(h.state.tables["focus-a"].owner).toBeNull();
    expect(h.state.tables["focus-a"].focus).toBeNull();
    expect(Object.keys(h.state.players)).toEqual(["H"]);
  });
});

describe("table life (1.0)", () => {
  function seated() {
    const ctx = host();
    const { h } = ctx;
    for (const fp of ["A", "B"]) h.handle(fp, { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: fp, avatar: "", status: "" });
    const [s0, s1] = TABLES.find((t) => t.id === "focus-a")!.seats;
    Object.assign(h.state.players.A, { x: s0.x, y: s0.y });
    Object.assign(h.state.players.B, { x: s1.x, y: s1.y });
    h.handle("A", { t: "space.sit", space: "sp1", seat: s0.id });
    h.handle("B", { t: "space.sit", space: "sp1", seat: s1.id });
    return ctx;
  }

  it("lets anyone seated share a Jam, and only them or the owner change it", () => {
    const { h } = seated();
    const table = h.state.tables["focus-a"];
    table.owner = "A";
    const jam = "https://open.spotify.com/socialsession/abc123";
    // B is only a guest: sharing a Jam is allowed, changing the topic is not.
    expect(h.handle("B", { t: "space.table", space: "sp1", table: "focus-a", jam })).toBe(true);
    expect([table.jam, table.jamBy]).toEqual([jam, "B"]);
    expect(h.handle("B", { t: "space.table", space: "sp1", table: "focus-a", topic: "hack" })).toBe(false);
    // The owner may end it; then B's next Jam is B's again, and B ends it.
    expect(h.handle("A", { t: "space.table", space: "sp1", table: "focus-a", jam: null })).toBe(true);
    expect(h.handle("B", { t: "space.table", space: "sp1", table: "focus-a", jam })).toBe(true);
    expect(h.handle("B", { t: "space.table", space: "sp1", table: "focus-a", jam: null })).toBe(true);
    expect([table.jam, table.jamBy]).toEqual([null, null]);
    // A guest never replaces someone else's Jam.
    h.handle("A", { t: "space.table", space: "sp1", table: "focus-a", jam });
    expect(h.handle("B", { t: "space.table", space: "sp1", table: "focus-a", jam: null })).toBe(false);
  });

  it("moderates every public text on the host, and tells only the author", () => {
    const { h, sent } = seated();
    expect(h.handle("A", { t: "space.say", space: "sp1", table: "focus-a", text: "sale n3gre" })).toBe(false);
    expect(h.state.tables["focus-a"].chat ?? []).toHaveLength(0);
    const told = sent.filter(([, m]) => m.t === "space.refused");
    expect(told.map(([fp]) => fp)).toEqual(["A"]);
    expect(h.handle("A", { t: "space.goal", space: "sp1", table: "focus-a", text: "je vais te tuer", done: false })).toBe(false);
    // Swearing is fine.
    expect(h.handle("A", { t: "space.say", space: "sp1", table: "focus-a", text: "putain ce segfault" })).toBe(true);
    // A refused nickname still joins, under a neutral one.
    h.handle("C", { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: "tarlouze", avatar: "", status: "" });
    expect(h.state.players.C.nick).toBe("Invité");
  });

  it("keeps a short chat, rate-limits messages and reactions", () => {
    const { h, now } = seated();
    for (let i = 0; i < 60; i++) {
      now.t += 1000;
      h.handle("A", { t: "space.say", space: "sp1", table: "focus-a", text: `m${i}` });
    }
    const chat = h.state.tables["focus-a"].chat!;
    expect(chat).toHaveLength(50);
    expect(chat.at(-1)?.text).toBe("m59");
    expect(h.handle("A", { t: "space.say", space: "sp1", table: "focus-a", text: "trop vite" })).toBe(false);
    expect(h.handle("B", { t: "space.react", space: "sp1", react: "wave" })).toBe(true);
    expect(h.handle("B", { t: "space.react", space: "sp1", react: "clap" })).toBe(false);
    now.t += 2500;
    expect(h.handle("B", { t: "space.react", space: "sp1", react: "clap" })).toBe(true);
    expect(readClient({ t: "space.react", space: "sp1", react: "skull" })).toBeNull();
  });

  it("shares one listening per table, never anyone else's", () => {
    const { h, now } = seated();
    const music = { title: "Song", artist: "Band", art: null, playing: true, source: "mpris" as const, at: now.t };
    expect(h.handle("A", { t: "space.music", space: "sp1", table: "focus-a", music })).toBe(true);
    expect(h.state.tables["focus-a"].music?.byNick).toBe("A");
    // B cannot replace a fresh one, nor stop it (A owns the table and shares it).
    expect(h.handle("B", { t: "space.music", space: "sp1", table: "focus-a", music: { ...music, title: "Other" } })).toBe(false);
    expect(h.handle("B", { t: "space.music", space: "sp1", table: "focus-a", music: null })).toBe(false);
    expect(h.handle("A", { t: "space.music", space: "sp1", table: "focus-a", music: null })).toBe(true);
    // Covers must be small images; anything else is dropped.
    const read = readClient({ t: "space.music", space: "sp1", table: "focus-a", music: { ...music, art: "javascript:alert(1)" } });
    expect(read && read.t === "space.music" ? read.music?.art : "x").toBeNull();
  });
});

describe("campus (1.3)", () => {
  it("opens the entrance onto the spawn and hangs wall things on walls only", () => {
    expect(MAP.floor[ENTRANCE.y][ENTRANCE.x]).toBe("wall");
    expect(Math.hypot(ENTRANCE.x - SPAWN.x, ENTRANCE.y - SPAWN.y)).toBeLessThanOrEqual(1);
    const onWall = new Set(["window", "wallboard", "menu", "screen", "sign", "entrance"]);
    for (const d of DECO) {
      for (let y = d.y; y < d.y + d.h; y++)
        for (let x = d.x; x < d.x + d.w; x++) {
          if (onWall.has(d.kind)) expect(MAP.floor[y][x], `${d.kind} at ${x},${y}`).toBe("wall");
          else expect(MAP.floor[y][x], `${d.kind} at ${x},${y}`).not.toBe("wall");
        }
    }
  });
});

describe("nudges", () => {
  function three() {
    const ctx = host();
    for (const fp of ["A", "B"]) ctx.h.handle(fp, { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: fp, avatar: "", status: "available" });
    ctx.sent.length = 0;
    return ctx;
  }

  it("are checked, and reach only the person they are for", () => {
    expect(readClient({ t: "space.nudge", space: "sp1", to: "B", kind: "coffee" })).toEqual({ t: "space.nudge", space: "sp1", to: "B", kind: "coffee" });
    expect(readClient({ t: "space.nudge", space: "sp1", to: "B", kind: "slap" })).toBeNull();
    expect(readClient({ t: "space.nudge", space: "sp1", kind: "wave" })).toBeNull();
    const { h, sent } = three();
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "B", kind: "coffee" })).toBe(true);
    expect(sent).toHaveLength(1);
    expect(sent[0][0]).toBe("B");
    expect(sent[0][1]).toMatchObject({ t: "space.nudged", from: "A", nick: "A", kind: "coffee" });
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "A", kind: "wave" }), "to oneself").toBe(false);
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "Z", kind: "wave" }), "absent").toBe(false);
  });

  it("are rate-limited, respect do not disturb, and a wave is seen by all", () => {
    const { h, sent, now } = three();
    h.handle("A", { t: "space.nudge", space: "sp1", to: "B", kind: "help" });
    now.t += 1000;
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "H", kind: "help" }), "too soon").toBe(false);
    now.t += 3000;
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "B", kind: "help" }), "same one within a minute").toBe(false);
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "B", kind: "wave" })).toBe(true);
    expect(h.state.players.A.react?.e).toBe("wave");
    expect(sent.some(([to, m]) => to === "*" && m.t === "space.state")).toBe(true);
    h.state.players.B.status = "dnd";
    now.t += 4000;
    sent.length = 0;
    expect(h.handle("A", { t: "space.nudge", space: "sp1", to: "B", kind: "cowork" })).toBe(false);
    expect(sent.map(([to, m]) => [to, m.t])).toEqual([["A", "space.refused"]]);
    // B (in do not disturb) may still answer, and an answer is never "the same one".
    expect(h.handle("B", { t: "space.nudge", space: "sp1", to: "A", kind: "later" })).toBe(true);
    now.t += 4000;
    expect(h.handle("B", { t: "space.nudge", space: "sp1", to: "A", kind: "later" })).toBe(true);
  });
});

describe("shared focus timer", () => {
  const f: Focus = { phase: "work", startedAt: 0, endsAt: 25 * 60_000, workMin: 25, breakMin: 5, cycle: 1, by: "A" };

  it("follows from its start, whoever looks and whenever", () => {
    expect(focusAt(f, 10 * 60_000)).toEqual({ phase: "work", cycle: 1, endsAt: 25 * 60_000, total: 25 * 60_000 });
    expect(focusAt(f, 26 * 60_000)).toMatchObject({ phase: "break", cycle: 1, endsAt: 30 * 60_000 });
    // Someone joining two hours later sees the same phase as everyone.
    expect(focusAt(f, 125 * 60_000)).toMatchObject({ phase: "work", cycle: 5, endsAt: 145 * 60_000 });
    expect(focusAt(f, 146 * 60_000)).toMatchObject({ phase: "break", cycle: 5, endsAt: 150 * 60_000 });
    expect(focusAt(f, 150 * 60_000)).toMatchObject({ phase: "work", cycle: 6 });
    // A state from an older host (no start) keeps what it says.
    expect(focusAt({ ...f, startedAt: undefined, phase: "break", cycle: 3 }, 1)).toMatchObject({ phase: "break", cycle: 3 });
  });

  it("is started by the host's clock and ticks without drifting", () => {
    const { h, now } = host();
    h.handle("A", { t: "space.join", space: "sp1", v: SPACE_VERSION, nick: "A", avatar: "", status: "" });
    const [s0] = TABLES.find((t) => t.id === "cowork-a")!.seats;
    Object.assign(h.state.players.A, { x: s0.x, y: s0.y });
    h.handle("A", { t: "space.sit", space: "sp1", seat: s0.id });
    h.handle("A", { t: "space.focus", space: "sp1", table: "cowork-a", action: "start", workMin: 50, breakMin: 10 });
    const start = now.t;
    expect(h.state.tables["cowork-a"].focus).toMatchObject({ startedAt: start, endsAt: start + 50 * 60_000 });
    // The host's tick runs late (a hidden window): the phase still ends on time.
    now.t = start + 50 * 60_000 + 7_000;
    h.tick();
    expect(h.state.tables["cowork-a"].focus).toMatchObject({ phase: "break", endsAt: start + 60 * 60_000 });
  });

  it("reads the host's clock from the least delayed message", () => {
    const c = new HostClock();
    expect(c.offset).toBe(0);
    c.sample(10_500, 10_000); // host 500 ms ahead, plus network delay
    c.sample(20_800, 20_000);
    c.sample(30_700, 30_000);
    expect(c.offset).toBe(800);
    c.sample("junk", 1);
    c.sample(Number.NaN, 1);
    c.sample(1e15, 1);
    expect(c.offset).toBe(800);
    expect(c.now(1000)).toBe(1800);
    c.reset();
    expect(c.offset).toBe(0);
  });
});

describe("invitations", () => {
  it("name the host, are dated, and are refused when malformed", () => {
    const now = 1_000_000_000;
    const host = "ab".repeat(32);
    expect(readInvite({ t: "space.invite", space: "abcd-1", name: "Campus", hostNick: "Léa", host, at: now - 60_000 }, "c0ffee00", now)).toEqual({ space: "abcd-1", name: "Campus", hostNick: "Léa", host, at: now - 60_000 });
    // From the host itself (no `host` field), or a future or ancient date: now.
    expect(readInvite({ t: "space.invite", space: "s", name: "x", hostNick: "y", at: now + 5 }, "c0ffee00", now)).toMatchObject({ host: "c0ffee00", at: now });
    expect(readInvite({ t: "space.invite", space: "s", host: "not hex!", at: 5 }, "c0ffee00", now)).toMatchObject({ host: "c0ffee00", at: now });
    expect(readInvite({ t: "space.invite", space: "../x" }, "c0ffee00", now)).toBeNull();
    expect(readInvite({ t: "space.announce", space: "s" }, "c0ffee00", now)).toBeNull();
  });
});

describe("sprites in motion", () => {
  it("walk in four images and breathe slowly, at rest only", () => {
    const poses = [0, 1, 2, 3].map((i) => JSON.stringify(walkPose(i)));
    expect(new Set(poses).size).toBe(3); // the two passing images are the same
    expect(walkPose(4)).toEqual(walkPose(0));
    expect(walkPose(-1)).toEqual(walkPose(3));
    // One full breath every 8 beats.
    const seq = Array.from({ length: 8 }, (_, i) => breath(i * IDLE_BEAT, 0));
    expect(seq).toEqual([0, 0, 0, 0, 1, 1, 1, 1]);
    expect(nextBeat(310)).toBe(600);
  });

  it("sit down, arrive and pop bubbles over short transitions, instantly without motion", () => {
    expect(sitStage(true, 0)).toBe(0);
    expect(sitStage(true, 0.5)).toBe(1);
    expect(sitStage(true, 1)).toBe(2);
    expect(sitStage(false, 1)).toBe(0);
    expect(progress(100, 220, 240)).toBe(0.5);
    expect(progress(100, 220, 240, true)).toBe(1);
    const door = { x: 23, y: 10 };
    const to = { x: 23, y: 11 };
    expect(arrival(0, door, to)).toMatchObject({ x: 23, y: 10, alpha: 0, door: true });
    expect(arrival(1, door, to)).toEqual({ x: 23, y: 11, alpha: 1, door: false, walking: false });
    expect(bubble(0, 2600).scale).toBeCloseTo(0.6);
    expect(bubble(0.5, 2600)).toMatchObject({ scale: 1, alpha: 1, rise: 6 });
    expect(bubble(1, 2600).alpha).toBe(0);
    expect(notes(0, 1, true)).toHaveLength(1);
    expect(notes(500, 1)).toHaveLength(3);
  });
});

describe("online transport (relayed room, Dev channel)", () => {
  const info = (host: boolean): RoomInfo => ({ roomId: "ab".repeat(16), host, hostAccount: "acc-h", hostFp: "FP-H", me: host ? "acc-h" : "acc-a", myFp: host ? "FP-H" : "FP-A", members: host ? [{ accountId: "acc-a", fp: "FP-A" }] : [] });

  it("never relays what stays on the local network", () => {
    for (const t of ["space.board", "space.announce", "teklive.frame", "audio.chunk", "file.offer"]) expect(relayable(t), t).toBe(false);
    for (const t of ["space.join", "space.move", "space.state", "space.say", "space.bye"]) expect(relayable(t), t).toBe(true);
    expect(relayable(undefined)).toBe(false);
  });

  it("the host speaks to accounts, with the same protocol, and not to itself", () => {
    const out: Array<[string | null, string]> = [];
    const route = new OnlineRoute(info(true), (to, msg) => out.push([to, String(msg.t)]));
    const seen: string[] = [];
    const h = new SpaceHost("r", "Salle", me("FP-H"), route.transport(() => ["FP-H", "FP-A", "FP-B"], (m) => seen.push(m.t)), () => 1_000);
    h.handle("FP-A", { t: "space.join", space: "r", v: SPACE_VERSION, nick: "Ana", avatar: "", status: "available" });
    // The welcome goes to Ana's account; the state to everybody known except her, and to no unknown fingerprint.
    expect(out[0]).toEqual(["acc-a", "space.welcome"]);
    expect(out.filter(([to]) => to === "acc-h")).toHaveLength(0);
    expect(out.every(([to]) => to === "acc-a")).toBe(true);
    route.learn("FP-B", "acc-b");
    h.handle("FP-A", { t: "space.join", space: "r", v: SPACE_VERSION, nick: "Ana", avatar: "", status: "busy" });
    expect(out.some(([to, t]) => to === "acc-b" && t === "space.state")).toBe(true);
    expect(out.some(([to, t]) => to === "acc-a" && t === "space.state")).toBe(false);
    expect(seen).toContain("space.state");
    // A board or an announce is dropped by the road itself.
    out.length = 0;
    route.sendTo("FP-A", { t: "space.board", space: "r" });
    route.sendTo("FP-A", { t: "space.announce" });
    expect(out).toEqual([]);
  });

  it("a member only ever writes to the host", () => {
    const out: Array<[string | null, string]> = [];
    const route = new OnlineRoute(info(false), (to, msg) => out.push([to, String(msg.t)]));
    route.sendTo("FP-H", { t: "space.join" });
    route.sendTo("FP-X", { t: "space.say" });
    route.broadcast(["FP-H", "FP-A", "FP-X"], { t: "space.move" });
    expect(out).toEqual([[null, "space.join"], [null, "space.move"]]);
    expect(route.fpOf("acc-h")).toBe("FP-H");
  });
});
