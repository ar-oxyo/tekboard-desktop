// The phone's persistent session. A short access token (15 minutes) lives in this page's
// memory only; the refresh token (IndexedDB) is renewed with a signature of the phone's
// non-extractable proof key, before the access token expires or after a 401. One renewal
// at a time (in this page, and across the tabs of this origin with Web Locks), one retry
// per request: never a loop.
//
// Codes the server answers: `session_expired` (renew), `reauth_required` (pair again),
// `device_revoked` (403), `clock_skew` (the phone's clock is off: the offset is taken from
// the server's `Date` header, once, and the renewal is tried again).
import { b64u, refreshMessage, signProof } from "./crypto";
import { t } from "./i18n";
import type { BoundSession, Device } from "./store";

export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

/** The error for an answer, with a message the person can act on. */
export function apiError(status: number, code: string): ApiError {
  const msg =
    status === 0
      ? t("Pas de réseau, ou le serveur ne répond pas.")
      : code === "device_revoked"
        ? t("Ce téléphone a été révoqué depuis ton ordinateur.")
        : code === "clock_skew"
          ? t("L'heure de ce téléphone est décalée : règle-la sur l'heure automatique, puis réessaie.")
          : status === 401
            ? t("Ce téléphone n'est plus associé (session finie ou appareil révoqué).")
            : status === 410
              ? t("Ce code d'association a expiré : recommence depuis ton ordinateur.")
              : status === 429
                ? t("Trop de requêtes : réessaie dans une minute.")
                : t("Le serveur a refusé la demande ({status}).", { status });
  return new ApiError(status, code, msg);
}

export interface RefreshAnswer {
  access_token: string;
  expires_at: number;
  refresh_token: string;
  idle_days: number;
  idle_expires_at: number;
}

export interface SessionDeps {
  fetch: (input: string, init: RequestInit) => Promise<Response>;
  /** Milliseconds, like `Date.now()`. */
  now: () => number;
  load: () => Promise<Device | undefined>;
  /** Writes the renewed session alone (never the rest of the device). */
  saveSession: (s: BoundSession) => Promise<void>;
  /** Runs `f` alone across the tabs of this origin (Web Locks), or as is without them. */
  exclusive: <T>(f: () => Promise<T>) => Promise<T>;
  sleep: (ms: number) => Promise<void>;
  online: () => boolean;
  random: (n: number) => Uint8Array;
}

/** Renew this long before the access token expires (seconds). */
export const RENEW_EARLY = 60;
/** A renewal that got no answer is sent again soon: if the server did rotate, the same
 *  token is still accepted for 60 seconds (its grace for a lost answer). */
export const NETWORK_RETRIES_MS = [500, 2000, 5000];

export class Session {
  private access: { token: string; expiresAt: number } | null = null;
  private inflight: Promise<string> | null = null;
  /** Seconds to add to this phone's clock to get the server's. */
  private offset = 0;

  constructor(private d: SessionDeps) {}

  private nowS(): number {
    return Math.floor(this.d.now() / 1000) + this.offset;
  }

  /** The first access token, from the pairing. */
  adopt(token: string, expiresAt: number): void {
    this.access = { token, expiresAt };
  }

  /** Forgets the access token (a signed-out or forgotten phone). */
  clear(): void {
    this.access = null;
  }

  /** A token for the next request: the legacy one, the access token while it has more
   *  than a minute left, or a renewed one. */
  async token(dev: Device): Promise<string> {
    if (!dev.session) return dev.token;
    const a = this.access;
    if (a && a.expiresAt - this.nowS() > RENEW_EARLY) return a.token;
    return this.renew();
  }

  /** A 401 for `token`: the next `token()` renews, unless another renewal already
   *  replaced it. */
  expired(token: string): void {
    if (this.access?.token === token) this.access = null;
  }

  /** One renewal at a time: concurrent callers share it. */
  renew(): Promise<string> {
    if (!this.inflight) {
      this.inflight = this.d.exclusive(() => this.renewNow()).finally(() => {
        this.inflight = null;
      });
    }
    return this.inflight;
  }

  private async renewNow(): Promise<string> {
    // Read under the lock: another tab may have rotated the token meanwhile.
    const dev = await this.d.load();
    const s = dev?.session;
    if (!dev || !s) throw apiError(401, "reauth_required");
    // The access token another tab just got is not ours (memory only), but if this page
    // already holds a fresh one (a caller waited on the lock), use it.
    const a = this.access;
    if (a && a.expiresAt - this.nowS() > RENEW_EARLY) return a.token;
    let netTries = 0;
    let skewFixed = false;
    for (;;) {
      const ts = this.nowS();
      const nonce = this.d.random(16);
      const signature = await signProof(s.proofKey, await refreshMessage(s.origin, s.refreshToken, ts, nonce));
      let r: Response;
      try {
        r = await this.d.fetch("/v1/session/refresh", {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ refresh_token: s.refreshToken, ts, nonce: b64u(nonce), signature: b64u(signature) }),
          credentials: "omit",
          cache: "no-store",
          redirect: "error",
          referrerPolicy: "no-referrer",
        });
      } catch {
        if (this.d.online() && netTries < NETWORK_RETRIES_MS.length) {
          await this.d.sleep(NETWORK_RETRIES_MS[netTries++]);
          continue;
        }
        throw apiError(0, "offline");
      }
      if (r.ok) {
        const v = (await r.json()) as RefreshAnswer;
        // Saved before use: a token kept only in memory would be lost with the page.
        await this.d.saveSession({ ...s, refreshToken: v.refresh_token, idleDays: v.idle_days, idleUntil: v.idle_expires_at });
        this.access = { token: v.access_token, expiresAt: v.expires_at };
        return v.access_token;
      }
      const code = await r
        .json()
        .then((j: { error?: string }) => j.error ?? "error")
        .catch(() => "error");
      if (r.status === 401 && code === "clock_skew" && !skewFixed) {
        const server = Date.parse(r.headers.get("Date") ?? "");
        if (Number.isFinite(server)) {
          this.offset = Math.round((server - this.d.now()) / 1000);
          skewFixed = true;
          continue;
        }
      }
      throw apiError(r.status, code);
    }
  }
}

/** Web Locks when the browser has them (Safari 15.4+, Chrome 69+), else this page only. */
export function webLock(name: string): <T>(f: () => Promise<T>) => Promise<T> {
  return <T>(f: () => Promise<T>) => {
    const locks = typeof navigator !== "undefined" ? navigator.locks : undefined;
    return locks?.request ? (locks.request(name, f) as Promise<T>) : f();
  };
}
