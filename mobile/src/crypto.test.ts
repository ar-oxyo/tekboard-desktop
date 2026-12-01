// The phone's crypto against vectors produced by the desktop's Rust code
// (src-tauri/src/cloud/vectors.rs): same MAC, same code, same keys, same plaintexts.
import { describe, expect, it } from "vitest";
import {
  b64u,
  checkNotRolledBack,
  CryptoError,
  generateDeviceKey,
  generateProofKey,
  hex,
  offerMac,
  offerMessage,
  openPairEnvelope,
  openRotation,
  openSync,
  pairingCode,
  pairingKey,
  refreshMessage,
  signProof,
  parsePairFragment,
  rawPublic,
  syncAad,
  unb64u,
  unhex,
  verifyLog,
  wrappedInfo,
  type LogEntry,
} from "./crypto";
import v from "./vectors.json";

const subtle = globalThis.crypto.subtle;
const importPriv = (jwk: JsonWebKey) => subtle.importKey("jwk", jwk, { name: "ECDH", namedCurve: "P-256" }, false, ["deriveBits"]);
const importK = (raw: string) => subtle.importKey("raw", unb64u(raw), "AES-GCM", false, ["encrypt", "decrypt"]);
const fp = (h: string) => unhex(h);

async function sealWith(k: CryptoKey, cat: string, version: number, text: string): Promise<Uint8Array> {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = new Uint8Array(await subtle.encrypt({ name: "AES-GCM", iv, additionalData: syncAad(cat, version) }, k, new TextEncoder().encode(text)));
  const out = new Uint8Array(16 + ct.length);
  out.set(new TextEncoder().encode("TKS1"));
  out.set(iv, 4);
  out.set(ct, 16);
  return out;
}

describe("pairing", () => {
  const p = v.pairing;

  it("reads the QR fragment and nothing malformed", () => {
    const link = parsePairFragment(p.link.split("#")[1])!;
    expect(link.pairId).toBe(p.pairId);
    expect(b64u(link.desktopPub)).toBe(p.desktopPub);
    expect(b64u(link.secret)).toBe(p.secret);
    expect(parsePairFragment("#abc.def.ghi")).toBeNull();
    expect(parsePairFragment(`#${p.pairId}.${p.desktopPub}`)).toBeNull();
    expect(parsePairFragment(`#${p.pairId}.${p.secret}.${p.secret}`)).toBeNull(); // 32 bytes is not a P-256 point
  });

  it("computes the same offer MAC and 6-digit code as the desktop", async () => {
    const phonePub = unb64u(p.phonePub);
    expect(b64u(await offerMac(unb64u(p.secret), offerMessage(p.pairId, phonePub)))).toBe(p.offerMac);
    expect(await pairingCode(unb64u(p.desktopPub), phonePub)).toBe(p.code);
  });

  it("derives W and opens the envelope: K, the account fingerprint, the desktop that paired", async () => {
    const priv = await importPriv(p.phoneJwk);
    const link = parsePairFragment(p.link.split("#")[1])!;
    const w = await pairingKey(priv, unb64u(p.phonePub), link);
    const env = await openPairEnvelope(w, unb64u(p.envelope));
    expect(env.epoch).toBe(p.epoch);
    expect(hex(env.accountFp)).toBe(p.accountFp);
    expect(b64u(env.signer)).toBe(p.signer);
    expect(env.signerDevice).toBe(p.signerDevice);
    expect(env.k.extractable).toBe(false);
    // K opens what the desktop sealed with it.
    const plain = await openSync(env.k, v.sync.category, v.sync.version, unb64u(v.sync.blob));
    expect(new TextDecoder().decode(plain)).toBe(v.sync.plaintext);
  });

  it("refuses a tampered envelope or another pairing", async () => {
    const priv = await importPriv(p.phoneJwk);
    const link = parsePairFragment(p.link.split("#")[1])!;
    const w = await pairingKey(priv, unb64u(p.phonePub), link);
    for (const i of [6, 30, 100, 170]) {
      const t = unb64u(p.envelope);
      t[i] ^= 1;
      await expect(openPairEnvelope(w, t)).rejects.toThrow(CryptoError);
    }
    const other = await pairingKey(priv, unb64u(p.phonePub), { ...link, pairId: "ffffffffffffffffffffffffffffffff" });
    await expect(openPairEnvelope(other, unb64u(p.envelope))).rejects.toThrow(CryptoError);
  });

  it("generates a device key whose private half cannot be exported", async () => {
    const pair = await generateDeviceKey();
    expect(pair.privateKey.extractable).toBe(false);
    expect((await rawPublic(pair.publicKey)).length).toBe(65);
    await expect(subtle.exportKey("jwk", pair.privateKey)).rejects.toBeTruthy();
  });
});

describe("sync copies", () => {
  it("binds the category and the version, and refuses rollback", async () => {
    const k = await importK(v.pairing.k);
    const blob = unb64u(v.sync.blob);
    await expect(openSync(k, "agenda", v.sync.version, blob)).rejects.toThrow(CryptoError);
    await expect(openSync(k, v.sync.category, v.sync.version + 1, blob)).rejects.toThrow(CryptoError);
    const mine = await sealWith(k, "agenda", 2, "{}");
    expect(new TextDecoder().decode(await openSync(k, "agenda", 2, mine))).toBe("{}");
    expect(() => checkNotRolledBack("agenda", 4, 5)).toThrow(/ancienne version/);
    expect(() => checkNotRolledBack("agenda", 5, 5)).not.toThrow();
  });
});

describe("device log", () => {
  const d = v.devlog;
  const entries = d.entries as LogEntry[];

  it("trusts exactly what the desktop trusts", async () => {
    const view = await verifyLog(entries, fp(d.accountFp), null);
    expect(view.rejected).toEqual([]);
    expect([...view.devices.entries()].filter(([, x]) => x.active).map(([id]) => id).sort()).toEqual([...d.trusted].sort());
    expect([...view.signers].sort()).toEqual([...d.signers].sort());
    expect(view.head?.hash).toBe(d.head);
  });

  it("ignores an entry injected by the server and reports it", async () => {
    const view = await verifyLog([...entries, d.forged as LogEntry], fp(d.accountFp), null);
    expect(view.devices.has((d.forged as LogEntry).device_id)).toBe(false);
    expect(view.rejected.length).toBe(1);
  });

  it("refuses another account, a broken chain and a shortened log", async () => {
    await expect(verifyLog(entries, new Uint8Array(32), null)).rejects.toMatchObject({ code: "devlog_root" });
    await expect(verifyLog([entries[0], ...entries.slice(2)], fp(d.accountFp), null)).rejects.toMatchObject({ code: "devlog_broken" });
    const head = (await verifyLog(entries, fp(d.accountFp), null)).head!;
    await expect(verifyLog(entries.slice(0, 3), fp(d.accountFp), head)).rejects.toMatchObject({ code: "devlog_rollback" });
  });
});

describe("rotation", () => {
  const r = v.rotation;

  it("opens K sent by a trusted desktop, for this device only", async () => {
    const view = await verifyLog(v.devlog.entries as LogEntry[], fp(v.devlog.accountFp), null);
    const priv = await importPriv(r.phoneJwk);
    const pub = concat65(r.phoneJwk);
    const blob = unb64u(r.wrapped);
    expect(wrappedInfo(blob)).toEqual({ kind: "rotation", epoch: r.epoch });
    const { epoch, k } = await openRotation(priv, pub, r.deviceId, blob, (s) => view.signers.has(s));
    expect(epoch).toBe(r.epoch);
    expect(k.extractable).toBe(false);
    // Same K as the desktop's: it opens a copy sealed with the vector's K.
    const theirs = await sealWith(await importK(r.k), "tasks", 9, "ok");
    expect(new TextDecoder().decode(await openSync(k, "tasks", 9, theirs))).toBe("ok");
    await expect(openRotation(priv, pub, "00".repeat(16), blob, () => true)).rejects.toThrow(CryptoError);
  });

  it("refuses K signed by a key the log does not trust", async () => {
    const view = await verifyLog(v.devlog.entries as LogEntry[], fp(v.devlog.accountFp), null);
    const priv = await importPriv(r.phoneJwk);
    await expect(openRotation(priv, concat65(r.phoneJwk), r.deviceId, unb64u(r.rogue), (s) => view.signers.has(s))).rejects.toMatchObject({ code: "untrusted_wrap" });
  });
});

function concat65(jwk: { x: string; y: string }): Uint8Array {
  const out = new Uint8Array(65);
  out[0] = 4;
  out.set(unb64u(jwk.x), 1);
  out.set(unb64u(jwk.y), 33);
  return out;
}

describe("persistent session", () => {
  const r = v.refresh;
  it("builds the same refresh message as the desktop and the server", async () => {
    const msg = await refreshMessage(r.origin, r.token, r.ts, unb64u(r.nonce));
    expect(b64u(msg)).toBe(r.message);
  });

  it("reads a P-256 signature in the server's format (r ‖ s), and signs in it", async () => {
    const pub = await crypto.subtle.importKey("raw", unb64u(r.proofPub), { name: "ECDSA", namedCurve: "P-256" }, false, ["verify"]);
    const msg = unb64u(r.message);
    expect(await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, pub, unb64u(r.signature), msg)).toBe(true);
    msg[msg.length - 1] ^= 1;
    expect(await crypto.subtle.verify({ name: "ECDSA", hash: "SHA-256" }, pub, unb64u(r.signature), msg)).toBe(false);
    const mine = await generateProofKey();
    const sig = await signProof(mine.privateKey, unb64u(r.message));
    expect(sig).toHaveLength(64);
  });

  it("creates a proof key whose private half cannot be exported", async () => {
    const k = await generateProofKey();
    expect(k.privateKey.extractable).toBe(false);
    await expect(crypto.subtle.exportKey("pkcs8", k.privateKey)).rejects.toThrow();
    expect(await rawPublic(k.publicKey)).toHaveLength(65);
  });
});

describe("device log shape", () => {
  it("refuses an operation or a kind outside the list, even an inherited property name", async () => {
    const e = { ...(v.devlog.entries[1] as LogEntry) };
    for (const bad of [{ ...e, op: "constructor" }, { ...e, kind: "toString" }, { ...e, op: "delete" }]) {
      await expect(verifyLog([v.devlog.entries[0] as LogEntry, bad], unhex(v.devlog.accountFp), null)).rejects.toMatchObject({ code: "devlog_invalid" });
    }
  });
});
