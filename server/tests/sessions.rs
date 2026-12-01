//! Lot 3b: persistent phone sessions. Short access token, rotating refresh token bound to
//! the phone's ECDSA P-256 key, reuse detection, inactivity limit, revocation.

mod common;

use axum::http::{Method, StatusCode};
use common::*;
use p256::ecdsa::{signature::Signer, Signature, SigningKey as PKey};
use serde_json::{json, Value};
use tekconnect_server::clock::Clock;
use tekconnect_server::crypto;

const DAY: i64 = 24 * 3600;

struct Phone {
    key: PKey,
    access: String,
    refresh: String,
    device_id: String,
}

fn proof_key() -> PKey {
    PKey::from_slice(&crypto::random_bytes::<32>()).unwrap()
}

fn raw(k: &PKey) -> String {
    crypto::b64(k.verifying_key().to_encoded_point(false).as_bytes())
}

/// Pairs a phone that offers a proof key; returns its first tokens.
async fn pair_bound(h: &H, owner: &User) -> Phone {
    let key = proof_key();
    let p = h.post("/v1/pair", Some(&owner.token), json!({})).await;
    let id = p.json()["pair_id"].as_str().unwrap().to_string();
    let offer = h
        .post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "proof_pubkey": raw(&key) }))
        .await;
    assert_eq!(offer.status, StatusCode::OK, "{}", offer.text());
    let claim = offer.json()["claim"].as_str().unwrap().to_string();
    let c = h.post(&format!("/v1/pair/{id}/confirm"), Some(&owner.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Téléphone" })).await;
    assert_eq!(c.status, StatusCode::OK, "{}", c.text());
    let r = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    assert_eq!(v["scope"], "sync_read");
    assert_eq!(v["origin"], h.state.cfg.public_url.as_str());
    assert_eq!(v["idle_days"], 90);
    assert_eq!(v["expires_at"].as_i64().unwrap(), h.clock.now() + 900, "a 15-minute access token");
    Phone {
        key,
        access: v["token"].as_str().unwrap().into(),
        refresh: v["refresh_token"].as_str().unwrap().into(),
        device_id: v["device_id"].as_str().unwrap().into(),
    }
}

/// The body of a refresh signed by `key` for `token`, at `ts` with `nonce`.
fn signed(h: &H, key: &PKey, token: &str, ts: i64, nonce: [u8; 16]) -> Value {
    let hash = crypto::sha256(token.as_bytes());
    let msg = crypto::refresh_message(&h.state.cfg.public_url, &hash, ts as u64, &nonce);
    let sig: Signature = key.sign(&msg);
    json!({ "refresh_token": token, "ts": ts, "nonce": crypto::b64(&nonce), "signature": crypto::b64(&sig.to_bytes()) })
}

async fn refresh_with(h: &H, key: &PKey, token: &str) -> Resp {
    let body = signed(h, key, token, h.clock.now(), crypto::random_bytes::<16>());
    h.post("/v1/session/refresh", None, body).await
}

/// Refreshes and updates the phone's tokens; panics unless it worked.
async fn refresh(h: &H, p: &mut Phone) {
    let r = refresh_with(h, &p.key, &p.refresh).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    let (access, next) = (v["access_token"].as_str().unwrap().to_string(), v["refresh_token"].as_str().unwrap().to_string());
    assert_ne!(next, p.refresh, "the refresh token rotates");
    assert_ne!(access, p.access);
    p.access = access;
    p.refresh = next;
}

fn error(r: &Resp) -> String {
    r.json()["error"].as_str().unwrap_or_default().to_string()
}

#[tokio::test]
async fn the_refresh_token_rotates_and_the_access_token_is_short() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::OK);
    // The refresh token is never a bearer token.
    assert_eq!(h.get("/v1/sync", Some(&p.refresh)).await.status, StatusCode::UNAUTHORIZED);

    let first = p.access.clone();
    refresh(&h, &mut p).await;
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::OK);
    // After 15 minutes the access token is over, with a code that says "refresh".
    h.clock.advance(15 * 60);
    let r = h.get("/v1/sync", Some(&first)).await;
    assert_eq!((r.status, error(&r)), (StatusCode::UNAUTHORIZED, "session_expired".into()));
    // Read-only, like before: a phone never writes.
    assert_eq!(h.put_blob("agenda", &p.access, blob(64)).await.status, StatusCode::UNAUTHORIZED);
    refresh(&h, &mut p).await;
    assert_eq!(h.put_blob("agenda", &p.access, blob(64)).await.status, StatusCode::FORBIDDEN);
    // Only hashes are stored.
    for t in [&p.access, &p.refresh] {
        assert!(h.db_contains(t.as_bytes()).is_none());
        assert!(h.db_contains(&t.as_bytes()[4..]).is_none());
    }
    assert_eq!(h.count("SELECT COUNT(*) FROM refresh_tokens WHERE used_at IS NULL"), 1, "one live refresh token per phone");
}

#[tokio::test]
async fn a_reused_refresh_token_revokes_the_whole_family_and_tells_the_account() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    let r1 = p.refresh.clone();
    refresh(&h, &mut p).await;
    h.clock.advance(5 * 60);
    refresh(&h, &mut p).await;
    // R1 again, signed by the right key (someone else uses a copy of the session).
    let r = refresh_with(&h, &p.key, &r1).await;
    assert_eq!((r.status, error(&r)), (StatusCode::UNAUTHORIZED, "reauth_required".into()));
    // The whole family is over: the live refresh token and the access tokens.
    let r = refresh_with(&h, &p.key, &p.refresh).await;
    assert_eq!(error(&r), "reauth_required");
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::UNAUTHORIZED);
    // The account is told, with the phone it concerns.
    let n = h.get("/v1/notifications", Some(&a.token)).await.json();
    let reuse = n.as_array().unwrap().iter().find(|x| x["kind"] == "device_reuse").expect("a device_reuse notification");
    assert_eq!(reuse["payload"]["device_id"], p.device_id.as_str());
    // The device itself stays listed (the desktop revokes it and rotates K).
    let list = h.get("/v1/devices", Some(&a.token)).await.json();
    let phone = list.as_array().unwrap().iter().find(|d| d["id"] == p.device_id.as_str()).unwrap();
    assert_eq!(phone["persistent"], false);
}

#[tokio::test]
async fn a_lost_answer_may_be_retried_once_within_the_grace_window() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let p = pair_bound(&h, &a).await;
    let r1 = p.refresh.clone();
    // The answer to the first refresh is lost: R2 never reaches the phone.
    let lost = refresh_with(&h, &p.key, &r1).await.json()["refresh_token"].as_str().unwrap().to_string();
    h.clock.advance(20);
    let again = refresh_with(&h, &p.key, &r1).await;
    assert_eq!(again.status, StatusCode::OK, "{}", again.text());
    let r3 = again.json()["refresh_token"].as_str().unwrap().to_string();
    // R2 was replaced: presenting it later is a reuse.
    let r = refresh_with(&h, &p.key, &lost).await;
    assert_eq!(error(&r), "reauth_required");
    assert_eq!(error(&refresh_with(&h, &p.key, &r3).await), "reauth_required", "the family is over");

    // After the grace window, the predecessor is a plain reuse.
    let mut q = pair_bound(&h, &a).await;
    let old = q.refresh.clone();
    refresh(&h, &mut q).await;
    h.clock.advance(61);
    assert_eq!(error(&refresh_with(&h, &q.key, &old).await), "reauth_required");
    assert_eq!(error(&refresh_with(&h, &q.key, &q.refresh).await), "reauth_required");
}

#[tokio::test]
async fn no_refresh_without_the_phone_proof_and_a_failed_proof_changes_nothing() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    // No proof at all.
    let r = h.post("/v1/session/refresh", None, json!({ "refresh_token": p.refresh })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    // A wrong signature, a signature of another message, a stranger's key.
    let mut body = signed(&h, &p.key, &p.refresh, h.clock.now(), [1; 16]);
    body["signature"] = json!(crypto::b64(&[0u8; 64]));
    assert_eq!(error(&h.post("/v1/session/refresh", None, body).await), "reauth_required");
    let mut body = signed(&h, &p.key, &p.refresh, h.clock.now(), [2; 16]);
    body["ts"] = json!(h.clock.now() - 1);
    assert_eq!(error(&h.post("/v1/session/refresh", None, body).await), "reauth_required");
    let thief = proof_key();
    assert_eq!(error(&refresh_with(&h, &thief, &p.refresh).await), "reauth_required");
    // A stolen spent token with a wrong proof cannot even cut the phone off.
    let r1 = p.refresh.clone();
    refresh(&h, &mut p).await;
    h.clock.advance(120);
    assert_eq!(error(&refresh_with(&h, &thief, &r1).await), "reauth_required");
    // Nothing happened: the phone refreshes as usual.
    refresh(&h, &mut p).await;
    assert_eq!(h.count("SELECT COUNT(*) FROM refresh_families WHERE revoked_at IS NOT NULL"), 0);
    // Unknown or malformed tokens say nothing more.
    let (fake, _) = crypto::new_refresh_token();
    assert_eq!(error(&refresh_with(&h, &p.key, &fake).await), "reauth_required");
    assert_eq!(error(&refresh_with(&h, &p.key, &p.access).await), "reauth_required");
}

#[tokio::test]
async fn a_proof_is_dated_and_single_use() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    // Outside ± 2 minutes: the phone's clock is off, nothing is looked up.
    for ts in [h.clock.now() - 121, h.clock.now() + 121] {
        let r = h.post("/v1/session/refresh", None, signed(&h, &p.key, &p.refresh, ts, crypto::random_bytes())).await;
        assert_eq!((r.status, error(&r)), (StatusCode::UNAUTHORIZED, "clock_skew".into()));
    }
    // Within the window, from either side.
    let body = signed(&h, &p.key, &p.refresh, h.clock.now() + 100, [3; 16]);
    let r = h.post("/v1/session/refresh", None, body.clone()).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let next = r.json()["refresh_token"].as_str().unwrap().to_string();
    // The very same request replayed (by someone who saw it): refused, and it does not
    // count as a reuse that would end the family.
    h.clock.advance(61);
    assert_eq!(error(&h.post("/v1/session/refresh", None, body).await), "reauth_required");
    p.refresh = next;
    refresh(&h, &mut p).await;
    // A replayed nonce with a fresh signature of the live token: refused too.
    let r = h.post("/v1/session/refresh", None, signed(&h, &p.key, &p.refresh, h.clock.now(), [3; 16])).await;
    assert_eq!(error(&r), "reauth_required");
    refresh(&h, &mut p).await;
}

#[tokio::test]
async fn inactivity_ends_the_session_after_the_account_limit() {
    let h = H::new();
    let a = h.signup("Alice").await;
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.json()["phone_idle_days"], 90);
    let mut p = pair_bound(&h, &a).await;
    // Used every 80 days: alive well past the old 90-day ceiling.
    for _ in 0..3 {
        h.clock.advance(80 * DAY);
        h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await;
        refresh(&h, &mut p).await;
    }
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::OK);
    let list = h.get("/v1/devices", Some(&p.access)).await;
    assert_eq!(list.status, StatusCode::FORBIDDEN, "the phone cannot list devices");

    // The account chooses 30 days; it applies at once.
    let desk = h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await.json()["token"].as_str().unwrap().to_string();
    for bad in [json!({ "phone_idle_days": 45 }), json!({}), json!({ "phone_idle_days": "90" })] {
        assert_eq!(h.call(Method::PATCH, "/v1/me", Some(&desk), Some(bad)).await.status, StatusCode::BAD_REQUEST);
    }
    let r = h.call(Method::PATCH, "/v1/me", Some(&p.access), Some(json!({ "phone_idle_days": 180 }))).await;
    assert_eq!(r.status, StatusCode::FORBIDDEN, "a phone cannot extend its own session");
    let r = h.call(Method::PATCH, "/v1/me", Some(&desk), Some(json!({ "phone_idle_days": 30 }))).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/me", Some(&desk)).await.json()["phone_idle_days"], 30);
    let list = h.get("/v1/devices", Some(&desk)).await.json();
    let phone = list.as_array().unwrap().iter().find(|d| d["id"] == p.device_id.as_str()).unwrap().clone();
    assert_eq!(phone["persistent"], true);
    assert_eq!(phone["session_until"].as_i64().unwrap(), h.clock.now() + 30 * DAY);
    h.clock.advance(30 * DAY + 1);
    let r = refresh_with(&h, &p.key, &p.refresh).await;
    assert_eq!((r.status, error(&r)), (StatusCode::UNAUTHORIZED, "reauth_required".into()));
    // The display name alone still works (older desktops send only that).
    let desk = h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await.json()["token"].as_str().unwrap().to_string();
    let r = h.call(Method::PATCH, "/v1/me", Some(&desk), Some(json!({ "display_name": "Alice B" }))).await;
    assert_eq!(r.status, StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn revocation_is_immediate_during_a_session() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let p = pair_bound(&h, &a).await;
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::OK);
    assert_eq!(h.delete(&format!("/v1/devices/{}", p.device_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    // The access token stops at once; the refresh says why, to the phone's key only.
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::UNAUTHORIZED);
    let r = refresh_with(&h, &p.key, &p.refresh).await;
    assert_eq!((r.status, error(&r)), (StatusCode::FORBIDDEN, "device_revoked".into()));
    let r = refresh_with(&h, &proof_key(), &p.refresh).await;
    assert_eq!(error(&r), "reauth_required", "without the key, nothing is revealed");
}

#[tokio::test]
async fn a_phone_that_signs_out_ends_its_family() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    refresh(&h, &mut p).await;
    assert_eq!(h.post("/v1/auth/logout", Some(&p.access), json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(error(&refresh_with(&h, &p.key, &p.refresh).await), "reauth_required");
    assert_eq!(h.count("SELECT COUNT(*) FROM refresh_families WHERE revoked_reason = 'logout'"), 1);
    assert_eq!(h.count("SELECT COUNT(*) FROM sessions WHERE family_id IS NOT NULL"), 0);
}

#[tokio::test]
async fn two_phones_are_independent_and_cannot_renew_each_other() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p1 = pair_bound(&h, &a).await;
    let mut p2 = pair_bound(&h, &a).await;
    // Phone A with its own key cannot renew phone B's session, nor the reverse.
    assert_eq!(error(&refresh_with(&h, &p1.key, &p2.refresh).await), "reauth_required");
    assert_eq!(error(&refresh_with(&h, &p2.key, &p1.refresh).await), "reauth_required");
    refresh(&h, &mut p1).await;
    refresh(&h, &mut p2).await;
    // A reuse on A does not touch B.
    let old = p1.refresh.clone();
    refresh(&h, &mut p1).await;
    h.clock.advance(61);
    assert_eq!(error(&refresh_with(&h, &p1.key, &old).await), "reauth_required");
    refresh(&h, &mut p2).await;
    // Revoking B does not touch A's new pairing either.
    let mut p3 = pair_bound(&h, &a).await;
    assert_eq!(h.delete(&format!("/v1/devices/{}", p2.device_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    refresh(&h, &mut p3).await;
    // Another account's phone is a stranger to this one.
    let b = h.signup("Bob").await;
    let mut pb = pair_bound(&h, &b).await;
    refresh(&h, &mut pb).await;
    let r = h.get("/v1/sync/key", Some(&pb.access)).await;
    assert_eq!(r.json()["device_id"], pb.device_id.as_str());
}

#[tokio::test]
async fn the_proof_key_is_checked_at_the_offer() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let id = h.post("/v1/pair", Some(&a.token), json!({})).await.json()["pair_id"].as_str().unwrap().to_string();
    let mut bad = vec![4u8];
    bad.extend_from_slice(&[1u8; 64]);
    let r = h
        .post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "proof_pubkey": crypto::b64(&bad) }))
        .await;
    assert_eq!((r.status, error(&r)), (StatusCode::BAD_REQUEST, "invalid_key".into()), "not a point of the curve");
    // A desktop never offers a proof key.
    let id = h.post("/v1/pair", Some(&a.token), json!({ "kind": "desktop" })).await.json()["pair_id"].as_str().unwrap().to_string();
    let r = h
        .post(
            &format!("/v1/pair/{id}/offer"),
            None,
            json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": b64k(&key()), "proof_pubkey": raw(&proof_key()) }),
        )
        .await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn purge_forgets_nonces_spent_tokens_and_dead_families() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    refresh(&h, &mut p).await;
    let mut gone = pair_bound(&h, &a).await;
    refresh(&h, &mut gone).await;
    assert_eq!(h.count("SELECT COUNT(*) FROM proof_nonces"), 2);
    h.clock.advance(10 * 60);
    let now = h.clock.now();
    let purged = h.state.db.with(|c| tekconnect_server::purge::purge(c, now).unwrap());
    assert_eq!(purged.nonces, 2);
    // The second phone stays idle past the 90-day limit; the first keeps refreshing.
    for _ in 0..3 {
        h.clock.advance(40 * DAY);
        refresh(&h, &mut p).await;
    }
    let now = h.clock.now();
    h.state.db.with(|c| tekconnect_server::purge::purge(c, now).unwrap());
    assert_eq!(h.count("SELECT COUNT(*) FROM refresh_families"), 1, "the idle family is gone");
    assert!(h.count("SELECT COUNT(*) FROM refresh_tokens") <= 3, "spent tokens older than 30 days are gone");
    assert_eq!(error(&refresh_with(&h, &gone.key, &gone.refresh).await), "reauth_required");
    refresh(&h, &mut p).await;
    // An expired access token answers `session_expired` for a day, then is forgotten.
    let old = p.access.clone();
    h.clock.advance(DAY + 900);
    let now = h.clock.now();
    h.state.db.with(|c| tekconnect_server::purge::purge(c, now).unwrap());
    assert_eq!(error(&h.get("/v1/sync", Some(&old)).await), "unauthorized");
}

#[tokio::test]
async fn version_says_tekconnect_without_an_account() {
    let h = H::new();
    let r = h.get("/v1/version", None).await;
    assert_eq!(r.status, StatusCode::OK);
    let v = r.json();
    assert_eq!(v["service"], "tekconnect");
    assert_eq!(v["api"], 1);
    assert!(v["version"].as_str().is_some_and(|s| !s.is_empty()));
}

#[tokio::test]
async fn a_renewal_loop_leaves_a_bounded_number_of_rows() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let mut p = pair_bound(&h, &a).await;
    let family = h.state.db.with(|c| {
        c.query_row("SELECT id FROM refresh_families WHERE device_id = ?1", [&p.device_id], |r| r.get::<_, String>(0)).unwrap()
    });
    for _ in 0..150 {
        refresh(&h, &mut p).await;
        h.clock.advance(1);
    }
    let access = h.count(&format!("SELECT COUNT(*) FROM sessions WHERE family_id = '{family}'"));
    let spent = h.count(&format!("SELECT COUNT(*) FROM refresh_tokens WHERE family_id = '{family}' AND used_at IS NOT NULL"));
    assert!(access <= 3, "{access} access tokens");
    assert!(spent <= 100, "{spent} spent refresh tokens");
    assert_eq!(h.get("/v1/sync", Some(&p.access)).await.status, StatusCode::OK);
    // The phone goes on renewing, and a recent spent token is still caught as a reuse.
    let before = p.refresh.clone();
    refresh(&h, &mut p).await;
    h.clock.advance(61);
    let r = refresh_with(&h, &p.key, &before).await;
    assert_eq!(error(&r), "reauth_required");
    assert_eq!(refresh_with(&h, &p.key, &p.refresh).await.status, StatusCode::UNAUTHORIZED, "the whole family ended");
}
