//! Phase B2: mandatory recovery key, and the append-only device log (signed by the
//! calling desktop, chained by hash, reset by a recovery, gone with the account).

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use tekconnect_server::crypto;
use tekconnect_server::devlog::{self, LogEntry};

fn enc_key() -> [u8; 65] {
    let mut k = [4u8; 65];
    k[1..33].copy_from_slice(&crypto::random_bytes::<32>());
    k[33..].copy_from_slice(&crypto::random_bytes::<32>());
    k
}

/// A signed entry and its chain hash.
#[allow(clippy::too_many_arguments)]
fn entry(signer: &SigningKey, seq: u64, prev: [u8; 32], op: &str, device_id: &str, kind: &str, enc: Option<[u8; 65]>, sign: Option<[u8; 32]>) -> (Value, [u8; 32]) {
    let opb = match op {
        "add" => devlog::OP_ADD,
        "revoke" => devlog::OP_REVOKE,
        _ => devlog::OP_VOUCH,
    };
    let kb = if kind == "desktop" { devlog::KIND_DESKTOP } else { devlog::KIND_MOBILE };
    let id: [u8; 16] = hex::decode(device_id).unwrap().try_into().unwrap();
    let pk = signer.verifying_key().to_bytes();
    let msg = devlog::message(seq, &prev, opb, &id, kb, enc.as_ref(), sign.as_ref(), &pk);
    let sig = signer.sign(&msg).to_bytes();
    let e = LogEntry {
        seq,
        prev: crypto::b64(&prev),
        op: op.into(),
        device_id: device_id.into(),
        kind: kind.into(),
        enc_pub: enc.map(|k| crypto::b64(&k)),
        sign_pub: sign.map(|k| crypto::b64(&k)),
        signer: crypto::b64(&pk),
        sig: crypto::b64(&sig),
    };
    (serde_json::to_value(e).unwrap(), devlog::entry_hash(&msg, &sig))
}

fn root(u: &User) -> (Value, [u8; 32]) {
    entry(&u.key, 0, [0; 32], "add", &u.device_id, "desktop", Some(enc_key()), Some(u.key.verifying_key().to_bytes()))
}

async fn log(h: &H, token: &str) -> Vec<Value> {
    let r = h.get("/v1/devices/log", Some(token)).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    r.json()["entries"].as_array().unwrap().clone()
}

#[tokio::test]
async fn a_new_account_needs_its_recovery_key() {
    let h = H::new();
    let k = key();
    let pk = crypto::b64(k.verifying_key().as_bytes());
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": pk })).await.json();
    let cid: [u8; 16] = hex::decode(ch["challenge_id"].as_str().unwrap()).unwrap().try_into().unwrap();
    let nonce: [u8; 32] = crypto::unb64(ch["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
    let sig = k.sign(&crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, k.verifying_key().as_bytes()));
    let r = h
        .post("/v1/auth/login", None, json!({ "challenge_id": ch["challenge_id"], "pubkey": pk, "signature": crypto::b64(&sig.to_bytes()), "device_name": "Poste" }))
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json()["error"], "recovery_required");
    assert_eq!(h.count("SELECT COUNT(*) FROM accounts"), 0, "no account without its kit");
    // With one (the helper sends it), the account exists and says so.
    let u = h.signup("Alice").await;
    assert_eq!(h.get("/v1/me", Some(&u.token)).await.json()["has_recovery"], true);
}

#[tokio::test]
async fn the_device_log_is_append_only_chained_and_signed_by_the_caller() {
    let h = H::new();
    let a = h.signup("Alice").await;
    assert!(log(&h, &a.token).await.is_empty());

    // The root must be the account key adding itself, at seq 0.
    let stranger = key();
    let (bad, _) = entry(&stranger, 0, [0; 32], "add", &a.device_id, "desktop", Some(enc_key()), Some(stranger.verifying_key().to_bytes()));
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), bad).await.status, StatusCode::FORBIDDEN, "signed by another key");
    let (late, _) = entry(&a.key, 1, [0; 32], "add", &a.device_id, "desktop", Some(enc_key()), Some(a.key.verifying_key().to_bytes()));
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), late).await.status, StatusCode::CONFLICT, "seq must follow");
    let (phone_first, _) = entry(&a.key, 0, [0; 32], "add", &a.device_id, "mobile", Some(enc_key()), None);
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), phone_first).await.json()["error"], "invalid_root");
    let (r0, h0) = root(&a);
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), r0.clone()).await.status, StatusCode::CREATED);
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), r0.clone()).await.status, StatusCode::CONFLICT, "no second root");

    // A phone, added by the desktop that paired it.
    let (phone, phone_id) = h.pair_phone(&a).await;
    let (wrong_prev, _) = entry(&a.key, 1, [7; 32], "add", &phone_id, "mobile", Some(enc_key()), None);
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), wrong_prev).await.json()["error"], "log_conflict");
    let (e1, h1) = entry(&a.key, 1, h0, "add", &phone_id, "mobile", Some(enc_key()), None);
    let mut tampered = e1.clone();
    tampered["kind"] = json!("desktop");
    tampered["sign_pub"] = json!(crypto::b64(stranger.verifying_key().as_bytes()));
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), tampered).await.json()["error"], "invalid_entry", "the signature covers every field");
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), e1.clone()).await.status, StatusCode::CREATED);
    let (ghost, _) = entry(&a.key, 2, h1, "add", &crypto::new_id(), "mobile", Some(enc_key()), None);
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), ghost).await.json()["error"], "unknown_device");

    // The phone reads the log (it verifies it too) but never writes.
    let seen = log(&h, &phone).await;
    assert_eq!(seen, vec![r0, e1]);
    let (by_phone, _) = entry(&a.key, 2, h1, "revoke", &phone_id, "mobile", None, None);
    assert_eq!(h.post("/v1/devices/log", Some(&phone), by_phone).await.status, StatusCode::FORBIDDEN);

    // Nothing edits or deletes an entry.
    assert_eq!(h.call(Method::DELETE, "/v1/devices/log", Some(&a.token), None).await.status, StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(h.call(Method::PUT, "/v1/devices/log", Some(&a.token), Some(json!({}))).await.status, StatusCode::METHOD_NOT_ALLOWED);
    let edit = h.state.db.with(|c| c.execute("UPDATE device_log SET body = '{}' WHERE seq = 0", []));
    assert!(edit.is_err(), "the trigger refuses any edit");
    assert_eq!(log(&h, &a.token).await.len(), 2);

    // Another account sees its own (empty) log, never Alice's.
    let b = h.signup("Bob").await;
    assert!(log(&h, &b.token).await.is_empty());
    let (cross, _) = entry(&b.key, 2, h1, "revoke", &phone_id, "mobile", None, None);
    assert_eq!(h.post("/v1/devices/log", Some(&b.token), cross).await.status, StatusCode::CONFLICT, "Bob's log is empty: seq 2 does not follow");
    assert_eq!(log(&h, &a.token).await.len(), 2);
}

#[tokio::test]
async fn a_linked_desktop_signs_with_its_own_key_only() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let (r0, h0) = root(&a);
    h.post("/v1/devices/log", Some(&a.token), r0).await;
    let second = key();
    let id = h.post("/v1/pair", Some(&a.token), json!({ "kind": "desktop" })).await.json()["pair_id"].as_str().unwrap().to_string();
    let offer = h
        .post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": crypto::b64(second.verifying_key().as_bytes()) }))
        .await
        .json();
    h.post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), json!({ "wrapped_key": crypto::b64(&[9u8; 180]), "device_name": "Portable" })).await;
    let claimed = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": offer["claim"] })).await.json();
    let (token, dev) = (claimed["token"].as_str().unwrap().to_string(), claimed["device_id"].as_str().unwrap().to_string());

    let (add, h1) = entry(&a.key, 1, h0, "add", &dev, "desktop", Some(enc_key()), Some(second.verifying_key().to_bytes()));
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), add).await.status, StatusCode::CREATED);
    // The second desktop countersigns the first one, with its own key.
    let (spoof, _) = entry(&a.key, 2, h1, "vouch", &a.device_id, "desktop", None, Some(a.key.verifying_key().to_bytes()));
    assert_eq!(h.post("/v1/devices/log", Some(&token), spoof).await.json()["error"], "not_your_key");
    let (vouch, _) = entry(&second, 2, h1, "vouch", &a.device_id, "desktop", None, Some(a.key.verifying_key().to_bytes()));
    assert_eq!(h.post("/v1/devices/log", Some(&token), vouch).await.status, StatusCode::CREATED);
    assert_eq!(log(&h, &a.token).await.len(), 3);

    // Revoked, it can no longer append.
    h.delete(&format!("/v1/devices/{dev}"), Some(&a.token)).await;
    let l = h.login_with(&second, &h.state.cfg.public_url, "x").await;
    assert_eq!(l.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn recovery_restarts_the_log_and_account_deletion_removes_it() {
    let h = H::new();
    let (lost, rec) = signup_with_recovery(&h, "Alice").await;
    let (r0, _) = root(&lost);
    assert_eq!(h.post("/v1/devices/log", Some(&lost.token), r0).await.status, StatusCode::CREATED);
    // The kit replaces the key the chain was rooted in: the log starts over, rooted in the new key.
    let new_key = key();
    let r = recover(&h, &rec, &rec, &new_key, &new_key).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    let a = User { key: new_key, token: v["token"].as_str().unwrap().into(), account_id: v["account_id"].as_str().unwrap().into(), device_id: v["device_id"].as_str().unwrap().into() };
    assert!(log(&h, &a.token).await.is_empty());
    let (r0, _) = root(&a);
    assert_eq!(h.post("/v1/devices/log", Some(&a.token), r0).await.status, StatusCode::CREATED);
    assert_eq!(h.count("SELECT COUNT(*) FROM device_log"), 1);
    assert_eq!(h.delete("/v1/account", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.count("SELECT COUNT(*) FROM device_log"), 0, "cascade with the account");
    assert!(h.db_contains(a.key.verifying_key().as_bytes()).is_none());
}
