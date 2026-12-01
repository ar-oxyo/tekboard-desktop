//! Randomness, ids, tokens and signatures. Only proven crates: `getrandom`, `sha2`,
//! `subtle`, `ed25519-dalek`. Nothing here invents a primitive.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use ed25519_dalek::{Signature, VerifyingKey};
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

/// Prefix of every session token, so secret scanners and `log::redact` recognise it.
pub const TOKEN_PREFIX: &str = "tkc_";
/// Domain separation for the login signature.
pub const AUTH_DOMAIN: &[u8] = b"TekConnect auth v1\0";

/// Bytes from the OS generator. A failure is fatal: never a zero or weak token.
pub fn random_bytes<const N: usize>() -> [u8; N] {
    let mut b = [0u8; N];
    getrandom::fill(&mut b).expect("OS randomness unavailable");
    b
}

/// A random 128-bit id, 32 lowercase hex characters.
pub fn new_id() -> String {
    hex::encode(random_bytes::<16>())
}

pub fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

/// A new session token and the hash that is stored. The token itself is never stored.
pub fn new_token() -> (String, [u8; 32]) {
    let token = format!("{TOKEN_PREFIX}{}", b64(&random_bytes::<32>()));
    let hash = sha256(token.as_bytes());
    (token, hash)
}

/// Shape check before hashing: `tkc_` + 43 base64url characters.
pub fn is_token(s: &str) -> bool {
    s.strip_prefix(TOKEN_PREFIX).is_some_and(|rest| {
        rest.len() == 43 && rest.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    })
}

pub fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.ct_eq(b).into()
}

pub fn b64(data: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(data)
}

pub fn unb64(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.as_bytes()).ok()
}

/// Public fingerprint of an account key: hex SHA-256.
pub fn fingerprint(pubkey: &[u8]) -> String {
    hex::encode(sha256(pubkey))
}

/// An Ed25519 public key, refusing malformed and weak (small-order) keys.
pub fn parse_pubkey(bytes: &[u8]) -> Option<VerifyingKey> {
    let arr: [u8; 32] = bytes.try_into().ok()?;
    let key = VerifyingKey::from_bytes(&arr).ok()?;
    (!key.is_weak()).then_some(key)
}

/// The exact bytes a client signs to log in. The server origin is bound in, so a
/// signature collected by another server is useless here.
pub fn auth_message(origin: &str, challenge_id: &[u8; 16], nonce: &[u8; 32], pubkey: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(AUTH_DOMAIN.len() + origin.len() + 1 + 16 + 32 + 32);
    m.extend_from_slice(AUTH_DOMAIN);
    m.extend_from_slice(origin.as_bytes());
    m.push(0);
    m.extend_from_slice(challenge_id);
    m.extend_from_slice(nonce);
    m.extend_from_slice(pubkey);
    m
}

/// Domain separation for the recovery signature.
pub const RECOVER_DOMAIN: &[u8] = b"TekConnect recover v1\0";

/// The exact bytes signed by both the recovery key and the new device key to replace a
/// lost desktop key. The new key is bound in, so the recovery signature cannot be
/// replayed for another key, and the device signature proves the new key is held.
pub fn recover_message(origin: &str, challenge_id: &[u8; 16], nonce: &[u8; 32], recovery: &[u8; 32], new_key: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(RECOVER_DOMAIN.len() + origin.len() + 1 + 16 + 32 + 64);
    m.extend_from_slice(RECOVER_DOMAIN);
    m.extend_from_slice(origin.as_bytes());
    m.push(0);
    m.extend_from_slice(challenge_id);
    m.extend_from_slice(nonce);
    m.extend_from_slice(recovery);
    m.extend_from_slice(new_key);
    m
}

/// Strict verification (no malleable signatures, no weak keys).
pub fn verify(key: &VerifyingKey, msg: &[u8], sig: &[u8]) -> bool {
    match Signature::from_slice(sig) {
        Ok(sig) => key.verify_strict(msg, &sig).is_ok(),
        Err(_) => false,
    }
}

// ---- phone sessions: refresh token bound to a non-extractable key ----

/// Refresh tokens of a phone: `tkr_` + 32 random bytes, never valid as a bearer token.
pub const REFRESH_PREFIX: &str = "tkr_";
pub const REFRESH_DOMAIN: &[u8] = b"TekConnect refresh v1\0";

pub fn new_refresh_token() -> (String, [u8; 32]) {
    let token = format!("{REFRESH_PREFIX}{}", b64(&random_bytes::<32>()));
    let hash = sha256(token.as_bytes());
    (token, hash)
}

pub fn is_refresh_token(s: &str) -> bool {
    s.strip_prefix(REFRESH_PREFIX).is_some_and(|rest| {
        rest.len() == 43 && rest.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_')
    })
}

/// What the phone signs to refresh: `"TekConnect refresh v1\0" ‖ origin ‖ 0x00 ‖
/// SHA-256(refresh token) ‖ timestamp (u64 big-endian, seconds) ‖ nonce (16 bytes)`.
/// Bound to the server, to this very token, to a time window and to a single use.
pub fn refresh_message(origin: &str, token_hash: &[u8; 32], ts: u64, nonce: &[u8; 16]) -> Vec<u8> {
    let mut m = Vec::with_capacity(REFRESH_DOMAIN.len() + origin.len() + 1 + 32 + 8 + 16);
    m.extend_from_slice(REFRESH_DOMAIN);
    m.extend_from_slice(origin.as_bytes());
    m.push(0);
    m.extend_from_slice(token_hash);
    m.extend_from_slice(&ts.to_be_bytes());
    m.extend_from_slice(nonce);
    m
}

/// A P-256 public key as WebCrypto exports it (raw, uncompressed, 65 bytes), checked to be
/// a point of the curve (RustCrypto `p256`).
pub fn parse_proof_key(raw: &[u8]) -> Option<p256::ecdsa::VerifyingKey> {
    if raw.len() != 65 || raw[0] != 0x04 {
        return None;
    }
    p256::ecdsa::VerifyingKey::from_sec1_bytes(raw).ok()
}

/// ECDSA P-256 with SHA-256 over `msg`; `sig` is `r ‖ s` (64 bytes, WebCrypto's format).
/// Replay is stopped by the single-use nonce, not by the signature bytes, so the
/// malleability of ECDSA (high or low `s`) does not matter here.
pub fn verify_proof(key: &p256::ecdsa::VerifyingKey, msg: &[u8], sig: &[u8]) -> bool {
    use p256::ecdsa::signature::Verifier;
    match p256::ecdsa::Signature::from_slice(sig) {
        Ok(sig) => key.verify(msg, &sig).is_ok(),
        Err(_) => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn refresh_proofs_verify_only_for_the_right_key_and_message() {
        use p256::ecdsa::{signature::Signer as _, Signature as PSig, SigningKey as PKey};
        let k = PKey::from_slice(&random_bytes::<32>()).unwrap();
        let raw = k.verifying_key().to_encoded_point(false);
        let vk = parse_proof_key(raw.as_bytes()).unwrap();
        let (t, h) = new_refresh_token();
        assert!(is_refresh_token(&t) && !is_token(&t));
        let msg = refresh_message("https://tek.example.org", &h, 1_790_000_000, &[7; 16]);
        let sig: PSig = k.sign(&msg);
        assert!(verify_proof(&vk, &msg, &sig.to_bytes()));
        let other = refresh_message("https://tek.example.org", &h, 1_790_000_001, &[7; 16]);
        assert!(!verify_proof(&vk, &other, &sig.to_bytes()));
        let k2 = PKey::from_slice(&random_bytes::<32>()).unwrap();
        assert!(!verify_proof(&vk, &msg, &PSig::to_bytes(&k2.sign(&msg))));
        assert!(!verify_proof(&vk, &msg, &[0; 64]));
        assert!(parse_proof_key(&[4; 65]).is_none(), "not a point of the curve");
        assert!(parse_proof_key(&raw.as_bytes()[..64]).is_none());
    }

    /// The phone's format, from the vectors the desktop writes for the PWA
    /// (`mobile/src/vectors.json`): same message, and its signature verifies here.
    #[test]
    fn refresh_proof_matches_the_phone_vectors() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mobile/src/vectors.json");
        let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        let r = &v["refresh"];
        let token = r["token"].as_str().unwrap();
        let nonce: [u8; 16] = unb64(r["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
        let msg = refresh_message(r["origin"].as_str().unwrap(), &sha256(token.as_bytes()), r["ts"].as_u64().unwrap(), &nonce);
        assert_eq!(b64(&msg), r["message"].as_str().unwrap());
        let key = parse_proof_key(&unb64(r["proofPub"].as_str().unwrap()).unwrap()).unwrap();
        assert!(verify_proof(&key, &msg, &unb64(r["signature"].as_str().unwrap()).unwrap()));
        assert!(is_refresh_token(token));
    }

    #[test]
    fn tokens_are_random_and_hashed() {
        let (a, ha) = new_token();
        let (b, hb) = new_token();
        assert_ne!(a, b);
        assert_ne!(ha, hb);
        assert!(is_token(&a));
        assert_eq!(sha256(a.as_bytes()), ha);
        assert!(!is_token("tkc_short"));
        assert!(!is_token(&a.replace("tkc_", "xyz_")));
    }

    #[test]
    fn ids_are_128_bit_hex() {
        let id = new_id();
        assert!(is_id(&id));
        assert!(!is_id("0123"));
        assert!(!is_id(&id.to_uppercase()));
    }

    #[test]
    fn signature_round_trip_and_origin_binding() {
        let sk = SigningKey::from_bytes(&random_bytes::<32>());
        let pk = sk.verifying_key();
        let (cid, nonce) = (random_bytes::<16>(), random_bytes::<32>());
        let msg = auth_message("https://a.example", &cid, &nonce, pk.as_bytes());
        let sig = sk.sign(&msg).to_bytes();
        assert!(verify(&pk, &msg, &sig));
        let other = auth_message("https://b.example", &cid, &nonce, pk.as_bytes());
        assert!(!verify(&pk, &other, &sig));
        assert!(!verify(&pk, &msg, &sig[..63]));
    }

    #[test]
    fn recovery_signature_is_bound_to_the_new_key_and_separated_from_login() {
        let rec = SigningKey::from_bytes(&random_bytes::<32>());
        let (cid, nonce) = (random_bytes::<16>(), random_bytes::<32>());
        let (k1, k2) = (random_bytes::<32>(), random_bytes::<32>());
        let msg = recover_message("https://a.example", &cid, &nonce, rec.verifying_key().as_bytes(), &k1);
        let sig = rec.sign(&msg).to_bytes();
        assert!(verify(&rec.verifying_key(), &msg, &sig));
        let other = recover_message("https://a.example", &cid, &nonce, rec.verifying_key().as_bytes(), &k2);
        assert!(!verify(&rec.verifying_key(), &other, &sig));
        let login = auth_message("https://a.example", &cid, &nonce, rec.verifying_key().as_bytes());
        assert!(!verify(&rec.verifying_key(), &login, &sig));
    }

    #[test]
    fn weak_keys_are_refused() {
        // The identity point (small order).
        let mut identity = [0u8; 32];
        identity[0] = 1;
        assert!(parse_pubkey(&identity).is_none());
        assert!(parse_pubkey(&[0u8; 31]).is_none());
    }
}
