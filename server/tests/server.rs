//! HTTP behaviour of the server: authentication, isolation, invitations, relations,
//! pairing, sync, deletion, secrets, limits and purge.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use ed25519_dalek::SigningKey;
use serde_json::json;

use common::{blob, phone_key, H, T0};
use tekconnect_server::clock::Clock;
use tekconnect_server::config::{Config, Rate};
use tekconnect_server::crypto;

// ---------- authentication and sessions ----------

#[tokio::test]
async fn signup_creates_account_and_me_matches_key() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let me = h.get("/v1/me", Some(&a.token)).await;
    assert_eq!(me.status, StatusCode::OK);
    let me = me.json();
    assert_eq!(me["account_id"], a.account_id);
    assert_eq!(me["display_name"], "Alice");
    assert_eq!(me["scope"], "full");
    assert_eq!(me["fingerprint"], crypto::fingerprint(a.key.verifying_key().as_bytes()));
    // Same key again: same account, not a new one.
    let again = h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await.json();
    assert_eq!(again["account_id"], a.account_id);
    assert_eq!(again["created"], false);
    assert_eq!(h.count("SELECT COUNT(*) FROM accounts"), 1);
}

#[tokio::test]
async fn login_refuses_wrong_origin_reuse_expiry_and_key_swap() {
    let h = H::new();
    let key = SigningKey::from_bytes(&crypto::random_bytes::<32>());
    // Signature made for another server.
    let r = h.login_with(&key, "https://evil.example", "Mallory").await;
    assert_eq!(r.status, StatusCode::UNAUTHORIZED);

    // A challenge is single use, even after a failure.
    let pk = crypto::b64(key.verifying_key().as_bytes());
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": pk })).await.json();
    let bad = json!({ "challenge_id": ch["challenge_id"], "pubkey": pk, "signature": crypto::b64(&[0u8; 64]), "device_name": "x" });
    assert_eq!(h.post("/v1/auth/login", None, bad.clone()).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.count("SELECT COUNT(*) FROM challenges"), 0);

    // Expired challenge.
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": pk })).await.json();
    h.clock.advance(61);
    let cid: [u8; 16] = hex::decode(ch["challenge_id"].as_str().unwrap()).unwrap().try_into().unwrap();
    let nonce: [u8; 32] = crypto::unb64(ch["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
    use ed25519_dalek::Signer;
    let sig = key.sign(&crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, key.verifying_key().as_bytes()));
    let late = json!({ "challenge_id": ch["challenge_id"], "pubkey": pk, "signature": crypto::b64(&sig.to_bytes()), "device_name": "x" });
    assert_eq!(h.post("/v1/auth/login", None, late).await.status, StatusCode::UNAUTHORIZED);

    // A challenge issued for one key cannot be answered with another.
    let other = SigningKey::from_bytes(&crypto::random_bytes::<32>());
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": pk })).await.json();
    let cid: [u8; 16] = hex::decode(ch["challenge_id"].as_str().unwrap()).unwrap().try_into().unwrap();
    let nonce: [u8; 32] = crypto::unb64(ch["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
    let opk = other.verifying_key();
    let sig = other.sign(&crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, opk.as_bytes()));
    let swap = json!({ "challenge_id": ch["challenge_id"], "pubkey": crypto::b64(opk.as_bytes()), "signature": crypto::b64(&sig.to_bytes()), "device_name": "x" });
    assert_eq!(h.post("/v1/auth/login", None, swap).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.count("SELECT COUNT(*) FROM accounts"), 0);
}

#[tokio::test]
async fn weak_or_malformed_keys_are_refused() {
    let h = H::new();
    let mut identity = [0u8; 32];
    identity[0] = 1;
    for pk in [crypto::b64(&identity), crypto::b64(&[1u8; 31]), "pas du base64 !".into()] {
        let r = h.post("/v1/auth/challenge", None, json!({ "pubkey": pk })).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST);
        assert_eq!(r.json()["error"], "invalid_key");
    }
}

#[tokio::test]
async fn invalid_sessions_are_unauthorized() {
    let h = H::new();
    let a = h.signup("Alice").await;
    assert_eq!(h.get("/v1/me", None).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.get("/v1/me", Some("n'importe quoi")).await.status, StatusCode::UNAUTHORIZED);
    // Well-formed but unknown token.
    let (fake, _) = crypto::new_token();
    assert_eq!(h.get("/v1/me", Some(&fake)).await.status, StatusCode::UNAUTHORIZED);
    // A different auth scheme.
    let req = Request::builder().uri("/v1/me").header(header::AUTHORIZATION, format!("Basic {}", a.token)).body(Body::empty()).unwrap();
    assert_eq!(h.send(req).await.status, StatusCode::UNAUTHORIZED);
    // Expiry after 30 days.
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::OK);
    h.clock.advance(30 * 24 * 3600 + 1);
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn logout_revokes_only_that_session() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let second = h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await.json();
    let t2 = second["token"].as_str().unwrap().to_string();
    assert_eq!(h.post("/v1/auth/logout", Some(&a.token), json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.post("/v1/auth/logout", Some(&a.token), json!({})).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.get("/v1/me", Some(&t2)).await.status, StatusCode::OK);
}

#[tokio::test]
async fn strict_validation_of_bodies() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let r = h.post("/v1/auth/challenge", None, json!({ "pubkey": "x", "extra": 1 })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json()["error"], "invalid_body", "no echo of the input");
    let r = h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(json!({ "display_name": "x".repeat(41) }))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let r = h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(json!({ "display_name": "Alice\u{0000}" }))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    let big = json!({ "kind": "friend", "preview": { "message": "a".repeat(20_000) } });
    assert_eq!(h.post("/v1/invites", Some(&a.token), big).await.status, StatusCode::PAYLOAD_TOO_LARGE);
    let req = Request::builder()
        .method(Method::POST)
        .uri("/v1/invites")
        .header(header::AUTHORIZATION, format!("Bearer {}", a.token))
        .body(Body::from(r#"{"kind":"friend"}"#))
        .unwrap();
    assert_eq!(h.send(req).await.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert_eq!(h.get("/v1/invites/not-an-id", Some(&a.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.get("/nope", None).await.status, StatusCode::NOT_FOUND);
}

// ---------- isolation and permissions ----------

#[tokio::test]
async fn accounts_cannot_touch_each_other() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let c = h.signup("Carol").await;

    let inv = h.post("/v1/invites", Some(&a.token), json!({ "kind": "space", "target": "space-1", "permissions": ["join"] })).await.json();
    let inv_id = inv["id"].as_str().unwrap();
    assert_eq!(h.delete(&format!("/v1/invites/{inv_id}"), Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.get("/v1/invites", Some(&b.token)).await.json().as_array().unwrap().len(), 0);

    let pair = h.post("/v1/pair", Some(&a.token), json!({})).await.json();
    let pid = pair["pair_id"].as_str().unwrap();
    assert_eq!(h.get(&format!("/v1/pair/{pid}"), Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    h.post(&format!("/v1/pair/{pid}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[1; 32]) })).await;
    let steal = h.post(&format!("/v1/pair/{pid}/confirm"), Some(&b.token), json!({ "wrapped_key": crypto::b64(&[1; 64]), "device_name": "Pirate" })).await;
    assert_eq!(steal.status, StatusCode::NOT_FOUND);
    assert_eq!(h.delete(&format!("/v1/pair/{pid}"), Some(&b.token)).await.status, StatusCode::NOT_FOUND);

    assert_eq!(h.put_blob("agenda", &a.token, blob(256)).await.status, StatusCode::OK);
    assert_eq!(h.get("/v1/sync/agenda", Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.get("/v1/sync", Some(&b.token)).await.json().as_array().unwrap().len(), 0);
    assert_eq!(h.delete("/v1/sync/agenda", Some(&b.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/sync/agenda", Some(&a.token)).await.status, StatusCode::OK, "B's delete only touched B");

    assert_eq!(h.delete(&format!("/v1/devices/{}", a.device_id), Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    let wk = json!({ "wrapped_key": crypto::b64(&[2; 64]) });
    assert_eq!(h.call(Method::PUT, &format!("/v1/devices/{}/wrapped-key", a.device_id), Some(&b.token), Some(wk)).await.status, StatusCode::NOT_FOUND);

    // A request from A to B: C can neither accept, decline nor cancel it.
    h.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await;
    let incoming = h.get("/v1/friends", Some(&b.token)).await.json();
    let rid = incoming["incoming"][0]["id"].as_str().unwrap().to_string();
    for path in [format!("/v1/friends/requests/{rid}/accept"), format!("/v1/friends/requests/{rid}/decline")] {
        assert_eq!(h.post(&path, Some(&c.token), json!({})).await.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(h.delete(&format!("/v1/friends/requests/{rid}"), Some(&c.token)).await.status, StatusCode::NOT_FOUND);
    // B's notifications are B's.
    assert_eq!(h.get("/v1/notifications", Some(&b.token)).await.json().as_array().unwrap().len(), 1);
    assert_eq!(h.get("/v1/notifications", Some(&c.token)).await.json().as_array().unwrap().len(), 0);
    let nid = h.get("/v1/notifications", Some(&b.token)).await.json()[0]["id"].as_str().unwrap().to_string();
    h.post("/v1/notifications/read", Some(&c.token), json!({ "ids": [nid] })).await;
    assert_eq!(h.get("/v1/notifications", Some(&b.token)).await.json()[0]["read"], false);
}

#[tokio::test]
async fn phone_token_is_read_only() {
    let h = H::new();
    let a = h.signup("Alice").await;
    assert_eq!(h.put_blob("tasks", &a.token, blob(128)).await.status, StatusCode::OK);
    let (phone, _) = h.pair_phone(&a).await;
    assert_eq!(h.get("/v1/sync", Some(&phone)).await.status, StatusCode::OK);
    assert_eq!(h.get("/v1/sync/tasks", Some(&phone)).await.status, StatusCode::OK);
    assert_eq!(h.get("/v1/sync/key", Some(&phone)).await.status, StatusCode::OK);
    assert_eq!(h.get("/v1/presence", Some(&phone)).await.status, StatusCode::FORBIDDEN, "presence is a separate permission");
    assert_eq!(h.get("/v1/me", Some(&phone)).await.json()["scope"], "sync_read");
    assert_eq!(h.put_blob("tasks", &phone, blob(128)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.delete("/v1/sync/tasks", Some(&phone)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.post("/v1/invites", Some(&phone), json!({ "kind": "friend" })).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.get("/v1/friends", Some(&phone)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.get("/v1/devices", Some(&phone)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.post("/v1/pair", Some(&phone), json!({})).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.delete("/v1/account", Some(&phone)).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.get("/v1/sync/key", Some(&a.token)).await.status, StatusCode::NOT_FOUND, "a desktop has no wrapped key");
}

// ---------- devices ----------

#[tokio::test]
async fn revoked_device_loses_access_at_once() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let (phone, phone_dev) = h.pair_phone(&a).await;
    let devices = h.get("/v1/devices", Some(&a.token)).await.json();
    assert_eq!(devices.as_array().unwrap().len(), 2);
    assert_eq!(h.delete(&format!("/v1/devices/{}", a.device_id), Some(&a.token)).await.status, StatusCode::CONFLICT);
    assert_eq!(h.delete(&format!("/v1/devices/{phone_dev}"), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/sync", Some(&phone)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.get("/v1/sync/key", Some(&phone)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.count("SELECT COUNT(*) FROM devices WHERE wrapped_key IS NOT NULL"), 0, "wrapped key erased");
    assert_eq!(h.get("/v1/devices", Some(&a.token)).await.json().as_array().unwrap().len(), 1);
    assert_eq!(h.delete(&format!("/v1/devices/{phone_dev}"), Some(&a.token)).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn revoked_desktop_key_cannot_log_in_again() {
    let h = H::new();
    let a = h.signup("Alice").await;
    h.state.db.with(|c| c.execute("UPDATE devices SET revoked_at = 1 WHERE id = ?1", [&a.device_id]).unwrap());
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::UNAUTHORIZED);
    let r = h.login_with(&a.key, &h.state.cfg.public_url, "Alice").await;
    assert_eq!(r.status, StatusCode::FORBIDDEN);
    assert_eq!(r.json()["error"], "device_revoked");
}

// ---------- invitations ----------

#[tokio::test]
async fn invitation_rules() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let r = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend" })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let inv = r.json();
    assert_eq!(inv["expires_at"].as_i64().unwrap(), T0 + 7 * 24 * 3600, "7 days by default");
    let id = inv["id"].as_str().unwrap();
    assert!(crypto::is_id(id));
    assert_eq!(inv["url"], format!("{}/i/{id}", h.state.cfg.public_url));
    assert_eq!(inv["deep_link"], format!("tekboard://invite/{id}"));
    for bad in [
        json!({ "kind": "friend", "ttl_days": 31 }),
        json!({ "kind": "friend", "ttl_days": 0 }),
        json!({ "kind": "friend", "max_uses": 0 }),
        json!({ "kind": "friend", "max_uses": 51 }),
        json!({ "kind": "friend", "permissions": ["edit"] }),
        json!({ "kind": "hub", "target": "p1", "permissions": ["admin"] }),
        json!({ "kind": "space" }),
        json!({ "kind": "friend", "target": "x" }),
        json!({ "kind": "space", "target": "../etc" }),
        json!({ "kind": "group" }),
    ] {
        assert_eq!(h.post("/v1/invites", Some(&a.token), bad.clone()).await.status, StatusCode::BAD_REQUEST, "{bad}");
    }
    let r = h.post("/v1/invites", Some(&a.token), json!({ "kind": "hub", "target": "p1", "permissions": ["view", "comment"], "ttl_days": 30 })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(r.json()["expires_at"].as_i64().unwrap(), T0 + 30 * 24 * 3600);
}

#[tokio::test]
async fn friend_invite_accept_uses_expiry_and_revocation() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let c = h.signup("Carol").await;
    let inv = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "max_uses": 1, "preview": { "show_name": true } })).await.json();
    let id = inv["id"].as_str().unwrap().to_string();

    let d = h.get(&format!("/v1/invites/{id}"), Some(&b.token)).await;
    assert_eq!(d.status, StatusCode::OK);
    let d = d.json();
    assert_eq!(d["inviter"]["account_id"], a.account_id);
    assert_eq!(d["inviter"]["display_name"], "Alice");
    assert_eq!(d["inviter"]["fingerprint"], crypto::fingerprint(a.key.verifying_key().as_bytes()));

    assert_eq!(h.post(&format!("/v1/invites/{id}/accept"), Some(&a.token), json!({})).await.status, StatusCode::CONFLICT, "own invite");
    assert_eq!(h.post(&format!("/v1/invites/{id}/accept"), Some(&b.token), json!({})).await.status, StatusCode::OK);
    assert_eq!(h.post(&format!("/v1/invites/{id}/accept"), Some(&b.token), json!({})).await.status, StatusCode::OK, "idempotent");
    assert_eq!(h.get("/v1/friends", Some(&a.token)).await.json()["friends"][0]["account_id"], b.account_id);
    let notes = h.get("/v1/notifications", Some(&a.token)).await.json();
    assert_eq!(notes[0]["kind"], "invite_accepted");
    // Used up for anyone else.
    assert_eq!(h.post(&format!("/v1/invites/{id}/accept"), Some(&c.token), json!({})).await.status, StatusCode::GONE);
    assert_eq!(h.get(&format!("/v1/invites/{id}"), Some(&c.token)).await.status, StatusCode::GONE);

    // Revoked.
    let inv2 = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "max_uses": 5 })).await.json();
    let id2 = inv2["id"].as_str().unwrap().to_string();
    assert_eq!(h.delete(&format!("/v1/invites/{id2}"), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.post(&format!("/v1/invites/{id2}/accept"), Some(&c.token), json!({})).await.status, StatusCode::GONE);

    // Expired.
    let inv3 = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "ttl_days": 1 })).await.json();
    let id3 = inv3["id"].as_str().unwrap().to_string();
    h.clock.advance(24 * 3600);
    assert_eq!(h.post(&format!("/v1/invites/{id3}/accept"), Some(&c.token), json!({})).await.status, StatusCode::GONE);
    assert_eq!(h.get(&format!("/i/{id3}"), None).await.status, StatusCode::GONE);

    // Unknown.
    assert_eq!(h.post(&format!("/v1/invites/{}/accept", crypto::new_id()), Some(&c.token), json!({})).await.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn space_invite_grants_nothing_beyond_its_permissions() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let inv = h.post("/v1/invites", Some(&a.token), json!({ "kind": "space", "target": "salle-42", "permissions": ["join"], "max_uses": 3 })).await.json();
    let id = inv["id"].as_str().unwrap();
    let r = h.post(&format!("/v1/invites/{id}/accept"), Some(&b.token), json!({})).await.json();
    assert_eq!(r["kind"], "space");
    assert_eq!(r["target"], "salle-42");
    assert_eq!(r["permissions"], json!(["join"]));
    assert_eq!(h.get("/v1/friends", Some(&a.token)).await.json()["friends"].as_array().unwrap().len(), 0, "a space invite is not a friendship");
    assert_eq!(h.get("/v1/invites", Some(&a.token)).await.json()[0]["uses"], 1);
}

#[tokio::test]
async fn blocked_people_cannot_use_invites_or_request() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    h.befriend(&a, &b).await;
    assert_eq!(h.post("/v1/blocks", Some(&a.token), json!({ "account_id": b.account_id })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/friends", Some(&a.token)).await.json()["friends"].as_array().unwrap().len(), 0, "block ends the friendship");
    assert_eq!(h.get("/v1/presence", Some(&b.token)).await.json().as_array().unwrap().len(), 0);

    let inv = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "max_uses": 5 })).await.json();
    let id = inv["id"].as_str().unwrap();
    assert_eq!(h.get(&format!("/v1/invites/{id}"), Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.post(&format!("/v1/invites/{id}/accept"), Some(&b.token), json!({})).await.status, StatusCode::NOT_FOUND);

    // B's request looks pending but nothing is stored or notified.
    let r = h.post("/v1/friends/requests", Some(&b.token), json!({ "to": a.account_id })).await;
    assert_eq!(r.status, StatusCode::ACCEPTED);
    assert_eq!(r.json()["status"], "pending");
    assert_eq!(h.count("SELECT COUNT(*) FROM friend_requests"), 0);
    let r = h.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await;
    assert_eq!(r.status, StatusCode::CONFLICT, "unblock first");
    assert_eq!(h.delete(&format!("/v1/blocks/{}", b.account_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await.status, StatusCode::ACCEPTED);
}

#[tokio::test]
async fn preview_page_shows_only_what_was_chosen() {
    let h = H::new();
    let a = h.signup("Alice Secrète").await;
    let inv = h
        .post(
            "/v1/invites",
            Some(&a.token),
            json!({ "kind": "space", "target": "s1", "permissions": ["join", "chat"], "preview": { "title": "Table <b>Corewar</b>", "message": "Viens\nréviser" } }),
        )
        .await
        .json();
    let id = inv["id"].as_str().unwrap();
    let page = h.get(&format!("/i/{id}"), None).await;
    assert_eq!(page.status, StatusCode::OK);
    let html = page.text();
    assert!(html.contains("Table &lt;b&gt;Corewar&lt;/b&gt;"));
    assert!(html.contains("Viens\nréviser"));
    assert!(!html.contains("Alice"), "name hidden unless show_name");
    assert!(!html.contains("s1\""), "target not shown");
    assert!(!html.contains("<script"));
    assert!(html.contains(&format!("tekboard://invite/{id}")));
    let csp = page.headers.get(header::CONTENT_SECURITY_POLICY).unwrap().to_str().unwrap();
    assert!(csp.starts_with("default-src 'none'"));
    assert_eq!(page.headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    assert_eq!(page.headers.get(header::REFERRER_POLICY).unwrap(), "no-referrer");

    let shown = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "preview": { "show_name": true } })).await.json();
    let html = h.get(&format!("/i/{}", shown["id"].as_str().unwrap()), None).await.text();
    assert!(html.contains("Alice Secrète"));

    h.delete(&format!("/v1/invites/{id}"), Some(&a.token)).await;
    let gone = h.get(&format!("/i/{id}"), None).await;
    assert_eq!(gone.status, StatusCode::GONE);
    assert!(!gone.text().contains("Corewar"), "nothing shown once revoked");
    assert_eq!(h.get(&format!("/i/{}", crypto::new_id()), None).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.get("/i/%3Cscript%3E", None).await.status, StatusCode::NOT_FOUND);
}

// ---------- relations and notifications ----------

#[tokio::test]
async fn friend_requests_and_notifications() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": a.account_id })).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": crypto::new_id() })).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await.status, StatusCode::ACCEPTED);
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await.status, StatusCode::ACCEPTED, "idempotent");
    let fb = h.get("/v1/friends", Some(&b.token)).await.json();
    assert_eq!(fb["incoming"].as_array().unwrap().len(), 1);
    let rid = fb["incoming"][0]["id"].as_str().unwrap().to_string();
    let n = h.get("/v1/notifications", Some(&b.token)).await.json();
    assert_eq!(n[0]["kind"], "friend_request");
    assert_eq!(n[0]["payload"]["from"]["account_id"], a.account_id);

    assert_eq!(h.post(&format!("/v1/friends/requests/{rid}/accept"), Some(&b.token), json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/friends", Some(&a.token)).await.json()["friends"][0]["account_id"], b.account_id);
    assert_eq!(h.get("/v1/notifications", Some(&a.token)).await.json()[0]["kind"], "friend_accepted");
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await.status, StatusCode::CONFLICT);

    let p = h.get("/v1/presence", Some(&a.token)).await.json();
    assert_eq!(p[0]["account_id"], b.account_id);
    assert_eq!(p[0]["status"], "offline");

    assert_eq!(h.post("/v1/notifications/read", Some(&a.token), json!({ "all": true })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/notifications", Some(&a.token)).await.json()[0]["read"], true);
    assert_eq!(h.post("/v1/notifications/read", Some(&a.token), json!({})).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.delete("/v1/notifications", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/notifications", Some(&a.token)).await.json().as_array().unwrap().len(), 0);

    assert_eq!(h.delete(&format!("/v1/friends/{}", b.account_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/friends", Some(&b.token)).await.json()["friends"].as_array().unwrap().len(), 0);
}

// ---------- pairing ----------

#[tokio::test]
async fn pairing_is_single_use_and_short_lived() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let id = h.post("/v1/pair", Some(&a.token), json!({})).await.json()["pair_id"].as_str().unwrap().to_string();
    assert_eq!(h.get(&format!("/v1/pair/{id}"), Some(&a.token)).await.json()["state"], "open");
    let bad_key = h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": crypto::b64(&[4u8; 33]), "mac": crypto::b64(&[0; 32]) })).await;
    assert_eq!(bad_key.status, StatusCode::BAD_REQUEST);
    let offer = h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[5; 32]) })).await;
    assert_eq!(offer.status, StatusCode::OK);
    let claim = offer.json()["claim"].as_str().unwrap().to_string();
    let again = h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[5; 32]) })).await;
    assert_eq!(again.status, StatusCode::CONFLICT, "one offer only");
    let st = h.get(&format!("/v1/pair/{id}"), Some(&a.token)).await.json();
    assert_eq!(st["state"], "offered");
    assert_eq!(st["mac"], crypto::b64(&[5; 32]));

    // Wrong claim, then pending before the desktop confirms.
    assert_eq!(h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": crypto::b64(&[0; 32]) })).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await.status, StatusCode::ACCEPTED);
    let conf = json!({ "wrapped_key": crypto::b64(&[3; 92]), "device_name": "Téléphone" });
    assert_eq!(h.post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), conf.clone()).await.status, StatusCode::OK);
    assert_eq!(h.post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), conf).await.status, StatusCode::CONFLICT);
    let r = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await;
    assert_eq!(r.status, StatusCode::OK);
    let v = r.json();
    assert_eq!(v["wrapped_key"], crypto::b64(&[3; 92]));
    let phone = v["token"].as_str().unwrap().to_string();
    assert_eq!(h.get("/v1/sync/key", Some(&phone)).await.json()["wrapped_key"], crypto::b64(&[3; 92]));
    // Consumed: the claim cannot give a second token.
    assert_eq!(h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await.status, StatusCode::FORBIDDEN);
    assert_eq!(h.count("SELECT COUNT(*) FROM sessions WHERE scope = 'sync_read'"), 1);

    // Expiry after 5 minutes.
    let id2 = h.post("/v1/pair", Some(&a.token), json!({})).await.json()["pair_id"].as_str().unwrap().to_string();
    h.clock.advance(300);
    let late = h.post(&format!("/v1/pair/{id2}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[5; 32]) })).await;
    assert_eq!(late.status, StatusCode::GONE);

    // At most 3 open pairings.
    for _ in 0..3 {
        assert_eq!(h.post("/v1/pair", Some(&a.token), json!({})).await.status, StatusCode::CREATED);
    }
    assert_eq!(h.post("/v1/pair", Some(&a.token), json!({})).await.status, StatusCode::CONFLICT);
}

#[tokio::test]
async fn confirmed_but_unclaimed_phone_is_purged() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let id = h.post("/v1/pair", Some(&a.token), json!({})).await.json()["pair_id"].as_str().unwrap().to_string();
    h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[5; 32]) })).await;
    h.post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), json!({ "wrapped_key": crypto::b64(&[3; 92]), "device_name": "Téléphone" })).await;
    assert_eq!(h.count("SELECT COUNT(*) FROM devices WHERE kind = 'mobile'"), 1);
    h.clock.advance(301);
    let now = h.clock.now();
    let p = h.state.db.with(|c| tekconnect_server::purge::purge(c, now).unwrap());
    assert_eq!(p.devices, 1, "the unclaimed phone goes (its pairing with it, by cascade)");
    assert_eq!(h.count("SELECT COUNT(*) FROM pairings"), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM devices WHERE kind = 'mobile'"), 0);
}

// ---------- sync ----------

#[tokio::test]
async fn sync_store_round_trip_and_deletion() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let data = blob(4096);
    let r = h.put_blob("agenda", &a.token, data.clone()).await;
    assert_eq!(r.status, StatusCode::OK);
    assert_eq!(r.json()["version"], 1);
    assert_eq!(r.json()["size"], 4096);
    assert_eq!(h.put_blob("agenda", &a.token, data.clone()).await.json()["version"], 2);
    let g = h.get("/v1/sync/agenda", Some(&a.token)).await;
    assert_eq!(g.bytes, data);
    assert_eq!(g.headers.get("x-sync-version").unwrap(), "2");
    assert_eq!(g.headers.get(header::CACHE_CONTROL).unwrap(), "no-store");
    let list = h.get("/v1/sync", Some(&a.token)).await.json();
    assert_eq!(list[0]["category"], "agenda");
    assert!(list[0].get("data").is_none(), "the list carries metadata only");

    assert_eq!(h.put_blob("secrets", &a.token, blob(128)).await.status, StatusCode::NOT_FOUND);
    let plain = [b"TKS1".as_slice(), &[0u8; 12], br#"{"title":"Kick-off Corewar","room":"Amphi 4"}"#.repeat(10).as_slice()].concat();
    assert_eq!(h.put_blob("tasks", &a.token, plain).await.json()["error"], "not_encrypted");
    assert_eq!(h.put_blob("tasks", &a.token, b"court".to_vec()).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(h.put_blob("tasks", &a.token, blob(512 * 1024 + 1)).await.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(h.put_blob("tasks", &a.token, blob(512 * 1024)).await.status, StatusCode::OK);
    let req = Request::builder()
        .method(Method::PUT)
        .uri("/v1/sync/tasks")
        .header(header::AUTHORIZATION, format!("Bearer {}", a.token))
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(blob(128)))
        .unwrap();
    assert_eq!(h.send(req).await.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);

    assert_eq!(h.delete("/v1/sync/agenda", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/sync/agenda", Some(&a.token)).await.status, StatusCode::NOT_FOUND, "deletion is checked");
    assert!(h.db_contains(&data[16..80]).is_none(), "the blob bytes are gone");
    assert_eq!(h.delete("/v1/sync", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/sync", Some(&a.token)).await.json().as_array().unwrap().len(), 0);
}

// ---------- account deletion ----------

#[tokio::test]
async fn account_deletion_removes_everything() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    h.befriend(&a, &b).await;
    h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend" })).await;
    let binv = h.post("/v1/invites", Some(&b.token), json!({ "kind": "friend", "max_uses": 2 })).await.json();
    let c = h.signup("Carol").await;
    h.post(&format!("/v1/invites/{}/accept", binv["id"].as_str().unwrap()), Some(&a.token), json!({})).await;
    h.post("/v1/friends/requests", Some(&a.token), json!({ "to": c.account_id })).await;
    h.put_blob("projects", &a.token, blob(1024)).await;
    let (phone, _) = h.pair_phone(&a).await;
    h.post("/v1/pair", Some(&a.token), json!({})).await;
    h.post("/v1/auth/challenge", None, json!({ "pubkey": crypto::b64(a.key.verifying_key().as_bytes()) })).await;

    assert_eq!(h.delete("/v1/account", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(h.get("/v1/sync", Some(&phone)).await.status, StatusCode::UNAUTHORIZED);
    let pk = a.key.verifying_key().to_bytes();
    assert_eq!(h.db_contains(a.account_id.as_bytes()), None, "account id left somewhere");
    assert_eq!(h.db_contains(&pk), None, "public key left somewhere");
    assert_eq!(h.db_contains(a.device_id.as_bytes()), None);
    assert_eq!(h.count("SELECT COUNT(*) FROM sync_blobs"), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM devices WHERE kind = 'mobile'"), 0);
    // Bob keeps his own data; Alice is gone from it.
    assert_eq!(h.get("/v1/me", Some(&b.token)).await.status, StatusCode::OK);
    assert_eq!(h.get("/v1/friends", Some(&b.token)).await.json()["friends"].as_array().unwrap().len(), 0);
    assert_eq!(h.get("/v1/invites", Some(&b.token)).await.json()[0]["uses"], 1, "the use count stays, the person does not");
}

// ---------- secrets ----------

const FAKE_MY_JWT: &str = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJsb2dpbiI6ImZha2UuZXR1ZGlhbnRAZXhhbXBsZS5vcmcifQ.ZmFrZS1zaWduYXR1cmUtZm9yLXRlc3Rz";
const FAKE_ICS: &str = "https://intra.example.invalid/0123456789abcdef0123456789abcdef01234567/planning.ics";

#[tokio::test]
async fn never_stores_or_logs_cookie_or_my_token() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let cookie = format!("user={FAKE_MY_JWT}");

    // Clear-text fields carrying a secret are refused.
    for text in [cookie.clone(), FAKE_MY_JWT.to_string(), format!("Authorization: Bearer {FAKE_MY_JWT}"), FAKE_ICS.to_string(), "/home/alice/.config/tekboard".into(), a.token.clone()] {
        let r = h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(json!({ "display_name": text }))).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "name {text}");
        let r = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "preview": { "message": text } })).await;
        assert_eq!(r.status, StatusCode::BAD_REQUEST, "message {text}");
        assert_eq!(r.json()["error"], "secret_refused");
    }
    let r = h.login_with(&SigningKey::from_bytes(&crypto::random_bytes::<32>()), &h.state.cfg.public_url, FAKE_MY_JWT).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);

    // A client that wrongly forwards its MY cookie in headers: it is ignored, never logged.
    let req = Request::builder()
        .uri(format!("/v1/me?token={FAKE_MY_JWT}"))
        .header(header::AUTHORIZATION, format!("Bearer {}", a.token))
        .header(header::COOKIE, &cookie)
        .header("x-my-token", FAKE_MY_JWT)
        .body(Body::empty())
        .unwrap();
    assert_eq!(h.send(req).await.status, StatusCode::OK);
    let req = Request::builder().uri(format!("/i/{}", crypto::new_id())).header(header::COOKIE, &cookie).body(Body::empty()).unwrap();
    h.send(req).await;
    h.put_blob("stats", &a.token, blob(512)).await;
    let (phone, _) = h.pair_phone(&a).await;
    h.get("/v1/sync/stats", Some(&phone)).await;

    // Nothing in the database: no MY token, no cookie, no ICS link, no raw session token.
    for needle in [FAKE_MY_JWT.as_bytes(), b"user=eyJ", b"planning.ics", a.token.as_bytes(), phone.as_bytes(), b"tkc_"] {
        assert_eq!(h.db_contains(needle), None, "{} stored", String::from_utf8_lossy(needle));
    }
    // Nothing in the logs either, and no ids or IPs.
    let logs = h.logs.lines().join("\n");
    assert!(!logs.is_empty());
    for needle in ["eyJ", "user=", "Cookie", "cookie", "Bearer", "tkc_", &a.token[4..], &phone[4..], &a.account_id, "planning", "127.0.0.1"] {
        assert!(!logs.contains(needle), "log leaks {needle}:\n{logs}");
    }
    assert!(logs.contains("GET /v1/me 200"), "{logs}");
    assert!(logs.contains("GET /i/{id} 404"), "route template, not the raw path: {logs}");
}

// ---------- rate limiting ----------

#[tokio::test]
async fn public_routes_are_rate_limited_per_address() {
    let mut cfg = Config::for_tests();
    cfg.rate_public = Rate { burst: 3, per_minute: 6 };
    cfg.trust_proxy = true;
    let h = H::with(cfg);
    let pk = crypto::b64(SigningKey::from_bytes(&crypto::random_bytes::<32>()).verifying_key().as_bytes());
    let challenge = |ip: &'static str| {
        let pk = pk.clone();
        let h = &h;
        async move {
            let req = Request::builder()
                .method(Method::POST)
                .uri("/v1/auth/challenge")
                .header(header::CONTENT_TYPE, "application/json")
                .header("x-forwarded-for", ip)
                .body(Body::from(json!({ "pubkey": pk }).to_string()))
                .unwrap();
            h.send(req).await.status
        }
    };
    for _ in 0..3 {
        assert_eq!(challenge("203.0.113.1").await, StatusCode::OK);
    }
    assert_eq!(challenge("203.0.113.1").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(challenge("203.0.113.2").await, StatusCode::OK, "another address has its own bucket");
    h.clock.advance(10);
    assert_eq!(challenge("203.0.113.1").await, StatusCode::OK, "refilled");
}

#[tokio::test]
async fn writes_are_rate_limited_per_account() {
    let mut cfg = Config::for_tests();
    cfg.rate_write = Rate { burst: 2, per_minute: 1 };
    let h = H::with(cfg);
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let body = json!({ "display_name": "Alice" });
    assert_eq!(h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(body.clone())).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(body.clone())).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(body.clone())).await.status, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(h.get("/v1/me", Some(&a.token)).await.status, StatusCode::OK, "reads are not counted");
    assert_eq!(h.call(Method::PATCH, "/v1/me", Some(&b.token), Some(body)).await.status, StatusCode::NO_CONTENT);
}

// ---------- purge ----------

#[tokio::test]
async fn purge_drops_what_expired() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let pk = crypto::b64(a.key.verifying_key().as_bytes());
    h.post("/v1/auth/challenge", None, json!({ "pubkey": pk })).await;
    h.post("/v1/pair", Some(&a.token), json!({})).await;
    h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "ttl_days": 1 })).await;
    let b = h.signup("Bob").await;
    h.post("/v1/friends/requests", Some(&b.token), json!({ "to": a.account_id })).await;
    h.clock.advance(31 * 24 * 3600 + 1);
    let now = h.clock.now();
    let p = h.state.db.with(|c| tekconnect_server::purge::purge(c, now).unwrap());
    assert_eq!(p.challenges, 1);
    assert_eq!(p.pairings, 1);
    assert_eq!(p.sessions, 2);
    assert_eq!(p.notifications, 1);
    assert_eq!(p.invites, 1);
    assert_eq!(h.count("SELECT COUNT(*) FROM accounts"), 2, "accounts stay");
}
