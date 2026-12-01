//! End-to-end sealing of TekConnect remote (Lot 4): message keys, messages, shared files and
//! relayed rooms. Only proven constructions, nothing invented here:
//! - HPKE (RFC 9180) from the `hpke` crate, pinned to 0.12.0: mode Auth (0x02),
//!   DHKEM(P-256, HKDF-SHA256) (0x0010), HKDF-SHA256 (0x0001), AES-256-GCM (0x0002), always
//!   `single_shot_seal` / `single_shot_open`. Checked against the CFRG vector of that suite
//!   (`testdata/rfc9180_auth_p256_sha256_aes256gcm.json`).
//! - STREAM-BE32 (Hoang, Reyhanitabar, Rogaway, Vizár) from RustCrypto `aead`, over AES-256-GCM.
//! - AES-256-GCM (`aes-gcm`) and Ed25519 (`ed25519-dalek`, `verify_strict`).
//!
//! Nothing in this file talks to the server: `peers` picks the keys, the service (T4) moves
//! the bytes. Times are explicit arguments (`now_s` in seconds, `now_ms` in milliseconds).
//!
//! # TKK1: message key of a desktop
//! One HPKE P-256 key pair per desktop (distinct from its TKW2 receiving key). The public half
//! is published as `{device_id (hex 32), epoch, pub (base64url, 65 bytes uncompressed),
//! not_after (Unix seconds), sig (base64url, 64)}`, where `sig` is the desktop's Ed25519
//! signature (its key in the device log) over:
//!
//! `"tekboard-msgkey-v1\0" ‖ account fingerprint (32) ‖ device_id (16) ‖ epoch (u64 BE) ‖
//! pub (65) ‖ not_after (i64 BE)`
//!
//! A key counts only if the signature holds with the key of an active signer desktop of the
//! log verified from the *pinned* fingerprint (see `peers`), its epoch is at least the last
//! one seen for that device, and `not_after` is in the future (and at most 45 days ahead).
//! Rotation every 30 days; the old private key is kept 15 days to open late messages, then
//! dropped (zeroized). A secret key never has `Debug`, `Serialize` or `Display` in clear.
//!
//! # TKM1: one message for one device
//! `"TKM1" ‖ suite (u16 BE, = 1) ‖ sender device (16) ‖ sender epoch (u64 BE) ‖ recipient
//! device (16) ‖ recipient epoch (u64 BE) ‖ msg_id (16) ‖ enc (65) ‖ ciphertext`
//! - suite 1 = the HPKE suite above; any other value is refused.
//! - `aad` = the 70 header bytes before `enc`. `enc` itself is bound by HPKE: the KEM context
//!   is `enc ‖ pkR ‖ pkS` (RFC 9180 §4.1), so a changed `enc` changes the key. This is what
//!   lets the message use `single_shot_seal`, which only returns `enc` with the ciphertext.
//! - `info` = `"tekboard-msg-v1\0" ‖ sender account fingerprint ‖ recipient account
//!   fingerprint`, both the pinned ones.
//! - plaintext = `len (u32 BE) ‖ JSON ‖ zeros`, padded to a multiple of 256 bytes, 8192 at
//!   most (so a sealed item stays under 8.2 KiB, well within the server's 12 KiB).
//! - JSON, read with `deny_unknown_fields` and bounded lengths:
//!   `{"v":1, "kind":…, "conv":"<account id>", "sent_at":<ms>, "seq":<u64>}` where `kind` is
//!   `"nudge"` or one of `{"text":{"text"}}` (2000 characters at most),
//!   `{"react":{"target","e"}}`, `{"receipt":{"ids":[…],"state":"delivered"|"read"}}`,
//!   `{"share":{…}}` (see `ShareOffer`), `{"share_ack":{"share_id"}}`, and, in the Dev channel
//!   only, `{"space_invite":{"room_id"}}` and `{"room_key":{"room_id","epoch","key"}}`.
//! - `conv` names the account the sender writes to (the friend). A friend's message must name
//!   me; a copy from my own other desktop names the friend.
//! - Refused: a `msg_id` already seen (kept 30 days), `sent_at` older than 15 days or more
//!   than 10 minutes ahead, a `conv` that does not match the sender.
//! - The plaintext goes through `cloud::guard` before sealing (`seal_message`); what leaves is
//!   only ever a `Sealed`.
//!
//! # STREAM: files shared through the server
//! A fresh file key FK (32) and nonce prefix (7) per share; STREAM-BE32 over AES-256-GCM
//! (nonce = prefix ‖ counter (u32 BE) ‖ last flag (1)), chunks of 1 MiB, the last one shorter;
//! AAD = `"tekboard-share-v1\0" ‖ share_id`. 25 MiB at most. The receiver knows the number of
//! chunks, the size and the SHA-256 of the zip from the sealed `share` message: a truncated,
//! reordered or swapped chunk does not open, a missing tail is refused at `finish`.
//!
//! # TKR1: frames of a relayed room (Dev channel)
//! `"TKR1" ‖ epoch (u32 BE) ‖ direction (1: to the member, 2: to the host) ‖ counter (u64 BE) ‖
//! AES-256-GCM(K_m)`, nonce = `direction ‖ 00 00 00 ‖ counter`, AAD = `"tekboard-room-v1\0" ‖
//! room_id (16) ‖ member fingerprint (32) ‖ header (17)`. One key K_m per member and session
//! (sent in a `room_key` message); the counter is strictly increasing per direction; 64 KiB
//! per frame at most. (Not to be confused with the `TKR1-` prefix of the recovery kit, a text
//! code: different medium, never parsed by the same code.)

use std::collections::HashMap;

use aes_gcm::aead::generic_array::GenericArray;
use aes_gcm::aead::stream::{NewStream, StreamBE32, StreamPrimitive};
use aes_gcm::aead::{Aead, KeyInit, OsRng, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use hpke::rand_core::{CryptoRng, RngCore};
use hpke::{Deserializable, Kem as KemTrait, OpModeR, OpModeS, Serializable};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use super::crypto::random;
use super::devlog::{hex, unhex16};
use super::guard::Guard;
use crate::error::{AppError, Result};

type Kem = hpke::kem::DhP256HkdfSha256;
type Kdf = hpke::kdf::HkdfSha256;
type HpkeAead = hpke::aead::AesGcm256;
type HpkePublic = <Kem as KemTrait>::PublicKey;
type HpkePrivate = <Kem as KemTrait>::PrivateKey;
type HpkeEnc = <Kem as KemTrait>::EncappedKey;

const DAY_S: i64 = 86_400;
const DAY_MS: i64 = DAY_S * 1000;

/// HPKE mode Auth, as written in RFC 9180 §5.
pub const HPKE_MODE_AUTH: u8 = 0x02;
/// The only TKM1 suite: mode Auth, KEM 0x0010, KDF 0x0001, AEAD 0x0002.
pub const SUITE: u16 = 1;

/// A message key is rotated after this long.
pub const KEY_ROTATE_S: i64 = 30 * DAY_S;
/// The previous private key is kept this long after a rotation, then erased.
pub const OLD_KEY_KEEP_S: i64 = 15 * DAY_S;
/// `not_after` is at most this far ahead (the server refuses more, so do we).
pub const KEY_LIFETIME_S: i64 = KEY_ROTATE_S + OLD_KEY_KEEP_S;
/// Clock difference tolerated between two computers.
pub const CLOCK_SKEW_S: i64 = 600;

/// A message older than this is refused (the seen ids outlive it: 30 days).
pub const MSG_MAX_AGE_MS: i64 = 15 * DAY_MS;
/// A message dated further ahead than this is refused.
pub const MSG_MAX_AHEAD_MS: i64 = 10 * 60 * 1000;
/// How long a seen `msg_id` is remembered.
pub const SEEN_KEEP_MS: i64 = 30 * DAY_MS;
/// Devices a message is sealed for, at most (the server takes 8 items).
pub const MAX_DEVICES: usize = 8;

fn bad(code: &'static str, msg: &str) -> AppError {
    AppError::new(code, msg)
}

fn b64(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

fn unb64<const N: usize>(s: &str) -> Option<[u8; N]> {
    if s.len() > N.div_ceil(3) * 4 {
        return None;
    }
    URL_SAFE_NO_PAD.decode(s.as_bytes()).ok()?.try_into().ok()
}

fn is_hex32(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// An identifier from the server (account, share): `[A-Za-z0-9_-]{1,64}`.
fn is_ident(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

/// Free text: at most `max` characters, no control character but a line break or a tab.
fn is_text(s: &str, max: usize) -> bool {
    s.chars().count() <= max && !s.chars().any(|c| c.is_control() && c != '\n' && c != '\t')
}

// ───────────────────────────── TKK1: message keys ─────────────────────────────

pub const MSGKEY_DOMAIN: &[u8] = b"tekboard-msgkey-v1\0";

/// The HPKE key pair of this desktop. Erased from memory when dropped (the private scalar is
/// a `p256::SecretKey`, zeroized on drop); never printed nor serialized in clear.
#[derive(Clone)]
pub struct MsgSecret {
    sk: HpkePrivate,
    pk: HpkePublic,
    public: [u8; 65],
}

impl std::fmt::Debug for MsgSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("MsgSecret(••••)")
    }
}

impl MsgSecret {
    /// A new key pair: RFC 9180 `DeriveKeyPair` over 32 fresh random bytes (what
    /// `Kem::gen_keypair` does, with the zero check of `crypto::random`).
    pub fn generate() -> Result<Self> {
        let ikm = Zeroizing::new(random::<32>()?);
        Ok(Self::derive(&ikm[..]))
    }

    fn derive(ikm: &[u8]) -> Self {
        let (sk, pk) = Kem::derive_keypair(ikm);
        Self::from_pair(sk, pk)
    }

    fn from_pair(sk: HpkePrivate, pk: HpkePublic) -> Self {
        let mut public = [0u8; 65];
        public.copy_from_slice(&pk.to_bytes());
        MsgSecret { sk, pk, public }
    }

    /// Back from the 32 secret bytes kept in `secrets.json` (0600).
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let sk = HpkePrivate::from_bytes(b).map_err(|_| bad("invalid_key", "Clé de messagerie illisible."))?;
        let pk = Kem::sk_to_pk(&sk);
        Ok(Self::from_pair(sk, pk))
    }

    /// The 32 secret bytes, to store (0600); erased when the copy is dropped.
    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        let mut out = Zeroizing::new([0u8; 32]);
        self.sk.write_exact(&mut out[..]);
        out
    }

    /// The public key, SEC1 uncompressed (65 bytes).
    pub fn public(&self) -> &[u8; 65] {
        &self.public
    }
}

/// A TKK1 record, as `GET /v1/accounts/{id}/keys` returns it in `msg_keys`. Public data.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct MsgKey {
    pub device_id: String,
    pub epoch: u64,
    #[serde(rename = "pub")]
    pub public: String,
    pub not_after: i64,
    pub sig: String,
}

impl MsgKey {
    /// The body of `PUT /v1/keys/msg` (the device comes from the session).
    pub fn upload_body(&self) -> serde_json::Value {
        serde_json::json!({ "epoch": self.epoch, "pub": self.public, "not_after": self.not_after, "sig": self.sig })
    }
}

/// A message key that passed every check: what messages are sealed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeerKey {
    pub device_id: [u8; 16],
    pub epoch: u64,
    pub public: [u8; 65],
    pub not_after: i64,
}

/// The signed bytes of a TKK1 (see the module documentation).
pub fn msgkey_message(account_fp: &[u8; 32], device_id: &[u8; 16], epoch: u64, public: &[u8; 65], not_after: i64) -> Vec<u8> {
    let mut m = Vec::with_capacity(MSGKEY_DOMAIN.len() + 32 + 16 + 8 + 65 + 8);
    m.extend_from_slice(MSGKEY_DOMAIN);
    m.extend_from_slice(account_fp);
    m.extend_from_slice(device_id);
    m.extend_from_slice(&epoch.to_be_bytes());
    m.extend_from_slice(public);
    m.extend_from_slice(&not_after.to_be_bytes());
    m
}

/// `not_after` of a key published now.
pub fn key_not_after(now_s: i64) -> i64 {
    now_s + KEY_LIFETIME_S
}

/// Signs this desktop's message key with its Ed25519 device key.
pub fn sign_msgkey(device_key: &SigningKey, account_fp: &[u8; 32], device_id: &[u8; 16], epoch: u64, secret: &MsgSecret, not_after: i64) -> MsgKey {
    let sig = device_key.sign(&msgkey_message(account_fp, device_id, epoch, secret.public(), not_after)).to_bytes();
    MsgKey { device_id: hex(device_id), epoch, public: b64(secret.public()), not_after, sig: b64(&sig) }
}

/// Checks a TKK1 against the signer the device log gives for its device: format, a valid
/// P-256 point, the signature (strict, no weak key), and `not_after` in (now, now + 45 days].
/// The epoch floor and the device's standing in the log are checked by `peers`.
pub fn verify_msgkey(k: &MsgKey, account_fp: &[u8; 32], signer: &[u8; 32], now_s: i64) -> Result<PeerKey> {
    let invalid = || bad("msgkey_invalid", "Clé de messagerie illisible : ignorée.");
    let device_id = unhex16(&k.device_id).ok_or_else(invalid)?;
    let public = unb64::<65>(&k.public).filter(|p| p[0] == 4).ok_or_else(invalid)?;
    HpkePublic::from_bytes(&public).map_err(|_| invalid())?;
    let sig = unb64::<64>(&k.sig).ok_or_else(invalid)?;
    let msg = msgkey_message(account_fp, &device_id, k.epoch, &public, k.not_after);
    let ok = VerifyingKey::from_bytes(signer)
        .is_ok_and(|vk| !vk.is_weak() && vk.verify_strict(&msg, &ed25519_dalek::Signature::from_bytes(&sig)).is_ok());
    if !ok {
        return Err(bad("msgkey_signature", "Clé de messagerie mal signée : ignorée."));
    }
    if k.not_after <= now_s {
        return Err(bad("msgkey_expired", "Clé de messagerie expirée : ignorée."));
    }
    if k.not_after > now_s + KEY_LIFETIME_S + CLOCK_SKEW_S {
        return Err(bad("msgkey_invalid", "Clé de messagerie valable trop longtemps : ignorée."));
    }
    Ok(PeerKey { device_id, epoch: k.epoch, public, not_after: k.not_after })
}

// ───────────────────────────── HPKE (RFC 9180), the one suite ─────────────────────────────

fn hpke_seal<R: CryptoRng + RngCore>(from: &MsgSecret, to_pub: &[u8; 65], info: &[u8], aad: &[u8], plaintext: &[u8], rng: &mut R) -> Result<([u8; 65], Vec<u8>)> {
    let pk_r = HpkePublic::from_bytes(to_pub).map_err(|_| bad("msgkey_invalid", "Clé de messagerie du destinataire illisible."))?;
    let mode = OpModeS::<Kem>::Auth((from.sk.clone(), from.pk.clone()));
    let (enc, ct) = hpke::single_shot_seal::<HpkeAead, Kdf, Kem, R>(&mode, &pk_r, info, plaintext, aad, rng)
        .map_err(|_| bad("seal_failed", "Chiffrement impossible."))?;
    let mut e = [0u8; 65];
    e.copy_from_slice(&enc.to_bytes());
    Ok((e, ct))
}

fn hpke_open(me: &MsgSecret, from_pub: &[u8; 65], enc: &[u8; 65], info: &[u8], aad: &[u8], ct: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let failed = || bad("msg_open_failed", "Message altéré ou scellé pour une autre clé : ignoré.");
    let pk_s = HpkePublic::from_bytes(from_pub).map_err(|_| failed())?;
    let enc = HpkeEnc::from_bytes(enc).map_err(|_| failed())?;
    hpke::single_shot_open::<HpkeAead, Kdf, Kem>(&OpModeR::Auth(pk_s), &me.sk, &enc, info, ct, aad).map(Zeroizing::new).map_err(|_| failed())
}

// ───────────────────────────── TKM1: messages ─────────────────────────────

pub const MSG_MAGIC: &[u8; 4] = b"TKM1";
pub const MSG_INFO_DOMAIN: &[u8] = b"tekboard-msg-v1\0";
/// Header bytes authenticated as AAD (everything before `enc`).
pub const MSG_HEADER_LEN: usize = 4 + 2 + 16 + 8 + 16 + 8 + 16;
const ENC_LEN: usize = 65;
const TAG_LEN: usize = 16;
/// The plaintext is padded to a multiple of this.
pub const MSG_PAD: usize = 256;
/// Largest padded plaintext.
pub const MSG_MAX_PADDED: usize = 8192;
/// Largest sealed TKM1.
pub const MSG_MAX_SEALED: usize = MSG_HEADER_LEN + ENC_LEN + MSG_MAX_PADDED + TAG_LEN;

/// `info` of a message: both account fingerprints, the pinned ones.
pub fn msg_info(sender_fp: &[u8; 32], recipient_fp: &[u8; 32]) -> Vec<u8> {
    [MSG_INFO_DOMAIN, sender_fp, recipient_fp].concat()
}

/// The clear header of a TKM1.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub suite: u16,
    pub from_device: [u8; 16],
    pub from_epoch: u64,
    pub to_device: [u8; 16],
    pub to_epoch: u64,
    pub msg_id: [u8; 16],
}

impl Header {
    fn bytes(&self) -> [u8; MSG_HEADER_LEN] {
        let mut h = [0u8; MSG_HEADER_LEN];
        h[..4].copy_from_slice(MSG_MAGIC);
        h[4..6].copy_from_slice(&self.suite.to_be_bytes());
        h[6..22].copy_from_slice(&self.from_device);
        h[22..30].copy_from_slice(&self.from_epoch.to_be_bytes());
        h[30..46].copy_from_slice(&self.to_device);
        h[46..54].copy_from_slice(&self.to_epoch.to_be_bytes());
        h[54..70].copy_from_slice(&self.msg_id);
        h
    }
}

/// Reads the clear header of a sealed message (to find the keys): magic, suite and size are
/// checked, nothing is trusted before `open_message`.
pub fn parse_header(blob: &[u8]) -> Result<Header> {
    let invalid = || bad("msg_invalid", "Message chiffré illisible : ignoré.");
    let body = blob.len().checked_sub(MSG_HEADER_LEN + ENC_LEN + TAG_LEN).ok_or_else(invalid)?;
    if blob.len() > MSG_MAX_SEALED || body == 0 || body % MSG_PAD != 0 || &blob[..4] != MSG_MAGIC {
        return Err(invalid());
    }
    let suite = u16::from_be_bytes([blob[4], blob[5]]);
    if suite != SUITE {
        return Err(bad("msg_suite", "Message chiffré d'un format inconnu : ignoré."));
    }
    let a16 = |r: std::ops::Range<usize>| <[u8; 16]>::try_from(&blob[r]).unwrap_or([0; 16]);
    let u64at = |at: usize| u64::from_be_bytes(<[u8; 8]>::try_from(&blob[at..at + 8]).unwrap_or([0; 8]));
    Ok(Header { suite, from_device: a16(6..22), from_epoch: u64at(22), to_device: a16(30..46), to_epoch: u64at(46), msg_id: a16(54..70) })
}

/// A secret 32-byte key carried inside a sealed message (a file key, a room key). It is
/// serialized (base64url) only into a TKM1 plaintext, which is sealed at once; never
/// printed.
#[derive(Clone, PartialEq, Eq)]
pub struct WireKey(Zeroizing<[u8; 32]>);

impl WireKey {
    pub fn from_bytes(b: &[u8; 32]) -> Self {
        WireKey(Zeroizing::new(*b))
    }
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Debug for WireKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WireKey(••••)")
    }
}

impl Serialize for WireKey {
    fn serialize<S: Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&Zeroizing::new(b64(&self.0[..])))
    }
}

impl<'de> Deserialize<'de> for WireKey {
    fn deserialize<D: Deserializer<'de>>(d: D) -> std::result::Result<Self, D::Error> {
        let s = Zeroizing::new(String::deserialize(d)?);
        let raw = Zeroizing::new(if s.len() == 43 { URL_SAFE_NO_PAD.decode(s.as_bytes()).unwrap_or_default() } else { Vec::new() });
        let arr: [u8; 32] = raw.as_slice().try_into().map_err(|_| serde::de::Error::custom("key"))?;
        Ok(WireKey(Zeroizing::new(arr)))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptState {
    Delivered,
    Read,
}

/// What a shared file looks like before it is accepted (shown, never executed).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub kind: String,
    pub title: String,
    pub preview: String,
    pub files: Vec<String>,
}

/// The `share` message: everything needed to fetch and open a shared file.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct ShareOffer {
    pub share_id: String,
    pub fk: WireKey,
    /// base64url, 7 bytes.
    pub nonce_prefix: String,
    pub chunks: u32,
    pub size: u64,
    /// Hex SHA-256 of the zip.
    pub zip_sha256: String,
    pub manifest: Manifest,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub enum Kind {
    Text { text: String },
    Nudge,
    /// `e` empty takes the reaction back.
    React { target: String, e: String },
    Receipt { ids: Vec<String>, state: ReceiptState },
    Share(ShareOffer),
    ShareAck { share_id: String },
    /// Dev channel only.
    SpaceInvite { room_id: String },
    /// Dev channel only.
    RoomKey { room_id: String, epoch: u32, key: WireKey },
}

/// The JSON inside a TKM1.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Envelope {
    pub v: u8,
    pub kind: Kind,
    /// The account written to (the friend), see the module documentation.
    pub conv: String,
    /// Milliseconds since the Unix epoch, by the sender's clock.
    pub sent_at: i64,
    pub seq: u64,
}

pub const TEXT_MAX: usize = 2000;
pub const RECEIPT_MAX: usize = 100;
pub const MANIFEST_FILES_MAX: usize = 50;

impl Envelope {
    pub fn new(kind: Kind, conv: &str, sent_at: i64, seq: u64) -> Self {
        Envelope { v: 1, kind, conv: conv.to_string(), sent_at, seq }
    }

    /// The bounds of every field, on both sides.
    pub fn validate(&self) -> Result<()> {
        let invalid = |why: &str| Err(AppError::new("msg_invalid", format!("Message refusé : {why}.")));
        if self.v != 1 {
            return invalid("version inconnue");
        }
        if !is_ident(&self.conv) {
            return invalid("conversation illisible");
        }
        if self.sent_at <= 0 {
            return invalid("date illisible");
        }
        match &self.kind {
            Kind::Text { text } => {
                if text.is_empty() || !is_text(text, TEXT_MAX) {
                    return invalid("texte vide, trop long ou avec des caractères de contrôle");
                }
            }
            Kind::Nudge => {}
            Kind::React { target, e } => {
                if !is_hex32(target) || e.len() > 32 || !is_text(e, 16) || e.contains(['\n', '\t']) {
                    return invalid("réaction illisible");
                }
            }
            Kind::Receipt { ids, .. } => {
                if ids.is_empty() || ids.len() > RECEIPT_MAX || !ids.iter().all(|i| is_hex32(i)) {
                    return invalid("accusé illisible");
                }
            }
            Kind::Share(o) => {
                let m = &o.manifest;
                let manifest_ok = is_ident(&m.kind)
                    && m.kind.len() <= 32
                    && is_text(&m.title, 120)
                    && is_text(&m.preview, 280)
                    && m.files.len() <= MANIFEST_FILES_MAX
                    && m.files.iter().all(|f| !f.is_empty() && is_text(f, 200) && !f.contains(['\n', '\t']));
                let share_ok = is_ident(&o.share_id)
                    && unb64::<7>(&o.nonce_prefix).is_some()
                    && o.size <= SHARE_MAX
                    && o.chunks == share_chunks(o.size)
                    && is_hex64(&o.zip_sha256);
                if !manifest_ok || !share_ok {
                    return invalid("partage illisible");
                }
            }
            Kind::ShareAck { share_id } => {
                if !is_ident(share_id) {
                    return invalid("accusé de partage illisible");
                }
            }
            Kind::SpaceInvite { room_id } | Kind::RoomKey { room_id, .. } => {
                if !super::room::ENABLED {
                    return invalid("salles en ligne désactivées");
                }
                if !is_hex32(room_id) {
                    return invalid("salle illisible");
                }
            }
        }
        Ok(())
    }
}

fn pad(json: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
    let total = (4 + json.len()).div_ceil(MSG_PAD) * MSG_PAD;
    if total > MSG_MAX_PADDED {
        return Err(bad("msg_too_long", "Message trop long pour être envoyé."));
    }
    let mut out = Zeroizing::new(Vec::with_capacity(total));
    out.extend_from_slice(&(json.len() as u32).to_be_bytes());
    out.extend_from_slice(json);
    out.resize(total, 0);
    Ok(out)
}

fn unpad(p: &[u8]) -> Option<&[u8]> {
    if p.len() < MSG_PAD || p.len() > MSG_MAX_PADDED || p.len() % MSG_PAD != 0 {
        return None;
    }
    let len = u32::from_be_bytes(p[..4].try_into().ok()?) as usize;
    let json = p.get(4..4 + len)?;
    p[4 + len..].iter().all(|&b| b == 0).then_some(json)
}

/// This desktop, sending or receiving: its account, the account fingerprint, its device id
/// and the message key of `epoch` (to open, the key of the header's recipient epoch).
#[derive(Debug)]
pub struct Identity<'a> {
    pub account: &'a str,
    pub fp: [u8; 32],
    pub device_id: [u8; 16],
    pub epoch: u64,
    pub key: &'a MsgSecret,
}

/// A device of an account and its verified message key (from `peers`).
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub account: String,
    pub fp: [u8; 32],
    pub key: PeerKey,
}

/// A sealed message for one device: the only form a message leaves in.
pub struct Sealed {
    device: [u8; 16],
    epoch: u64,
    body: Vec<u8>,
}

impl Sealed {
    pub fn device(&self) -> &[u8; 16] {
        &self.device
    }
    /// The recipient key epoch the message was sealed to.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }
    pub fn body(&self) -> &[u8] {
        &self.body
    }
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Sealed").field("device", &hex(&self.device)).field("epoch", &self.epoch).field("len", &self.body.len()).finish()
    }
}

/// Checks the plaintext with the egress guard, then seals it once per target device (at most
/// 8, never this desktop). A blocked plaintext seals nothing.
pub fn seal_message(guard: &Guard, me: &Identity, to: &[Target], msg_id: [u8; 16], env: &Envelope) -> Result<Vec<Sealed>> {
    seal_message_with(guard, me, to, msg_id, env, &mut OsRng)
}

fn seal_message_with<R: CryptoRng + RngCore>(guard: &Guard, me: &Identity, to: &[Target], msg_id: [u8; 16], env: &Envelope, rng: &mut R) -> Result<Vec<Sealed>> {
    env.validate()?;
    if to.is_empty() || to.len() > MAX_DEVICES {
        return Err(bad("msg_recipients", "Aucun appareil destinataire, ou trop d'appareils."));
    }
    if to.iter().any(|t| t.key.device_id == me.device_id || (t.account != me.account && t.account != env.conv)) {
        return Err(bad("msg_recipients", "Destinataire hors de cette conversation."));
    }
    guard.check_json(&serde_json::to_value(env)?).map_err(|b| AppError::new("cloud_blocked", b.to_string()))?;
    let plain = pad(&Zeroizing::new(serde_json::to_vec(env)?))?;
    to.iter()
        .map(|t| {
            let h = Header { suite: SUITE, from_device: me.device_id, from_epoch: me.epoch, to_device: t.key.device_id, to_epoch: t.key.epoch, msg_id };
            let aad = h.bytes();
            let (enc, ct) = hpke_seal(me.key, &t.key.public, &msg_info(&me.fp, &t.fp), &aad, &plain, rng)?;
            let mut body = Vec::with_capacity(MSG_HEADER_LEN + ENC_LEN + ct.len());
            body.extend_from_slice(&aad);
            body.extend_from_slice(&enc);
            body.extend_from_slice(&ct);
            Ok(Sealed { device: t.key.device_id, epoch: t.key.epoch, body })
        })
        .collect()
}

/// The `msg_id`s already received (kept 30 days). The service stores them in `social.db`;
/// `SeenSet` is the in-memory version.
pub trait SeenIds {
    /// Records `msg_id` and answers whether it was new: `Ok(false)` is a replay. Must be an
    /// atomic check-and-insert.
    fn insert(&mut self, msg_id: &[u8; 16], now_ms: i64) -> Result<bool>;
}

#[derive(Default, Debug)]
pub struct SeenSet {
    ids: HashMap<[u8; 16], i64>,
}

impl SeenSet {
    /// Forgets the ids older than 30 days (the age limit refuses those messages anyway).
    pub fn prune(&mut self, now_ms: i64) {
        self.ids.retain(|_, at| now_ms - *at <= SEEN_KEEP_MS);
    }
    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }
}

impl SeenIds for SeenSet {
    fn insert(&mut self, msg_id: &[u8; 16], now_ms: i64) -> Result<bool> {
        if self.ids.contains_key(msg_id) {
            return Ok(false);
        }
        self.ids.insert(*msg_id, now_ms);
        Ok(true)
    }
}

/// A message that passed every check.
#[derive(Clone, Debug, PartialEq)]
pub struct Received {
    pub msg_id: [u8; 16],
    pub from_device: [u8; 16],
    /// The friend this conversation is with.
    pub peer: String,
    /// Sent by one of my other desktops (the « sent » copy).
    pub mine: bool,
    pub envelope: Envelope,
}

/// Opens a message for this desktop from `from` (the sender's device and key, found by
/// `peers` from the header): header, HPKE Auth, padding, JSON, bounds, age, conversation, and
/// last the replay check (the id is recorded only for a message that passed everything else).
pub fn open_message(blob: &[u8], me: &Identity, from: &Target, now_ms: i64, seen: &mut dyn SeenIds) -> Result<Received> {
    let h = parse_header(blob)?;
    if h.to_device != me.device_id || h.to_epoch != me.epoch {
        return Err(bad("msg_not_for_me", "Message adressé à un autre appareil ou à une autre clé : ignoré."));
    }
    if h.from_device != from.key.device_id || h.from_epoch != from.key.epoch {
        return Err(bad("msg_sender_key", "La clé de l'expéditeur ne correspond pas : message ignoré."));
    }
    if (from.account == me.account) != (from.fp == me.fp) {
        return Err(bad("msg_sender_key", "Compte de l'expéditeur incohérent : message ignoré."));
    }
    let enc: [u8; 65] = blob[MSG_HEADER_LEN..MSG_HEADER_LEN + ENC_LEN].try_into().map_err(|_| bad("msg_invalid", "Message chiffré illisible : ignoré."))?;
    let plain = hpke_open(me.key, &from.key.public, &enc, &msg_info(&from.fp, &me.fp), &blob[..MSG_HEADER_LEN], &blob[MSG_HEADER_LEN + ENC_LEN..])?;
    let json = unpad(&plain).ok_or_else(|| bad("msg_invalid", "Message déchiffré illisible : ignoré."))?;
    // Never echo serde's message: it would repeat what the sender wrote.
    let env: Envelope = serde_json::from_slice(json).map_err(|_| bad("msg_invalid", "Message déchiffré illisible : ignoré."))?;
    env.validate()?;
    if env.sent_at < now_ms - MSG_MAX_AGE_MS {
        return Err(bad("msg_too_old", "Message trop ancien : ignoré."));
    }
    if env.sent_at > now_ms + MSG_MAX_AHEAD_MS {
        return Err(bad("msg_from_future", "Message daté dans le futur : ignoré."));
    }
    let mine = from.account == me.account;
    let conv_ok = if mine { env.conv != me.account } else { env.conv == me.account };
    if !conv_ok {
        return Err(bad("msg_wrong_conv", "Message rangé dans une autre conversation : ignoré."));
    }
    if !seen.insert(&h.msg_id, now_ms)? {
        return Err(bad("msg_replay", "Message déjà reçu : ignoré."));
    }
    let peer = if mine { env.conv.clone() } else { from.account.clone() };
    Ok(Received { msg_id: h.msg_id, from_device: h.from_device, peer, mine, envelope: env })
}

// ───────────────────────────── STREAM: shared files ─────────────────────────────

pub const SHARE_DOMAIN: &[u8] = b"tekboard-share-v1\0";
pub const SHARE_CHUNK: usize = 1 << 20;
pub const SHARE_MAX: u64 = 25 << 20;

/// Number of chunks of a file of `size` bytes (an empty file is one empty chunk).
pub fn share_chunks(size: u64) -> u32 {
    size.div_ceil(SHARE_CHUNK as u64).max(1) as u32
}

/// AAD of every chunk of a share: `"tekboard-share-v1\0" ‖ share_id`.
pub fn share_aad(share_id: &str) -> Vec<u8> {
    [SHARE_DOMAIN, share_id.as_bytes()].concat()
}

/// The file key FK and the STREAM nonce prefix of one share. Never printed.
#[derive(Clone)]
pub struct ShareKey {
    fk: Zeroizing<[u8; 32]>,
    nonce_prefix: [u8; 7],
}

impl std::fmt::Debug for ShareKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ShareKey(••••)")
    }
}

impl ShareKey {
    /// A fresh key for a new share (never reused for another file).
    pub fn generate() -> Result<Self> {
        Ok(ShareKey { fk: Zeroizing::new(random::<32>()?), nonce_prefix: random::<7>()? })
    }
    /// Back from what the service kept to resume an upload.
    pub fn from_parts(fk: &[u8; 32], nonce_prefix: &[u8; 7]) -> Self {
        ShareKey { fk: Zeroizing::new(*fk), nonce_prefix: *nonce_prefix }
    }
    pub fn fk(&self) -> &[u8; 32] {
        &self.fk
    }
    pub fn nonce_prefix(&self) -> &[u8; 7] {
        &self.nonce_prefix
    }
    fn stream(&self) -> StreamBE32<Aes256Gcm> {
        StreamBE32::from_aead(Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.fk[..])), GenericArray::from_slice(&self.nonce_prefix[..]))
    }
}

fn chunk_len(size: u64, chunks: u32, n: u32) -> usize {
    if n + 1 < chunks {
        SHARE_CHUNK
    } else {
        (size - (chunks as u64 - 1) * SHARE_CHUNK as u64) as usize
    }
}

/// A file being uploaded. It owns the zip, so a chunk sealed again (to resume) is the same
/// bytes at the same position: never two plaintexts under one nonce.
pub struct ShareUpload {
    share_id: String,
    key: ShareKey,
    data: Vec<u8>,
    sha: [u8; 32],
}

impl std::fmt::Debug for ShareUpload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareUpload").field("share_id", &self.share_id).field("size", &self.data.len()).finish()
    }
}

impl ShareUpload {
    /// A new upload under a fresh key.
    pub fn new(share_id: &str, data: Vec<u8>) -> Result<Self> {
        Self::build(share_id, data, ShareKey::generate()?)
    }

    /// Resumes an upload after a restart, with the key kept for it. Other bytes than the ones
    /// first announced are refused (they would reuse the nonces).
    pub fn resume(share_id: &str, data: Vec<u8>, key: ShareKey, zip_sha256: &[u8; 32]) -> Result<Self> {
        let up = Self::build(share_id, data, key)?;
        if &up.sha != zip_sha256 {
            return Err(bad("share_changed", "Le fichier a changé depuis le début de l'envoi : recommence le partage."));
        }
        Ok(up)
    }

    fn build(share_id: &str, data: Vec<u8>, key: ShareKey) -> Result<Self> {
        if !is_ident(share_id) {
            return Err(bad("share_invalid", "Partage illisible."));
        }
        if data.len() as u64 > SHARE_MAX {
            return Err(bad("share_too_large", "Fichier trop gros pour un partage (25 Mio au plus)."));
        }
        let sha = Sha256::digest(&data).into();
        Ok(ShareUpload { share_id: share_id.to_string(), key, data, sha })
    }

    pub fn size(&self) -> u64 {
        self.data.len() as u64
    }
    pub fn chunks(&self) -> u32 {
        share_chunks(self.size())
    }
    pub fn sha256(&self) -> &[u8; 32] {
        &self.sha
    }
    pub fn key(&self) -> &ShareKey {
        &self.key
    }

    /// Chunk `n`, sealed (1 MiB + 16 bytes, the last one shorter).
    pub fn chunk(&self, n: u32) -> Result<Vec<u8>> {
        let chunks = self.chunks();
        if n >= chunks {
            return Err(bad("share_invalid", "Morceau hors du partage."));
        }
        let start = n as usize * SHARE_CHUNK;
        let part = &self.data[start..start + chunk_len(self.size(), chunks, n)];
        let aad = share_aad(&self.share_id);
        self.key.stream().encrypt(n, n + 1 == chunks, Payload { msg: part, aad: &aad }).map_err(|_| bad("seal_failed", "Chiffrement impossible."))
    }

    /// The `share` message announcing this upload.
    pub fn offer(&self, manifest: Manifest) -> ShareOffer {
        ShareOffer {
            share_id: self.share_id.clone(),
            fk: WireKey::from_bytes(self.key.fk()),
            nonce_prefix: b64(self.key.nonce_prefix()),
            chunks: self.chunks(),
            size: self.size(),
            zip_sha256: hex(&self.sha),
            manifest,
        }
    }
}

/// A file being received, chunk after chunk in order: each chunk opens only at its position
/// and in its share, the last one only as the last, and `finish` checks that nothing is
/// missing and that the SHA-256 is the announced one.
pub struct ShareDownload {
    key: ShareKey,
    aad: Vec<u8>,
    chunks: u32,
    size: u64,
    sha: [u8; 32],
    next: u32,
    got: u64,
    hasher: Sha256,
}

impl std::fmt::Debug for ShareDownload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ShareDownload").field("chunks", &self.chunks).field("next", &self.next).finish()
    }
}

impl ShareDownload {
    /// From the (sealed, so authenticated) `share` message.
    pub fn new(offer: &ShareOffer) -> Result<Self> {
        let invalid = || bad("share_invalid", "Partage illisible.");
        let prefix = unb64::<7>(&offer.nonce_prefix).ok_or_else(invalid)?;
        if !is_ident(&offer.share_id) || offer.size > SHARE_MAX || offer.chunks != share_chunks(offer.size) || !is_hex64(&offer.zip_sha256) {
            return Err(invalid());
        }
        let mut sha = [0u8; 32];
        for (i, b) in sha.iter_mut().enumerate() {
            *b = u8::from_str_radix(&offer.zip_sha256[2 * i..2 * i + 2], 16).map_err(|_| invalid())?;
        }
        Ok(ShareDownload {
            key: ShareKey::from_parts(offer.fk.bytes(), &prefix),
            aad: share_aad(&offer.share_id),
            chunks: offer.chunks,
            size: offer.size,
            sha,
            next: 0,
            got: 0,
            hasher: Sha256::new(),
        })
    }

    /// Index of the chunk expected next.
    pub fn next_index(&self) -> u32 {
        self.next
    }

    /// Opens the next chunk.
    pub fn open_next(&mut self, sealed: &[u8]) -> Result<Vec<u8>> {
        let n = self.next;
        if n >= self.chunks {
            return Err(bad("share_invalid", "Morceau en trop : partage refusé."));
        }
        if sealed.len() != chunk_len(self.size, self.chunks, n) + TAG_LEN {
            return Err(bad("share_corrupt", "Morceau de partage de mauvaise taille : refusé."));
        }
        let plain = self
            .key
            .stream()
            .decrypt(n, n + 1 == self.chunks, Payload { msg: sealed, aad: &self.aad })
            .map_err(|_| bad("share_corrupt", "Morceau de partage altéré, déplacé ou d'un autre partage : refusé."))?;
        self.hasher.update(&plain);
        self.got += plain.len() as u64;
        self.next += 1;
        Ok(plain)
    }

    /// Every chunk received, the size and the SHA-256 announced.
    pub fn finish(self) -> Result<()> {
        if self.next != self.chunks || self.got != self.size {
            return Err(bad("share_truncated", "Partage incomplet : refusé."));
        }
        let sha: [u8; 32] = self.hasher.finalize().into();
        if sha != self.sha {
            return Err(bad("share_corrupt", "L'empreinte du fichier reçu ne correspond pas : refusé."));
        }
        Ok(())
    }
}

// ───────────────────────────── TKR1: relayed room frames (Dev channel) ─────────────────────────────

pub const ROOM_MAGIC: &[u8; 4] = b"TKR1";
pub const ROOM_DOMAIN: &[u8] = b"tekboard-room-v1\0";
pub const ROOM_HEADER_LEN: usize = 4 + 4 + 1 + 8;
/// A frame, header included, at most.
pub const ROOM_FRAME_MAX: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    ToMember = 1,
    ToHost = 2,
}

/// K_m: the key of one member for one session. Never printed.
#[derive(Clone)]
pub struct RoomKey(Zeroizing<[u8; 32]>);

impl std::fmt::Debug for RoomKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RoomKey(••••)")
    }
}

impl RoomKey {
    pub fn generate() -> Result<Self> {
        Ok(RoomKey(Zeroizing::new(random::<32>()?)))
    }
    /// The key as carried in the `room_key` message.
    pub fn to_wire(&self) -> WireKey {
        WireKey::from_bytes(&self.0)
    }
    pub fn from_wire(w: &WireKey) -> Self {
        RoomKey(Zeroizing::new(*w.bytes()))
    }
}

/// One side of the link between the host and one member.
pub struct RoomLink {
    key: RoomKey,
    room_id: [u8; 16],
    member_fp: [u8; 32],
    epoch: u32,
    send: Direction,
    send_next: u64,
    recv_last: Option<u64>,
}

impl std::fmt::Debug for RoomLink {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RoomLink").field("room", &hex(&self.room_id)).field("epoch", &self.epoch).field("send", &self.send).finish()
    }
}

impl RoomLink {
    /// The host's side of its link with `member_fp`.
    pub fn host(key: RoomKey, room_id: [u8; 16], member_fp: [u8; 32], epoch: u32) -> Self {
        RoomLink { key, room_id, member_fp, epoch, send: Direction::ToMember, send_next: 0, recv_last: None }
    }
    /// A member's side (its own fingerprint).
    pub fn member(key: RoomKey, room_id: [u8; 16], my_fp: [u8; 32], epoch: u32) -> Self {
        RoomLink { key, room_id, member_fp: my_fp, epoch, send: Direction::ToHost, send_next: 0, recv_last: None }
    }

    fn header(&self, dir: Direction, counter: u64) -> [u8; ROOM_HEADER_LEN] {
        let mut h = [0u8; ROOM_HEADER_LEN];
        h[..4].copy_from_slice(ROOM_MAGIC);
        h[4..8].copy_from_slice(&self.epoch.to_be_bytes());
        h[8] = dir as u8;
        h[9..].copy_from_slice(&counter.to_be_bytes());
        h
    }

    fn aad(&self, header: &[u8]) -> Vec<u8> {
        [ROOM_DOMAIN, &self.room_id[..], &self.member_fp[..], header].concat()
    }

    fn nonce(dir: u8, counter: u64) -> [u8; 12] {
        let mut n = [0u8; 12];
        n[0] = dir;
        n[4..].copy_from_slice(&counter.to_be_bytes());
        n
    }

    fn gcm(&self) -> Aes256Gcm {
        Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(&self.key.0[..]))
    }

    /// Seals the next frame in this side's direction.
    pub fn seal(&mut self, data: &[u8]) -> Result<Vec<u8>> {
        if ROOM_HEADER_LEN + data.len() + TAG_LEN > ROOM_FRAME_MAX {
            return Err(bad("room_frame_too_large", "Trame de salle trop grosse."));
        }
        let counter = self.send_next;
        self.send_next = counter.checked_add(1).ok_or_else(|| bad("room_counter", "Session de salle épuisée : reconnecte-toi."))?;
        let header = self.header(self.send, counter);
        let ct = self
            .gcm()
            .encrypt(Nonce::from_slice(&Self::nonce(self.send as u8, counter)), Payload { msg: data, aad: &self.aad(&header) })
            .map_err(|_| bad("seal_failed", "Chiffrement impossible."))?;
        Ok([&header[..], &ct].concat())
    }

    /// Opens a frame from the other side: same epoch, the other direction, a counter higher
    /// than the last one accepted. A frame that fails changes nothing.
    pub fn open(&mut self, frame: &[u8]) -> Result<Vec<u8>> {
        let invalid = || bad("room_frame", "Trame de salle refusée.");
        if frame.len() < ROOM_HEADER_LEN + TAG_LEN || frame.len() > ROOM_FRAME_MAX || &frame[..4] != ROOM_MAGIC {
            return Err(invalid());
        }
        let epoch = u32::from_be_bytes(frame[4..8].try_into().map_err(|_| invalid())?);
        let expected = match self.send {
            Direction::ToMember => Direction::ToHost,
            Direction::ToHost => Direction::ToMember,
        };
        if epoch != self.epoch || frame[8] != expected as u8 {
            return Err(invalid());
        }
        let counter = u64::from_be_bytes(frame[9..ROOM_HEADER_LEN].try_into().map_err(|_| invalid())?);
        if self.recv_last.is_some_and(|last| counter <= last) {
            return Err(bad("room_replay", "Trame de salle rejouée : refusée."));
        }
        let header = &frame[..ROOM_HEADER_LEN];
        let plain = self
            .gcm()
            .decrypt(Nonce::from_slice(&Self::nonce(frame[8], counter)), Payload { msg: &frame[ROOM_HEADER_LEN..], aad: &self.aad(header) })
            .map_err(|_| invalid())?;
        self.recv_last = Some(counter);
        Ok(plain)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::cloud::crypto::sha256;

    /// A generator that replays fixed bytes: only for the reference vectors.
    pub(crate) struct Fixed(pub Vec<u8>);
    impl RngCore for Fixed {
        fn next_u32(&mut self) -> u32 {
            let mut b = [0u8; 4];
            self.fill_bytes(&mut b);
            u32::from_be_bytes(b)
        }
        fn next_u64(&mut self) -> u64 {
            let mut b = [0u8; 8];
            self.fill_bytes(&mut b);
            u64::from_be_bytes(b)
        }
        fn fill_bytes(&mut self, dest: &mut [u8]) {
            assert!(self.0.len() >= dest.len(), "fixed generator exhausted");
            let rest = self.0.split_off(dest.len());
            dest.copy_from_slice(&self.0);
            self.0 = rest;
        }
        fn try_fill_bytes(&mut self, dest: &mut [u8]) -> std::result::Result<(), hpke::rand_core::Error> {
            self.fill_bytes(dest);
            Ok(())
        }
    }
    impl CryptoRng for Fixed {}

    fn unhex(s: &str) -> Vec<u8> {
        (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
    }

    // ── RFC 9180 ──

    /// The CFRG reference vector of exactly our suite (mode Auth, P-256, HKDF-SHA256,
    /// AES-256-GCM), through the functions the messages use.
    #[test]
    fn hpke_matches_the_rfc9180_auth_vector_of_our_suite() {
        let v: serde_json::Value = serde_json::from_str(include_str!("testdata/rfc9180_auth_p256_sha256_aes256gcm.json")).unwrap();
        let s = |k: &str| unhex(v[k].as_str().unwrap());
        assert_eq!(v["mode"], HPKE_MODE_AUTH as u64);
        assert_eq!(v["kem_id"], <Kem as KemTrait>::KEM_ID as u64);
        assert_eq!(v["kdf_id"], <Kdf as hpke::kdf::Kdf>::KDF_ID as u64);
        assert_eq!(v["aead_id"], <HpkeAead as hpke::aead::Aead>::AEAD_ID as u64);

        // DeriveKeyPair, as `MsgSecret::generate` uses it.
        let r = MsgSecret::derive(&s("ikmR"));
        let snd = MsgSecret::derive(&s("ikmS"));
        assert_eq!(&r.to_bytes()[..], &s("skRm")[..]);
        assert_eq!(&r.public()[..], &s("pkRm")[..]);
        assert_eq!(&snd.to_bytes()[..], &s("skSm")[..]);
        assert_eq!(&snd.public()[..], &s("pkSm")[..]);
        assert_eq!(&MsgSecret::from_bytes(&s("skRm")).unwrap().public()[..], &s("pkRm")[..]);

        let e = &v["encryption"];
        let (pt, aad, ct) = (unhex(e["pt"].as_str().unwrap()), unhex(e["aad"].as_str().unwrap()), unhex(e["ct"].as_str().unwrap()));
        let info = s("info");
        let enc: [u8; 65] = s("enc").try_into().unwrap();
        let pk_s: [u8; 65] = s("pkSm").try_into().unwrap();
        let pk_r: [u8; 65] = s("pkRm").try_into().unwrap();

        // Open the reference ciphertext.
        assert_eq!(&hpke_open(&r, &pk_s, &enc, &info, &aad, &ct).unwrap()[..], &pt[..]);
        // Seal with the reference ephemeral key: the same bytes come out.
        let (enc2, ct2) = hpke_seal(&snd, &pk_r, &info, &aad, &pt, &mut Fixed(s("ikmE"))).unwrap();
        assert_eq!(enc2, enc);
        assert_eq!(ct2, ct);
        // Base mode would not open it: the sender's key is part of the derivation.
        let other = MsgSecret::derive(&[7u8; 32]);
        assert!(hpke_open(&r, other.public(), &enc, &info, &aad, &ct).is_err());
    }

    // ── TKK1 ──

    fn fp(n: u8) -> [u8; 32] {
        sha256(&[n])
    }

    #[test]
    fn a_message_key_is_signed_over_the_exact_bytes_and_checked() {
        let dk = SigningKey::from_bytes(&[1; 32]);
        let signer = dk.verifying_key().to_bytes();
        let sec = MsgSecret::derive(&[2; 32]);
        let now = 1_800_000_000;
        let k = sign_msgkey(&dk, &fp(1), &[3; 16], 4, &sec, key_not_after(now));
        // The exact layout of the signed message.
        let m = msgkey_message(&fp(1), &[3; 16], 4, sec.public(), key_not_after(now));
        assert_eq!(m.len(), 19 + 32 + 16 + 8 + 65 + 8);
        assert_eq!(&m[..19], b"tekboard-msgkey-v1\0");
        assert_eq!(&m[19..51], &fp(1));
        assert_eq!(&m[67..75], &4u64.to_be_bytes());
        assert_eq!(&m[140..], &key_not_after(now).to_be_bytes());
        let pk = verify_msgkey(&k, &fp(1), &signer, now).unwrap();
        assert_eq!((pk.device_id, pk.epoch, pk.public), ([3; 16], 4, *sec.public()));
        assert_eq!(k.upload_body()["pub"], k.public);

        let code = |k: &MsgKey, fp_: &[u8; 32], s: &[u8; 32], t: i64| verify_msgkey(k, fp_, s, t).unwrap_err().code();
        assert_eq!(code(&k, &fp(2), &signer, now), "msgkey_signature", "another account");
        assert_eq!(code(&k, &fp(1), &SigningKey::from_bytes(&[9; 32]).verifying_key().to_bytes(), now), "msgkey_signature", "another signer");
        let edits: [fn(&mut MsgKey); 4] = [
            |k: &mut MsgKey| k.epoch += 1,
            |k: &mut MsgKey| k.not_after += 1,
            |k: &mut MsgKey| k.device_id = hex(&[4; 16]),
            |k: &mut MsgKey| k.public = b64(MsgSecret::derive(&[5; 32]).public()),
        ];
        for edit in edits {
            let mut t = k.clone();
            edit(&mut t);
            assert_eq!(code(&t, &fp(1), &signer, now), "msgkey_signature");
        }
        assert_eq!(code(&k, &fp(1), &signer, key_not_after(now)), "msgkey_expired");
        let far = sign_msgkey(&dk, &fp(1), &[3; 16], 4, &sec, now + KEY_LIFETIME_S + CLOCK_SKEW_S + 1);
        assert_eq!(code(&far, &fp(1), &signer, now), "msgkey_invalid", "a key valid for too long");
        let mut junk = k.clone();
        junk.public = b64(&[4u8; 65]); // not a point of the curve
        assert_eq!(code(&junk, &fp(1), &signer, now), "msgkey_invalid");
    }

    #[test]
    fn a_secret_key_round_trips_and_never_prints() {
        let k = MsgSecret::generate().unwrap();
        let back = MsgSecret::from_bytes(&k.to_bytes()[..]).unwrap();
        assert_eq!(back.public(), k.public());
        assert_ne!(MsgSecret::generate().unwrap().public(), k.public());
        assert!(MsgSecret::from_bytes(&[0u8; 32]).is_err(), "zero is not a scalar");
        let printed = format!("{k:?} {:?} {:?} {:?}", ShareKey::generate().unwrap(), RoomKey::generate().unwrap(), WireKey::from_bytes(&[0xab; 32]));
        assert!(!printed.contains("ab") && printed.matches("••••").count() == 4, "{printed}");
    }

    // ── TKM1 ──

    pub(crate) struct Party {
        pub account: String,
        pub fp: [u8; 32],
        pub device: [u8; 16],
        pub epoch: u64,
        pub key: MsgSecret,
    }

    impl Party {
        pub fn new(account: &str, n: u8) -> Self {
            Party { account: account.into(), fp: fp(account.as_bytes()[0]), device: [n; 16], epoch: 1, key: MsgSecret::derive(&[n; 32]) }
        }
        pub fn me(&self) -> Identity<'_> {
            Identity { account: &self.account, fp: self.fp, device_id: self.device, epoch: self.epoch, key: &self.key }
        }
        pub fn target(&self) -> Target {
            Target { account: self.account.clone(), fp: self.fp, key: PeerKey { device_id: self.device, epoch: self.epoch, public: *self.key.public(), not_after: i64::MAX } }
        }
    }

    const NOW: i64 = 1_800_000_000_000;

    fn guard() -> Guard {
        Guard::new(&[], &[], Some("/home/alice"))
    }

    fn text(t: &str, conv: &str) -> Envelope {
        Envelope::new(Kind::Text { text: t.into() }, conv, NOW, 1)
    }

    fn seal1(from: &Party, to: &Party, id: u8, env: &Envelope) -> Vec<u8> {
        let mut s = seal_message(&guard(), &from.me(), &[to.target()], [id; 16], env).unwrap();
        s.remove(0).body
    }

    #[test]
    fn a_message_round_trips_padded_to_256() {
        let (a, b) = (Party::new("alice", 1), Party::new("bob", 2));
        let env = text("Salut, tu as fini le bootstrap ?", "bob");
        let blob = seal1(&a, &b, 9, &env);
        assert_eq!(&blob[..4], b"TKM1");
        assert_eq!((blob.len() - MSG_HEADER_LEN - 65 - 16) % 256, 0);
        let h = parse_header(&blob).unwrap();
        assert_eq!((h.from_device, h.to_device, h.msg_id, h.to_epoch), (a.device, b.device, [9; 16], 1));
        let got = open_message(&blob, &b.me(), &a.target(), NOW, &mut SeenSet::default()).unwrap();
        assert_eq!(got.envelope, env);
        assert_eq!((got.peer.as_str(), got.mine, got.msg_id), ("alice", false, [9; 16]));
        // The size says nothing below 256 bytes.
        assert_eq!(seal1(&a, &b, 1, &text("a", "bob")).len(), seal1(&a, &b, 1, &text(&"z".repeat(120), "bob")).len());
        assert_eq!(seal1(&a, &b, 1, &text(&"z".repeat(400), "bob")).len(), MSG_HEADER_LEN + 65 + 512 + 16);
        // Two seals of the same message differ (fresh ephemeral key).
        assert_ne!(seal1(&a, &b, 9, &env), blob);
    }

    #[test]
    fn a_message_seals_once_per_device_and_my_copy_opens_on_my_other_desktop() {
        let (a1, b1) = (Party::new("alice", 1), Party::new("bob", 2));
        let (mut a2, mut b2) = (Party::new("alice", 3), Party::new("bob", 4));
        a2.epoch = 7;
        b2.epoch = 5;
        let env = text("On se voit au hub ?", "bob");
        let sealed = seal_message(&guard(), &a1.me(), &[b1.target(), b2.target(), a2.target()], [5; 16], &env).unwrap();
        assert_eq!(sealed.iter().map(|s| (*s.device(), s.epoch())).collect::<Vec<_>>(), vec![([2; 16], 1), ([4; 16], 5), ([3; 16], 7)]);
        let copy = open_message(sealed[2].body(), &a2.me(), &a1.target(), NOW, &mut SeenSet::default()).unwrap();
        assert_eq!((copy.peer.as_str(), copy.mine), ("bob", true));
        assert!(open_message(sealed[1].body(), &b2.me(), &a1.target(), NOW, &mut SeenSet::default()).is_ok());
        // Each item opens only on its device.
        assert_eq!(open_message(sealed[0].body(), &b2.me(), &a1.target(), NOW, &mut SeenSet::default()).unwrap_err().code(), "msg_not_for_me");
        // Never to myself, nor to an account outside the conversation, nor to more than 8.
        let c = Party::new("carol", 6);
        for to in [vec![a1.target()], vec![b1.target(), c.target()], vec![b1.target(); 9], vec![]] {
            assert_eq!(seal_message(&guard(), &a1.me(), &to, [5; 16], &env).unwrap_err().code(), "msg_recipients");
        }
    }

    #[test]
    fn a_wrong_recipient_sender_info_or_header_does_not_open() {
        let (a, b) = (Party::new("alice", 1), Party::new("bob", 2));
        let blob = seal1(&a, &b, 9, &text("Coucou", "bob"));
        let open = |blob: &[u8], me: &Identity, from: &Target| open_message(blob, me, from, NOW, &mut SeenSet::default()).map(|_| ()).unwrap_err().code();

        // Wrong recipient: another key on the same device id and epoch.
        let mut eve = Party::new("bob", 2);
        eve.key = MsgSecret::derive(&[66; 32]);
        assert_eq!(open(&blob, &eve.me(), &a.target()), "msg_open_failed");
        // Wrong sender key: Auth mode binds the sender.
        let mut forged = a.target();
        forged.key.public = *MsgSecret::derive(&[77; 32]).public();
        assert_eq!(open(&blob, &b.me(), &forged), "msg_open_failed");
        // Another `info`: either pinned fingerprint differs.
        let mut b_other_fp = Party::new("bob", 2);
        b_other_fp.fp = fp(b'x');
        assert_eq!(open(&blob, &b_other_fp.me(), &a.target()), "msg_open_failed");
        let mut a_other_fp = a.target();
        a_other_fp.fp = fp(b'y');
        assert_eq!(open(&blob, &b.me(), &a_other_fp), "msg_open_failed");

        // Any changed header byte (AAD), `enc` byte, or ciphertext byte.
        for i in (4..blob.len()).step_by(7).chain([5, 6, 30, 54, 69, 70, 134, 135, blob.len() - 1]) {
            let mut t = blob.clone();
            t[i] ^= 1;
            let from = if (6..30).contains(&i) {
                // Make the sender lookup follow the edited header, as the service would.
                let h = parse_header(&t).unwrap();
                Target { key: PeerKey { device_id: h.from_device, epoch: h.from_epoch, ..a.target().key }, ..a.target() }
            } else {
                a.target()
            };
            let mut me = b.me();
            if let Ok(h) = parse_header(&t) {
                me.device_id = h.to_device;
                me.epoch = h.to_epoch;
            }
            assert!(open_message(&t, &me, &from, NOW, &mut SeenSet::default()).is_err(), "byte {i}");
        }
        // Unknown suite, cut short, grown.
        let mut t = blob.clone();
        t[5] = 2;
        assert_eq!(parse_header(&t).unwrap_err().code(), "msg_suite");
        assert_eq!(parse_header(&blob[..blob.len() - 1]).unwrap_err().code(), "msg_invalid");
        assert!(parse_header(&[&blob[..], &[0u8; 256]].concat()).is_ok(), "only the size class is checked here");
        assert_eq!(open(&[&blob[..], &[0u8; 256]].concat(), &b.me(), &a.target()), "msg_open_failed");
    }

    #[test]
    fn a_replayed_old_future_or_misfiled_message_is_refused() {
        let (a, b, c) = (Party::new("alice", 1), Party::new("bob", 2), Party::new("carol", 3));
        let blob = seal1(&a, &b, 9, &text("Une fois", "bob"));
        let mut seen = SeenSet::default();
        assert!(open_message(&blob, &b.me(), &a.target(), NOW, &mut seen).is_ok());
        assert_eq!(open_message(&blob, &b.me(), &a.target(), NOW, &mut seen).unwrap_err().code(), "msg_replay");
        // Re-sealed under the same id: still a replay.
        let again = seal1(&a, &b, 9, &text("Autre texte", "bob"));
        assert_eq!(open_message(&again, &b.me(), &a.target(), NOW, &mut seen).unwrap_err().code(), "msg_replay");
        // A refused message does not burn its id.
        let late = seal1(&a, &b, 10, &text("Vieux", "bob"));
        assert_eq!(open_message(&late, &b.me(), &a.target(), NOW + MSG_MAX_AGE_MS + 1, &mut seen).unwrap_err().code(), "msg_too_old");
        assert_eq!(open_message(&late, &b.me(), &a.target(), NOW - MSG_MAX_AHEAD_MS - 1, &mut seen).unwrap_err().code(), "msg_from_future");
        assert!(open_message(&late, &b.me(), &a.target(), NOW, &mut seen).is_ok());
        seen.prune(NOW + SEEN_KEEP_MS + 1);
        assert!(seen.is_empty());
        // Alice files a message to Bob under her conversation with Carol (`seal_message` would
        // not, a modified client could): Bob refuses it.
        let json = format!(r#"{{"v":1,"kind":"nudge","conv":"{}","sent_at":{NOW},"seq":1}}"#, c.account);
        let misfiled = seal_raw(&a, &b, &pad(json.as_bytes()).unwrap());
        assert_eq!(open_message(&misfiled, &b.me(), &a.target(), NOW, &mut SeenSet::default()).unwrap_err().code(), "msg_wrong_conv");
        // A copy from my own desktop must name someone else.
        let a2 = Party::new("alice", 4);
        let self_conv = seal_message(&guard(), &a.me(), &[a2.target()], [13; 16], &text("Moi", "alice")).unwrap();
        assert_eq!(open_message(self_conv[0].body(), &a2.me(), &a.target(), NOW, &mut SeenSet::default()).unwrap_err().code(), "msg_wrong_conv");
    }

    /// Seals arbitrary plaintext bytes as a TKM1 (to test what the receiver refuses).
    fn seal_raw(from: &Party, to: &Party, plain: &[u8]) -> Vec<u8> {
        let h = Header { suite: SUITE, from_device: from.device, from_epoch: from.epoch, to_device: to.device, to_epoch: to.epoch, msg_id: [1; 16] };
        let aad = h.bytes();
        let (enc, ct) = hpke_seal(&from.key, to.key.public(), &msg_info(&from.fp, &to.fp), &aad, plain, &mut OsRng).unwrap();
        [&aad[..], &enc, &ct].concat()
    }

    #[test]
    fn the_json_is_strict_and_bounded() {
        let (a, b) = (Party::new("alice", 1), Party::new("bob", 2));
        let open = |plain: &[u8]| open_message(&seal_raw(&a, &b, plain), &b.me(), &a.target(), NOW, &mut SeenSet::default()).map(|_| ());
        let padded = |json: &str| pad(json.as_bytes()).unwrap().to_vec();
        let ok = format!(r#"{{"v":1,"kind":{{"text":{{"text":"hé"}}}},"conv":"bob","sent_at":{NOW},"seq":3}}"#);
        assert!(open(&padded(&ok)).is_ok());
        assert!(open(&padded(&format!(r#"{{"v":1,"kind":"nudge","conv":"bob","sent_at":{NOW},"seq":3}}"#))).is_ok());
        for json in [
            format!(r#"{{"v":1,"kind":{{"text":{{"text":"hé"}}}},"conv":"bob","sent_at":{NOW},"seq":3,"x":1}}"#),
            format!(r#"{{"v":1,"kind":{{"text":{{"text":"hé","html":"<b>"}}}},"conv":"bob","sent_at":{NOW},"seq":3}}"#),
            format!(r#"{{"v":1,"kind":{{"exec":{{"cmd":"ls"}}}},"conv":"bob","sent_at":{NOW},"seq":3}}"#),
            format!(r#"{{"v":2,"kind":"nudge","conv":"bob","sent_at":{NOW},"seq":3}}"#),
            format!(r#"{{"v":1,"kind":"nudge","conv":"bob","conv":"bob","sent_at":{NOW},"seq":3}}"#),
            format!(r#"{{"v":1,"kind":{{"text":{{"text":"{}"}}}},"conv":"bob","sent_at":{NOW},"seq":3}}"#, "a".repeat(TEXT_MAX + 1)),
            format!(r#"{{"v":1,"kind":{{"text":{{"text":"a\u0007b"}}}},"conv":"bob","sent_at":{NOW},"seq":3}}"#),
            format!(r#"{{"v":1,"kind":{{"receipt":{{"ids":[],"state":"read"}}}},"conv":"bob","sent_at":{NOW},"seq":3}}"#),
            format!(r#"{{"v":1,"kind":"nudge","conv":"b/../ob","sent_at":{NOW},"seq":3}}"#),
        ] {
            assert_eq!(open(&padded(&json)).unwrap_err().code(), "msg_invalid", "{json}");
        }
        // Padding: not a multiple of 256, a length past the end, or non-zero filler.
        let mut p = padded(&ok);
        p.push(0);
        assert_eq!(open(&p).unwrap_err().code(), "msg_invalid");
        let mut p = padded(&ok);
        p[..4].copy_from_slice(&1000u32.to_be_bytes());
        assert_eq!(open(&p).unwrap_err().code(), "msg_invalid");
        let mut p = padded(&ok);
        *p.last_mut().unwrap() = 1;
        assert_eq!(open(&p).unwrap_err().code(), "msg_invalid");
        // The sender refuses too much text before sealing anything.
        let long = text(&"é".repeat(TEXT_MAX + 1), "bob");
        assert_eq!(seal_message(&guard(), &a.me(), &[b.target()], [1; 16], &long).unwrap_err().code(), "msg_invalid");
        // 2000 four-byte characters still fit in 8 KiB.
        assert!(seal_message(&guard(), &a.me(), &[b.target()], [1; 16], &text(&"🦀".repeat(TEXT_MAX), "bob")).is_ok());
    }

    #[test]
    fn every_kind_round_trips_and_room_kinds_stay_in_the_dev_channel() {
        let (a, b) = (Party::new("alice", 1), Party::new("bob", 2));
        let up = ShareUpload::new("sh_1", b"PK fake zip".to_vec()).unwrap();
        let kinds = vec![
            Kind::Nudge,
            Kind::React { target: hex(&[1; 16]), e: "👍".into() },
            Kind::Receipt { ids: vec![hex(&[1; 16]), hex(&[2; 16])], state: ReceiptState::Read },
            Kind::Share(up.offer(Manifest { kind: "project".into(), title: "my_ls".into(), preview: "Makefile, src/main.c".into(), files: vec!["Makefile".into(), "src/main.c".into()] })),
            Kind::ShareAck { share_id: "sh_1".into() },
        ];
        for (i, k) in kinds.into_iter().enumerate() {
            let env = Envelope::new(k, "bob", NOW, i as u64);
            let got = open_message(&seal1(&a, &b, i as u8, &env), &b.me(), &a.target(), NOW, &mut SeenSet::default()).unwrap();
            assert_eq!(got.envelope, env);
        }
        for k in [Kind::SpaceInvite { room_id: hex(&[3; 16]) }, Kind::RoomKey { room_id: hex(&[3; 16]), epoch: 1, key: RoomKey::generate().unwrap().to_wire() }] {
            assert_eq!(Envelope::new(k, "bob", NOW, 1).validate().is_ok(), crate::cloud::room::ENABLED);
        }
    }

    // ── egress guard ──

    #[test]
    fn the_guard_refuses_a_blocked_plaintext_before_sealing() {
        let (a, b) = (Party::new("alice", 1), Party::new("bob", 2));
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiJmYWtlIn0.c2lnbmF0dXJlLWZha2U";
        for t in [format!("mon jeton : {jwt}"), "regarde /home/alice/secret.txt".into(), "Cookie: user=abc".into()] {
            let err = seal_message(&guard(), &a.me(), &[b.target()], [1; 16], &text(&t, "bob")).unwrap_err();
            assert_eq!(err.code(), "cloud_blocked", "{t}");
            assert!(!err.to_string().contains("eyJ") && !err.to_string().contains("alice"), "the refusal never repeats the secret");
        }
        // The share manifest goes through the same guard.
        let up = ShareUpload::new("sh_1", vec![1, 2, 3]).unwrap();
        let offer = up.offer(Manifest { kind: "file".into(), title: "notes".into(), preview: format!("Bearer {jwt}"), files: vec![] });
        assert_eq!(seal_message(&guard(), &a.me(), &[b.target()], [1; 16], &Envelope::new(Kind::Share(offer), "bob", NOW, 1)).unwrap_err().code(), "cloud_blocked");
    }

    // ── STREAM ──

    fn manifest() -> Manifest {
        Manifest { kind: "file".into(), title: "t".into(), preview: String::new(), files: vec![] }
    }

    fn data(len: usize) -> Vec<u8> {
        (0..len).map(|i| (i * 31 % 251) as u8).collect()
    }

    fn upload(id: &str, d: &[u8]) -> (ShareUpload, Vec<Vec<u8>>) {
        let up = ShareUpload::new(id, d.to_vec()).unwrap();
        let chunks = (0..up.chunks()).map(|n| up.chunk(n).unwrap()).collect();
        (up, chunks)
    }

    fn download(offer: &ShareOffer, chunks: &[Vec<u8>]) -> Result<Vec<u8>> {
        let mut d = ShareDownload::new(offer)?;
        let mut out = Vec::new();
        for c in chunks {
            out.extend(d.open_next(c)?);
        }
        d.finish()?;
        Ok(out)
    }

    #[test]
    fn a_share_round_trips_in_1_mib_chunks() {
        for len in [0, 1, SHARE_CHUNK, SHARE_CHUNK + 1, 2 * SHARE_CHUNK + SHARE_CHUNK / 2] {
            let d = data(len);
            let (up, chunks) = upload("sh_1", &d);
            assert_eq!(chunks.len() as u32, share_chunks(len as u64));
            assert!(chunks.iter().all(|c| c.len() <= SHARE_CHUNK + 16));
            assert_eq!(download(&up.offer(manifest()), &chunks).unwrap(), d, "{len}");
            // Sealing a chunk again (resume) gives the same bytes.
            assert_eq!(up.chunk(0).unwrap(), chunks[0]);
        }
        assert_eq!(share_aad("sh_1"), b"tekboard-share-v1\0sh_1");
        assert_eq!(ShareUpload::new("sh_1", vec![0; SHARE_MAX as usize + 1]).unwrap_err().code(), "share_too_large");
    }

    #[test]
    fn a_truncated_reordered_or_swapped_share_is_refused() {
        let d = data(3 * SHARE_CHUNK - 10);
        let (up, chunks) = upload("sh_1", &d);
        let offer = up.offer(manifest());
        // Truncated: the tail is missing.
        assert_eq!(download(&offer, &chunks[..2]).unwrap_err().code(), "share_truncated");
        // Truncated and re-announced as shorter: the new last chunk is not flagged last.
        let mut short = offer.clone();
        short.size = 2 * SHARE_CHUNK as u64;
        short.chunks = 2;
        assert_eq!(download(&short, &chunks[..2]).unwrap_err().code(), "share_corrupt");
        // Reordered.
        let swapped = vec![chunks[1].clone(), chunks[0].clone(), chunks[2].clone()];
        assert_eq!(download(&offer, &swapped).unwrap_err().code(), "share_corrupt");
        // A chunk of another share, even under the same key.
        let other = ShareUpload::resume("sh_2", d.clone(), up.key().clone(), up.sha256()).unwrap();
        let mut mixed = chunks.clone();
        mixed[1] = other.chunk(1).unwrap();
        assert_eq!(download(&offer, &mixed).unwrap_err().code(), "share_corrupt");
        // An extra chunk, a flipped bit, a wrong hash.
        let mut d2 = ShareDownload::new(&offer).unwrap();
        for c in &chunks {
            d2.open_next(c).unwrap();
        }
        assert_eq!(d2.open_next(&chunks[2]).unwrap_err().code(), "share_invalid");
        let mut flipped = chunks.clone();
        flipped[0][100] ^= 1;
        assert_eq!(download(&offer, &flipped).unwrap_err().code(), "share_corrupt");
        let mut wrong_hash = offer.clone();
        wrong_hash.zip_sha256 = hex(&[0; 32]);
        assert_eq!(download(&wrong_hash, &chunks).unwrap_err().code(), "share_corrupt");
        // Resuming with other bytes would reuse nonces: refused.
        assert_eq!(ShareUpload::resume("sh_1", data(10), up.key().clone(), up.sha256()).unwrap_err().code(), "share_changed");
    }

    // ── TKR1 ──

    fn link_pair() -> (RoomLink, RoomLink) {
        let k = RoomKey::generate().unwrap();
        let k2 = RoomKey::from_wire(&k.to_wire());
        (RoomLink::host(k, [7; 16], fp(b'm'), 3), RoomLink::member(k2, [7; 16], fp(b'm'), 3))
    }

    #[test]
    fn room_frames_round_trip_both_ways() {
        let (mut host, mut member) = link_pair();
        let f = member.seal(b"{\"t\":\"space.hello\"}").unwrap();
        assert_eq!(&f[..4], b"TKR1");
        assert_eq!(f[8], Direction::ToHost as u8);
        assert_eq!(host.open(&f).unwrap(), b"{\"t\":\"space.hello\"}");
        for i in 0..3u8 {
            assert_eq!(member.open(&host.seal(&[i]).unwrap()).unwrap(), vec![i]);
        }
        assert!(member.seal(&vec![0; ROOM_FRAME_MAX]).is_err(), "64 KiB per frame");
    }

    #[test]
    fn a_replayed_reflected_or_foreign_frame_is_refused() {
        let (mut host, mut member) = link_pair();
        let f0 = member.seal(b"a").unwrap();
        let f1 = member.seal(b"b").unwrap();
        assert!(host.open(&f1).is_ok());
        assert_eq!(host.open(&f1).unwrap_err().code(), "room_replay", "same counter");
        assert_eq!(host.open(&f0).unwrap_err().code(), "room_replay", "older counter");
        // My own frame sent back to me: wrong direction. Forcing the direction byte does not
        // help (fresh link, so no counter is in the way): it is in the nonce and the AAD.
        let (mut fresh_host, _) = link_pair();
        let mine = fresh_host.seal(b"c").unwrap();
        assert_eq!(fresh_host.open(&mine).unwrap_err().code(), "room_frame");
        let mut turned = mine.clone();
        turned[8] = Direction::ToHost as u8;
        assert_eq!(fresh_host.open(&turned).unwrap_err().code(), "room_frame");
        // Another epoch, room, or member; a flipped byte. The counter is unchanged after a failure.
        let k = RoomKey::from_wire(&member.key.to_wire());
        let mut other_room = RoomLink::host(k.clone(), [8; 16], fp(b'm'), 3);
        let mut other_member = RoomLink::host(k.clone(), [7; 16], fp(b'n'), 3);
        let mut other_epoch = RoomLink::host(k, [7; 16], fp(b'm'), 4);
        let f2 = member.seal(b"d").unwrap();
        assert!(other_room.open(&f2).is_err());
        assert!(other_member.open(&f2).is_err());
        assert!(other_epoch.open(&f2).is_err());
        let mut bad = f2.clone();
        bad[ROOM_HEADER_LEN] ^= 1;
        assert!(host.open(&bad).is_err());
        let mut bumped = f2.clone();
        bumped[16] ^= 1; // counter edited
        assert!(host.open(&bumped).is_err());
        assert_eq!(host.open(&f2).unwrap(), b"d", "the failures did not move the counter");
    }
}
