// What the phone keeps, in IndexedDB (this origin only): its ECDH key, its proof key and K
// as non-extractable CryptoKeys, the refresh token of its session, the last versions and
// log head seen, and the last encrypted copies (still encrypted: offline reading opens
// them with K). Nothing goes to localStorage.
//
// The refresh token sits here on purpose: alone it is useless. The server renews the
// session only with a signature of the proof key, whose private half is a
// non-extractable CryptoKey (WebCrypto never gives its bytes, not even to this page), and
// a spent token presented again ends the whole session. The short access token is never
// written anywhere: it lives in the page's memory (`session.ts`).
import type { Category } from "./data";

/** A persistent session, bound to this phone's proof key. */
export interface BoundSession {
  /** The live refresh token: rotates at every renewal. */
  refreshToken: string;
  /** Private half of the ECDSA P-256 proof key, non-extractable. */
  proofKey: CryptoKey;
  /** The server's origin, as it checks it in the signed message. */
  origin: string;
  /** Inactivity limit chosen on the computer (30, 90 or 180 days). */
  idleDays: number;
  /** The session ends then if the phone is not opened before (server time, seconds). */
  idleUntil?: number;
}

export interface Device {
  deviceId: string;
  accountId: string;
  /** Hex SHA-256 of the account key, from the pairing envelope (never from the server). */
  accountFp: string;
  /** Paired without a proof key (older server): its sliding 30/90-day token. Empty when
   *  `session` is set. */
  token: string;
  session?: BoundSession;
  /** The phone's ECDH key (private half non-extractable) and its raw public half. */
  keys: CryptoKeyPair;
  publicRaw: Uint8Array;
  k: CryptoKey;
  epoch: number;
  versions: Partial<Record<Category, number>>;
  logHead: { seq: number; hash: string } | null;
  pairedAt: number;
}

export interface CachedCopy {
  version: number;
  blob: Uint8Array;
  fetchedAt: number;
}

const DB = "tekboard-mobile";
const STORE = "kv";

function open(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => r.result.createObjectStore(STORE);
    r.onsuccess = () => resolve(r.result);
    r.onerror = () => reject(r.error);
  });
}

async function tx<T>(mode: IDBTransactionMode, f: (s: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await open();
  try {
    return await new Promise<T>((resolve, reject) => {
      const req = f(db.transaction(STORE, mode).objectStore(STORE));
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => reject(req.error);
    });
  } finally {
    db.close();
  }
}

/** Reads and rewrites the device in one transaction (atomic against another tab). Nothing
 *  is written when there is no device (a phone forgotten meanwhile stays forgotten). */
async function update(f: (d: Device) => Device): Promise<Device | undefined> {
  const db = await open();
  try {
    return await new Promise<Device | undefined>((resolve, reject) => {
      const t = db.transaction(STORE, "readwrite");
      const s = t.objectStore(STORE);
      let out: Device | undefined;
      const g = s.get("device") as IDBRequest<Device | undefined>;
      g.onsuccess = () => {
        if (g.result) s.put((out = f(g.result)), "device");
      };
      t.oncomplete = () => resolve(out);
      t.onerror = () => reject(t.error);
      t.onabort = () => reject(t.error);
    });
  } finally {
    db.close();
  }
}

export const store = {
  device: () => tx<Device | undefined>("readonly", (s) => s.get("device") as IDBRequest<Device | undefined>),
  /** Only at pairing: the whole device, session included. */
  setDevice: (d: Device) => tx("readwrite", (s) => s.put(d, "device")),
  /** Everything but the session, which only the session client changes (a copy of the
   *  device read before a renewal must never bring back a spent refresh token). */
  saveData: (d: Device) => update((cur) => ({ ...d, token: cur.token, session: cur.session })),
  /** The renewed session, nothing else. */
  saveSession: (session: BoundSession) => update((cur) => ({ ...cur, token: "", session })),
  copy: (c: Category) => tx<CachedCopy | undefined>("readonly", (s) => s.get(`copy:${c}`) as IDBRequest<CachedCopy | undefined>),
  setCopy: (c: Category, v: CachedCopy) => tx("readwrite", (s) => s.put(v, `copy:${c}`)),
  dropCopy: (c: Category) => tx("readwrite", (s) => s.delete(`copy:${c}`)),
  /** Forgets everything on this phone. */
  wipe: () => tx("readwrite", (s) => s.clear()),
};
