// What the phone keeps, in IndexedDB (this origin only): its ECDH key and K as
// non-extractable CryptoKeys, the session token, the last versions and log head seen, and
// the last encrypted copies (still encrypted: offline reading opens them with K).
import type { Category } from "./data";

export interface Device {
  deviceId: string;
  accountId: string;
  /** Hex SHA-256 of the account key, from the pairing envelope (never from the server). */
  accountFp: string;
  token: string;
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

export const store = {
  device: () => tx<Device | undefined>("readonly", (s) => s.get("device") as IDBRequest<Device | undefined>),
  setDevice: (d: Device) => tx("readwrite", (s) => s.put(d, "device")),
  copy: (c: Category) => tx<CachedCopy | undefined>("readonly", (s) => s.get(`copy:${c}`) as IDBRequest<CachedCopy | undefined>),
  setCopy: (c: Category, v: CachedCopy) => tx("readwrite", (s) => s.put(v, `copy:${c}`)),
  dropCopy: (c: Category) => tx("readwrite", (s) => s.delete(`copy:${c}`)),
  /** Forgets everything on this phone. */
  wipe: () => tx("readwrite", (s) => s.clear()),
};
