//! The account's device log: append-only, each entry signed by a desktop of the account
//! (docs/alpha/TEKCONNECT.md, « Journal des appareils »).
//!
//! The server is not the judge here. The clients verify the chain from the account key
//! (whose fingerprint they hold out of band) and ignore anything that does not trace back
//! to it, so a server that injects a device gains nothing. The server only keeps the log
//! well formed: a valid signature by the calling desktop's own key, the next sequence
//! number, the hash of the previous entry, and never an edit or a deletion.

use serde::{Deserialize, Serialize};

use crate::crypto;

pub const DOMAIN: &[u8] = b"tekboard-devlog-v1\0";
/// Bound on entries per account (a device added, revoked, vouched for: a few each).
pub const MAX_ENTRIES: i64 = 2000;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LogEntry {
    pub seq: u64,
    /// SHA-256 of the previous entry (`message ‖ sig`), base64url; 32 zero bytes for the first.
    pub prev: String,
    /// `add`, `revoke` or `vouch`.
    pub op: String,
    pub device_id: String,
    /// `desktop` or `mobile`.
    pub kind: String,
    /// P-256 key the device receives K under (raw uncompressed, 65 bytes): `add` only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enc_pub: Option<String>,
    /// Ed25519 key of a desktop: `add` of a desktop, and `vouch`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_pub: Option<String>,
    /// Ed25519 key that signed this entry.
    pub signer: String,
    pub sig: String,
}

/// An entry checked for shape, with its raw fields.
pub struct Parsed {
    pub op: u8,
    pub device_id: [u8; 16],
    pub kind: u8,
    pub sign_pub: Option<[u8; 32]>,
    pub signer: [u8; 32],
    pub prev: [u8; 32],
    pub message: Vec<u8>,
    pub sig: [u8; 64],
}

pub const OP_ADD: u8 = 1;
pub const OP_REVOKE: u8 = 2;
pub const OP_VOUCH: u8 = 3;
pub const KIND_DESKTOP: u8 = 1;
pub const KIND_MOBILE: u8 = 2;

fn fixed<const N: usize>(s: &str) -> Option<[u8; N]> {
    crypto::unb64(s)?.try_into().ok()
}

/// The signed bytes: `DOMAIN` ‖ seq (u64 BE) ‖ prev (32) ‖ op (1) ‖ device id (16) ‖
/// kind (1) ‖ enc_pub (65, zeros if absent) ‖ sign_pub (32, zeros if absent) ‖ signer (32).
pub fn message(seq: u64, prev: &[u8; 32], op: u8, device_id: &[u8; 16], kind: u8, enc_pub: Option<&[u8; 65]>, sign_pub: Option<&[u8; 32]>, signer: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(DOMAIN.len() + 8 + 32 + 1 + 16 + 1 + 65 + 32 + 32);
    m.extend_from_slice(DOMAIN);
    m.extend_from_slice(&seq.to_be_bytes());
    m.extend_from_slice(prev);
    m.push(op);
    m.extend_from_slice(device_id);
    m.push(kind);
    m.extend_from_slice(enc_pub.map(|k| k.as_slice()).unwrap_or(&[0u8; 65]));
    m.extend_from_slice(sign_pub.map(|k| k.as_slice()).unwrap_or(&[0u8; 32]));
    m.extend_from_slice(signer);
    m
}

/// Hash that chains the log: SHA-256(message ‖ sig).
pub fn entry_hash(message: &[u8], sig: &[u8; 64]) -> [u8; 32] {
    crypto::sha256(&[message, sig.as_slice()].concat())
}

/// Shape and signature; `None` for anything malformed or wrongly signed.
pub fn parse(e: &LogEntry) -> Option<Parsed> {
    let op = match e.op.as_str() {
        "add" => OP_ADD,
        "revoke" => OP_REVOKE,
        "vouch" => OP_VOUCH,
        _ => return None,
    };
    let kind = match e.kind.as_str() {
        "desktop" => KIND_DESKTOP,
        "mobile" => KIND_MOBILE,
        _ => return None,
    };
    if !crypto::is_id(&e.device_id) {
        return None;
    }
    let device_id: [u8; 16] = hex::decode(&e.device_id).ok()?.try_into().ok()?;
    let prev: [u8; 32] = fixed(&e.prev)?;
    let enc_pub: Option<[u8; 65]> = match e.enc_pub.as_deref() {
        Some(s) => Some(fixed::<65>(s).filter(|k| k[0] == 4)?),
        None => None,
    };
    let sign_pub: Option<[u8; 32]> = match e.sign_pub.as_deref() {
        Some(s) => Some(crypto::parse_pubkey(&crypto::unb64(s)?)?.to_bytes()),
        None => None,
    };
    // Which fields each operation carries; nothing more.
    let shape_ok = match op {
        OP_ADD => enc_pub.is_some() && (sign_pub.is_some() == (kind == KIND_DESKTOP)),
        OP_REVOKE => enc_pub.is_none() && sign_pub.is_none(),
        _ => kind == KIND_DESKTOP && enc_pub.is_none() && sign_pub.is_some(),
    };
    if !shape_ok || e.seq >= MAX_ENTRIES as u64 {
        return None;
    }
    let signer_key = crypto::parse_pubkey(&crypto::unb64(&e.signer)?)?;
    let signer = signer_key.to_bytes();
    let sig: [u8; 64] = fixed(&e.sig)?;
    let msg = message(e.seq, &prev, op, &device_id, kind, enc_pub.as_ref(), sign_pub.as_ref(), &signer);
    if !crypto::verify(&signer_key, &msg, &sig) {
        return None;
    }
    Some(Parsed { op, device_id, kind, sign_pub, signer, prev, message: msg, sig })
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    fn signed(key: &SigningKey, seq: u64, prev: [u8; 32], op: &str, device_id: &str, kind: &str, enc: Option<[u8; 65]>, sign: Option<[u8; 32]>) -> LogEntry {
        let opb = match op { "add" => OP_ADD, "revoke" => OP_REVOKE, _ => OP_VOUCH };
        let kb = if kind == "desktop" { KIND_DESKTOP } else { KIND_MOBILE };
        let id: [u8; 16] = hex::decode(device_id).unwrap().try_into().unwrap();
        let signer = key.verifying_key().to_bytes();
        let msg = message(seq, &prev, opb, &id, kb, enc.as_ref(), sign.as_ref(), &signer);
        LogEntry {
            seq,
            prev: crypto::b64(&prev),
            op: op.into(),
            device_id: device_id.into(),
            kind: kind.into(),
            enc_pub: enc.map(|k| crypto::b64(&k)),
            sign_pub: sign.map(|k| crypto::b64(&k)),
            signer: crypto::b64(&signer),
            sig: crypto::b64(&key.sign(&msg).to_bytes()),
        }
    }

    #[test]
    fn shape_and_signature_are_checked() {
        let k = SigningKey::from_bytes(&[3u8; 32]);
        let enc = [4u8; 65];
        let id = "0123456789abcdef0123456789abcdef";
        let root = signed(&k, 0, [0; 32], "add", id, "desktop", Some(enc), Some(k.verifying_key().to_bytes()));
        let p = parse(&root).expect("well formed");
        assert_eq!(p.op, OP_ADD);
        let mut bad = root.clone();
        bad.seq = 1; // the signature covers the sequence number
        assert!(parse(&bad).is_none());
        let mut bad = root.clone();
        bad.sign_pub = None; // a desktop is added with its signing key
        assert!(parse(&bad).is_none());
        let phone = signed(&k, 1, entry_hash(&p.message, &p.sig), "add", id, "mobile", Some(enc), None);
        assert!(parse(&phone).is_some());
        let with_sign = signed(&k, 1, [0; 32], "add", id, "mobile", Some(enc), Some([9u8; 32]));
        assert!(parse(&with_sign).is_none(), "a phone has no signing key");
        let rev = signed(&k, 2, [0; 32], "revoke", id, "mobile", Some(enc), None);
        assert!(parse(&rev).is_none(), "a revocation carries no key");
        let mut odd = signed(&k, 2, [0; 32], "revoke", id, "mobile", None, None);
        odd.op = "delete".into();
        assert!(parse(&odd).is_none());
    }
}
