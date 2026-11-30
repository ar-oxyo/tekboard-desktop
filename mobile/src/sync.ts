// The phone's side of the protocol: pairing, the key after a rotation, the encrypted
// copies (version checked, then opened), presence. Same origin only: the page is served
// by the TekConnect server under /m/, the API is under /v1/.
import {
  b64u,
  checkNotRolledBack,
  CryptoError,
  generateDeviceKey,
  hex,
  offerMac,
  offerMessage,
  openPairEnvelope,
  openRotation,
  openSync,
  pairingCode,
  pairingKey,
  rawPublic,
  unb64u,
  unhex,
  verifyLog,
  wrappedInfo,
  type LogEntry,
  type PairLink,
} from "./crypto";
import { CATEGORIES, parseCopy, type Category, type Copies } from "./data";
import { t } from "./i18n";
import { store, type Device } from "./store";

export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

async function call(path: string, token?: string, init: RequestInit = {}): Promise<Response> {
  const headers = new Headers(init.headers);
  if (token) headers.set("Authorization", `Bearer ${token}`);
  if (init.body) headers.set("Content-Type", "application/json");
  let r: Response;
  try {
    r = await fetch(path, { ...init, headers, credentials: "omit", cache: "no-store", redirect: "error", referrerPolicy: "no-referrer" });
  } catch {
    throw new ApiError(0, "offline", t("Pas de réseau, ou le serveur ne répond pas."));
  }
  if (r.ok || r.status === 202) return r;
  const code = await r
    .json()
    .then((j: { error?: string }) => j.error ?? "error")
    .catch(() => "error");
  const msg =
    r.status === 401
      ? t("Ce téléphone n'est plus associé (session finie ou appareil révoqué).")
      : r.status === 410
        ? t("Ce code d'association a expiré : recommence depuis ton ordinateur.")
        : r.status === 429
          ? t("Trop de requêtes : réessaie dans une minute.")
          : t("Le serveur a refusé la demande ({status}).", { status: r.status });
  throw new ApiError(r.status, code, msg);
}

async function json<T>(path: string, token?: string, init?: RequestInit): Promise<T> {
  return (await (await call(path, token, init)).json()) as T;
}

// ───────────── pairing ─────────────

export interface Pairing {
  link: PairLink;
  keys: CryptoKeyPair;
  publicRaw: Uint8Array;
  claim: string;
  code: string;
}

/** Answers the QR: a fresh ECDH key (non-extractable), its MAC with the QR secret. */
export async function startPairing(link: PairLink): Promise<Pairing> {
  const keys = await generateDeviceKey();
  const publicRaw = await rawPublic(keys.publicKey);
  const mac = await offerMac(link.secret, offerMessage(link.pairId, publicRaw));
  const r = await json<{ claim: string }>(`/v1/pair/${link.pairId}/offer`, undefined, { method: "POST", body: JSON.stringify({ phone_pubkey: b64u(publicRaw), mac: b64u(mac) }) });
  return { link, keys, publicRaw, claim: r.claim, code: await pairingCode(link.desktopPub, publicRaw) };
}

interface Claimed {
  token: string;
  scope: string;
  account_id: string;
  device_id: string;
  wrapped_key: string;
}

/** `null` while the computer has not confirmed; then the device, saved. */
export async function claimPairing(p: Pairing): Promise<Device | null> {
  const r = await call(`/v1/pair/${p.link.pairId}/claim`, undefined, { method: "POST", body: JSON.stringify({ claim: p.claim }) });
  if (r.status === 202) return null;
  const c = (await r.json()) as Claimed;
  if (c.scope !== "sync_read") throw new CryptoError("bad_scope", t("Réponse inattendue du serveur : association refusée."));
  const w = await pairingKey(p.keys.privateKey, p.publicRaw, p.link);
  const env = await openPairEnvelope(w, unb64u(c.wrapped_key));
  // The fingerprint comes from the envelope; a server that claims another account is refused.
  const me = await json<{ fingerprint: string }>("/v1/me", c.token);
  if (me.fingerprint.toLowerCase() !== hex(env.accountFp)) throw new CryptoError("fingerprint", t("Le serveur annonce un autre compte que celui de ton ordinateur : association refusée."));
  const dev: Device = {
    deviceId: c.device_id,
    accountId: c.account_id,
    accountFp: hex(env.accountFp),
    token: c.token,
    keys: p.keys,
    publicRaw: p.publicRaw,
    k: env.k,
    epoch: env.epoch,
    versions: {},
    logHead: null,
    pairedAt: Math.floor(Date.now() / 1000),
  };
  await store.setDevice(dev);
  return dev;
}

// ───────────── K after a rotation ─────────────

/** Takes the new K when a desktop of the log rotated it; never an older epoch. */
export async function refreshKey(dev: Device): Promise<Device> {
  const r = await json<{ wrapped_key: string }>("/v1/sync/key", dev.token);
  const blob = unb64u(r.wrapped_key);
  const info = wrappedInfo(blob);
  if (info.kind !== "rotation" || info.epoch <= dev.epoch) return dev;
  const log = await json<{ entries: LogEntry[] }>("/v1/devices/log", dev.token);
  const view = await verifyLog(log.entries, unhex(dev.accountFp), dev.logHead);
  const { epoch, k } = await openRotation(dev.keys.privateKey, dev.publicRaw, dev.deviceId, blob, (s) => view.signers.has(s));
  const next = { ...dev, k, epoch, logHead: view.head };
  await store.setDevice(next);
  return next;
}

// ───────────── the copies ─────────────

export interface Loaded {
  dev: Device;
  copies: Copies;
  /** Read from this phone's encrypted cache, without the network. */
  offline: boolean;
  problems: string[];
}

interface Listed {
  category: Category;
  version: number;
  updated_at: number;
}

export async function loadCopies(dev: Device): Promise<Loaded> {
  const problems: string[] = [];
  let listed: Listed[];
  try {
    listed = (await json<Listed[]>("/v1/sync", dev.token)).filter((l) => CATEGORIES.includes(l.category));
  } catch (e) {
    if (e instanceof ApiError && e.status === 0) return { dev, copies: await fromCache(dev, problems), offline: true, problems };
    throw e;
  }
  try {
    dev = await refreshKey(dev);
  } catch (e) {
    problems.push(e instanceof Error ? e.message : String(e));
  }
  const copies: Copies = {};
  const versions = { ...dev.versions };
  for (const l of listed) {
    try {
      checkNotRolledBack(l.category, l.version, versions[l.category] ?? 0);
      const cached = await store.copy(l.category);
      let blob: Uint8Array;
      let version = l.version;
      if (cached && cached.version === l.version) blob = cached.blob;
      else {
        const r = await call(`/v1/sync/${l.category}`, dev.token);
        version = Number(r.headers.get("X-Sync-Version"));
        checkNotRolledBack(l.category, version, versions[l.category] ?? 0);
        blob = new Uint8Array(await r.arrayBuffer());
      }
      const plain = await openSync(dev.k, l.category, version, blob);
      (copies as Record<string, unknown>)[l.category] = parseCopy(l.category, new TextDecoder().decode(plain));
      versions[l.category] = version;
      if (!cached || cached.version !== version) await store.setCopy(l.category, { version, blob, fetchedAt: Date.now() });
    } catch (e) {
      problems.push(e instanceof Error ? e.message : String(e));
    }
  }
  // A copy the user deleted on the computer goes from this phone too.
  for (const c of CATEGORIES) if (!listed.some((l) => l.category === c)) await store.dropCopy(c);
  dev = { ...dev, versions };
  await store.setDevice(dev);
  return { dev, copies, offline: false, problems };
}

async function fromCache(dev: Device, problems: string[]): Promise<Copies> {
  const copies: Copies = {};
  for (const c of CATEGORIES) {
    const cached = await store.copy(c);
    if (!cached) continue;
    try {
      const plain = await openSync(dev.k, c, cached.version, cached.blob);
      (copies as Record<string, unknown>)[c] = parseCopy(c, new TextDecoder().decode(plain));
    } catch (e) {
      problems.push(e instanceof Error ? e.message : String(e));
    }
  }
  return copies;
}

export interface FriendLive {
  accountId: string;
  status: string;
}

/** Friends' presence, only when the computer turned it on for this phone (403 otherwise). */
export async function presence(dev: Device): Promise<FriendLive[] | null> {
  try {
    const list = await json<Array<{ account_id: string; status: string }>>("/v1/presence", dev.token);
    return list.map((f) => ({ accountId: f.account_id, status: f.status }));
  } catch (e) {
    if (e instanceof ApiError && (e.status === 403 || e.status === 0)) return null;
    throw e;
  }
}

/** Ends the session on the server (best effort) and forgets everything here. */
export async function forget(dev: Device | null): Promise<void> {
  if (dev) await call("/v1/auth/logout", dev.token, { method: "POST", body: "{}" }).catch(() => undefined);
  await store.wipe();
}
