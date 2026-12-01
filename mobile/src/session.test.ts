// The session client on a fake fetch: renewal before expiry and after a 401, one renewal
// at a time, no loop, the clock offset, a lost answer, the end codes.
import { describe, expect, it } from "vitest";
import { generateProofKey, refreshMessage, unb64u } from "./crypto";
import { ApiError, Session, type SessionDeps } from "./session";
import { endKind } from "./states";
import type { BoundSession, Device } from "./store";

const T0 = 1_790_000_000;

interface Sent {
  body: { refresh_token: string; ts: number; nonce: string; signature: string };
}

async function rig(answers: Array<Response | "network">, opts: { now?: number; online?: boolean; session?: boolean } = {}) {
  const proof = await generateProofKey();
  let stored: Device | undefined = {
    deviceId: "d",
    accountId: "a",
    accountFp: "00",
    token: opts.session === false ? "tkc_legacy" : "",
    session:
      opts.session === false ? undefined : { refreshToken: "tkr_1", proofKey: proof.privateKey, origin: "https://tek.example", idleDays: 90 },
    keys: proof,
    publicRaw: new Uint8Array(65),
    k: proof.privateKey,
    epoch: 1,
    versions: {},
    logHead: null,
    pairedAt: T0,
  };
  const sent: Sent[] = [];
  const slept: number[] = [];
  let clock = (opts.now ?? T0) * 1000;
  const deps: SessionDeps = {
    fetch: async (_path, init) => {
      sent.push({ body: JSON.parse(String(init.body)) });
      const a = answers.shift();
      if (!a) throw new Error("no more answers");
      if (a === "network") throw new TypeError("Failed to fetch");
      return a;
    },
    now: () => clock,
    load: async () => stored,
    saveSession: async (s: BoundSession) => {
      if (stored) stored = { ...stored, session: s };
    },
    exclusive: (f) => f(),
    sleep: async (ms) => void slept.push(ms),
    online: () => opts.online ?? true,
    random: (n) => crypto.getRandomValues(new Uint8Array(n)),
  };
  return {
    s: new Session(deps),
    sent,
    slept,
    proof,
    dev: () => stored!,
    advance: (secs: number) => (clock += secs * 1000),
  };
}

function ok(n: number, now = T0): Response {
  return Response.json({ access_token: `tkc_a${n}`, expires_at: now + 900, refresh_token: `tkr_${n + 1}`, idle_days: 90, idle_expires_at: now + 90 * 86400 });
}

function err(status: number, code: string, headers: Record<string, string> = {}): Response {
  return Response.json({ error: code }, { status, headers });
}

describe("session client", () => {
  it("uses the legacy token of an older pairing as is", async () => {
    const r = await rig([], { session: false });
    expect(await r.s.token(r.dev())).toBe("tkc_legacy");
    expect(r.sent).toHaveLength(0);
  });

  it("keeps the access token in memory and renews it a minute before it expires", async () => {
    const r = await rig([ok(2, T0 + 841)]);
    r.s.adopt("tkc_a1", T0 + 900);
    expect(await r.s.token(r.dev())).toBe("tkc_a1");
    r.advance(839);
    expect(await r.s.token(r.dev())).toBe("tkc_a1");
    r.advance(1);
    expect(await r.s.token(r.dev())).toBe("tkc_a2");
    expect(r.sent).toHaveLength(1);
    // The rotated refresh token is saved; the access token is not.
    expect(r.dev().session?.refreshToken).toBe("tkr_3");
    expect(JSON.stringify({ ...r.dev(), keys: null, k: null, session: { ...r.dev().session, proofKey: null } })).not.toContain("tkc_a2");
  });

  it("signs the refresh with the proof key, bound to the token, the time and a nonce", async () => {
    const r = await rig([ok(1)]);
    await r.s.token(r.dev());
    const b = r.sent[0].body;
    expect(b.refresh_token).toBe("tkr_1");
    expect(b.ts).toBe(T0);
    expect(unb64u(b.nonce)).toHaveLength(16);
    const msg = await refreshMessage("https://tek.example", "tkr_1", T0, unb64u(b.nonce));
    const good = await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, r.proof.publicKey, unb64u(b.signature), msg);
    expect(good).toBe(true);
    const other = await refreshMessage("https://tek.example", "tkr_2", T0, unb64u(b.nonce));
    expect(await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, r.proof.publicKey, unb64u(b.signature), other)).toBe(false);
  });

  it("runs a single renewal for concurrent requests", async () => {
    const r = await rig([ok(1)]);
    const tokens = await Promise.all([r.s.token(r.dev()), r.s.token(r.dev()), r.s.renew()]);
    expect(tokens).toEqual(["tkc_a1", "tkc_a1", "tkc_a1"]);
    expect(r.sent).toHaveLength(1);
  });

  it("renews after a 401 on the access token, once, and never loops", async () => {
    const r = await rig([ok(1), err(401, "reauth_required")]);
    r.s.adopt("tkc_a0", T0 + 900);
    // A 401 on tkc_a0: the next token is a renewed one.
    r.s.expired("tkc_a0");
    expect(await r.s.token(r.dev())).toBe("tkc_a1");
    // A stale 401 (an older token) does not throw the fresh one away.
    r.s.expired("tkc_a0");
    expect(await r.s.token(r.dev())).toBe("tkc_a1");
    expect(r.sent).toHaveLength(1);
    // A renewal the server refuses ends with its code, after one request.
    r.s.expired("tkc_a1");
    const e = await r.s.token(r.dev()).catch((x) => x);
    expect(e).toBeInstanceOf(ApiError);
    expect([e.status, e.code]).toEqual([401, "reauth_required"]);
    expect(r.sent).toHaveLength(2);
    expect(endKind(e.status, e.code)).toBe("expired");
  });

  it("takes the server's time from the Date header once when the phone's clock is off", async () => {
    const serverNow = new Date((T0 + 600) * 1000).toUTCString();
    const r = await rig([err(401, "clock_skew", { Date: serverNow }), ok(1, T0 + 600)]);
    expect(await r.s.token(r.dev())).toBe("tkc_a1");
    expect(r.sent.map((s) => s.body.ts)).toEqual([T0, T0 + 600]);

    const w = await rig([err(401, "clock_skew", { Date: serverNow }), err(401, "clock_skew", { Date: serverNow })]);
    const e = await w.s.token(w.dev()).catch((x) => x);
    expect(e.code).toBe("clock_skew");
    expect(w.sent).toHaveLength(2);
    expect(endKind(e.status, e.code)).toBeNull();
  });

  it("sends a renewal again soon when the answer was lost, with the same token", async () => {
    const r = await rig(["network", "network", ok(1)]);
    expect(await r.s.token(r.dev())).toBe("tkc_a1");
    expect(r.sent.map((s) => s.body.refresh_token)).toEqual(["tkr_1", "tkr_1", "tkr_1"]);
    expect(new Set(r.sent.map((s) => s.body.nonce)).size).toBe(3);
    expect(r.slept.reduce((a, b) => a + b, 0)).toBeLessThan(60_000);

    const off = await rig(["network"], { online: false });
    const e = await off.s.token(off.dev()).catch((x) => x);
    expect([e.status, e.code]).toEqual([0, "offline"]);
    expect(off.sent).toHaveLength(1);
    expect(endKind(e.status, e.code)).toBeNull();
    expect(off.dev().session?.refreshToken).toBe("tkr_1");
  });

  it("says revoked for a revoked phone, and pair again when nothing is left to renew", async () => {
    const r = await rig([err(403, "device_revoked")]);
    const e = await r.s.token(r.dev()).catch((x) => x);
    expect([e.status, e.code]).toEqual([403, "device_revoked"]);
    expect(endKind(e.status, e.code)).toBe("revoked");

    const gone = await rig([]);
    const dev = gone.dev();
    gone.dev().session = undefined;
    const e2 = await gone.s.renew().catch((x) => x);
    expect(e2.code).toBe("reauth_required");
    expect(dev).toBeTruthy();
  });

  it("maps the server's codes to the right screen", () => {
    expect(endKind(401, "session_expired")).toBe("expired");
    expect(endKind(401, "unauthorized")).toBe("expired");
    expect(endKind(401, "reauth_required")).toBe("expired");
    expect(endKind(403, "device_revoked")).toBe("revoked");
    expect(endKind(403, "presence_not_allowed")).toBeNull();
    expect(endKind(0, "offline")).toBeNull();
    expect(endKind(429, "rate_limited")).toBeNull();
  });
});
