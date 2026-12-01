//! TKK1, the message key of a desktop (Lot 4), as far as the server checks it.
//!
//! A desktop publishes an HPKE P-256 public key signed with its own Ed25519 device key
//! (`devices.pubkey`) over:
//!
//! `"tekboard-msgkey-v1\0" ‖ account fingerprint (32) ‖ device_id (16) ‖ epoch (u64 BE) ‖
//! pub (65) ‖ not_after (i64 BE)`
//!
//! The server checks the signature with the key of the session's own device, so a session
//! cannot publish a key for another device. It is a belt, not the trust anchor: clients
//! verify the device log from the fingerprint they pinned and ignore anything else.

use serde::{Deserialize, Serialize};

use crate::crypto;

pub const DOMAIN: &[u8] = b"tekboard-msgkey-v1\0";
/// `not_after` is at most this far ahead: a 30-day rotation plus 15 days of overlap.
pub const MAX_LIFETIME: i64 = 45 * 24 * 3600;
/// Clock difference tolerated between the desktop and the server.
pub const CLOCK_SKEW: i64 = 600;
/// Epochs kept per device (the current one and those still needed for late messages).
pub const KEPT_PER_DEVICE: i64 = 3;

/// A TKK1 as `GET /v1/accounts/{id}/keys` returns it, and as stored (`msg_keys.body`).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct MsgKey {
    /// Hex, 32 characters.
    pub device_id: String,
    pub epoch: u64,
    /// SEC1 uncompressed P-256 point (65 bytes), base64url.
    #[serde(rename = "pub")]
    pub public: String,
    /// Unix seconds.
    pub not_after: i64,
    /// Ed25519 signature (64 bytes), base64url.
    pub sig: String,
}

/// The signed bytes.
pub fn message(account_fp: &[u8; 32], device_id: &[u8; 16], epoch: u64, public: &[u8; 65], not_after: i64) -> Vec<u8> {
    let mut m = Vec::with_capacity(DOMAIN.len() + 32 + 16 + 8 + 65 + 8);
    m.extend_from_slice(DOMAIN);
    m.extend_from_slice(account_fp);
    m.extend_from_slice(device_id);
    m.extend_from_slice(&epoch.to_be_bytes());
    m.extend_from_slice(public);
    m.extend_from_slice(&not_after.to_be_bytes());
    m
}

/// Checks a key published by the device whose Ed25519 key is `device_pubkey`, for the
/// account whose key is `account_pubkey`. The error is a short code for a 400.
pub fn check(k: &MsgKey, account_pubkey: &[u8], device_pubkey: &[u8], now: i64) -> Result<(), &'static str> {
    if k.epoch > i64::MAX as u64 {
        return Err("invalid_key");
    }
    let device_id: [u8; 16] = hex::decode(&k.device_id)
        .ok()
        .filter(|_| crypto::is_id(&k.device_id))
        .and_then(|v| v.try_into().ok())
        .ok_or("invalid_key")?;
    let public: [u8; 65] = crypto::unb64(&k.public).and_then(|v| v.try_into().ok()).ok_or("invalid_key")?;
    if public[0] != 4 || p256::PublicKey::from_sec1_bytes(&public).is_err() {
        return Err("invalid_key");
    }
    if k.not_after <= now || k.not_after > now + MAX_LIFETIME + CLOCK_SKEW {
        return Err("invalid_not_after");
    }
    let sig = crypto::unb64(&k.sig).filter(|s| s.len() == 64).ok_or("invalid_key")?;
    let signer = crypto::parse_pubkey(device_pubkey).ok_or("bad_signature")?;
    let fp = crypto::sha256(account_pubkey);
    if !crypto::verify(&signer, &message(&fp, &device_id, k.epoch, &public, k.not_after), &sig) {
        return Err("bad_signature");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    const NOW: i64 = 1_790_000_000;

    /// A valid P-256 point: the generator of the curve.
    fn point() -> [u8; 65] {
        let hex_g = "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c296\
                     4fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
        hex::decode(hex_g).unwrap().try_into().unwrap()
    }

    /// A TKK1 signed by `device` for the account of `account` (a vector produced by an
    /// `ed25519-dalek` signature, as a desktop does).
    fn signed(account: &SigningKey, device: &SigningKey, id: [u8; 16], epoch: u64, not_after: i64) -> MsgKey {
        let fp = crypto::sha256(account.verifying_key().as_bytes());
        let public = point();
        let sig = device.sign(&message(&fp, &id, epoch, &public, not_after)).to_bytes();
        MsgKey { device_id: hex::encode(id), epoch, public: crypto::b64(&public), not_after, sig: crypto::b64(&sig) }
    }

    fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }

    #[test]
    fn message_layout() {
        let m = message(&[1; 32], &[2; 16], 0x0102, &[4; 65], -1);
        assert_eq!(m.len(), 19 + 32 + 16 + 8 + 65 + 8);
        assert_eq!(&m[..19], b"tekboard-msgkey-v1\0");
        assert_eq!(&m[19..51], &[1; 32]);
        assert_eq!(&m[51..67], &[2; 16]);
        assert_eq!(&m[67..75], &[0, 0, 0, 0, 0, 0, 1, 2]);
        assert_eq!(&m[75..140], &[4; 65]);
        assert_eq!(&m[140..], &[0xff; 8]);
    }

    #[test]
    fn accepts_the_device_signature_only() {
        let (acc, dev) = (key(1), key(2));
        let pk = |k: &SigningKey| k.verifying_key().to_bytes();
        let k = signed(&acc, &dev, [7; 16], 3, NOW + 30 * 86400);
        assert_eq!(check(&k, &pk(&acc), &pk(&dev), NOW), Ok(()));
        // Another key's signature, or checked against another device or account: refused.
        let other = signed(&acc, &key(3), [7; 16], 3, NOW + 30 * 86400);
        assert_eq!(check(&other, &pk(&acc), &pk(&dev), NOW), Err("bad_signature"));
        assert_eq!(check(&k, &pk(&key(9)), &pk(&dev), NOW), Err("bad_signature"));
        // Any field changed after signing: refused.
        for edit in [
            |k: &mut MsgKey| k.epoch += 1,
            |k: &mut MsgKey| k.not_after -= 1,
            |k: &mut MsgKey| k.device_id = hex::encode([8u8; 16]),
        ] {
            let mut bad = k.clone();
            edit(&mut bad);
            assert_eq!(check(&bad, &pk(&acc), &pk(&dev), NOW), Err("bad_signature"));
        }
    }

    #[test]
    fn refuses_malformed_or_out_of_time_keys() {
        let (acc, dev) = (key(1), key(2));
        let pk = |k: &SigningKey| k.verifying_key().to_bytes();
        let expired = signed(&acc, &dev, [7; 16], 1, NOW);
        assert_eq!(check(&expired, &pk(&acc), &pk(&dev), NOW), Err("invalid_not_after"));
        let too_long = signed(&acc, &dev, [7; 16], 1, NOW + MAX_LIFETIME + CLOCK_SKEW + 1);
        assert_eq!(check(&too_long, &pk(&acc), &pk(&dev), NOW), Err("invalid_not_after"));
        let at_limit = signed(&acc, &dev, [7; 16], 1, NOW + MAX_LIFETIME);
        assert_eq!(check(&at_limit, &pk(&acc), &pk(&dev), NOW), Ok(()));
        let mut not_a_point = signed(&acc, &dev, [7; 16], 1, NOW + 86400);
        not_a_point.public = crypto::b64(&[4u8; 65]);
        assert_eq!(check(&not_a_point, &pk(&acc), &pk(&dev), NOW), Err("invalid_key"));
        let mut short = signed(&acc, &dev, [7; 16], 1, NOW + 86400);
        short.public = crypto::b64(&[4u8; 33]);
        assert_eq!(check(&short, &pk(&acc), &pk(&dev), NOW), Err("invalid_key"));
        let huge_epoch = signed(&acc, &dev, [7; 16], u64::MAX, NOW + 86400);
        assert_eq!(check(&huge_epoch, &pk(&acc), &pk(&dev), NOW), Err("invalid_key"));
    }
}
