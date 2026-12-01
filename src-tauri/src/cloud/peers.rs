//! The message keys of an account's desktops, as far as this computer can trust them, and who
//! a message is sealed for (Lot 4, `docs/alpha/TEKCONNECT.md`).
//!
//! Input: the answer of `GET /v1/accounts/{id}/keys` (`{pubkey, fingerprint, log, msg_keys}`)
//! and what this computer pinned for that account (the fingerprint taken when the friendship
//! started, or my own; the last log head seen; the last key epoch seen per device). The
//! server's `pubkey` and `fingerprint` only serve to notice that the account key changed:
//! trust comes from the pinned fingerprint alone.
//!
//! A key is kept only if `devlog::verify` passes from the pinned fingerprint, its device is an
//! active signer desktop of that log, its TKK1 signature holds with that desktop's key, it has
//! not expired, and its epoch is at least the last one seen. Everything else is ignored and
//! listed in `Directory::ignored` (a device injected by the server, a phone, a revoked or not
//! yet vouched desktop, a bad or stale key). Phones never receive messages.

use std::collections::BTreeMap;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};

use super::crypto::sha256;
use super::devlog::{self, hex, unhex16, LogEntry, KIND_DESKTOP};
use super::seal::{verify_msgkey, MsgKey, PeerKey, Target, MAX_DEVICES};
use crate::error::{AppError, Result};

/// The answer of `GET /v1/accounts/{id}/keys`.
#[derive(Deserialize, Clone, Debug)]
pub struct AccountKeys {
    pub pubkey: String,
    pub fingerprint: String,
    #[serde(default)]
    pub log: Vec<LogEntry>,
    #[serde(default)]
    pub msg_keys: Vec<MsgKey>,
}

/// What this computer pinned for an account.
#[derive(Clone, Debug)]
pub struct Pin<'a> {
    pub account: &'a str,
    /// The account fingerprint pinned when the friendship started (or my own).
    pub fp: [u8; 32],
    /// The last device-log head seen for this account (`Directory::head` of the last lookup).
    pub log_head: Option<(u64, [u8; 32])>,
    /// The last key epoch seen per device, hex id → epoch (`Directory::floors`).
    pub floors: &'a BTreeMap<String, u64>,
}

/// Why a key or a log entry was left out. Shown in « Avancé » (appareils de l'ami).
#[derive(Serialize, Clone, Debug, PartialEq, Eq)]
#[serde(tag = "why", rename_all = "snake_case")]
pub enum Ignored {
    /// A key for a device the verified log does not have: injected by the server.
    Injected { device: String },
    /// A device of the log that is not an active signer desktop (a phone, a desktop that has
    /// not countersigned yet).
    NotSigner { device: String },
    Revoked { device: String },
    /// Bad signature, unreadable, expired, or a second key for the same epoch.
    BadKey { device: String, epoch: u64, code: &'static str },
    /// Older than the last key seen for this device (a server serving an old key).
    Stale { device: String, epoch: u64 },
    /// A log entry that does not trace back to the account key (`devlog::verify`).
    LogEntry { entry: String },
}

/// The trusted desktops of an account and their message keys.
#[derive(Clone, Debug)]
pub struct Directory {
    pub account: String,
    pub fp: [u8; 32],
    /// To keep as the next `Pin::log_head`.
    pub head: Option<(u64, [u8; 32])>,
    /// Hex device id → its valid keys, newest epoch first.
    keys: BTreeMap<String, Vec<PeerKey>>,
    pub ignored: Vec<Ignored>,
}

impl Directory {
    fn target(&self, key: &PeerKey) -> Target {
        Target { account: self.account.clone(), fp: self.fp, key: key.clone() }
    }

    /// The newest key of each trusted desktop: what messages are sealed to.
    pub fn current(&self) -> Vec<&PeerKey> {
        self.keys.values().filter_map(|v| v.first()).collect()
    }

    /// The key a message from `device` was sealed with (its header's epoch), to open it.
    pub fn sender(&self, device: &[u8; 16], epoch: u64) -> Option<Target> {
        self.keys.get(&hex(device))?.iter().find(|k| k.epoch == epoch).map(|k| self.target(k))
    }

    /// The highest epoch seen per device, to keep as the next `Pin::floors`.
    pub fn floors(&self) -> BTreeMap<String, u64> {
        self.keys.iter().filter_map(|(d, v)| Some((d.clone(), v.first()?.epoch))).collect()
    }
}

/// The result of a lookup.
#[derive(Clone, Debug)]
pub enum Lookup {
    Trusted(Directory),
    /// The account key is not the pinned one any more (a recovery, or a lying server): nothing
    /// is sealed to this account, and the conversation stays blocked, until the safety code of
    /// `served_fp` is checked and pinned.
    KeyChanged { served_fp: [u8; 32] },
}

fn bad(code: &'static str, msg: &str) -> AppError {
    AppError::new(code, msg)
}

/// A device id as the server sent it, only if it is one (never echo an arbitrary string).
fn shown(device: &str) -> String {
    if unhex16(device).is_some() {
        device.to_string()
    } else {
        "?".to_string()
    }
}

/// Builds the directory of an account from the server's answer and the pin.
pub fn lookup(resp: &AccountKeys, pin: &Pin, now_s: i64) -> Result<Lookup> {
    let pubkey: [u8; 32] = URL_SAFE_NO_PAD
        .decode(resp.pubkey.as_bytes())
        .ok()
        .and_then(|v| v.try_into().ok())
        .ok_or_else(|| bad("keys_invalid", "Clés du compte illisibles."))?;
    let served_fp = sha256(&pubkey);
    if served_fp != pin.fp {
        return Ok(Lookup::KeyChanged { served_fp });
    }
    if !resp.fingerprint.eq_ignore_ascii_case(&hex(&pin.fp)) {
        return Err(bad("keys_invalid", "Le serveur a renvoyé une empreinte incohérente : clés refusées."));
    }
    let view = devlog::verify(&resp.log, &pin.fp, pin.log_head)?;
    let mut ignored: Vec<Ignored> = view.rejected.iter().map(|r| Ignored::LogEntry { entry: r.clone() }).collect();
    let mut keys: BTreeMap<String, Vec<PeerKey>> = BTreeMap::new();
    for k in &resp.msg_keys {
        let device = shown(&k.device_id);
        let Some(d) = view.devices.get(&k.device_id) else {
            ignored.push(Ignored::Injected { device });
            continue;
        };
        if !d.active {
            ignored.push(Ignored::Revoked { device });
            continue;
        }
        let signer = match d.sign_pub {
            Some(s) if d.kind == KIND_DESKTOP && view.signers.contains(&s) => s,
            _ => {
                ignored.push(Ignored::NotSigner { device });
                continue;
            }
        };
        let pk = match verify_msgkey(k, &pin.fp, &signer, now_s) {
            Ok(pk) => pk,
            Err(e) => {
                ignored.push(Ignored::BadKey { device, epoch: k.epoch, code: e.code() });
                continue;
            }
        };
        if pin.floors.get(&device).is_some_and(|&floor| pk.epoch < floor) {
            ignored.push(Ignored::Stale { device, epoch: pk.epoch });
            continue;
        }
        let list = keys.entry(device.clone()).or_default();
        if list.iter().any(|x| x.epoch == pk.epoch) {
            ignored.push(Ignored::BadKey { device, epoch: pk.epoch, code: "msgkey_duplicate" });
            continue;
        }
        list.push(pk);
    }
    for list in keys.values_mut() {
        list.sort_by(|a, b| b.epoch.cmp(&a.epoch));
    }
    Ok(Lookup::Trusted(Directory { account: pin.account.to_string(), fp: pin.fp, head: view.head, keys, ignored }))
}

/// Who a message is sealed for.
#[derive(Clone, Debug)]
pub struct Recipients {
    pub targets: Vec<Target>,
    /// Devices left out beyond 8 (hex ids).
    pub dropped: Vec<String>,
}

/// The friend's desktops first, then my other desktops (the « sent » copy), 8 at most; never
/// this desktop. Refused when the friend has no desktop ready.
pub fn recipients(friend: &Directory, mine: &Directory, my_device: &[u8; 16]) -> Result<Recipients> {
    if friend.account == mine.account || friend.fp == mine.fp {
        return Err(bad("msg_recipients", "Destinataire invalide."));
    }
    let newest_first = |d: &Directory| {
        let mut v: Vec<Target> = d.current().into_iter().filter(|k| &k.device_id != my_device).map(|k| d.target(k)).collect();
        v.sort_by(|a, b| b.key.not_after.cmp(&a.key.not_after).then(a.key.device_id.cmp(&b.key.device_id)));
        v
    };
    let theirs = newest_first(friend);
    if theirs.is_empty() {
        return Err(bad("no_recipient", "Ton ami n'a encore aucun ordinateur prêt à recevoir des messages chiffrés."));
    }
    let mut all = theirs;
    for t in newest_first(mine) {
        if !all.iter().any(|x| x.key.device_id == t.key.device_id) {
            all.push(t);
        }
    }
    let dropped = all.iter().skip(MAX_DEVICES).map(|t| hex(&t.key.device_id)).collect();
    all.truncate(MAX_DEVICES);
    Ok(Recipients { targets: all, dropped })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::devlog::tests::{add_desktop, add_phone, id, key, push, revoke, vouch};
    use crate::cloud::guard::Guard;
    use crate::cloud::seal::{self, key_not_after, parse_header, sign_msgkey, Envelope, Identity, Kind, MsgSecret, SeenSet};
    use ed25519_dalek::SigningKey;

    const NOW: i64 = 1_800_000_000;

    fn secret(dev: u8, epoch: u64) -> MsgSecret {
        MsgSecret::from_bytes(&[[dev; 16], [epoch as u8; 16]].concat()).unwrap()
    }

    fn mk(signer: &SigningKey, fp: &[u8; 32], dev: u8, epoch: u64) -> MsgKey {
        sign_msgkey(signer, fp, &id(dev), epoch, &secret(dev, epoch), key_not_after(NOW))
    }

    fn fp_of(k: &SigningKey) -> [u8; 32] {
        sha256(k.verifying_key().as_bytes())
    }

    fn answer(root: &SigningKey, log: Vec<LogEntry>, msg_keys: Vec<MsgKey>) -> AccountKeys {
        let pk = root.verifying_key().to_bytes();
        AccountKeys { pubkey: URL_SAFE_NO_PAD.encode(pk), fingerprint: crate::cloud::crypto::fingerprint(&pk), log, msg_keys }
    }

    fn trusted(l: Lookup) -> Directory {
        match l {
            Lookup::Trusted(d) => d,
            Lookup::KeyChanged { .. } => panic!("key changed"),
        }
    }

    /// Bob: B11 root, B12 desktop (vouched), B13 phone, B14 desktop not vouched, B15 desktop
    /// vouched then revoked, B16 added by a key the server made up.
    fn bob() -> (SigningKey, Vec<LogEntry>, Vec<MsgKey>) {
        let (b1, b2, b4, b5, server) = (key(11), key(12), key(14), key(15), key(99));
        let fp = fp_of(&b1);
        let mut log = Vec::new();
        push(&mut log, &b1, add_desktop(11, &b1));
        push(&mut log, &b1, add_desktop(12, &b2));
        push(&mut log, &b2, vouch(11, &b1));
        push(&mut log, &b2, add_phone(13));
        push(&mut log, &b1, add_desktop(14, &b4));
        push(&mut log, &b1, add_desktop(15, &b5));
        push(&mut log, &b5, vouch(11, &b1));
        push(&mut log, &b1, revoke(15, KIND_DESKTOP));
        push(&mut log, &server, add_desktop(16, &server));
        let expired = sign_msgkey(&b1, &fp, &id(11), 0, &secret(11, 0), NOW - 1);
        let keys = vec![
            mk(&b1, &fp, 11, 1),
            mk(&b1, &fp, 11, 2),
            mk(&b2, &fp, 12, 1),
            mk(&b1, &fp, 12, 3),     // B12's key signed by B11: bad signature
            mk(&server, &fp, 13, 1), // a phone
            mk(&b4, &fp, 14, 1),     // not vouched
            mk(&b5, &fp, 15, 1),     // revoked
            mk(&server, &fp, 16, 1), // injected through the log
            mk(&server, &fp, 17, 1), // injected, not even in the log
            expired,
        ];
        (b1, log, keys)
    }

    #[test]
    fn only_active_signer_desktops_with_a_valid_key_are_kept_and_the_rest_is_reported() {
        let (b1, log, keys) = bob();
        let floors = BTreeMap::from([(hex(&id(11)), 2), (hex(&id(12)), 1)]);
        let pin = Pin { account: "bob", fp: fp_of(&b1), log_head: None, floors: &floors };
        let dir = trusted(lookup(&answer(&b1, log, keys), &pin, NOW).unwrap());
        let current: Vec<([u8; 16], u64)> = dir.current().iter().map(|k| (k.device_id, k.epoch)).collect();
        assert_eq!(current, vec![(id(11), 2), (id(12), 1)]);
        assert_eq!(dir.current()[0].public, *secret(11, 2).public(), "the key of the signed record");
        assert!(dir.sender(&id(11), 2).is_some());
        assert!(dir.sender(&id(11), 1).is_none(), "below the floor");
        assert!(dir.sender(&id(13), 1).is_none(), "a phone never");
        assert_eq!(dir.floors(), floors);
        let d = |n: u8| hex(&id(n));
        let expected = vec![
            Ignored::LogEntry { entry: "8: signé par une clé inconnue".into() },
            Ignored::Stale { device: d(11), epoch: 1 },
            Ignored::BadKey { device: d(12), epoch: 3, code: "msgkey_signature" },
            Ignored::NotSigner { device: d(13) },
            Ignored::NotSigner { device: d(14) },
            Ignored::Revoked { device: d(15) },
            Ignored::Injected { device: d(16) },
            Ignored::Injected { device: d(17) },
            Ignored::BadKey { device: d(11), epoch: 0, code: "msgkey_expired" },
        ];
        assert_eq!(dir.ignored, expected);
        assert_eq!(serde_json::to_value(&dir.ignored[6]).unwrap()["why"], "injected");
        // A first lookup (no floor) keeps both epochs of B11, newest first.
        let none = BTreeMap::new();
        let (b1, log, keys) = bob();
        let first = trusted(lookup(&answer(&b1, log, keys), &Pin { floors: &none, ..pin.clone() }, NOW).unwrap());
        assert_eq!(first.current()[0].epoch, 2);
        assert!(first.sender(&id(11), 1).is_some());
        assert_eq!(first.floors()[&hex(&id(11))], 2);
    }

    #[test]
    fn a_changed_account_key_a_lying_server_or_a_rolled_back_log_is_caught() {
        let (b1, log, keys) = bob();
        let none = BTreeMap::new();
        let pin = Pin { account: "bob", fp: fp_of(&b1), log_head: None, floors: &none };
        // After a recovery the server serves the new key: flagged, nothing trusted.
        let new_root = key(42);
        match lookup(&answer(&new_root, log.clone(), keys.clone()), &pin, NOW).unwrap() {
            Lookup::KeyChanged { served_fp } => assert_eq!(served_fp, fp_of(&new_root)),
            Lookup::Trusted(_) => panic!("must flag the change"),
        }
        // The pinned key, but the fingerprint field says otherwise.
        let mut lying = answer(&b1, log.clone(), keys.clone());
        lying.fingerprint = crate::cloud::crypto::fingerprint(new_root.verifying_key().as_bytes());
        assert_eq!(lookup(&lying, &pin, NOW).unwrap_err().code(), "keys_invalid");
        // The pinned key, but a log rooted elsewhere.
        let mut other = Vec::new();
        push(&mut other, &new_root, add_desktop(11, &new_root));
        assert_eq!(lookup(&answer(&b1, other, keys.clone()), &pin, NOW).unwrap_err().code(), "devlog_root");
        // A log cut back to before a revocation already seen.
        let head = trusted(lookup(&answer(&b1, log.clone(), keys.clone()), &pin, NOW).unwrap()).head;
        let after = Pin { log_head: head, ..pin.clone() };
        assert_eq!(lookup(&answer(&b1, log[..7].to_vec(), keys), &after, NOW).unwrap_err().code(), "devlog_rollback");
    }

    fn alice() -> (SigningKey, Directory) {
        let (a1, a2) = (key(1), key(2));
        let fp = fp_of(&a1);
        let mut log = Vec::new();
        push(&mut log, &a1, add_desktop(1, &a1));
        push(&mut log, &a1, add_desktop(2, &a2));
        push(&mut log, &a2, vouch(1, &a1));
        let keys = vec![mk(&a1, &fp, 1, 1), mk(&a2, &fp, 2, 4)];
        let none = BTreeMap::new();
        let dir = trusted(lookup(&answer(&a1, log, keys), &Pin { account: "alice", fp, log_head: None, floors: &none }, NOW).unwrap());
        (a1, dir)
    }

    fn bob_dir() -> Directory {
        let (b1, log, keys) = bob();
        let none = BTreeMap::new();
        trusted(lookup(&answer(&b1, log, keys), &Pin { account: "bob", fp: fp_of(&b1), log_head: None, floors: &none }, NOW).unwrap())
    }

    #[test]
    fn recipients_are_the_friend_desktops_then_my_other_desktops_eight_at_most() {
        let (_, mine) = alice();
        let bob = bob_dir();
        let r = recipients(&bob, &mine, &id(1)).unwrap();
        let ids: Vec<[u8; 16]> = r.targets.iter().map(|t| t.key.device_id).collect();
        assert_eq!(ids, vec![id(11), id(12), id(2)], "never this desktop, never a phone or an injected device");
        assert_eq!(r.targets[2].account, "alice");
        assert!(r.dropped.is_empty());

        // A friend with ten desktops: eight items, the friend's first.
        let root = key(20);
        let fp = fp_of(&root);
        let mut log = Vec::new();
        push(&mut log, &root, add_desktop(20, &root));
        let mut keys = vec![mk(&root, &fp, 20, 1)];
        for n in 21..30 {
            let k = key(n);
            push(&mut log, &root, add_desktop(n, &k));
            push(&mut log, &k, vouch(20, &root));
            keys.push(mk(&k, &fp, n, 1));
        }
        let none = BTreeMap::new();
        let big = trusted(lookup(&answer(&root, log, keys), &Pin { account: "carol", fp, log_head: None, floors: &none }, NOW).unwrap());
        let r = recipients(&big, &mine, &id(1)).unwrap();
        assert_eq!(r.targets.len(), MAX_DEVICES);
        assert!(r.targets.iter().all(|t| t.account == "carol"));
        assert_eq!(r.dropped.len(), 3);
        assert!(r.dropped.contains(&hex(&id(2))), "my copy goes last");

        // A friend without any desktop ready, or myself as the friend.
        let mut empty = bob_dir();
        empty.keys.clear();
        assert_eq!(recipients(&empty, &mine, &id(1)).unwrap_err().code(), "no_recipient");
        assert_eq!(recipients(&mine, &mine, &id(1)).unwrap_err().code(), "msg_recipients");
    }

    /// Alice's desktop seals through the directories; Bob's desktop and Alice's other desktop
    /// open with the sender found from the header in their own view of Alice's account.
    #[test]
    fn a_message_goes_through_the_directories_end_to_end() {
        let (_, alice_dir) = alice();
        let bob = bob_dir();
        let a1_secret = secret(1, 1);
        let me = Identity { account: "alice", fp: alice_dir.fp, device_id: id(1), epoch: 1, key: &a1_secret };
        let r = recipients(&bob, &alice_dir, &id(1)).unwrap();
        let env = Envelope::new(Kind::Text { text: "Le rendu est à 23 h 42.".into() }, "bob", NOW * 1000, 1);
        let sealed = seal::seal_message(&Guard::new(&[], &[], None), &me, &r.targets, [3; 16], &env).unwrap();
        assert_eq!(sealed.len(), 3);
        for (s, (dev, epoch, account)) in sealed.iter().zip([(11u8, 2u64, "bob"), (12, 1, "bob"), (2, 4, "alice")]) {
            let k = secret(dev, epoch);
            let fp = if account == "bob" { bob.fp } else { alice_dir.fp };
            let rcpt = Identity { account, fp, device_id: id(dev), epoch, key: &k };
            let h = parse_header(s.body()).unwrap();
            let from = alice_dir.sender(&h.from_device, h.from_epoch).unwrap();
            let got = seal::open_message(s.body(), &rcpt, &from, NOW * 1000, &mut SeenSet::default()).unwrap();
            assert_eq!(got.envelope, env);
            // Bob files it with Alice; Alice's other desktop files her copy with Bob.
            assert_eq!(got.peer, if account == "alice" { "bob" } else { "alice" });
            assert_eq!(got.mine, account == "alice");
        }
    }
}
