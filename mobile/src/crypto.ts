// The phone's cryptography, in WebCrypto only (no library, nothing invented). The formats
// are those of the desktop (src-tauri/src/cloud/crypto.rs and devlog.rs) and are written
// down in docs/alpha/TEKCONNECT.md; `vectors.json`, produced by the desktop's code, keeps
// both sides equal (crypto.test.ts).
//
// Keys stay non-extractable: the phone's ECDH key, the pairing key W, the data key K.
// K is unwrapped straight into a CryptoKey (`unwrapKey`), never held as bytes here.

export type Bytes = Uint8Array<ArrayBuffer>;

const subtle = () => globalThis.crypto.subtle;
const enc = new TextEncoder();

export class CryptoError extends Error {
  constructor(
    public code: string,
    message: string,
  ) {
    super(message);
  }
}

// ───────────── encodings ─────────────

export function b64u(bytes: Uint8Array): string {
  let s = "";
  for (const b of bytes) s += String.fromCharCode(b);
  return btoa(s).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export function unb64u(s: string): Bytes {
  if (!/^[A-Za-z0-9_-]*$/.test(s)) throw new CryptoError("bad_encoding", "Encodage illisible.");
  const pad = s.replace(/-/g, "+").replace(/_/g, "/") + "===".slice((s.length + 3) % 4);
  const bin = atob(pad);
  const out = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) out[i] = bin.charCodeAt(i);
  return out;
}

export function hex(bytes: Uint8Array): string {
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export function unhex(s: string): Bytes {
  if (!/^([0-9a-f]{2})*$/i.test(s)) throw new CryptoError("bad_encoding", "Encodage illisible.");
  const out = new Uint8Array(s.length / 2);
  for (let i = 0; i < out.length; i++) out[i] = parseInt(s.slice(2 * i, 2 * i + 2), 16);
  return out;
}

export function concat(...parts: Uint8Array[]): Bytes {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let o = 0;
  for (const p of parts) {
    out.set(p, o);
    o += p.length;
  }
  return out;
}

function u64(n: number): Bytes {
  if (!Number.isSafeInteger(n) || n < 0) throw new CryptoError("bad_number", "Nombre hors limites.");
  const out = new Uint8Array(8);
  new DataView(out.buffer).setBigUint64(0, BigInt(n));
  return out;
}

function readU64(b: Uint8Array, at: number): number {
  const v = new DataView(b.buffer, b.byteOffset + at, 8).getBigUint64(0);
  if (v > BigInt(Number.MAX_SAFE_INTEGER)) throw new CryptoError("bad_number", "Nombre hors limites.");
  return Number(v);
}

function equal(a: Uint8Array, b: Uint8Array): boolean {
  if (a.length !== b.length) return false;
  let d = 0;
  for (let i = 0; i < a.length; i++) d |= a[i] ^ b[i];
  return d === 0;
}

export async function sha256(data: Uint8Array): Promise<Bytes> {
  return new Uint8Array(await subtle().digest("SHA-256", data.slice()));
}

// ───────────── pairing ─────────────

export interface PairLink {
  pairId: string;
  desktopPub: Bytes;
  secret: Bytes;
}

/** The QR's fragment, `#<pair id>.<desktop key>.<secret>`; it never reaches the server. */
export function parsePairFragment(fragment: string): PairLink | null {
  const parts = fragment.replace(/^#/, "").split(".");
  if (parts.length !== 3 || !/^[0-9a-f]{32}$/.test(parts[0])) return null;
  try {
    const desktopPub = unb64u(parts[1]);
    const secret = unb64u(parts[2]);
    if (desktopPub.length !== 65 || desktopPub[0] !== 4 || secret.length !== 32) return null;
    return { pairId: parts[0], desktopPub, secret };
  } catch {
    return null;
  }
}

/** The phone's long-lived ECDH key: K reaches it under this key after a rotation. */
export async function generateDeviceKey(): Promise<CryptoKeyPair> {
  return (await subtle().generateKey({ name: "ECDH", namedCurve: "P-256" }, false, ["deriveBits"])) as CryptoKeyPair;
}

export async function rawPublic(key: CryptoKey): Promise<Bytes> {
  return new Uint8Array(await subtle().exportKey("raw", key));
}

// ───────────── persistent session: proof of the phone's key ─────────────

/** The phone's proof key: ECDSA P-256, private half non-extractable. Every refresh of the
 *  session is signed by it, so the refresh token kept in IndexedDB is useless alone. */
export async function generateProofKey(): Promise<CryptoKeyPair> {
  return (await subtle().generateKey({ name: "ECDSA", namedCurve: "P-256" }, false, ["sign", "verify"])) as CryptoKeyPair;
}

const REFRESH_DOMAIN = enc.encode("TekConnect refresh v1\0");

/** `"TekConnect refresh v1\0" ‖ origin ‖ 0x00 ‖ SHA-256(refresh token) ‖ ts (u64 BE) ‖ nonce (16)`,
 *  as the server (`server/src/crypto.rs`) rebuilds it. */
export async function refreshMessage(origin: string, refreshToken: string, ts: number, nonce: Uint8Array): Promise<Bytes> {
  if (nonce.length !== 16) throw new CryptoError("bad_nonce", "Nonce invalide.");
  return concat(REFRESH_DOMAIN, enc.encode(origin), new Uint8Array([0]), await sha256(enc.encode(refreshToken)), u64(ts), nonce);
}

/** ECDSA P-256 / SHA-256; WebCrypto gives `r ‖ s` (64 bytes), the format the server reads. */
export async function signProof(key: CryptoKey, msg: Uint8Array): Promise<Bytes> {
  return new Uint8Array(await subtle().sign({ name: "ECDSA", hash: "SHA-256" }, key, msg.slice()));
}

export function offerMessage(pairId: string, phonePub: Uint8Array): Bytes {
  return concat(enc.encode("tekboard-pair-offer-v1"), enc.encode(pairId), phonePub);
}

export async function offerMac(secret: Uint8Array, msg: Uint8Array): Promise<Bytes> {
  const k = await subtle().importKey("raw", secret.slice(), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return new Uint8Array(await subtle().sign("HMAC", k, msg.slice()));
}

/** First 4 bytes of SHA-256(desktop key ‖ phone key), big-endian, modulo 10⁶, 6 digits. */
export async function pairingCode(desktopPub: Uint8Array, phonePub: Uint8Array): Promise<string> {
  const h = await sha256(concat(desktopPub, phonePub));
  const n = new DataView(h.buffer).getUint32(0) % 1_000_000;
  return String(n).padStart(6, "0");
}

async function ecdh(priv: CryptoKey, peer: Uint8Array): Promise<Bytes> {
  const pub = await subtle().importKey("raw", peer.slice(), { name: "ECDH", namedCurve: "P-256" }, false, []);
  return new Uint8Array(await subtle().deriveBits({ name: "ECDH", public: pub }, priv, 256));
}

async function hkdfAesKey(shared: Uint8Array, salt: Uint8Array, info: Uint8Array, usages: KeyUsage[]): Promise<CryptoKey> {
  const base = await subtle().importKey("raw", shared.slice(), "HKDF", false, ["deriveKey"]);
  return subtle().deriveKey({ name: "HKDF", hash: "SHA-256", salt: salt.slice(), info: info.slice() }, base, { name: "AES-GCM", length: 256 }, false, usages);
}

/** W: ECDH (phone key × QR key), HKDF-SHA256, salt = pair id, info = "tekboard-pair-v1" ‖ QR key ‖ phone key. */
export async function pairingKey(priv: CryptoKey, phonePub: Uint8Array, link: PairLink): Promise<CryptoKey> {
  const shared = await ecdh(priv, link.desktopPub);
  return hkdfAesKey(shared, enc.encode(link.pairId), concat(enc.encode("tekboard-pair-v1"), link.desktopPub, phonePub), ["decrypt", "unwrapKey"]);
}

export interface Envelope {
  epoch: number;
  k: CryptoKey;
  accountFp: Bytes;
  signer: Bytes;
  signerDevice: string;
}

const PAIR_KEY_DOMAIN = enc.encode("tekboard-pair-key-v1\0");
const PAIR_META_DOMAIN = enc.encode("tekboard-pair-meta-v1\0");

/** `TKP1` ‖ epoch ‖ nonce ‖ GCM_W(K) ‖ nonce ‖ GCM_W(fingerprint ‖ signer ‖ signer's device). */
export async function openPairEnvelope(w: CryptoKey, blob: Uint8Array): Promise<Envelope> {
  if (blob.length !== 180 || !equal(blob.subarray(0, 4), enc.encode("TKP1"))) throw new CryptoError("bad_envelope", "Enveloppe d'association illisible.");
  const e = blob.slice(4, 12);
  try {
    const k = await subtle().unwrapKey("raw", blob.slice(24, 72), w, { name: "AES-GCM", iv: blob.slice(12, 24), additionalData: concat(PAIR_KEY_DOMAIN, e) }, { name: "AES-GCM" }, false, ["decrypt"]);
    const meta = new Uint8Array(await subtle().decrypt({ name: "AES-GCM", iv: blob.slice(72, 84), additionalData: concat(PAIR_META_DOMAIN, e) }, w, blob.slice(84)));
    return { epoch: readU64(blob, 4), k, accountFp: meta.slice(0, 32), signer: meta.slice(32, 64), signerDevice: hex(meta.subarray(64, 80)) };
  } catch {
    throw new CryptoError("bad_envelope", "Enveloppe d'association altérée ou destinée à un autre appareil.");
  }
}

// ───────────── sync copies ─────────────

export function syncAad(category: string, version: number): Bytes {
  return concat(enc.encode("tekboard-sync-v1\0"), enc.encode(category), new Uint8Array([0]), u64(version));
}

/** `TKS1` ‖ nonce (12) ‖ AES-256-GCM under K; the AAD binds the category and the version. */
export async function openSync(k: CryptoKey, category: string, version: number, blob: Uint8Array): Promise<Bytes> {
  if (blob.length < 32 || !equal(blob.subarray(0, 4), enc.encode("TKS1"))) throw new CryptoError("bad_blob", "Copie illisible.");
  try {
    return new Uint8Array(await subtle().decrypt({ name: "AES-GCM", iv: blob.slice(4, 16), additionalData: syncAad(category, version) }, k, blob.slice(16)));
  } catch {
    throw new CryptoError("bad_blob", "Copie altérée ou chiffrée avec une autre clé.");
  }
}

/** A version older than one already seen is a server serving an old copy: refused. */
export function checkNotRolledBack(category: string, received: number, lastSeen: number): void {
  if (received < lastSeen) throw new CryptoError("rollback", `Le serveur a renvoyé une ancienne version de « ${category} » (${received} < ${lastSeen}). Elle est refusée.`);
}

// ───────────── the device log ─────────────

export interface LogEntry {
  seq: number;
  prev: string;
  op: string;
  device_id: string;
  kind: string;
  enc_pub?: string;
  sign_pub?: string;
  signer: string;
  sig: string;
}

export interface LogDevice {
  kind: "desktop" | "mobile";
  encPub: Bytes;
  signPub: string | null;
  addedBy: string;
  vouched: boolean;
  active: boolean;
}

export interface LogView {
  devices: Map<string, LogDevice>;
  /** base64url Ed25519 keys whose signatures count. */
  signers: Set<string>;
  rejected: string[];
  head: { seq: number; hash: string } | null;
}

const OPS: Record<string, number> = { add: 1, revoke: 2, vouch: 3 };
const KINDS: Record<string, number> = { desktop: 1, mobile: 2 };

function fixed(s: string | undefined, n: number): Bytes | null {
  if (s === undefined) return null;
  const b = unb64u(s);
  if (b.length !== n) throw new CryptoError("devlog_invalid", "Journal des appareils illisible : refusé.");
  return b;
}

function logMessage(e: LogEntry, prev: Uint8Array, encPub: Uint8Array | null, signPub: Uint8Array | null, signer: Uint8Array): Bytes {
  return concat(
    enc.encode("tekboard-devlog-v1\0"),
    u64(e.seq),
    prev,
    new Uint8Array([OPS[e.op]]),
    unhex(e.device_id),
    new Uint8Array([KINDS[e.kind]]),
    encPub ?? new Uint8Array(65),
    signPub ?? new Uint8Array(32),
    signer,
  );
}

async function ed25519Verify(pub: Uint8Array, sig: Uint8Array, msg: Uint8Array): Promise<boolean> {
  try {
    const k = await subtle().importKey("raw", pub.slice(), { name: "Ed25519" }, false, ["verify"]);
    return await subtle().verify({ name: "Ed25519" }, k, sig.slice(), msg.slice());
  } catch {
    return false;
  }
}

/** Same rules as the desktop (devlog.rs): root = the account key adding itself; a desktop
 *  signs once it countersigned the one that added it; anything else is ignored and listed. */
export async function verifyLog(entries: LogEntry[], accountFp: Uint8Array, lastSeen: { seq: number; hash: string } | null): Promise<LogView> {
  const view: LogView = { devices: new Map(), signers: new Set(), rejected: [], head: null };
  let prevHash: Uint8Array = new Uint8Array(32);
  const hashes: string[] = [];
  for (let i = 0; i < entries.length; i++) {
    const e = entries[i];
    if (!Object.hasOwn(OPS, e.op) || !Object.hasOwn(KINDS, e.kind) || !/^[0-9a-f]{32}$/.test(e.device_id)) throw new CryptoError("devlog_invalid", "Journal des appareils illisible : refusé.");
    const prev = fixed(e.prev, 32)!;
    const encPub = fixed(e.enc_pub, 65);
    const signPub = fixed(e.sign_pub, 32);
    const signer = fixed(e.signer, 32)!;
    const sig = fixed(e.sig, 64)!;
    if (encPub && encPub[0] !== 4) throw new CryptoError("devlog_invalid", "Journal des appareils illisible : refusé.");
    if (e.seq !== i || !equal(prev, prevHash)) throw new CryptoError("devlog_broken", "Journal des appareils falsifié (chaîne rompue) : refusé.");
    const msg = logMessage(e, prev, encPub, signPub, signer);
    prevHash = await sha256(concat(msg, sig));
    hashes.push(hex(prevHash));
    const sigOk = await ed25519Verify(signer, sig, msg);
    const signerB64 = b64u(signer);
    if (i === 0) {
      const rootOk = sigOk && e.op === "add" && e.kind === "desktop" && !!signPub && equal(signPub, signer) && equal(await sha256(signer), accountFp) && !!encPub;
      if (!rootOk) throw new CryptoError("devlog_root", "Le journal des appareils ne part pas de la clé de ton compte : refusé.");
      view.signers.add(signerB64);
      view.devices.set(e.device_id, { kind: "desktop", encPub: encPub!, signPub: signerB64, addedBy: signerB64, vouched: true, active: true });
      continue;
    }
    const reject = (why: string) => view.rejected.push(`${i}: ${why}`);
    if (!sigOk) {
      reject("signature invalide");
      continue;
    }
    const pendingDesktop = [...view.devices.values()].some((d) => d.active && d.signPub === signerB64 && !d.vouched);
    if (e.op === "vouch" ? !pendingDesktop : !view.signers.has(signerB64)) {
      reject("signé par une clé inconnue");
      continue;
    }
    if (e.op === "add") {
      if (!encPub || view.devices.has(e.device_id) || (e.kind === "desktop") !== !!signPub) {
        reject("ajout en double ou incomplet");
        continue;
      }
      view.devices.set(e.device_id, { kind: e.kind as "desktop" | "mobile", encPub, signPub: signPub ? b64u(signPub) : null, addedBy: signerB64, vouched: false, active: true });
    } else if (e.op === "revoke") {
      const d = view.devices.get(e.device_id);
      if (!d || !d.active) {
        reject("révocation d'un appareil inconnu");
        continue;
      }
      d.active = false;
      if (d.signPub) view.signers.delete(d.signPub);
    } else {
      const target = view.devices.get(e.device_id);
      const targetOk = !!target && target.active && !!target.signPub && !!signPub && target.signPub === b64u(signPub);
      const me = [...view.devices.values()].find((d) => d.active && d.signPub === signerB64 && !d.vouched);
      if (me && targetOk && me.addedBy === b64u(signPub!)) {
        me.vouched = true;
        view.signers.add(signerB64);
      } else reject("contre-signature sans objet");
    }
  }
  if (lastSeen && hashes[lastSeen.seq] !== lastSeen.hash) throw new CryptoError("devlog_rollback", "Le serveur a renvoyé un journal des appareils plus ancien ou réécrit : refusé.");
  view.head = hashes.length ? { seq: hashes.length - 1, hash: hashes[hashes.length - 1] } : null;
  return view;
}

// ───────────── K after a rotation (TKW2) ─────────────

/** `TKW2` ‖ epoch ‖ device id ‖ ephemeral key (65) ‖ nonce ‖ GCM(K) ‖ signer ‖ signature.
 *  Opened only if signed by a desktop the log trusts, for this device. */
export async function openRotation(priv: CryptoKey, ownPub: Uint8Array, deviceId: string, blob: Uint8Array, trusted: (signer: string) => boolean): Promise<{ epoch: number; k: CryptoKey }> {
  if (blob.length !== 249 || !equal(blob.subarray(0, 4), enc.encode("TKW2"))) throw new CryptoError("bad_wrap", "Clé enveloppée illisible.");
  const signer = blob.slice(153, 185);
  const ok = await ed25519Verify(signer, blob.slice(185), concat(enc.encode("tekboard-wrap-v2-sig\0"), blob.subarray(0, 185)));
  if (!ok) throw new CryptoError("bad_wrap", "Clé enveloppée mal signée : refusée.");
  if (!trusted(b64u(signer))) throw new CryptoError("untrusted_wrap", "Cette clé a été envoyée par un appareil absent de ton journal : refusée.");
  const id = unhex(deviceId);
  if (!equal(blob.subarray(12, 28), id)) throw new CryptoError("bad_wrap", "Cette clé était destinée à un autre appareil.");
  const ephPub = blob.slice(28, 93);
  const w = await hkdfAesKey(await ecdh(priv, ephPub), id, concat(enc.encode("tekboard-wrap-v2"), ephPub, ownPub), ["unwrapKey"]);
  const aad = concat(enc.encode("tekboard-wrap-v2\0"), blob.subarray(4, 12), id);
  try {
    const k = await subtle().unwrapKey("raw", blob.slice(105, 153), w, { name: "AES-GCM", iv: blob.slice(93, 105), additionalData: aad }, { name: "AES-GCM" }, false, ["decrypt"]);
    return { epoch: readU64(blob, 4), k };
  } catch {
    throw new CryptoError("bad_wrap", "Clé enveloppée altérée.");
  }
}

/** Reads the kind and the epoch of a wrapped key without opening it. */
export function wrappedInfo(blob: Uint8Array): { kind: "pair" | "rotation" | null; epoch: number } {
  const magic = new TextDecoder().decode(blob.subarray(0, 4));
  const kind = magic === "TKP1" ? "pair" : magic === "TKW2" ? "rotation" : null;
  return { kind, epoch: blob.length >= 12 ? readU64(blob, 4) : 0 };
}
