//! The shared keyring: the account's device log, append-only on the server, each entry
//! signed by a desktop (docs/alpha/TEKCONNECT.md, « Journal des appareils »).
//!
//! Trust starts at the account key, whose fingerprint this computer holds out of band
//! (its own key, or the encrypted pairing envelope for a linked desktop). Entry 0 is that
//! key adding itself. A desktop added by a trusted signer becomes a signer once it has
//! countersigned (`vouch`) the desktop that linked it: the two sign each other. A device
//! counts only if its `add` traces back to the root this way; anything else in the log
//! (or in the server's device list) is ignored and reported, so a server that injects a
//! device never receives K. The chain is hashed, and the last head seen is remembered:
//! a log cut short or rewritten is refused.

use std::collections::{BTreeMap, HashSet};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use ed25519_dalek::{Signer, SigningKey, VerifyingKey};
use serde::{Deserialize, Serialize};

use super::crypto::sha256;
use crate::error::{AppError, Result};

pub const DOMAIN: &[u8] = b"tekboard-devlog-v1\0";
pub const OP_ADD: u8 = 1;
pub const OP_REVOKE: u8 = 2;
pub const OP_VOUCH: u8 = 3;
pub const KIND_DESKTOP: u8 = 1;
pub const KIND_MOBILE: u8 = 2;

/// One entry, exactly as the server stores and returns it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub seq: u64,
    pub prev: String,
    pub op: String,
    pub device_id: String,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enc_pub: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_pub: Option<String>,
    pub signer: String,
    pub sig: String,
}

/// What an entry says, before it is signed.
#[derive(Clone, Debug, PartialEq)]
pub struct Statement {
    pub op: u8,
    pub device_id: [u8; 16],
    pub kind: u8,
    pub enc_pub: Option<[u8; 65]>,
    pub sign_pub: Option<[u8; 32]>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub kind: u8,
    pub enc_pub: [u8; 65],
    pub sign_pub: Option<[u8; 32]>,
    pub added_by: [u8; 32],
    pub vouched: bool,
    pub active: bool,
}

/// The log as this computer believes it.
#[derive(Clone, Debug, Default)]
pub struct View {
    /// Devices whose `add` traces back to the account key (hex id → device).
    pub devices: BTreeMap<String, Device>,
    /// Keys whose signatures count from now on.
    pub signers: HashSet<[u8; 32]>,
    /// Entries ignored, with the reason (`seq: reason`).
    pub rejected: Vec<String>,
    /// `(seq, hash)` of the last entry, to remember.
    pub head: Option<(u64, [u8; 32])>,
}

impl View {
    pub fn trusted(&self, id: &str) -> Option<&Device> {
        self.devices.get(id).filter(|d| d.active)
    }
    /// Next `(seq, prev)` to append after this log.
    pub fn next(&self) -> (u64, [u8; 32]) {
        match self.head {
            Some((seq, hash)) => (seq + 1, hash),
            None => (0, [0u8; 32]),
        }
    }
}

fn bad(code: &'static str, msg: &str) -> AppError {
    AppError::new(code, msg)
}

pub fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn unhex16(s: &str) -> Option<[u8; 16]> {
    if s.len() != 32 {
        return None;
    }
    let mut out = [0u8; 16];
    for (i, o) in out.iter_mut().enumerate() {
        *o = u8::from_str_radix(s.get(2 * i..2 * i + 2)?, 16).ok()?;
    }
    Some(out)
}

fn b64(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

fn fixed<const N: usize>(s: &str) -> Option<[u8; N]> {
    URL_SAFE_NO_PAD.decode(s.as_bytes()).ok()?.try_into().ok()
}

/// The signed bytes (same layout as `server/src/devlog.rs` and `mobile/src/crypto.ts`).
pub fn message(seq: u64, prev: &[u8; 32], s: &Statement, signer: &[u8; 32]) -> Vec<u8> {
    let mut m = Vec::with_capacity(DOMAIN.len() + 8 + 32 + 1 + 16 + 1 + 65 + 32 + 32);
    m.extend_from_slice(DOMAIN);
    m.extend_from_slice(&seq.to_be_bytes());
    m.extend_from_slice(prev);
    m.push(s.op);
    m.extend_from_slice(&s.device_id);
    m.push(s.kind);
    m.extend_from_slice(s.enc_pub.as_ref().map(|k| k.as_slice()).unwrap_or(&[0u8; 65]));
    m.extend_from_slice(s.sign_pub.as_ref().map(|k| k.as_slice()).unwrap_or(&[0u8; 32]));
    m.extend_from_slice(signer);
    m
}

pub fn entry_hash(message: &[u8], sig: &[u8; 64]) -> [u8; 32] {
    sha256(&[message, sig.as_slice()].concat())
}

pub fn sign(key: &SigningKey, seq: u64, prev: &[u8; 32], s: &Statement) -> LogEntry {
    let signer = key.verifying_key().to_bytes();
    let msg = message(seq, prev, s, &signer);
    let sig = key.sign(&msg).to_bytes();
    LogEntry {
        seq,
        prev: b64(prev),
        op: match s.op {
            OP_ADD => "add",
            OP_REVOKE => "revoke",
            _ => "vouch",
        }
        .into(),
        device_id: hex(&s.device_id),
        kind: if s.kind == KIND_DESKTOP { "desktop" } else { "mobile" }.into(),
        enc_pub: s.enc_pub.map(|k| b64(&k)),
        sign_pub: s.sign_pub.map(|k| b64(&k)),
        signer: b64(&signer),
        sig: b64(&sig),
    }
}

struct Decoded {
    st: Statement,
    prev: [u8; 32],
    signer: [u8; 32],
    msg: Vec<u8>,
    sig: [u8; 64],
}

fn decode(e: &LogEntry) -> Option<Decoded> {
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
    let enc_pub = match e.enc_pub.as_deref() {
        Some(s) => Some(fixed::<65>(s).filter(|k| k[0] == 4)?),
        None => None,
    };
    let sign_pub = match e.sign_pub.as_deref() {
        Some(s) => Some(fixed::<32>(s)?),
        None => None,
    };
    let st = Statement { op, device_id: unhex16(&e.device_id)?, kind, enc_pub, sign_pub };
    let prev = fixed::<32>(&e.prev)?;
    let signer = fixed::<32>(&e.signer)?;
    let sig = fixed::<64>(&e.sig)?;
    let msg = message(e.seq, &prev, &st, &signer);
    Some(Decoded { st, prev, signer, msg, sig })
}

fn verify_sig(signer: &[u8; 32], msg: &[u8], sig: &[u8; 64]) -> bool {
    let Ok(k) = VerifyingKey::from_bytes(signer) else { return false };
    !k.is_weak() && k.verify_strict(msg, &ed25519_dalek::Signature::from_bytes(sig)).is_ok()
}

/// Checks the whole log against the account fingerprint and the last head seen.
/// A broken chain, a root that is not the account key, or a log that no longer holds the
/// head seen before is refused outright; a single entry that does not trace back to the
/// root is ignored and listed in `rejected`.
pub fn verify(entries: &[LogEntry], account_fp: &[u8; 32], last_seen: Option<(u64, [u8; 32])>) -> Result<View> {
    let mut view = View::default();
    let mut prev_hash = [0u8; 32];
    let mut hashes = Vec::with_capacity(entries.len());
    for (i, e) in entries.iter().enumerate() {
        let d = decode(e).ok_or_else(|| bad("devlog_invalid", "Journal des appareils illisible : refusé."))?;
        if e.seq != i as u64 || d.prev != prev_hash {
            return Err(bad("devlog_broken", "Journal des appareils falsifié (chaîne rompue) : refusé."));
        }
        prev_hash = entry_hash(&d.msg, &d.sig);
        hashes.push(prev_hash);
        let sig_ok = verify_sig(&d.signer, &d.msg, &d.sig);
        if i == 0 {
            let root_ok = sig_ok
                && d.st.op == OP_ADD
                && d.st.kind == KIND_DESKTOP
                && d.st.sign_pub == Some(d.signer)
                && &sha256(&d.signer) == account_fp;
            let Some(enc) = d.st.enc_pub.filter(|_| root_ok) else {
                return Err(bad("devlog_root", "Le journal des appareils ne part pas de la clé de ton compte : refusé."));
            };
            view.signers.insert(d.signer);
            view.devices.insert(hex(&d.st.device_id), Device { kind: KIND_DESKTOP, enc_pub: enc, sign_pub: Some(d.signer), added_by: d.signer, vouched: true, active: true });
            continue;
        }
        let reject = |view: &mut View, why: &str| view.rejected.push(format!("{i}: {why}"));
        if !sig_ok {
            reject(&mut view, "signature invalide");
            continue;
        }
        // A countersignature comes from a desktop added but not vouched yet; anything else
        // from a current signer.
        let pending_desktop = view.devices.values().any(|x| x.active && x.sign_pub == Some(d.signer) && !x.vouched);
        let allowed = if d.st.op == OP_VOUCH { pending_desktop } else { view.signers.contains(&d.signer) };
        if !allowed {
            reject(&mut view, "signé par une clé inconnue");
            continue;
        }
        let id = hex(&d.st.device_id);
        match d.st.op {
            OP_ADD => {
                let Some(enc) = d.st.enc_pub else {
                    reject(&mut view, "sans clé");
                    continue;
                };
                if view.devices.contains_key(&id) || (d.st.kind == KIND_DESKTOP) != d.st.sign_pub.is_some() {
                    reject(&mut view, "ajout en double ou incomplet");
                    continue;
                }
                view.devices.insert(id, Device { kind: d.st.kind, enc_pub: enc, sign_pub: d.st.sign_pub, added_by: d.signer, vouched: false, active: true });
            }
            OP_REVOKE => match view.devices.get_mut(&id).filter(|x| x.active) {
                Some(dev) => {
                    dev.active = false;
                    if let Some(k) = dev.sign_pub {
                        view.signers.remove(&k);
                    }
                }
                None => reject(&mut view, "révocation d'un appareil inconnu"),
            },
            _ => {
                // The new desktop (signer) countersigns the one that added it: from then
                // on, its own signatures count.
                let target_ok = view.devices.get(&id).is_some_and(|t| t.active && t.sign_pub.is_some() && t.sign_pub == d.st.sign_pub);
                let me = view.devices.values_mut().find(|x| x.active && x.sign_pub == Some(d.signer) && !x.vouched);
                match me {
                    Some(me) if target_ok && Some(me.added_by) == d.st.sign_pub => {
                        me.vouched = true;
                        view.signers.insert(d.signer);
                    }
                    _ => reject(&mut view, "contre-signature sans objet"),
                }
            }
        }
    }
    if let Some((seq, hash)) = last_seen {
        if hashes.get(seq as usize) != Some(&hash) {
            return Err(bad("devlog_rollback", "Le serveur a renvoyé un journal des appareils plus ancien ou réécrit : refusé."));
        }
    }
    view.head = hashes.last().map(|h| (hashes.len() as u64 - 1, *h));
    Ok(view)
}

/// Who receives the new K at a rotation: every other device of the server's list whose
/// entry traces back to the root, except those this computer revoked. The rest is ignored
/// (listed by name).
pub fn plan_rotation<'a>(view: &View, server: &'a [(String, String)], own_id: &str, revoked: &[String]) -> (Vec<(&'a str, [u8; 65])>, Vec<String>) {
    let mut wrap = Vec::new();
    let mut ignored = Vec::new();
    for (id, name) in server.iter().filter(|(id, _)| id != own_id) {
        match view.trusted(id).filter(|_| !revoked.contains(id)) {
            Some(d) => wrap.push((id.as_str(), d.enc_pub)),
            None => ignored.push(name.clone()),
        }
    }
    (wrap, ignored)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn key(n: u8) -> SigningKey {
        SigningKey::from_bytes(&[n; 32])
    }
    pub fn id(n: u8) -> [u8; 16] {
        [n; 16]
    }
    pub fn enc(n: u8) -> [u8; 65] {
        let mut k = [n; 65];
        k[0] = 4;
        k
    }

    /// Appends a signed statement to a log under construction.
    pub fn push(log: &mut Vec<LogEntry>, k: &SigningKey, s: Statement) {
        let (seq, prev) = match log.last() {
            Some(e) => {
                let d = decode(e).unwrap();
                (e.seq + 1, entry_hash(&d.msg, &d.sig))
            }
            None => (0, [0u8; 32]),
        };
        log.push(sign(k, seq, &prev, &s));
    }
    pub fn add_desktop(dev: u8, k: &SigningKey) -> Statement {
        Statement { op: OP_ADD, device_id: id(dev), kind: KIND_DESKTOP, enc_pub: Some(enc(dev)), sign_pub: Some(k.verifying_key().to_bytes()) }
    }
    pub fn add_phone(dev: u8) -> Statement {
        Statement { op: OP_ADD, device_id: id(dev), kind: KIND_MOBILE, enc_pub: Some(enc(dev)), sign_pub: None }
    }
    pub fn vouch(dev: u8, k: &SigningKey) -> Statement {
        Statement { op: OP_VOUCH, device_id: id(dev), kind: KIND_DESKTOP, enc_pub: None, sign_pub: Some(k.verifying_key().to_bytes()) }
    }
    pub fn revoke(dev: u8, kind: u8) -> Statement {
        Statement { op: OP_REVOKE, device_id: id(dev), kind, enc_pub: None, sign_pub: None }
    }
    fn fp(k: &SigningKey) -> [u8; 32] {
        sha256(k.verifying_key().as_bytes())
    }

    /// A (root) links B; B vouches for A; B pairs phone P.
    fn chain() -> (Vec<LogEntry>, SigningKey, SigningKey) {
        let (a, b) = (key(1), key(2));
        let mut log = Vec::new();
        push(&mut log, &a, add_desktop(1, &a));
        push(&mut log, &a, add_desktop(2, &b));
        push(&mut log, &b, vouch(1, &a));
        push(&mut log, &b, add_phone(3));
        (log, a, b)
    }

    #[test]
    fn a_chain_from_the_account_key_is_trusted_from_either_desktop() {
        let (log, a, b) = chain();
        let v = verify(&log, &fp(&a), None).unwrap();
        assert!(v.rejected.is_empty(), "{:?}", v.rejected);
        assert!(v.trusted(&hex(&id(3))).is_some(), "the phone B paired is trusted by A too");
        assert!(v.signers.contains(&b.verifying_key().to_bytes()), "B signs once it vouched");
        assert_eq!(v.head.unwrap().0, 3);
        assert_eq!(v.next().0, 4);
    }

    #[test]
    fn a_device_injected_by_the_server_without_a_valid_chain_is_ignored_and_reported() {
        let (mut log, a, _) = chain();
        // The server signs with a key of its own, or forges a signature by A.
        let server = key(9);
        push(&mut log, &server, add_phone(7));
        let mut forged = log.clone();
        let mut s = sign(&a, 0, &[0; 32], &add_phone(8));
        let d = decode(forged.last().unwrap()).unwrap();
        s.seq = forged.len() as u64;
        s.prev = b64(&entry_hash(&d.msg, &d.sig));
        forged.push(s); // signature made for seq 0: invalid here
        let v = verify(&forged, &fp(&a), None).unwrap();
        assert!(v.trusted(&hex(&id(7))).is_none());
        assert!(v.trusted(&hex(&id(8))).is_none());
        assert_eq!(v.rejected.len(), 2, "{:?}", v.rejected);
        // Not in the log at all, only in the server's device list: ignored at rotation.
        let server_list = vec![(hex(&id(1)), "A".into()), (hex(&id(2)), "B".into()), (hex(&id(3)), "P".into()), (hex(&id(7)), "Faux".into()), (hex(&id(5)), "Fantôme".into())];
        let (wrap, ignored) = plan_rotation(&v, &server_list, &hex(&id(1)), &[]);
        assert_eq!(wrap.iter().map(|(i, _)| i.to_string()).collect::<Vec<_>>(), vec![hex(&id(2)), hex(&id(3))]);
        assert_eq!(ignored, vec!["Faux".to_string(), "Fantôme".to_string()]);
        assert_eq!(wrap[1].1, enc(3), "wrapped to the key in the signed entry, never one the server picks");
        // Revoked here: out of the rotation even if the log (or the server) still lists it.
        let (wrap, ignored) = plan_rotation(&v, &server_list, &hex(&id(1)), &[hex(&id(3))]);
        assert_eq!(wrap.len(), 1);
        assert!(ignored.contains(&"P".to_string()));
    }

    #[test]
    fn a_desktop_that_did_not_vouch_cannot_add_devices() {
        let (a, b) = (key(1), key(2));
        let mut log = Vec::new();
        push(&mut log, &a, add_desktop(1, &a));
        push(&mut log, &a, add_desktop(2, &b));
        push(&mut log, &b, add_phone(3)); // before B's countersignature
        let v = verify(&log, &fp(&a), None).unwrap();
        assert!(v.trusted(&hex(&id(2))).is_some(), "B itself is trusted (A added it)");
        assert!(v.trusted(&hex(&id(3))).is_none());
        // A vouch must name the desktop that added the signer.
        let c = key(3);
        let mut log2 = Vec::new();
        push(&mut log2, &a, add_desktop(1, &a));
        push(&mut log2, &a, add_desktop(2, &b));
        push(&mut log2, &b, vouch(1, &a));
        push(&mut log2, &b, add_desktop(4, &c));
        push(&mut log2, &c, vouch(1, &a)); // C was added by B, not A
        assert_eq!(verify(&log2, &fp(&a), None).unwrap().rejected.len(), 1);
    }

    #[test]
    fn revocation_removes_the_device_and_its_signing_power() {
        let (mut log, a, b) = chain();
        push(&mut log, &a, revoke(2, KIND_DESKTOP));
        push(&mut log, &b, add_phone(6)); // B is out: ignored
        let v = verify(&log, &fp(&a), None).unwrap();
        assert!(v.trusted(&hex(&id(2))).is_none());
        assert!(v.trusted(&hex(&id(3))).is_some(), "what B did before its revocation stays");
        assert!(v.trusted(&hex(&id(6))).is_none());
        assert_eq!(v.rejected.len(), 1);
        // A revoked device does not come back.
        push(&mut log, &a, add_desktop(2, &b));
        assert!(verify(&log, &fp(&a), None).unwrap().trusted(&hex(&id(2))).is_none());
    }

    #[test]
    fn a_wrong_root_a_broken_chain_or_a_shortened_log_is_refused() {
        let (log, a, _) = chain();
        assert_eq!(verify(&log, &fp(&key(5)), None).unwrap_err().code(), "devlog_root", "another account's key");
        let mut cut = log.clone();
        cut.remove(1);
        assert_eq!(verify(&cut, &fp(&a), None).unwrap_err().code(), "devlog_broken");
        let mut edited = log.clone();
        edited[1].kind = "mobile".into();
        edited[1].sign_pub = None;
        assert!(verify(&edited, &fp(&a), None).is_err(), "an edit breaks the chain after it");
        let v = verify(&log, &fp(&a), None).unwrap();
        let head = v.head.unwrap();
        assert!(verify(&log, &fp(&a), Some(head)).is_ok());
        assert_eq!(verify(&log[..3], &fp(&a), Some(head)).unwrap_err().code(), "devlog_rollback");
        // Rewritten from the root with the same length: the head no longer matches.
        let mut other = Vec::new();
        push(&mut other, &a, add_desktop(1, &a));
        push(&mut other, &a, add_phone(9));
        push(&mut other, &a, add_phone(10));
        push(&mut other, &a, add_phone(11));
        assert_eq!(verify(&other, &fp(&a), Some(head)).unwrap_err().code(), "devlog_rollback");
    }
}
