// Development only: TekConnect Cloud for the browser mock (Settings › Confidentialité, the
// invitation ticket, pairing). Obviously fake server, keys and codes; nothing is sent.
//   ?cloud=on (default)  an account with Agenda and Tâches on, a phone and a second computer
//   ?cloud=new           no account yet (sign-up form, everything off)
//   ?cloud=off           a normal build: the cloud commands do not exist
//   ?open=invite         a received invitation (with ?invite=bare: a link without fingerprint)
//   ?server=down         the Phone connection test fails (also reachable by typing an address with
//                        "down", "tls", "dns", "notek", "slow" or "noweb" in it)
//   ?live=offline|disabled|connecting   the presence line (retry countdown, TekConnect turned off...)
//   ?friends=none        no friend yet (empty state);  ?me=dnd  my own activity (toasts go quiet)
//   ?social=demo         a message, a request and a share notification arrive after a moment
//   ?roominvite=1         an invitation to an online TekSpace room arrives after a moment (Dev)
//   (online room: "Ouvrir en ligne" answers, then Inès and Malo come in a moment later)
//   ?open=pair           the pairing dialog, at the 6-digit code step (with ?step=qr: the QR code)
import { emit } from "@tauri-apps/api/event";
import { encodeLook } from "../features/space/avatar";
import { AVATAR_PRESETS } from "../features/space/avatars";
import { SPACE_VERSION } from "../features/space/protocol";
import type { ChatMessage, CloudActivity, CloudCategory, CloudDevice, CloudFriend, CloudInviteCard, CloudInviteView, CloudLive, CloudNotification, CloudProfile, CloudRequests, CloudServer, CloudServerCheck, CloudStatus, PhoneIdleDays } from "../lib/api";

const now = () => Math.floor(Date.now() / 1000);
const SERVER = "https://cloud.example.org";
const ID = "4f1c2a9e7b3d4c5a8e9f0a1b2c3d4e5f";
const FP = "mfrggzdfmztwq2lknnwg23tpob";

let state: CloudStatus | null = null;
let devices: CloudDevice[] = [];
let phoneIdle: PhoneIdleDays = 90;
let invites: CloudInviteCard[] = [];

function category(id: CloudCategory["id"], on: boolean, ago: number, version: number, masked = 0): CloudCategory {
  return { id, enabled: on, version: on ? version : 0, lastSync: on ? now() - ago : null, masked };
}

function seed(p: URLSearchParams): CloudStatus {
  const mode = p.get("cloud") ?? "on";
  const on = mode !== "new";
  devices = on
    ? [
        { id: "d1", kind: "desktop", name: "TekBoard · poste-maison", createdAt: now() - 40 * 86_400, lastSeenAt: now() - 30, current: true, presenceRead: true },
        { id: "d2", kind: "mobile", name: "Téléphone de Lou", createdAt: now() - 12 * 86_400, lastSeenAt: now() - 2 * 3600, current: false, presenceRead: false, persistent: true, sessionUntil: now() - 2 * 3600 + phoneIdle * 86_400 },
        { id: "d3", kind: "desktop", name: "Portable", createdAt: now() - 3 * 86_400, lastSeenAt: now() - 26 * 3600, current: false, presenceRead: false },
        { id: "d5", kind: "mobile", name: "Pixel de Lou", createdAt: now() - 5 * 86_400, lastSeenAt: now() - 4 * 86_400, current: false, presenceRead: true, persistent: true, sessionUntil: now() - 4 * 86_400 + phoneIdle * 86_400 },
      ]
    : [];
  invites = on ? [card("Révisions Corewar", now() + 5 * 86_400)] : [];
  return {
    signedIn: on,
    server: on ? SERVER : null,
    displayName: on ? "Lou" : "",
    deviceId: on ? "d1" : null,
    safetyCode: on ? "2490 5651 7236 9141" : null,
    hasRecovery: on,
    categories: [category("agenda", on, 4 * 60, 37), category("projects", false, 0, 0), category("tasks", on, 4 * 60, 52, 1), category("stats", false, 0, 0), category("presence", false, 0, 0)],
    devices: on ? [{ id: "d2", name: "Téléphone de Lou", kind: "mobile", pairedAt: now() - 12 * 86_400 }, { id: "d3", name: "Portable", kind: "desktop", pairedAt: now() - 3 * 86_400 }, { id: "d5", name: "Pixel de Lou", kind: "mobile", pairedAt: now() - 5 * 86_400 }] : [],
    keyEpoch: on ? 2 : 0,
    shell: { version: "0.1.0-alpha.1", sha256: "91ccad7b1c6d046c71c9c86d2228a2163128433ce16990c2aeda4b737c4bc447" },
    untrusted: p.get("untrusted") ? ["Injecté"] : [],
  };
}

function card(title: string | null, expiresAt: number): CloudInviteCard {
  return {
    id: ID,
    kind: "friend",
    permissions: [],
    title,
    message: title ? "On se cale une séance jeudi ?" : null,
    showName: true,
    maxUses: 1,
    uses: 0,
    expiresAt,
    revoked: false,
    url: `${SERVER}/i/${ID}#${FP}`,
    deepLink: `tekboard://invite/${ID}#${FP}`,
    safetyCode: "2490 5651 7236 9141",
  };
}

function get(p: URLSearchParams): CloudStatus {
  if (p.get("cloud") === "off") throw "Command cloud_status not found";
  state ??= seed(p);
  return state;
}

type A = Record<string, unknown>;

export const cloudFixtures: Record<string, (a: A, p: URLSearchParams) => unknown> = {
  ...socialFixtures(),
  cloud_status: (_a, p) => get(p),
  cloud_devices: (_a, p) => (get(p), devices),
  cloud_phone_idle: (a) => {
    const d = a.days as PhoneIdleDays | null | undefined;
    if (d) {
      phoneIdle = d;
      devices = devices.map((x) => (x.persistent && x.lastSeenAt ? { ...x, sessionUntil: x.lastSeenAt + d * 86_400 } : x));
    }
    return phoneIdle;
  },
  cloud_shell_check: (_a, p) =>
    p.get("shell") === "bad"
      ? { published: true, matches: false, servedVersion: "0.1.0-alpha.1", servedSha256: "0".repeat(64), differing: ["assets/index.js"] }
      : { published: true, matches: true, servedVersion: "0.1.0-alpha.1", servedSha256: "91ccad7b1c6d046c71c9c86d2228a2163128433ce16990c2aeda4b737c4bc447", differing: [] },
  cloud_presence: (_a, p) =>
    p.get("live") === "offline"
      ? { state: "offline", retryIn: 8, friends: [], reason: "Réseau absent ou serveur injoignable." }
      : { state: "online", retryIn: null, friends: [{ accountId: "f1", status: "online" }, { accountId: "f2", status: "offline" }], reason: null },
  cloud_invites: (_a, p) => (get(p), invites),
  cloud_create: (a) => {
    state = { ...seed(new URLSearchParams("cloud=on")), displayName: String(a.displayName ?? "Lou"), server: String(a.server ?? SERVER) };
    state.categories = state.categories.map((c) => ({ ...c, enabled: false, lastSync: null, version: 0, masked: 0 }));
    devices = devices.filter((d) => d.current);
    state.devices = [];
    return { status: state, recoveryCode: "TKR1-MZXW-6YTB-OI4D-EMRS-GE3T-KNZW-G3TP-NFXW-Q5DF-OJTG-K4TB-MFQW-CYLB-MFQQ" };
  },
  cloud_set_category: (a, p) => {
    const s = get(p);
    s.categories = s.categories.map((c) => (c.id === a.category ? { ...c, enabled: !!a.enabled, lastSync: a.enabled ? now() : a.deleteRemote ? null : c.lastSync, version: a.enabled ? c.version + 1 : c.version } : c));
    return s;
  },
  cloud_sync_now: (_a, p) => {
    const s = get(p);
    s.categories = s.categories.map((c) => (c.enabled ? { ...c, lastSync: now(), version: c.version + 1 } : c));
    return { sent: s.categories.filter((c) => c.enabled).map((c) => c.id), masked: 1, failed: [] };
  },
  cloud_delete_remote: (_a, p) => {
    const s = get(p);
    s.categories = s.categories.map((c) => ({ ...c, lastSync: null }));
    return s;
  },
  cloud_pair_start: (a) => ({ pairId: ID, kind: a.kind, link: `${SERVER}/m/pair#${ID}.BHx5…demo.c2VjcmV0`, qr: fakeQr(), expiresAt: now() + 290 }),
  cloud_pair_poll: (_a, p) => (p.get("step") === "qr" ? { state: "open", code: null } : { state: "offered", code: "418027" }),
  cloud_pair_confirm: (a, p) => {
    const s = get(p);
    const d = { id: `d${devices.length + 10}`, name: String(a.deviceName), kind: "mobile" as const, pairedAt: now() };
    devices = [...devices, { id: d.id, kind: d.kind, name: d.name, createdAt: d.pairedAt, lastSeenAt: now(), current: false, presenceRead: false, persistent: d.kind === "mobile", sessionUntil: d.kind === "mobile" ? now() + phoneIdle * 86_400 : null }];
    s.devices = [...s.devices, d];
    return d;
  },
  cloud_server_check: (a, p): CloudServerCheck => {
    const host = String(a.server ?? "").toLowerCase();
    const mode = p.get("server") ?? (["down", "tls", "dns", "notek", "slow", "noweb"].find((k) => host.includes(k)) ?? "ok");
    const base = { httpStatus: null, version: null, mobilePage: false, latencyMs: null };
    switch (mode) {
      case "down":
        return { ...base, kind: "refused" };
      case "dns":
        return { ...base, kind: "dns" };
      case "tls":
        return { ...base, kind: "tls" };
      case "slow":
        return { ...base, kind: "timeout" };
      case "notek":
        return { ...base, kind: "not_tekconnect", httpStatus: 404 };
      case "noweb":
        return { ...base, kind: "ok", version: "0.1.0-alpha.1", latencyMs: 62 };
      default:
        return { ...base, kind: "ok", version: "0.1.0-alpha.1", mobilePage: true, latencyMs: 48 };
    }
  },
  cloud_revoke: (a, p) => {
    get(p);
    devices = devices.filter((d) => d.id !== a.deviceId);
    get(p).devices = get(p).devices.filter((d) => d.id !== a.deviceId);
    return { rewrapped: devices.filter((d) => !d.current).length, ignored: [], resent: ["agenda", "tasks"] };
  },
  cloud_invite_create: () => {
    const c = card(null, now() + 7 * 86_400);
    invites = [c, ...invites];
    return c;
  },
  cloud_invite_open: (a, p): CloudInviteView => {
    get(p);
    const bare = !String(a.link ?? "").includes("#");
    return {
      id: ID,
      kind: p.get("kind") === "space" ? "space" : "friend",
      permissions: p.get("kind") === "space" ? ["join", "chat"] : [],
      inviterName: "Inès",
      title: "Révisions Corewar",
      message: "On se cale une séance jeudi ?\nJ'apporte les tests.",
      expiresAt: now() + 5 * 86_400 + 3600,
      usesLeft: 1,
      safetyCode: "7311 0482 5590 2264",
      verified: !bare,
    };
  },
  cloud_invite_accept: () => ({ kind: "friend", permissions: [], target: null, inviterAccountId: "ab".repeat(16) }),
  cloud_invite_revoke: (a) => {
    invites = invites.filter((i) => i.id !== a.id);
    return null;
  },
};

/** The link the dev mock opens with `?open=invite`. */
export function demoInviteLink(p: URLSearchParams): string {
  return p.get("invite") === "bare" ? `tekboard://invite/${ID}` : `${SERVER}/i/${ID}#${FP}`;
}

/** A QR-looking pattern (finder squares and noise) for the screenshot: not a scannable code. */
function fakeQr(): { size: number; path: string } {
  const n = 29;
  const q = 4;
  let path = "";
  let seed = 7;
  const rnd = () => ((seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648);
  const finder = (x: number, y: number) => {
    for (let i = 0; i < 7; i++)
      for (let j = 0; j < 7; j++) {
        const ring = i === 0 || i === 6 || j === 0 || j === 6;
        const core = i >= 2 && i <= 4 && j >= 2 && j <= 4;
        if (ring || core) path += `M${x + i + q} ${y + j + q}h1v1h-1z`;
      }
  };
  finder(0, 0);
  finder(n - 7, 0);
  finder(0, n - 7);
  for (let x = 0; x < n; x++)
    for (let y = 0; y < n; y++) {
      const inFinder = (x < 8 && y < 8) || (x >= n - 8 && y < 8) || (x < 8 && y >= n - 8);
      if (!inFinder && rnd() < 0.48) path += `M${x + q} ${y + q}h1v1h-1z`;
    }
  return { size: n + 2 * q, path };
}


// ───────────────────────── TekConnect remote: friends, conversations ─────────────────────────

let friends: CloudFriend[] | null = null;
let requests: CloudRequests | null = null;
let profile: CloudProfile | null = null;
let enabled = true;
let servers: CloudServer[] | null = null;
let notifications: CloudNotification[] = [];
const convs = new Map<string, ChatMessage[]>();
let demoStarted = false;
let msgSeq = 100;

const ago = (s: number) => Date.now() - s * 1000;

function seedSocial(p: URLSearchParams) {
  if (friends) return;
  const none = p.get("friends") === "none" || p.has("empty");
  friends = none
    ? []
    : [
        { accountId: "f1", displayName: "Inès", avatar: "s1h1c4o2p0a1", status: "online", activity: "coding", statusText: "Corewar jusqu'à minuit", fingerprint: "mfrg g2dz mztw q2lk", verified: true, keyChanged: false, unread: 2 },
        { accountId: "f6", displayName: "Hugo", avatar: "s3h3c2o1p1a0", status: "online", activity: "helping", statusText: "Dispo pour relire vos Makefile", fingerprint: "nbsw y3dp eb3w 64tm", verified: false, keyChanged: false, unread: 0 },
        { accountId: "f2", displayName: "Malo", avatar: "s2h0c1o3p5a2", status: "busy", activity: "dnd", statusText: "Soutenance à 14 h, pas touche", fingerprint: "ovzw k4ta ojsx g5dj", verified: true, keyChanged: false, unread: 0 },
        { accountId: "f3", displayName: "Camille", avatar: "s0h2c7o4p3a4", status: "away", activity: "break", statusText: "", fingerprint: "mnxw g3dj nz2h kzlt", verified: true, keyChanged: false, unread: 0 },
        { accountId: "f4", displayName: "Yanis", avatar: "s4h5c0o0p6a3", status: "offline", activity: null, statusText: "", fingerprint: "pfxx k4tb mnsg c5dq", verified: true, keyChanged: true, unread: 1 },
        { accountId: "f5", displayName: "Sofia", avatar: "", status: "offline", activity: null, statusText: "Revient lundi", fingerprint: "ojqx g43f ozsw y3dp", verified: true, keyChanged: false, unread: 0 },
      ];
  requests = none ? { incoming: [], outgoing: [] } : { incoming: [{ id: "r1", accountId: "f7", displayName: "Théo", avatar: "s2h4c3o1p2a0", createdAt: now() - 3600 }], outgoing: [{ id: "r2", accountId: "f8", displayName: "Nora", avatar: "", createdAt: now() - 86_400 }] };
  profile = { displayName: "Lou", avatar: "s1h0c2o1p0a0", activity: (p.get("me") as CloudActivity | null) ?? "available", statusText: "Je révise la piscine Rust", statusUntil: now() + 6 * 3600 };
  servers = [
    { id: "official", origin: "https://tekboard.eu", kind: "official", accountName: null, active: false },
    { id: "a1b2c3d4e5f60718", origin: "https://tek.example.org", kind: "own", accountName: "Lou", active: p.get("server") !== "dev" },
    { id: "9f8e7d6c5b4a3921", origin: "http://127.0.0.1:8787", kind: "dev", accountName: null, active: p.get("server") === "dev" },
  ];
  const m = (id: string, mine: boolean, text: string, secAgo: number, state: ChatMessage["state"] = "read", extra: Partial<ChatMessage> = {}): ChatMessage => ({ id, mine, kind: "text", text, sentAt: ago(secAgo), state, ...extra });
  convs.set("f1", [
    m("m1", false, "T'as vu le sujet de Corewar ? La partie sur les processus est vicieuse.", 7200),
    m("m2", true, "Oui, je suis bloqué sur le fork. Tu veux qu'on regarde ensemble ?", 7000),
    m("m3", false, "Carrément. Je t'envoie mon plan de test.", 6900),
    { id: "m4", mine: false, kind: "share", sentAt: ago(6800), state: "read", share: { transferId: "t-in-1", title: "Plan de test Corewar", size: 18_400, status: "received" } },
    { id: "m5", mine: false, kind: "share", sentAt: ago(900), state: "read", share: { transferId: "t-in-2", title: "Makefile commun", size: 2_300, status: "offered" } },
    m("m6", true, "Merci, je regarde ça ce soir.", 3600, "read"),
    { id: "m7", mine: false, kind: "nudge", sentAt: ago(600), state: "read" },
    m("m8", false, "On se retrouve à 21 h pour le fork ?", 300, "delivered", { reactions: [] }),
    m("m9", true, "Parfait, à tout à l'heure.", 120, "delivered"),
    m("m10", true, "J'apporte les tests du bonus.", 60, "sent"),
    m("m11", true, "Au fait, mon portable n'a plus de batterie.", 20, "queued"),
  ]);
  convs.set("f4", [m("n1", false, "Je viens de réinstaller mon poste, je te redis quand c'est bon.", 90_000), m("n2", true, "Ok, préviens-moi.", 89_000, "read")]);
  convs.set("f2", [m("o1", true, "Bonne chance pour la soutenance !", 40_000, "read"), m("o2", false, "Merci, j'en ai besoin.", 39_000)]);
  notifications = none ? [] : [{ id: "nt1", kind: "message", from: "f1", fromName: "Inès", at: now() - 300, read: false }];
}

function liveOf(p: URLSearchParams): CloudLive {
  seedSocial(p);
  const unread = (friends ?? []).reduce((n, f) => n + f.unread, 0);
  if (!enabled || p.get("live") === "disabled") return { state: "disabled", retryIn: null, unread };
  if (p.get("cloud") === "new") return { state: "off", retryIn: null, unread: 0 };
  if (p.get("live") === "offline") return { state: "offline", retryIn: 12, reason: "Réseau absent ou serveur injoignable.", unread };
  if (p.get("live") === "connecting") return { state: "connecting", retryIn: null, unread };
  return { state: "online", retryIn: null, friends: (friends ?? []).map((f) => ({ accountId: f.accountId, status: f.status })), reason: null, unread };
}

function advance(accountId: string, id: string, states: ChatMessage["state"][]) {
  states.forEach((st, i) =>
    window.setTimeout(() => {
      const msg = convs.get(accountId)?.find((x) => x.id === id);
      if (!msg) return;
      msg.state = st;
      void emit("cloud-message", { accountId, message: { ...msg } });
    }, 900 * (i + 1)),
  );
}

function startDemo(p: URLSearchParams) {
  if (demoStarted || p.get("social") !== "demo") return;
  demoStarted = true;
  window.setTimeout(() => {
    const f = friends?.find((x) => x.accountId === "f6");
    if (!f) return;
    f.unread += 1;
    const msg: ChatMessage = { id: `m${++msgSeq}`, mine: false, kind: "text", text: "Tu peux relire mon Makefile quand tu as un moment ?", sentAt: Date.now(), state: "delivered" };
    convs.set("f6", [...(convs.get("f6") ?? []), msg]);
    void emit("cloud-message", { accountId: "f6", message: msg });
  }, 1500);
  window.setTimeout(() => void emit("cloud-social", { kind: "request", accountId: "f7", name: "Théo" }), 3500);
  window.setTimeout(() => void emit("cloud-notification", { id: "nt2", kind: "share", from: "f1", fromName: "Inès", at: now(), read: false }), 5500);
}

// Online TekSpace rooms (Dev): a host that two friends join, to look at the screen.
const ROOM = "ab".repeat(16);
const MY_FP = "a1".repeat(32);
const ROOM_GUESTS: Array<[string, string, number]> = [["f1", "Inès", 1], ["f2", "Malo", 4]];
const guestFp = (id: string) => id.repeat(32).slice(0, 64);

function roomOpen(p: URLSearchParams) {
  seedSocial(p);
  window.setTimeout(() => {
    ROOM_GUESTS.forEach(([id, nick, i], n) =>
      window.setTimeout(() => {
        void emit("cloud-room", { roomId: ROOM, kind: "join", accountId: id, fp: guestFp(id) });
        void emit("cloud-room", { roomId: ROOM, kind: "msg", accountId: id, fp: guestFp(id), msg: { t: "space.join", space: ROOM, v: SPACE_VERSION, nick, avatar: encodeLook(AVATAR_PRESETS[i]), status: n ? "busy" : "coding" } });
      }, n * 500),
    );
  }, 700);
  return { roomId: ROOM, host: true, hostAccount: ID, hostFp: MY_FP, me: ID, myFp: MY_FP, members: [] };
}

if (new URLSearchParams(window.location.search).get("roominvite")) {
  window.setTimeout(() => void emit("cloud-room-invite", { accountId: "f1", roomId: "cd".repeat(16) }), 2500);
}

function conv(id: string): ChatMessage[] {
  let c = convs.get(id);
  if (!c) convs.set(id, (c = []));
  return c;
}

function socialFixtures(): Record<string, (a: A, p: URLSearchParams) => unknown> {
  const f = (p: URLSearchParams) => (seedSocial(p), startDemo(p), friends ?? []);
  const friend = (a: A, p: URLSearchParams) => f(p).find((x) => x.accountId === a.accountId);
  return {
    cloud_servers: (_a, p) => (seedSocial(p), servers),
    cloud_server_use: (a, p) => {
      seedSocial(p);
      servers = (servers ?? []).map((s) => ({ ...s, active: s.origin === (a.origin ?? "") }));
      return get(p);
    },
    cloud_set_enabled: (a, p) => ((seedSocial(p), (enabled = !!a.enabled)), void emit("cloud-presence", liveOf(p)), null),
    cloud_profile: (_a, p) => (seedSocial(p), profile),
    cloud_retry_now: () => null,
    cloud_room_open: (_a, p) => roomOpen(p),
    cloud_room_invite: () => null,
    cloud_room_join: (a) => ({ roomId: String(a.roomId), host: false, hostAccount: "f1", hostFp: guestFp("f1"), me: ID, myFp: MY_FP, members: [] }),
    cloud_room_send: () => null,
    cloud_room_leave: () => null,
    cloud_profile_set: (a, p) => {
      seedSocial(p);
      const patch = Object.fromEntries(Object.entries(a).filter(([, v]) => v !== undefined));
      profile = { ...(profile as CloudProfile), ...patch };
      void emit("cloud-social", { kind: "profile", accountId: "me", name: profile.displayName });
      return profile;
    },
    cloud_friends: (_a, p) => f(p),
    cloud_requests: (_a, p) => (seedSocial(p), requests),
    cloud_friend_request: (_a, p) => (seedSocial(p), null),
    cloud_friend_answer: (a, p) => {
      seedSocial(p);
      const r = requests?.incoming.find((x) => x.id === a.requestId);
      if (requests) requests = { ...requests, incoming: requests.incoming.filter((x) => x.id !== a.requestId) };
      if (r && a.accept) friends = [...(friends ?? []), { accountId: r.accountId, displayName: r.displayName, avatar: r.avatar, status: "online", activity: "available", statusText: "", fingerprint: "mzxw 6ytb oi4d emrs", verified: false, keyChanged: false, unread: 0 }];
      return null;
    },
    cloud_friend_remove: (a, p) => ((friends = f(p).filter((x) => x.accountId !== a.accountId)), null),
    cloud_block: (a, p) => ((friends = a.blocked ? f(p).filter((x) => x.accountId !== a.accountId) : f(p)), null),
    cloud_friend_code: (a, p) => ({ code: "4180 2731 9054 6612", verified: !!friend(a, p)?.verified }),
    cloud_friend_verify: (a, p) => {
      const x = friend(a, p);
      if (x) Object.assign(x, { verified: true, keyChanged: false });
      return null;
    },
    cloud_messages: (a, p) => (seedSocial(p), [...conv(String(a.accountId))].sort((x, y) => x.sentAt - y.sentAt)),
    cloud_send: (a, p) => {
      seedSocial(p);
      const id = `m${++msgSeq}`;
      const offline = p.get("live") === "offline" || !enabled;
      const msg: ChatMessage = { id, mine: true, kind: "text", text: String(a.text), sentAt: Date.now(), state: "queued" };
      if (String(a.text).includes("#fail")) throw { code: "send_failed", message: "Le serveur n'a pas répondu. Le message reste en attente." };
      conv(String(a.accountId)).push(msg);
      if (!offline) advance(String(a.accountId), id, ["sent", "delivered", "read"]);
      return { ...msg };
    },
    cloud_nudge: () => null,
    cloud_react: (a, p) => {
      const m = conv(String(a.accountId)).find((x) => x.id === a.msgId);
      if (m) m.reactions = [...(m.reactions ?? []), String(a.e)];
      return (seedSocial(p), null);
    },
    cloud_mark_read: (a, p) => {
      const x = friend(a, p);
      if (x) x.unread = 0;
      return null;
    },
    cloud_clear_conversation: (a) => (convs.set(String(a.accountId), []), null),
    cloud_share_send: (a) => {
      const res = a.resource as { kind: string; path?: string; title?: string };
      const title = res.title ?? res.path?.split("/").pop() ?? "Partage";
      conv(String(a.accountId)).push({ id: `m${++msgSeq}`, mine: true, kind: "share", sentAt: Date.now(), state: "sent", share: { transferId: `t-out-${msgSeq}`, title, size: 42_000, status: "sending" } });
      return { id: `t-out-${msgSeq}`, direction: "out", peer: `cloud:${a.accountId}`, peerNick: "", kind: res.kind, title, size: 42_000, sha256: "", status: "sending", detail: null, progress: 0.2, preview: "", files: [], school: null, createdAt: now(), updatedAt: now() };
    },
    cloud_share_answer: (a) => {
      for (const list of convs.values()) {
        const m = list.find((x) => x.share?.transferId === a.transferId);
        if (m?.share) m.share.status = a.accept ? "received" : "declined";
      }
      return { id: a.transferId, direction: "in", peer: "cloud:f1", peerNick: "Inès", kind: "note", title: "Makefile commun", size: 2300, sha256: "", status: a.accept ? "received" : "declined", detail: null, progress: 1, preview: "", files: [], school: null, createdAt: now(), updatedAt: now() };
    },
    cloud_notifications: (_a, p) => (seedSocial(p), notifications),
    cloud_notifications_read: (a) => ((notifications = notifications.map((n) => ((a.ids as string[]).includes(n.id) ? { ...n, read: true } : n))), null),
    cloud_live: (_a, p) => (f(p), liveOf(p)),
  };
}
