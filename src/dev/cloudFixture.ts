// Development only: TekConnect Cloud for the browser mock (Settings › Confidentialité, the
// invitation ticket, pairing). Obviously fake server, keys and codes; nothing is sent.
//   ?cloud=on (default)  an account with Agenda and Tâches on, a phone and a second computer
//   ?cloud=new           no account yet (sign-up form, everything off)
//   ?cloud=off           a normal build: the cloud commands do not exist
//   ?open=invite         a received invitation (with ?invite=bare: a link without fingerprint)
//   ?server=down         the Phone connection test fails (also reachable by typing an address with
//                        "down", "tls", "dns", "notek", "slow" or "noweb" in it)
//   ?open=pair           the pairing dialog, at the 6-digit code step (with ?step=qr: the QR code)
import type { CloudCategory, CloudDevice, CloudServerCheck, CloudInviteCard, CloudInviteView, CloudStatus } from "../lib/api";

const now = () => Math.floor(Date.now() / 1000);
const SERVER = "https://cloud.example.org";
const ID = "4f1c2a9e7b3d4c5a8e9f0a1b2c3d4e5f";
const FP = "mfrggzdfmztwq2lknnwg23tpob";

let state: CloudStatus | null = null;
let devices: CloudDevice[] = [];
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
        { id: "d2", kind: "mobile", name: "Téléphone de Lou", createdAt: now() - 12 * 86_400, lastSeenAt: now() - 2 * 3600, current: false, presenceRead: false },
        { id: "d3", kind: "desktop", name: "Portable", createdAt: now() - 3 * 86_400, lastSeenAt: now() - 26 * 3600, current: false, presenceRead: false },
        { id: "d5", kind: "mobile", name: "Pixel de Lou", createdAt: now() - 5 * 86_400, lastSeenAt: now() - 4 * 86_400, current: false, presenceRead: true },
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
  cloud_status: (_a, p) => get(p),
  cloud_devices: (_a, p) => (get(p), devices),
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
    devices = [...devices, { id: d.id, kind: d.kind, name: d.name, createdAt: d.pairedAt, lastSeenAt: now(), current: false, presenceRead: false }];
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
