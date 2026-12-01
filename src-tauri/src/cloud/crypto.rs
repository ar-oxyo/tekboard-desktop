//! Cryptography of the cloud client. Only proven crates: RustCrypto `aes-gcm`, `p256`
//! (ECDH), `hkdf`, `hmac`, `sha2`, and `ed25519-dalek`. Nothing here invents a primitive;
//! the formats are written down in `docs/alpha/TEKCONNECT.md` (the phone must match them).

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use hkdf::Hkdf;
use hmac::{Hmac, Mac};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

use crate::error::{AppError, Result};

// ───────────────────────────── randomness ─────────────────────────────

/// Bytes from the system generator. An all-zero answer means the generator failed:
/// never a zero key or nonce.
pub fn random<const N: usize>() -> Result<[u8; N]> {
    let mut b = [0u8; N];
    crate::platform::fill_random(&mut b);
    if b.iter().all(|&x| x == 0) {
        return Err(AppError::new("no_randomness", "Le générateur aléatoire du système ne répond pas."));
    }
    Ok(b)
}

/// The message a phone signs to renew its session (`server/src/crypto.rs`,
/// `mobile/src/crypto.ts`): `"TekConnect refresh v1\0" ‖ origin ‖ 0x00 ‖ SHA-256(refresh
/// token) ‖ ts (u64 big-endian) ‖ nonce (16)`. Tests only: the desktop never renews a
/// phone's session, it checks the format against the phone (vectors) and the server (e2e).
#[cfg(test)]
pub fn refresh_message(origin: &str, refresh_token: &str, ts: u64, nonce: &[u8; 16]) -> Vec<u8> {
    let mut m = b"TekConnect refresh v1\0".to_vec();
    m.extend_from_slice(origin.as_bytes());
    m.push(0);
    m.extend_from_slice(&sha256(refresh_token.as_bytes()));
    m.extend_from_slice(&ts.to_be_bytes());
    m.extend_from_slice(nonce);
    m
}

pub fn sha256(data: &[u8]) -> [u8; 32] {
    Sha256::digest(data).into()
}

fn bad(code: &'static str, msg: &str) -> AppError {
    AppError::new(code, msg)
}

// ───────────────────────────── data key K and sync blobs ─────────────────────────────

/// The data key K (32 bytes), erased from memory when dropped.
#[derive(Clone)]
pub struct DataKey(Zeroizing<[u8; 32]>);

impl DataKey {
    pub fn generate() -> Result<Self> {
        Ok(DataKey(Zeroizing::new(random::<32>()?)))
    }
    pub fn from_bytes(b: &[u8]) -> Result<Self> {
        let arr: [u8; 32] = b.try_into().map_err(|_| bad("invalid_key", "Clé de données illisible."))?;
        Ok(DataKey(Zeroizing::new(arr)))
    }
    pub fn bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl std::fmt::Debug for DataKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("DataKey(••••)")
    }
}

/// Sync envelope: `TKS1` ‖ nonce (12) ‖ AES-256-GCM ciphertext and tag (16).
pub const SYNC_MAGIC: &[u8; 4] = b"TKS1";
pub const SYNC_DOMAIN: &[u8] = b"tekboard-sync-v1\0";

/// AAD of a blob: `"tekboard-sync-v1\0"` ‖ category ‖ `0x00` ‖ version (u64 big-endian).
/// A blob moved to another category or served under another version does not open.
pub fn sync_aad(category: &str, version: u64) -> Vec<u8> {
    let mut a = Vec::with_capacity(SYNC_DOMAIN.len() + category.len() + 9);
    a.extend_from_slice(SYNC_DOMAIN);
    a.extend_from_slice(category.as_bytes());
    a.push(0);
    a.extend_from_slice(&version.to_be_bytes());
    a
}

fn gcm(key: &[u8; 32]) -> Aes256Gcm {
    Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key))
}

pub fn seal(k: &DataKey, category: &str, version: u64, plaintext: &[u8]) -> Result<Vec<u8>> {
    seal_with(k, category, version, plaintext, random::<12>()?)
}

/// `seal` with a given nonce: only for the cross-check vectors of the phone.
pub fn seal_with(k: &DataKey, category: &str, version: u64, plaintext: &[u8], nonce: [u8; 12]) -> Result<Vec<u8>> {
    let ct = gcm(k.bytes())
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: plaintext, aad: &sync_aad(category, version) })
        .map_err(|_| bad("seal_failed", "Chiffrement impossible."))?;
    let mut out = Vec::with_capacity(4 + 12 + ct.len());
    out.extend_from_slice(SYNC_MAGIC);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ct);
    Ok(out)
}

pub fn open(k: &DataKey, category: &str, version: u64, blob: &[u8]) -> Result<Vec<u8>> {
    if blob.len() < 4 + 12 + 16 || &blob[..4] != SYNC_MAGIC {
        return Err(bad("not_a_blob", "Copie distante illisible."));
    }
    gcm(k.bytes())
        .decrypt(Nonce::from_slice(&blob[4..16]), Payload { msg: &blob[16..], aad: &sync_aad(category, version) })
        .map_err(|_| bad("open_failed", "Copie distante altérée ou chiffrée avec une autre clé."))
}

/// Refuses a version older than the last one seen for this category (a server serving
/// an old copy). Equal is fine: the same copy read again.
pub fn check_not_rolled_back(category: &str, received: u64, last_seen: u64) -> Result<()> {
    if received < last_seen {
        return Err(AppError::new(
            "rollback",
            format!("Le serveur a renvoyé une ancienne version de « {category} » (version {received}, déjà vu {last_seen}). Elle est refusée."),
        ));
    }
    Ok(())
}

// ───────────────────────────── pairing ─────────────────────────────

pub const OFFER_DOMAIN: &[u8] = b"tekboard-pair-offer-v1";
pub const PAIR_INFO: &[u8] = b"tekboard-pair-v1";

/// The desktop's ephemeral P-256 key for one pairing (in the QR, never stored).
pub struct Ephemeral(SecretKey);

impl Ephemeral {
    pub fn generate() -> Result<Self> {
        // A random scalar; the very rare value outside the field is drawn again.
        for _ in 0..8 {
            let b = Zeroizing::new(random::<32>()?);
            if let Ok(sk) = SecretKey::from_slice(b.as_slice()) {
                return Ok(Ephemeral(sk));
            }
        }
        Err(bad("no_randomness", "Clé éphémère impossible."))
    }
    /// Raw uncompressed point (65 bytes), as WebCrypto exports it.
    pub fn public(&self) -> Vec<u8> {
        self.0.public_key().to_encoded_point(false).as_bytes().to_vec()
    }
    /// The per-device wrapping key W: ECDH, then HKDF-SHA256 with salt = pair id and
    /// info = `"tekboard-pair-v1"` ‖ desktop key ‖ phone key.
    pub fn wrap_key(&self, pair_id: &str, peer: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
        let pk = PublicKey::from_sec1_bytes(peer).map_err(|_| bad("invalid_key", "Clé de l'appareil illisible."))?;
        let shared = p256::ecdh::diffie_hellman(self.0.to_nonzero_scalar(), pk.as_affine());
        derive_wrap_key(pair_id, shared.raw_secret_bytes().as_slice(), &self.public(), peer)
    }
    /// The other side of the same derivation: this key answers the QR's `desktop_pub`
    /// (a second desktop joining an account; the phone does the same in WebCrypto).
    pub fn wrap_key_as_peer(&self, pair_id: &str, desktop_pub: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
        let pk = PublicKey::from_sec1_bytes(desktop_pub).map_err(|_| bad("invalid_key", "Clé du lien illisible."))?;
        let shared = p256::ecdh::diffie_hellman(self.0.to_nonzero_scalar(), pk.as_affine());
        derive_wrap_key(pair_id, shared.raw_secret_bytes().as_slice(), desktop_pub, &self.public())
    }
}

pub fn derive_wrap_key(pair_id: &str, shared: &[u8], desktop_pub: &[u8], peer_pub: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let mut info = Vec::with_capacity(PAIR_INFO.len() + desktop_pub.len() + peer_pub.len());
    info.extend_from_slice(PAIR_INFO);
    info.extend_from_slice(desktop_pub);
    info.extend_from_slice(peer_pub);
    let mut out = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(pair_id.as_bytes()), shared)
        .expand(&info, out.as_mut_slice())
        .map_err(|_| bad("hkdf_failed", "Dérivation impossible."))?;
    Ok(out)
}

/// The bytes the phone (or the second desktop) authenticates with the QR secret:
/// `"tekboard-pair-offer-v1"` ‖ pair id ‖ its P-256 key ‖ its Ed25519 key (desktop only).
pub fn offer_message(pair_id: &str, peer_pub: &[u8], device_pub: Option<&[u8]>) -> Vec<u8> {
    let mut m = OFFER_DOMAIN.to_vec();
    m.extend_from_slice(pair_id.as_bytes());
    m.extend_from_slice(peer_pub);
    if let Some(d) = device_pub {
        m.extend_from_slice(d);
    }
    m
}

pub fn offer_mac(secret: &[u8], msg: &[u8]) -> [u8; 32] {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("HMAC takes any key length");
    m.update(msg);
    m.finalize().into_bytes().into()
}

/// Constant-time check of the offer's HMAC.
pub fn verify_offer_mac(secret: &[u8], msg: &[u8], mac: &[u8]) -> bool {
    let mut m = <Hmac<Sha256> as Mac>::new_from_slice(secret).expect("HMAC takes any key length");
    m.update(msg);
    m.verify_slice(mac).is_ok()
}

/// The 6-digit code shown on both screens: first 4 bytes of SHA-256(desktop key ‖ phone
/// key), as a big-endian number, modulo 1 000 000.
pub fn pairing_code(desktop_pub: &[u8], peer_pub: &[u8]) -> String {
    let h = sha256(&[desktop_pub, peer_pub].concat());
    let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000;
    format!("{n:06}")
}

// ───────────────────────────── pairing envelope (TKP1) ─────────────────────────────

pub const PAIR_MAGIC: &[u8; 4] = b"TKP1";
pub const PAIR_KEY_DOMAIN: &[u8] = b"tekboard-pair-key-v1\0";
pub const PAIR_META_DOMAIN: &[u8] = b"tekboard-pair-meta-v1\0";
pub const PAIR_ENVELOPE_LEN: usize = 4 + 8 + 12 + 48 + 12 + 96;

/// What the pairing envelope tells the new device besides K: the account fingerprint
/// (never taken from the server), and the desktop that paired it (its signing key and id).
#[derive(Clone, Debug, PartialEq)]
pub struct PairMeta {
    pub account_fp: [u8; 32],
    pub signer: [u8; 32],
    pub signer_device: [u8; 16],
}

/// `TKP1` ‖ epoch (8) ‖ nonce (12) ‖ AES-GCM_W(K) (48) ‖ nonce (12) ‖ AES-GCM_W(meta) (96),
/// with AAD `"tekboard-pair-key-v1\0" ‖ epoch` and `"tekboard-pair-meta-v1\0" ‖ epoch`.
/// K is sealed alone so that the phone can unwrap it straight into a non-extractable key.
pub fn seal_pair_envelope(w: &[u8; 32], epoch: u64, k: &DataKey, meta: &PairMeta) -> Result<Vec<u8>> {
    seal_pair_envelope_with(w, epoch, k, meta, random::<12>()?, random::<12>()?)
}

pub fn seal_pair_envelope_with(w: &[u8; 32], epoch: u64, k: &DataKey, meta: &PairMeta, n1: [u8; 12], n2: [u8; 12]) -> Result<Vec<u8>> {
    if n1 == n2 {
        return Err(bad("seal_failed", "Chiffrement impossible."));
    }
    let e = epoch.to_be_bytes();
    let g = gcm(w);
    let ck = g
        .encrypt(Nonce::from_slice(&n1), Payload { msg: k.bytes(), aad: &[PAIR_KEY_DOMAIN, &e].concat() })
        .map_err(|_| bad("seal_failed", "Chiffrement impossible."))?;
    let m = Zeroizing::new([meta.account_fp.as_slice(), &meta.signer, &meta.signer_device].concat());
    let cm = g
        .encrypt(Nonce::from_slice(&n2), Payload { msg: &m, aad: &[PAIR_META_DOMAIN, &e].concat() })
        .map_err(|_| bad("seal_failed", "Chiffrement impossible."))?;
    Ok([PAIR_MAGIC.as_slice(), &e, &n1, &ck, &n2, &cm].concat())
}

pub fn open_pair_envelope(w: &[u8; 32], blob: &[u8]) -> Result<(u64, DataKey, PairMeta)> {
    let err = || bad("invalid_wrapped_key", "Enveloppe d'association illisible ou altérée.");
    if blob.len() != PAIR_ENVELOPE_LEN || &blob[..4] != PAIR_MAGIC {
        return Err(err());
    }
    let e: [u8; 8] = blob[4..12].try_into().expect("8 bytes");
    let g = gcm(w);
    let k = g
        .decrypt(Nonce::from_slice(&blob[12..24]), Payload { msg: &blob[24..72], aad: &[PAIR_KEY_DOMAIN, &e].concat() })
        .map_err(|_| err())?;
    let m = Zeroizing::new(
        g.decrypt(Nonce::from_slice(&blob[72..84]), Payload { msg: &blob[84..], aad: &[PAIR_META_DOMAIN, &e].concat() })
            .map_err(|_| err())?,
    );
    let meta = PairMeta {
        account_fp: m[..32].try_into().expect("32"),
        signer: m[32..64].try_into().expect("32"),
        signer_device: m[64..80].try_into().expect("16"),
    };
    Ok((u64::from_be_bytes(e), DataKey::from_bytes(&Zeroizing::new(k))?, meta))
}

// ───────────────────────────── K for a device of the log (TKW2) ─────────────────────────────

pub const WRAP2_MAGIC: &[u8; 4] = b"TKW2";
pub const WRAP2_DOMAIN: &[u8] = b"tekboard-wrap-v2\0";
pub const WRAP2_INFO: &[u8] = b"tekboard-wrap-v2";
pub const WRAP2_SIG_DOMAIN: &[u8] = b"tekboard-wrap-v2-sig\0";
pub const WRAP2_LEN: usize = 4 + 8 + 16 + 65 + 12 + 48 + 32 + 64;

impl Ephemeral {
    /// The 32-byte scalar, to keep a device's receiving key in `secrets.json`.
    pub fn secret_bytes(&self) -> Zeroizing<[u8; 32]> {
        let mut a = Zeroizing::new([0u8; 32]);
        a.copy_from_slice(&self.0.to_bytes());
        a
    }
    pub fn from_secret(b: &[u8]) -> Result<Self> {
        SecretKey::from_slice(b).map(Ephemeral).map_err(|_| bad("invalid_key", "Clé de réception illisible."))
    }
    fn shared(&self, peer: &[u8]) -> Result<Zeroizing<Vec<u8>>> {
        let pk = PublicKey::from_sec1_bytes(peer).map_err(|_| bad("invalid_key", "Clé de l'appareil illisible."))?;
        let s = p256::ecdh::diffie_hellman(self.0.to_nonzero_scalar(), pk.as_affine());
        Ok(Zeroizing::new(s.raw_secret_bytes().to_vec()))
    }
}

fn wrap2_key(shared: &[u8], device_id: &[u8; 16], eph_pub: &[u8], recipient: &[u8]) -> Result<Zeroizing<[u8; 32]>> {
    let info = [WRAP2_INFO, eph_pub, recipient].concat();
    let mut out = Zeroizing::new([0u8; 32]);
    Hkdf::<Sha256>::new(Some(device_id), shared)
        .expand(&info, out.as_mut_slice())
        .map_err(|_| bad("hkdf_failed", "Dérivation impossible."))?;
    Ok(out)
}

fn wrap2_aad(epoch: u64, device_id: &[u8; 16]) -> Vec<u8> {
    [WRAP2_DOMAIN, &epoch.to_be_bytes(), device_id].concat()
}

/// K for one device of the log, by any desktop: ECDH between a fresh key and the device's
/// receiving key (from its signed entry), HKDF (salt = device id), AES-GCM, then signed by
/// this desktop so that the device knows who sent it (and the server cannot):
/// `TKW2` ‖ epoch ‖ device id ‖ ephemeral key (65) ‖ nonce ‖ ciphertext (48) ‖ signer (32) ‖ signature (64).
pub fn wrap_for_device(recipient: &[u8; 65], device_id: &[u8; 16], epoch: u64, k: &DataKey, signer: &ed25519_dalek::SigningKey) -> Result<Vec<u8>> {
    wrap_for_device_with(recipient, device_id, epoch, k, signer, &Ephemeral::generate()?, random::<12>()?)
}

pub fn wrap_for_device_with(recipient: &[u8; 65], device_id: &[u8; 16], epoch: u64, k: &DataKey, signer: &ed25519_dalek::SigningKey, eph: &Ephemeral, nonce: [u8; 12]) -> Result<Vec<u8>> {
    use ed25519_dalek::Signer as _;
    let eph_pub = eph.public();
    let w = wrap2_key(&eph.shared(recipient)?, device_id, &eph_pub, recipient)?;
    let ct = gcm(&w)
        .encrypt(Nonce::from_slice(&nonce), Payload { msg: k.bytes(), aad: &wrap2_aad(epoch, device_id) })
        .map_err(|_| bad("seal_failed", "Chiffrement impossible."))?;
    let mut out = [WRAP2_MAGIC.as_slice(), &epoch.to_be_bytes(), device_id, &eph_pub, &nonce, &ct, &signer.verifying_key().to_bytes()].concat();
    let sig = signer.sign(&[WRAP2_SIG_DOMAIN, &out].concat()).to_bytes();
    out.extend_from_slice(&sig);
    Ok(out)
}

/// Reads the magic of a wrapped key: `TKP1` (from the pairing) or `TKW2` (a rotation).
pub fn wrapped_kind(blob: &[u8]) -> Option<&'static str> {
    match blob.get(..4)? {
        b"TKP1" => Some("pair"),
        b"TKW2" => Some("rotation"),
        _ => None,
    }
}

pub fn wrapped_epoch(blob: &[u8]) -> Option<u64> {
    Some(u64::from_be_bytes(blob.get(4..12)?.try_into().ok()?))
}

/// Opens a `TKW2` for this device. `trusted` says whether a desktop signing key may hand
/// out K (it comes from the verified device log). Returns the epoch, K and the signer.
pub fn unwrap_for_device(own: &Ephemeral, device_id: &[u8; 16], blob: &[u8], trusted: impl Fn(&[u8; 32]) -> bool) -> Result<(u64, DataKey, [u8; 32])> {
    let err = |m: &str| bad("invalid_wrapped_key", m);
    if blob.len() != WRAP2_LEN || &blob[..4] != WRAP2_MAGIC {
        return Err(err("Clé enveloppée illisible."));
    }
    let signed_len = WRAP2_LEN - 64;
    let signer: [u8; 32] = blob[signed_len - 32..signed_len].try_into().expect("32");
    let sig: [u8; 64] = blob[signed_len..].try_into().expect("64");
    let vk = ed25519_dalek::VerifyingKey::from_bytes(&signer).map_err(|_| err("Clé enveloppée mal signée."))?;
    if vk.is_weak() || vk.verify_strict(&[WRAP2_SIG_DOMAIN, &blob[..signed_len]].concat(), &ed25519_dalek::Signature::from_bytes(&sig)).is_err() {
        return Err(err("Clé enveloppée mal signée : refusée."));
    }
    if !trusted(&signer) {
        return Err(bad("untrusted_wrap", "Cette clé a été envoyée par un appareil absent de ton journal : refusée."));
    }
    if blob[12..28] != device_id[..] {
        return Err(err("Cette clé était destinée à un autre appareil."));
    }
    let epoch = u64::from_be_bytes(blob[4..12].try_into().expect("8"));
    let eph_pub = &blob[28..93];
    let own_pub = own.public();
    let w = wrap2_key(&own.shared(eph_pub)?, device_id, eph_pub, &own_pub)?;
    let k = gcm(&w)
        .decrypt(Nonce::from_slice(&blob[93..105]), Payload { msg: &blob[105..153], aad: &wrap2_aad(epoch, device_id) })
        .map_err(|_| err("Clé enveloppée altérée."))?;
    Ok((epoch, DataKey::from_bytes(&Zeroizing::new(k))?, signer))
}

// ───────────────────────────── encodings, fingerprints, codes ─────────────────────────────

const B32: &[u8; 32] = b"abcdefghijklmnopqrstuvwxyz234567";

/// RFC 4648 base32, lowercase, without padding.
pub fn base32(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(5) * 8);
    let (mut buf, mut bits) = (0u32, 0u32);
    for &b in data {
        buf = (buf << 8) | b as u32;
        bits += 8;
        while bits >= 5 {
            bits -= 5;
            out.push(B32[((buf >> bits) & 31) as usize] as char);
        }
    }
    if bits > 0 {
        out.push(B32[((buf << (5 - bits)) & 31) as usize] as char);
    }
    out
}

pub fn unbase32(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() * 5 / 8);
    let (mut buf, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = B32.iter().position(|&x| x == c.to_ascii_lowercase())? as u32;
        buf = (buf << 5) | v;
        bits += 5;
        if bits >= 8 {
            bits -= 8;
            out.push((buf >> bits) as u8);
            buf &= (1 << bits) - 1;
        }
    }
    // Leftover bits must be zero padding.
    (buf == 0).then_some(out)
}

/// Hex SHA-256 of an account key, as the server shows it.
pub fn fingerprint(pubkey: &[u8]) -> String {
    sha256(pubkey).iter().map(|b| format!("{b:02x}")).collect()
}

/// The fingerprint prefix carried in an invitation link: 16 bytes, base32 (26 characters).
pub fn fingerprint_prefix(pubkey: &[u8]) -> String {
    base32(&sha256(pubkey)[..16])
}

/// The safety code to compare out of band: 4 groups of 4 digits from the fingerprint.
pub fn safety_code(pubkey: &[u8]) -> String {
    safety_code_of(&sha256(pubkey))
}

/// The same code from a fingerprint (the 32 bytes of SHA-256).
pub fn safety_code_of(fp: &[u8]) -> String {
    fp.chunks(4)
        .take(4)
        .map(|c| format!("{:04}", u32::from_be_bytes([c[0], c[1], c[2], c[3]]) % 10_000))
        .collect::<Vec<_>>()
        .join(" ")
}

// ───────────────────────────── recovery kit ─────────────────────────────

pub const RECOVERY_PREFIX: &str = "TKR1";

/// The recovery code: `TKR1-` then the 32-byte Ed25519 seed and a 2-byte checksum in
/// base32, by groups of 4. Shown once, never written to disk by TekBoard.
pub fn recovery_code(seed: &[u8; 32]) -> String {
    let sum = sha256(&[b"tekboard-recovery-v1".as_slice(), seed].concat());
    let body = base32(&[seed.as_slice(), &sum[..2]].concat()).to_uppercase();
    let groups: Vec<String> = body.as_bytes().chunks(4).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
    format!("{RECOVERY_PREFIX}-{}", groups.join("-"))
}

/// Reads a typed or pasted code (case, spaces and dashes do not matter). A typo fails
/// the checksum instead of giving another key.
pub fn parse_recovery_code(code: &str) -> Result<Zeroizing<[u8; 32]>> {
    let err = || bad("invalid_recovery", "Ce code de récupération n'est pas valide. Vérifie chaque groupe.");
    let flat: String = code.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    let body = flat.strip_prefix(&RECOVERY_PREFIX.to_lowercase()).ok_or_else(err)?;
    let raw = Zeroizing::new(unbase32(body).ok_or_else(err)?);
    if raw.len() != 34 {
        return Err(err());
    }
    let seed: [u8; 32] = raw[..32].try_into().expect("32 bytes");
    let sum = sha256(&[b"tekboard-recovery-v1".as_slice(), &seed].concat());
    if raw[32..] != sum[..2] {
        return Err(err());
    }
    Ok(Zeroizing::new(seed))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// The phone's side of the pairing, as the PWA will do it with WebCrypto.
    pub struct Phone {
        pub key: Ephemeral,
    }

    impl Phone {
        pub fn new() -> Self {
            Phone { key: Ephemeral::generate().unwrap() }
        }
        pub fn wrap_key(&self, pair_id: &str, desktop_pub: &[u8]) -> Zeroizing<[u8; 32]> {
            self.key.wrap_key_as_peer(pair_id, desktop_pub).unwrap()
        }
    }

    #[test]
    fn sync_blob_round_trip_and_aad_binding() {
        let k = DataKey::generate().unwrap();
        let blob = seal(&k, "agenda", 7, b"{\"events\":[]}").unwrap();
        assert_eq!(&blob[..4], SYNC_MAGIC);
        assert_eq!(open(&k, "agenda", 7, &blob).unwrap(), b"{\"events\":[]}");
        assert!(open(&k, "tasks", 7, &blob).is_err(), "category is in the AAD");
        assert!(open(&k, "agenda", 6, &blob).is_err(), "version is in the AAD");
        assert!(open(&DataKey::generate().unwrap(), "agenda", 7, &blob).is_err(), "another K");
        let mut t = blob.clone();
        *t.last_mut().unwrap() ^= 1;
        assert!(open(&k, "agenda", 7, &t).is_err(), "tampered");
        assert_ne!(seal(&k, "agenda", 7, b"x").unwrap(), seal(&k, "agenda", 7, b"x").unwrap(), "fresh nonce each time");
    }

    #[test]
    fn rollback_is_refused_with_a_clear_message() {
        assert!(check_not_rolled_back("agenda", 5, 5).is_ok());
        assert!(check_not_rolled_back("agenda", 6, 5).is_ok());
        let e = check_not_rolled_back("agenda", 4, 5).unwrap_err();
        assert_eq!(e.code(), "rollback");
        assert!(e.to_string().contains("ancienne version"));
    }

    #[test]
    fn pairing_both_sides_derive_the_same_wrap_key_and_code() {
        let desk = Ephemeral::generate().unwrap();
        let phone = Phone::new();
        let pair_id = "0123456789abcdef0123456789abcdef";
        let w_desk = desk.wrap_key(pair_id, &phone.key.public()).unwrap();
        let w_phone = phone.wrap_key(pair_id, &desk.public());
        assert_eq!(*w_desk, *w_phone);
        assert_eq!(pairing_code(&desk.public(), &phone.key.public()).len(), 6);
        assert_ne!(*desk.wrap_key("ffffffffffffffffffffffffffffffff", &phone.key.public()).unwrap(), *w_phone, "salted by the pair id");

        let k = DataKey::generate().unwrap();
        let meta = PairMeta { account_fp: [1; 32], signer: [2; 32], signer_device: [3; 16] };
        let env = seal_pair_envelope(&w_desk, 3, &k, &meta).unwrap();
        assert_eq!(env.len(), PAIR_ENVELOPE_LEN);
        let (epoch, k2, m2) = open_pair_envelope(&w_phone, &env).unwrap();
        assert_eq!((epoch, k2.bytes(), &m2), (3, k.bytes(), &meta));
        let mut t = env.clone();
        t[5] ^= 1; // epoch changed: the AAD no longer matches
        assert!(open_pair_envelope(&w_phone, &t).is_err());
        let mut t = env.clone();
        t[100] ^= 1; // the fingerprint part is authenticated too
        assert!(open_pair_envelope(&w_phone, &t).is_err());
        assert!(open_pair_envelope(&[0u8; 32], &env).is_err(), "another W");
        assert!(desk.wrap_key(pair_id, &[4u8; 65]).is_err(), "a point off the curve");
    }

    #[test]
    fn rotation_wraps_k_for_a_device_key_signed_by_the_sending_desktop() {
        let phone = Ephemeral::generate().unwrap();
        let pk: [u8; 65] = phone.public().try_into().unwrap();
        let desk = ed25519_dalek::SigningKey::from_bytes(&[7u8; 32]);
        let dk = desk.verifying_key().to_bytes();
        let id = [5u8; 16];
        let k = DataKey::generate().unwrap();
        let w = wrap_for_device(&pk, &id, 4, &k, &desk).unwrap();
        assert_eq!(w.len(), WRAP2_LEN);
        assert_eq!((wrapped_kind(&w), wrapped_epoch(&w)), (Some("rotation"), Some(4)));
        let (epoch, k2, signer) = unwrap_for_device(&phone, &id, &w, |s| s == &dk).unwrap();
        assert_eq!((epoch, k2.bytes(), signer), (4, k.bytes(), dk));
        // Signed by a key the log does not trust (the server's own): refused.
        let server = ed25519_dalek::SigningKey::from_bytes(&[9u8; 32]);
        let forged = wrap_for_device(&pk, &id, 5, &DataKey::generate().unwrap(), &server).unwrap();
        assert_eq!(unwrap_for_device(&phone, &id, &forged, |s| s == &dk).unwrap_err().code(), "untrusted_wrap");
        // Any changed byte breaks the signature; another device id or key does not open it.
        for i in [5, 20, 40, 100, 160] {
            let mut t = w.clone();
            t[i] ^= 1;
            assert!(unwrap_for_device(&phone, &id, &t, |_| true).is_err(), "byte {i}");
        }
        assert!(unwrap_for_device(&phone, &[6u8; 16], &w, |_| true).is_err());
        assert!(unwrap_for_device(&Ephemeral::generate().unwrap(), &id, &w, |_| true).is_err());
        // The receiving key survives a round trip through secrets.json.
        let back = Ephemeral::from_secret(phone.secret_bytes().as_slice()).unwrap();
        assert_eq!(back.public(), phone.public());
    }

    #[test]
    fn offer_mac_covers_every_field() {
        let secret = [5u8; 32];
        let msg = offer_message("abc", &[4u8; 65], None);
        let mac = offer_mac(&secret, &msg);
        assert!(verify_offer_mac(&secret, &msg, &mac));
        assert!(!verify_offer_mac(&[6u8; 32], &msg, &mac));
        assert!(!verify_offer_mac(&secret, &offer_message("abd", &[4u8; 65], None), &mac));
        assert!(!verify_offer_mac(&secret, &offer_message("abc", &[4u8; 65], Some(&[1u8; 32])), &mac), "device key is covered");
        assert!(!verify_offer_mac(&secret, &msg, &mac[..31]));
    }

    #[test]
    fn pairing_code_matches_the_documented_formula() {
        // SHA-256 of 65 bytes 0x04… and 65 bytes 0x05…, first 4 bytes mod 10^6.
        let (a, b) = ([4u8; 65], [5u8; 65]);
        let h = sha256(&[a.as_slice(), &b].concat());
        let n = u32::from_be_bytes([h[0], h[1], h[2], h[3]]) % 1_000_000;
        assert_eq!(pairing_code(&a, &b), format!("{n:06}"));
        assert_ne!(pairing_code(&a, &b), pairing_code(&b, &a), "order matters: desktop first");
    }

    #[test]
    fn base32_round_trip_and_rfc_vectors() {
        assert_eq!(base32(b"foobar"), "mzxw6ytboi");
        assert_eq!(base32(b"f"), "my");
        for n in 0..40 {
            let d: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(unbase32(&base32(&d)).unwrap(), d);
        }
        assert!(unbase32("m1").is_none());
    }

    #[test]
    fn fingerprint_prefix_and_safety_code() {
        let pk = [9u8; 32];
        assert_eq!(fingerprint_prefix(&pk).len(), 26);
        assert!(fingerprint(&pk).starts_with(&format!("{:02x}", sha256(&pk)[0])));
        let code = safety_code(&pk);
        assert_eq!(code.len(), 19);
        assert!(code.split(' ').all(|g| g.len() == 4 && g.chars().all(|c| c.is_ascii_digit())));
        assert_ne!(safety_code(&[8u8; 32]), code);
    }

    #[test]
    fn recovery_code_round_trip_and_typo_detection() {
        let seed = random::<32>().unwrap();
        let code = recovery_code(&seed);
        assert!(code.starts_with("TKR1-"));
        assert_eq!(*parse_recovery_code(&code).unwrap(), seed);
        assert_eq!(*parse_recovery_code(&code.to_lowercase().replace('-', " ")).unwrap(), seed);
        // One character changed: refused, never another key.
        let mut chars: Vec<char> = code.chars().collect();
        let i = 10;
        chars[i] = if chars[i] == 'A' { 'B' } else { 'A' };
        assert!(parse_recovery_code(&chars.into_iter().collect::<String>()).is_err());
        assert!(parse_recovery_code("TKR1-AAAA").is_err());
        assert!(parse_recovery_code("hello").is_err());
    }

    #[test]
    fn debug_never_shows_k() {
        let k = DataKey::from_bytes(&[0x41; 32]).unwrap();
        assert_eq!(format!("{k:?}"), "DataKey(••••)");
    }
}
