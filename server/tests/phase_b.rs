//! Phase B decisions: recovery kit, second desktop, sliding sessions, presence as a
//! separate permission, monotonic sync versions.

mod common;

use axum::http::StatusCode;
use common::*;
use ed25519_dalek::{Signer, SigningKey};
use serde_json::{json, Value};
use tekconnect_server::crypto;
use tekconnect_server::clock::Clock;
use tekconnect_server::purge;

const DAY: i64 = 24 * 3600;

fn key() -> SigningKey {
    SigningKey::from_bytes(&crypto::random_bytes::<32>())
}

fn b64k(k: &SigningKey) -> String {
    crypto::b64(k.verifying_key().as_bytes())
}

/// Signs up with a recovery key; returns the user and the recovery key.
async fn signup_with_recovery(h: &H, name: &str) -> (User, SigningKey) {
    let dev = key();
    let rec = key();
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(&dev) })).await.json();
    let (cid, nonce) = parse_challenge(&ch);
    let msg = crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, dev.verifying_key().as_bytes());
    let r = h
        .post(
            "/v1/auth/login",
            None,
            json!({
                "challenge_id": ch["challenge_id"],
                "pubkey": b64k(&dev),
                "signature": crypto::b64(&dev.sign(&msg).to_bytes()),
                "device_name": "Poste de test",
                "display_name": name,
                "recovery_pubkey": b64k(&rec),
            }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    let user = User {
        key: dev,
        token: v["token"].as_str().unwrap().into(),
        account_id: v["account_id"].as_str().unwrap().into(),
        device_id: v["device_id"].as_str().unwrap().into(),
    };
    (user, rec)
}

fn parse_challenge(ch: &Value) -> ([u8; 16], [u8; 32]) {
    let cid: [u8; 16] = hex::decode(ch["challenge_id"].as_str().unwrap()).unwrap().try_into().unwrap();
    let nonce: [u8; 32] = crypto::unb64(ch["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
    (cid, nonce)
}

/// The recovery request, signed by `rec_signer` (as the recovery key) and `dev_signer`.
async fn recover(h: &H, rec: &SigningKey, rec_signer: &SigningKey, new_key: &SigningKey, dev_signer: &SigningKey) -> Resp {
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(rec) })).await.json();
    let (cid, nonce) = parse_challenge(&ch);
    let msg = crypto::recover_message(
        &h.state.cfg.public_url,
        &cid,
        &nonce,
        rec.verifying_key().as_bytes(),
        new_key.verifying_key().as_bytes(),
    );
    h.post(
        "/v1/auth/recover",
        None,
        json!({
            "challenge_id": ch["challenge_id"],
            "recovery_pubkey": b64k(rec),
            "new_pubkey": b64k(new_key),
            "recovery_signature": crypto::b64(&rec_signer.sign(&msg).to_bytes()),
            "device_signature": crypto::b64(&dev_signer.sign(&msg).to_bytes()),
            "device_name": "Nouveau poste",
        }),
    )
    .await
}

// ---------- recovery kit ----------

#[tokio::test]
async fn recovery_kit_replaces_the_lost_desktop_key_and_nothing_else() {
    let h = H::new();
    let (a, rec) = signup_with_recovery(&h, "Alice").await;
    let b = h.signup("Bob").await;
    h.befriend(&a, &b).await;
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.json()["has_recovery"], true);
    assert!(h.db_contains(rec.verifying_key().as_bytes()).is_some(), "only the public half is stored");
    h.put_blob("agenda", &a.token, blob(256)).await;
    let (phone, _) = h.pair_phone(&a).await;
    let old_fp = h.get("/v1/me", Some(&a.token)).await.json()["fingerprint"].clone();

    // Wrong recovery key, or a new key that did not sign: refused, nothing changes.
    let stranger = key();
    let new_key = key();
    assert_eq!(recover(&h, &rec, &stranger, &new_key, &new_key).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(recover(&h, &rec, &rec, &new_key, &stranger).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(recover(&h, &stranger, &stranger, &new_key, &new_key).await.status, StatusCode::UNAUTHORIZED, "unknown recovery key");
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::OK);

    // A recovery key is not a login key: it cannot open (or create) an account.
    let r = h.login_with(&rec, &h.state.cfg.public_url, "Alice").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(h.count("SELECT COUNT(*) FROM accounts"), 2);

    // The right kit: a new desktop key on the same account, every old device revoked.
    let r = recover(&h, &rec, &rec, &new_key, &new_key).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["account_id"], a.account_id.as_str());
    assert_eq!(v["created"], false);
    let token = v["token"].as_str().unwrap().to_string();
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::UNAUTHORIZED, "old desktop session ended");
    assert_eq!(h.get("/v1/sync", Some(&phone)).await.status, StatusCode::UNAUTHORIZED, "phone held the lost K: revoked");
    let old = h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await;
    assert_eq!(old.status, StatusCode::FORBIDDEN, "the lost key never comes back");
    assert_eq!(h.get("/v1/sync", Some(&token)).await.json().as_array().unwrap().len(), 0, "copies under the lost K are gone");
    let me = h.get("/v1/me", Some(&token)).await.json();
    assert_ne!(me["fingerprint"], old_fp, "the account key changed");
    assert_eq!(h.get("/v1/friends", Some(&token)).await.json()["friends"].as_array().unwrap().len(), 1, "friends stay");
    assert_eq!(h.get("/v1/devices", Some(&token)).await.json().as_array().unwrap().len(), 1);
    // The new key logs in normally afterwards.
    let again = h.login_with(&new_key, &h.state.cfg.public_url, "Alice").await;
    assert_eq!(again.status, StatusCode::OK);
    assert_eq!(again.json()["account_id"], a.account_id.as_str());
    // The new key cannot be one already known.
    let r = recover(&h, &rec, &rec, &b.key, &b.key).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn recovery_key_is_recorded_only_at_creation_and_deleted_with_the_account() {
    let h = H::new();
    let (a, rec) = signup_with_recovery(&h, "Alice").await;
    // Logging in again with another recovery key changes nothing.
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(&a.key) })).await.json();
    let (cid, nonce) = parse_challenge(&ch);
    let msg = crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, a.key.verifying_key().as_bytes());
    let other = key();
    let r = h
        .post(
            "/v1/auth/login",
            None,
            json!({
                "challenge_id": ch["challenge_id"],
                "pubkey": b64k(&a.key),
                "signature": crypto::b64(&a.key.sign(&msg).to_bytes()),
                "device_name": "Poste",
                "recovery_pubkey": b64k(&other),
            }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK);
    assert!(h.db_contains(other.verifying_key().as_bytes()).is_none());
    // Same key as the device: refused.
    let k = key();
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(&k) })).await.json();
    let (cid, nonce) = parse_challenge(&ch);
    let msg = crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, k.verifying_key().as_bytes());
    let r = h
        .post(
            "/v1/auth/login",
            None,
            json!({
                "challenge_id": ch["challenge_id"], "pubkey": b64k(&k),
                "signature": crypto::b64(&k.sign(&msg).to_bytes()), "device_name": "Poste", "recovery_pubkey": b64k(&k),
            }),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // A pending recovery challenge goes with the account.
    h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(&rec) })).await;
    assert_eq!(h.delete("/v1/account", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert!(h.db_contains(rec.verifying_key().as_bytes()).is_none(), "recovery key erased");
}

// ---------- second desktop ----------

#[tokio::test]
async fn second_desktop_links_through_pairing_with_full_scope() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let second = key();

    // A phone cannot answer a desktop pairing, and a desktop key cannot answer a phone one.
    let p = h.post("/v1/pair", Some(&a.token), json!({ "kind": "desktop" })).await;
    assert_eq!(p.status, StatusCode::CREATED);
    assert_eq!(p.json()["kind"], "desktop");
    let id = p.json()["pair_id"].as_str().unwrap().to_string();
    let bad = h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]) })).await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);
    let m = h.post("/v1/pair", Some(&a.token), json!({})).await.json();
    let mid = m["pair_id"].as_str().unwrap();
    let bad = h
        .post(
            &format!("/v1/pair/{mid}/offer"),
            None,
            json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": b64k(&second) }),
        )
        .await;
    assert_eq!(bad.status, StatusCode::BAD_REQUEST);

    // The real desktop offer.
    let offer = h
        .post(
            &format!("/v1/pair/{id}/offer"),
            None,
            json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": b64k(&second) }),
        )
        .await;
    assert_eq!(offer.status, StatusCode::OK, "{}", offer.text());
    let claim = offer.json()["claim"].as_str().unwrap().to_string();
    let st = h.get(&format!("/v1/pair/{id}"), Some(&a.token)).await.json();
    assert_eq!(st["kind"], "desktop");
    assert_eq!(st["device_pubkey"], b64k(&second).as_str(), "the first desktop sees the key it will vouch for");
    let c = h
        .post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Portable" }))
        .await;
    assert_eq!(c.status, StatusCode::OK);
    let r = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await.json();
    assert_eq!(r["scope"], "full");
    let token = r["token"].as_str().unwrap();
    assert_eq!(h.get("/v1/devices", Some(token)).await.status, StatusCode::OK, "full scope");
    assert_eq!(h.get("/v1/sync/key", Some(token)).await.status, StatusCode::OK, "it gets its wrapped K");

    // Later, it logs in with its own key, on the same account.
    let l = h.login_with(&second, &h.state.cfg.public_url, "Alice").await;
    assert_eq!(l.status, StatusCode::OK, "{}", l.text());
    assert_eq!(l.json()["account_id"], a.account_id.as_str());
    assert_eq!(l.json()["created"], false);
    let devs = h.get("/v1/devices", Some(&a.token)).await.json();
    assert_eq!(devs.as_array().unwrap().iter().filter(|d| d["kind"] == "desktop").count(), 2);

    // Revoked from the first desktop, it is out at once and for good.
    let dev2 = r["device_id"].as_str().unwrap();
    assert_eq!(h.delete(&format!("/v1/devices/{dev2}"), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/me", Some(token)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.login_with(&second, &h.state.cfg.public_url, "Alice").await.status, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn a_key_already_known_cannot_be_linked() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let id = h.post("/v1/pair", Some(&a.token), json!({ "kind": "desktop" })).await.json()["pair_id"].as_str().unwrap().to_string();
    h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": b64k(&b.key) }))
        .await;
    let c = h
        .post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Portable" }))
        .await;
    assert_eq!(c.status, StatusCode::CONFLICT, "Bob's key does not join Alice's account");
}

// ---------- sliding sessions ----------

#[tokio::test]
async fn sessions_slide_by_30_days_and_end_after_90() {
    let h = H::new();
    let a = h.signup("Alice").await;
    // Used every 29 days: still alive at 87 days.
    for _ in 0..3 {
        h.clock.advance(29 * DAY);
        assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::OK);
    }
    // 90 days after the login, it ends whatever the use.
    h.clock.advance(3 * DAY + 1);
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::UNAUTHORIZED);
    // The desktop simply logs in again by challenge.
    assert_eq!(h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await.status, StatusCode::OK);

    // Unused for more than 30 days: expired.
    let b = h.signup("Bob").await;
    h.clock.advance(30 * DAY + 1);
    assert_eq!(h.get("/v1/me", Some(&b.token)).await.status, StatusCode::UNAUTHORIZED);

    // Purge drops sessions past either limit.
    let c = h.signup("Carol").await;
    let _ = c;
    h.clock.advance(31 * DAY);
    let now = h.clock.now();
    h.state.db.with(|conn| purge::purge(conn, now).unwrap());
    assert_eq!(h.count("SELECT COUNT(*) FROM sessions"), 0);
}

#[tokio::test]
async fn a_phone_session_also_ends_after_90_days() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let (phone, _) = h.pair_phone(&a).await;
    for _ in 0..3 {
        h.clock.advance(29 * DAY);
        assert_eq!(h.get("/v1/sync", Some(&phone)).await.status, StatusCode::OK);
        h.get("/v1/me", Some(&a.token)).await;
    }
    h.clock.advance(3 * DAY + 1);
    assert_eq!(h.get("/v1/sync", Some(&phone)).await.status, StatusCode::UNAUTHORIZED, "the phone must be paired again");
}

// ---------- presence_read ----------

#[tokio::test]
async fn phone_reads_presence_only_with_presence_read() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    h.befriend(&a, &b).await;
    let (phone, dev) = h.pair_phone(&a).await;

    let me = h.get("/v1/me", Some(&phone)).await.json();
    assert_eq!(me["scopes"], json!(["sync_read"]));
    let r = h.get("/v1/presence", Some(&phone)).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json()["error"], "presence_not_allowed");

    // The phone cannot grant itself the permission.
    let patch = |token: String, on: bool| {
        let h = &h;
        let dev = dev.clone();
        async move { h.call(axum::http::Method::PATCH, &format!("/v1/devices/{dev}"), Some(&token), Some(json!({ "presence_read": on }))).await }
    };
    assert_eq!(patch(phone.clone(), true).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.get("/v1/presence", Some(&phone)).await.status, StatusCode::FORBIDDEN);

    // Turned on from the desktop: allowed at once, listed on the device.
    assert_eq!(patch(a.token.clone(), true).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/presence", Some(&phone)).await.status, StatusCode::OK);
    assert_eq!(h.get("/v1/me", Some(&phone)).await.json()["scopes"], json!(["sync_read", "presence_read"]));
    let devs = h.get("/v1/devices", Some(&a.token)).await.json();
    assert!(devs.as_array().unwrap().iter().any(|d| d["id"] == dev.as_str() && d["presence_read"] == true));
    // Still read-only for everything else.
    assert_eq!(h.get("/v1/friends", Some(&phone)).await.status, StatusCode::FORBIDDEN);

    // Turned off: forbidden again.
    assert_eq!(patch(a.token.clone(), false).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/presence", Some(&phone)).await.status, StatusCode::FORBIDDEN);

    // Only phones carry the permission; another account's phone is a 404.
    let r = h
        .call(axum::http::Method::PATCH, &format!("/v1/devices/{}", a.device_id), Some(&a.token), Some(json!({ "presence_read": true })))
        .await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    let r = h.call(axum::http::Method::PATCH, &format!("/v1/devices/{dev}"), Some(&b.token), Some(json!({ "presence_read": true }))).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND);
    // A desktop keeps presence.
    assert_eq!(h.get("/v1/presence", Some(&a.token)).await.status, StatusCode::OK);
}

#[tokio::test]
async fn a_new_phone_starts_without_presence() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let (_, dev) = h.pair_phone(&a).await;
    h.call(axum::http::Method::PATCH, &format!("/v1/devices/{dev}"), Some(&a.token), Some(json!({ "presence_read": true }))).await;
    let (phone2, _) = h.pair_phone(&a).await;
    assert_eq!(h.get("/v1/presence", Some(&phone2)).await.status, StatusCode::FORBIDDEN, "off by default for each phone");
}

// ---------- sync versions ----------

#[tokio::test]
async fn sync_versions_are_chosen_by_the_desktop_and_only_go_up() {
    let h = H::new();
    let a = h.signup("Alice").await;
    assert_eq!(h.put_blob_v("agenda", &a.token, blob(256), None).await.json()["error"], "invalid_version");
    assert_eq!(h.put_blob_v("agenda", &a.token, blob(256), Some(0)).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.put_blob_v("agenda", &a.token, blob(256), Some(5)).await.json()["version"], 5);
    let r = h.put_blob_v("agenda", &a.token, blob(256), Some(5)).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json()["error"], "stale_version");
    assert_eq!(h.put_blob_v("agenda", &a.token, blob(256), Some(3)).await.status, StatusCode::CONFLICT, "no going back");
    assert_eq!(h.put_blob_v("agenda", &a.token, blob(256), Some(6)).await.status, StatusCode::OK);
    let g = h.get("/v1/sync/agenda", Some(&a.token)).await;
    assert_eq!(g.headers.get("x-sync-version").unwrap(), "6");
}
