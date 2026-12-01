//! Lot 4, TekConnect remote: the 14 cross-access tests of the design (section 8), plus the
//! profile, the pushes and the purge.
//!
//! Actors: A and B, friends; C, a stranger; D, blocked by B; A2, A's phone; A3, a revoked
//! desktop of A.

mod common;

use std::net::SocketAddr;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use ed25519_dalek::{Signer, SigningKey};
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

use common::{key, phone_key, Resp, User, H};
use tekconnect_server::clock::Clock as _;
use tekconnect_server::config::Config;
use tekconnect_server::{crypto, msgkey, purge, router};

const MIB: usize = 1 << 20;

/// A desktop session: its token and device, its own Ed25519 key, and the account key.
struct Desk {
    token: String,
    device_id: String,
    key: SigningKey,
    account_pub: [u8; 32],
}

fn desk(u: &User) -> Desk {
    Desk {
        token: u.token.clone(),
        device_id: u.device_id.clone(),
        key: u.key.clone(),
        account_pub: u.key.verifying_key().to_bytes(),
    }
}

/// A second desktop of `owner`, linked through pairing (full scope, its own key).
async fn link_desktop(h: &H, owner: &User) -> Desk {
    let second = key();
    let p = h.post("/v1/pair", Some(&owner.token), json!({ "kind": "desktop" })).await.json();
    let id = p["pair_id"].as_str().unwrap().to_string();
    let offer = h
        .post(
            &format!("/v1/pair/{id}/offer"),
            None,
            json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": crypto::b64(second.verifying_key().as_bytes()) }),
        )
        .await;
    assert_eq!(offer.status, StatusCode::OK, "{}", offer.text());
    let claim = offer.json()["claim"].as_str().unwrap().to_string();
    let c = h
        .post(&format!("/v1/pair/{id}/confirm"), Some(&owner.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Portable" }))
        .await;
    assert_eq!(c.status, StatusCode::OK);
    let r = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await.json();
    Desk {
        token: r["token"].as_str().unwrap().into(),
        device_id: r["device_id"].as_str().unwrap().into(),
        key: second,
        account_pub: owner.key.verifying_key().to_bytes(),
    }
}

/// The generator of P-256: a valid point for a message key.
fn point() -> [u8; 65] {
    hex::decode(
        "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5",
    )
    .unwrap()
    .try_into()
    .unwrap()
}

fn id16(s: &str) -> [u8; 16] {
    hex::decode(s).unwrap().try_into().unwrap()
}

/// A TKK1 body for `d`, signed by `signer`.
fn key_body(h: &H, d: &Desk, signer: &SigningKey, epoch: u64) -> Value {
    let fp = crypto::sha256(&d.account_pub);
    let not_after = h.clock.now() + 30 * 86400;
    let public = point();
    let sig = signer.sign(&msgkey::message(&fp, &id16(&d.device_id), epoch, &public, not_after)).to_bytes();
    json!({ "epoch": epoch, "pub": crypto::b64(&public), "not_after": not_after, "sig": crypto::b64(&sig) })
}

async fn put_key(h: &H, d: &Desk, epoch: u64) -> Resp {
    h.call(Method::PUT, "/v1/keys/msg", Some(&d.token), Some(key_body(h, d, &d.key, epoch))).await
}

/// A TKM1 envelope (random ciphertext), base64url.
fn envelope(from_device: &str, to_device: &str, epoch: u64, msg_id: &str) -> String {
    let mut b = b"TKM1".to_vec();
    b.extend_from_slice(&1u16.to_be_bytes());
    b.extend_from_slice(&id16(from_device));
    b.extend_from_slice(&1u64.to_be_bytes());
    b.extend_from_slice(&id16(to_device));
    b.extend_from_slice(&epoch.to_be_bytes());
    b.extend_from_slice(&id16(msg_id));
    while b.len() < 70 + 65 + 256 + 16 {
        b.extend_from_slice(&crypto::random_bytes::<32>());
    }
    crypto::b64(&b)
}

async fn send_msg(h: &H, from: &Desk, to: &str, msg_id: &str, items: &[(&str, u64)]) -> Resp {
    let items: Vec<Value> =
        items.iter().map(|(dev, ep)| json!({ "device": dev, "epoch": ep, "body": envelope(&from.device_id, dev, *ep, msg_id) })).collect();
    h.post("/v1/messages", Some(&from.token), json!({ "to": to, "msg_id": msg_id, "items": items })).await
}

async fn put_chunk(h: &H, token: &str, share: &str, n: u32, data: Vec<u8>) -> Resp {
    let req = Request::builder()
        .method(Method::PUT)
        .uri(format!("/v1/shares/{share}/chunks/{n}"))
        .header(header::AUTHORIZATION, format!("Bearer {token}"))
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .body(Body::from(data))
        .unwrap();
    h.send(req).await
}

/// Random "ciphertext" that does not start like a zip.
fn sealed(len: usize) -> Vec<u8> {
    let mut b = Vec::with_capacity(len);
    while b.len() < len {
        b.extend_from_slice(&crypto::random_bytes::<32>());
    }
    b.truncate(len);
    if len > 0 {
        b[0] = 0xA5;
    }
    b
}

/// A share of `size` clear bytes from `a` to `to`, every chunk uploaded, ready.
async fn ready_share(h: &H, a: &Desk, to: &str, size: usize) -> String {
    let chunks = size.div_ceil(MIB).max(1);
    let r = h.post("/v1/shares", Some(&a.token), json!({ "to": to, "size": size, "chunks": chunks })).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let id = r.json()["share_id"].as_str().unwrap().to_string();
    for n in 0..chunks {
        let clear = if n + 1 < chunks { MIB } else { size - (chunks - 1) * MIB };
        assert_eq!(put_chunk(h, &a.token, &id, n as u32, sealed(clear + 16)).await.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(h.post(&format!("/v1/shares/{id}/ready"), Some(&a.token), json!({})).await.status, StatusCode::NO_CONTENT);
    id
}

fn rooms_config() -> Config {
    let mut cfg = Config::for_tests();
    cfg.rooms = true;
    cfg
}

// ---- WebSocket helpers ----

type Ws = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn serve(h: &H) -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = router(h.state.clone()).into_make_service_with_connect_info::<SocketAddr>();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    addr
}

async fn wsend(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

/// Next JSON message within `ms`, or None (closed or silent).
async fn next_within(ws: &mut Ws, ms: u64) -> Option<Value> {
    loop {
        match tokio::time::timeout(Duration::from_millis(ms), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => return serde_json::from_str(t.as_str()).ok(),
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            _ => return None,
        }
    }
}

async fn until(ws: &mut Ws, kind: &str) -> Option<Value> {
    loop {
        let m = next_within(ws, 3000).await?;
        if m["type"] == kind {
            return Some(m);
        }
    }
}

async fn presence_ws(addr: SocketAddr, token: &str, activity: Option<&str>) -> Ws {
    let mut ws = connect_async(format!("ws://{addr}/v1/ws")).await.unwrap().0;
    let mut hello = json!({ "type": "hello", "token": token });
    if let Some(a) = activity {
        hello["activity"] = json!(a);
    }
    wsend(&mut ws, hello).await;
    until(&mut ws, "ready").await.unwrap();
    ws
}

async fn room_ws(addr: SocketAddr, room: &str, token: &str) -> (Ws, Value) {
    let mut ws = connect_async(format!("ws://{addr}/v1/rooms/{room}/ws")).await.unwrap().0;
    wsend(&mut ws, json!({ "type": "hello", "token": token })).await;
    let first = next_within(&mut ws, 3000).await.unwrap_or(Value::Null);
    (ws, first)
}

/// True when the socket closes within `ms`.
async fn closes_within(ws: &mut Ws, ms: u64) -> bool {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        match tokio::time::timeout(left, ws.next()).await {
            Err(_) => return false,
            Ok(None) | Ok(Some(Err(_))) | Ok(Some(Ok(Message::Close(_)))) => return true,
            Ok(Some(Ok(_))) => continue,
        }
    }
}

// ---- 1 to 14 ----

/// 1. C reads A's keys: 404. B reads them: 200. After a block either way: 404.
#[tokio::test]
async fn t01_keys_are_for_oneself_and_friends_not_blocked() {
    let h = H::new();
    let (a, b, c, x) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Carol").await, h.signup("Xavier").await);
    h.befriend(&a, &b).await;
    h.befriend(&a, &x).await;
    assert_eq!(put_key(&h, &desk(&a), 1).await.status, StatusCode::NO_CONTENT);
    let path = format!("/v1/accounts/{}/keys", a.account_id);

    assert_eq!(h.get(&path, Some(&c.token)).await.status, StatusCode::NOT_FOUND);
    let mine = h.get(&path, Some(&a.token)).await;
    assert_eq!(mine.status, StatusCode::OK);
    let r = h.get(&path, Some(&b.token)).await;
    assert_eq!(r.status, StatusCode::OK);
    let v = r.json();
    assert_eq!(v["pubkey"], crypto::b64(a.key.verifying_key().as_bytes()));
    assert_eq!(v["fingerprint"], crypto::fingerprint(a.key.verifying_key().as_bytes()));
    assert!(v["log"].as_array().unwrap().is_empty());
    let k = &v["msg_keys"][0];
    assert_eq!(k["device_id"], a.device_id.as_str());
    assert_eq!(k["epoch"], 1);
    let keys: Vec<&str> = k.as_object().unwrap().keys().map(String::as_str).collect();
    assert_eq!(keys, ["device_id", "epoch", "not_after", "pub", "sig"]);

    // B blocks A: neither reads the other's keys. A blocks X: same.
    assert_eq!(h.post("/v1/blocks", Some(&b.token), json!({ "account_id": a.account_id })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get(&path, Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.get(&format!("/v1/accounts/{}/keys", b.account_id), Some(&a.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.post("/v1/blocks", Some(&a.token), json!({ "account_id": x.account_id })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get(&path, Some(&x.token)).await.status, StatusCode::NOT_FOUND);
    // Unknown or malformed account: 404, no hint.
    assert_eq!(h.get("/v1/accounts/nope/keys", Some(&a.token)).await.status, StatusCode::NOT_FOUND);
}

/// 2. A message key signed by another key: 400. Epochs only go up.
#[tokio::test]
async fn t02_a_message_key_signed_by_another_key_is_refused() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let d = desk(&a);
    let forged = key_body(&h, &d, &key(), 1);
    let r = h.call(Method::PUT, "/v1/keys/msg", Some(&a.token), Some(forged)).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(r.json()["error"], "bad_signature");
    // A second desktop cannot publish under the first one's key either.
    let second = link_desktop(&h, &a).await;
    let r = h.call(Method::PUT, "/v1/keys/msg", Some(&second.token), Some(key_body(&h, &second, &a.key, 1))).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST);
    assert_eq!(put_key(&h, &second, 1).await.status, StatusCode::NO_CONTENT, "its own key works");

    assert_eq!(put_key(&h, &d, 2).await.status, StatusCode::NO_CONTENT);
    let body = key_body(&h, &d, &d.key, 2);
    assert_eq!(h.call(Method::PUT, "/v1/keys/msg", Some(&a.token), Some(body.clone())).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.call(Method::PUT, "/v1/keys/msg", Some(&a.token), Some(body)).await.status, StatusCode::NO_CONTENT, "the same key again");
    h.clock.advance(1);
    let r = put_key(&h, &d, 2).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::CONFLICT, json!("stale_epoch")), "another key at the same epoch");
    assert_eq!(put_key(&h, &d, 1).await.status, StatusCode::CONFLICT);
    // Too long-lived, or an unknown field: 400.
    let mut long = key_body(&h, &d, &d.key, 3);
    long["not_after"] = json!(h.clock.now() + 46 * 86400);
    assert_eq!(h.call(Method::PUT, "/v1/keys/msg", Some(&a.token), Some(long)).await.status, StatusCode::BAD_REQUEST);
    let mut extra = key_body(&h, &d, &d.key, 3);
    extra["device_id"] = json!(second.device_id);
    assert_eq!(h.call(Method::PUT, "/v1/keys/msg", Some(&a.token), Some(extra)).await.status, StatusCode::BAD_REQUEST);
    // At most three epochs are kept per device.
    for e in 3..=6 {
        assert_eq!(put_key(&h, &d, e).await.status, StatusCode::NO_CONTENT);
    }
    let n = h.count(&format!("SELECT COUNT(*) FROM msg_keys WHERE device_id = '{}'", d.device_id));
    assert_eq!(n, 3);
}

/// 3. A writes to C: 404. To a device of C, a revoked device, a phone or the session's own
/// device: 400. A stale epoch: 409.
#[tokio::test]
async fn t03_messages_reach_friends_desktops_at_their_current_epoch_only() {
    let h = H::new();
    let (a, b, c) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Carol").await);
    h.befriend(&a, &b).await;
    let (da, db, dc) = (desk(&a), desk(&b), desk(&c));
    for d in [&da, &db, &dc] {
        assert_eq!(put_key(&h, d, 1).await.status, StatusCode::NO_CONTENT);
    }
    let a3 = link_desktop(&h, &a).await;
    assert_eq!(put_key(&h, &a3, 1).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.delete(&format!("/v1/devices/{}", a3.device_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    let (_, a2) = h.pair_phone(&a).await;

    let id = crypto::new_id();
    assert_eq!(send_msg(&h, &da, &c.account_id, &id, &[(&dc.device_id, 1)]).await.status, StatusCode::NOT_FOUND);
    for dev in [&dc.device_id, &a3.device_id, &a2, &da.device_id] {
        let r = send_msg(&h, &da, &b.account_id, &id, &[(dev, 1)]).await;
        assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::BAD_REQUEST, json!("invalid_device")), "{dev}");
    }
    // An envelope that says something else than the request: 400.
    let items = json!([{ "device": db.device_id, "epoch": 1, "body": envelope(&db.device_id, &db.device_id, 1, &id) }]);
    let r = h.post("/v1/messages", Some(&a.token), json!({ "to": b.account_id, "msg_id": id, "items": items })).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::BAD_REQUEST, json!("invalid_envelope")));

    assert_eq!(put_key(&h, &db, 2).await.status, StatusCode::NO_CONTENT);
    let r = send_msg(&h, &da, &b.account_id, &id, &[(&db.device_id, 1)]).await;
    assert_eq!(r.status, StatusCode::CONFLICT);
    assert_eq!(r.json(), json!({ "error": "stale_key", "device": db.device_id }));

    let r = send_msg(&h, &da, &b.account_id, &id, &[(&db.device_id, 2)]).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    assert_eq!(r.json(), json!({ "msg_id": id, "created": true }));
    let r = send_msg(&h, &da, &b.account_id, &id, &[(&db.device_id, 2)]).await;
    assert_eq!((r.status, r.json()["created"].clone()), (StatusCode::OK, json!(false)), "a retry is idempotent");
    assert_eq!(h.count("SELECT COUNT(*) FROM mailbox"), 1);
    // Nothing was stored by the refused requests.
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM mailbox WHERE to_device <> '{}'", db.device_id)), 0);
}

/// 4. B reads only the mailbox of its session's device.
#[tokio::test]
async fn t04_each_desktop_reads_its_own_mailbox_only() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, b1) = (desk(&a), desk(&b));
    let b2 = link_desktop(&h, &b).await;
    for d in [&b1, &b2] {
        assert_eq!(put_key(&h, d, 1).await.status, StatusCode::NO_CONTENT);
    }
    let id = crypto::new_id();
    let r = send_msg(&h, &da, &b.account_id, &id, &[(&b1.device_id, 1), (&b2.device_id, 1)]).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());

    let m1 = h.get("/v1/mailbox", Some(&b1.token)).await.json();
    let m2 = h.get("/v1/mailbox?after=0&limit=10", Some(&b2.token)).await.json();
    assert_eq!(m1["items"].as_array().unwrap().len(), 1);
    assert_eq!(m2["items"].as_array().unwrap().len(), 1);
    assert_ne!(m1["items"][0]["body"], m2["items"][0]["body"], "each device gets the item sealed for it");
    let body = crypto::unb64(m1["items"][0]["body"].as_str().unwrap()).unwrap();
    assert_eq!(&body[30..46], id16(&b1.device_id).as_slice());
    let it = &m1["items"][0];
    assert_eq!((it["from"].as_str(), it["from_device"].as_str(), it["msg_id"].as_str()), (Some(a.account_id.as_str()), Some(da.device_id.as_str()), Some(id.as_str())));
    assert_eq!(m1["more"], false);
    assert!(h.get("/v1/mailbox", Some(&a.token)).await.json()["items"].as_array().unwrap().is_empty(), "A sees nothing of B's");
    assert_eq!(h.get("/v1/mailbox?device=x", Some(&b1.token)).await.status, StatusCode::BAD_REQUEST, "no other device can be named");
}

/// 5. An `ack` with a huge `upto` touches no other device.
#[tokio::test]
async fn t05_ack_only_touches_the_session_device() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, b1) = (desk(&a), desk(&b));
    let b2 = link_desktop(&h, &b).await;
    let a_other = link_desktop(&h, &a).await;
    for d in [&b1, &b2, &a_other] {
        assert_eq!(put_key(&h, d, 1).await.status, StatusCode::NO_CONTENT);
    }
    let id = crypto::new_id();
    let r = send_msg(&h, &da, &b.account_id, &id, &[(&b1.device_id, 1), (&b2.device_id, 1), (&a_other.device_id, 1)]).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    assert_eq!(h.post("/v1/mailbox/ack", Some(&b1.token), json!({ "upto": i64::MAX })).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM mailbox WHERE to_device = '{}'", b1.device_id)), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM mailbox"), 2, "B2's item and A's own copy stay");
    assert_eq!(h.post("/v1/mailbox/ack", Some(&b1.token), json!({ "upto": 1, "device": b2.device_id })).await.status, StatusCode::BAD_REQUEST);
}

/// 6. A2 (A's phone) gets 403 on every new route. A3 (a revoked desktop) gets 401, and its
/// mailbox and keys are gone.
#[tokio::test]
async fn t06_phone_is_refused_and_a_revoked_desktop_is_purged() {
    let h = H::with(rooms_config());
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (a2, _) = h.pair_phone(&a).await;
    let x = "0123456789abcdef0123456789abcdef";
    let routes: Vec<(Method, String, Option<Value>)> = vec![
        (Method::PUT, "/v1/me/profile".into(), Some(json!({ "avatar": null, "status_text": null }))),
        (Method::PUT, "/v1/keys/msg".into(), Some(json!({ "epoch": 1, "pub": "x", "not_after": 1, "sig": "x" }))),
        (Method::GET, format!("/v1/accounts/{}/keys", a.account_id), None),
        (Method::POST, "/v1/messages".into(), Some(json!({ "to": b.account_id, "msg_id": x, "items": [] }))),
        (Method::GET, "/v1/mailbox".into(), None),
        (Method::POST, "/v1/mailbox/ack".into(), Some(json!({ "upto": 1 }))),
        (Method::GET, "/v1/shares".into(), None),
        (Method::POST, "/v1/shares".into(), Some(json!({ "to": b.account_id, "size": 1, "chunks": 1 }))),
        (Method::GET, format!("/v1/shares/{x}/chunks/0"), None),
        (Method::POST, format!("/v1/shares/{x}/ready"), Some(json!({}))),
        (Method::DELETE, format!("/v1/shares/{x}"), None),
        (Method::GET, "/v1/rooms".into(), None),
        (Method::POST, "/v1/rooms".into(), Some(json!({}))),
        (Method::DELETE, format!("/v1/rooms/{x}"), None),
        (Method::POST, format!("/v1/rooms/{x}/members"), Some(json!({ "account_id": b.account_id }))),
        (Method::DELETE, format!("/v1/rooms/{x}/members/{}", b.account_id), None),
    ];
    for (m, path, body) in routes {
        let r = h.call(m.clone(), &path, Some(&a2), body).await;
        assert_eq!(r.status, StatusCode::FORBIDDEN, "{m} {path}");
    }
    assert_eq!(put_chunk(&h, &a2, x, 0, sealed(32)).await.status, StatusCode::FORBIDDEN);

    let a3 = link_desktop(&h, &a).await;
    assert_eq!(put_key(&h, &a3, 1).await.status, StatusCode::NO_CONTENT);
    assert_eq!(put_key(&h, &desk(&a), 1).await.status, StatusCode::NO_CONTENT);
    let id = crypto::new_id();
    let r = send_msg(&h, &desk(&b), &a.account_id, &id, &[(&a.device_id, 1), (&a3.device_id, 1)]).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    assert_eq!(h.delete(&format!("/v1/devices/{}", a3.device_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.get("/v1/mailbox", Some(&a3.token)).await.status, StatusCode::UNAUTHORIZED);
    assert_eq!(put_key(&h, &a3, 2).await.status, StatusCode::UNAUTHORIZED);
    let left = h.count(&format!(
        "SELECT (SELECT COUNT(*) FROM msg_keys WHERE device_id = '{0}') + (SELECT COUNT(*) FROM mailbox WHERE to_device = '{0}')",
        a3.device_id
    ));
    assert_eq!(left, 0);
    let keys = h.get(&format!("/v1/accounts/{}/keys", a.account_id), Some(&b.token)).await.json();
    assert_eq!(keys["msg_keys"].as_array().unwrap().len(), 1, "only the live desktop's key is listed");
    assert_eq!(h.get("/v1/mailbox", Some(&a.token)).await.json()["items"].as_array().unwrap().len(), 1, "A's own item stays");
}

/// 7. A share from A to B: C gets 404 reading and deleting; B writing and A reading a
/// chunk get 404; removing the friend deletes everything.
#[tokio::test]
async fn t07_a_share_is_for_its_sender_and_recipient_only() {
    let h = H::new();
    let (a, b, c) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Carol").await);
    h.befriend(&a, &b).await;
    let r = h.post("/v1/shares", Some(&a.token), json!({ "to": c.account_id, "size": 10, "chunks": 1 })).await;
    assert_eq!(r.status, StatusCode::NOT_FOUND, "not to a stranger");

    let r = h.post("/v1/shares", Some(&a.token), json!({ "to": b.account_id, "size": 10, "chunks": 1 })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let created = r.json();
    let id = created["share_id"].as_str().unwrap().to_string();
    assert_eq!(created["expires_at"], h.clock.now() + 7 * 86400);
    let data = sealed(26);
    assert_eq!(put_chunk(&h, &a.token, &id, 0, data.clone()).await.status, StatusCode::NO_CONTENT);
    let chunk = format!("/v1/shares/{id}/chunks/0");
    assert_eq!(h.get(&chunk, Some(&b.token)).await.status, StatusCode::NOT_FOUND, "not before ready");
    assert!(h.get("/v1/shares", Some(&b.token)).await.json()["in"].as_array().unwrap().is_empty());
    let out = h.get("/v1/shares", Some(&a.token)).await.json();
    assert_eq!(out["out"][0]["present"], json!([0]));
    assert_eq!(out["out"][0]["state"], "uploading");
    assert_eq!(h.post(&format!("/v1/shares/{id}/ready"), Some(&b.token), json!({})).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.post(&format!("/v1/shares/{id}/ready"), Some(&a.token), json!({})).await.status, StatusCode::NO_CONTENT);
    let notes = h.get("/v1/notifications", Some(&b.token)).await.json();
    assert_eq!(notes[0]["kind"], "share");
    assert_eq!(notes[0]["payload"]["share_id"], id.as_str());
    assert_eq!(notes[0]["payload"]["from"]["account_id"], a.account_id.as_str());

    assert_eq!(h.get(&chunk, Some(&c.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.delete(&format!("/v1/shares/{id}"), Some(&c.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(put_chunk(&h, &b.token, &id, 0, sealed(26)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(put_chunk(&h, &a.token, &id, 0, sealed(26)).await.status, StatusCode::CONFLICT, "no write once ready");
    assert_eq!(h.get(&chunk, Some(&a.token)).await.status, StatusCode::NOT_FOUND);
    let got = h.get(&chunk, Some(&b.token)).await;
    assert_eq!(got.status, StatusCode::OK);
    assert_eq!(got.bytes, data);
    assert_eq!(got.headers[header::CONTENT_TYPE], "application/octet-stream");
    assert_eq!(h.get("/v1/shares", Some(&b.token)).await.json()["in"][0]["account_id"], a.account_id.as_str());
    assert!(h.get("/v1/shares", Some(&c.token)).await.json()["in"].as_array().unwrap().is_empty());

    // A second share, then the friendship ends: everything between them goes.
    ready_share(&h, &desk(&b), &a.account_id, 5).await;
    assert_eq!(h.delete(&format!("/v1/friends/{}", b.account_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.count("SELECT (SELECT COUNT(*) FROM shares) + (SELECT COUNT(*) FROM share_chunks)"), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM notifications WHERE kind = 'share'"), 0);
    assert_eq!(h.get(&chunk, Some(&b.token)).await.status, StatusCode::NOT_FOUND);
}

/// 8. Quotas: 25 MiB + 1 refused; 101 MiB in flight refused; a chunk out of range, too big
/// or starting with `PK` refused; 507 at the server-wide ceiling.
#[tokio::test]
async fn t08_share_quotas_and_chunk_checks() {
    let mut cfg = Config::for_tests();
    cfg.share_total_max = 120 << 20;
    let h = H::with(cfg);
    let (a, b, e, f) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Eve").await, h.signup("Fred").await);
    h.befriend(&a, &b).await;
    h.befriend(&a, &e).await;
    h.befriend(&f, &b).await;
    let create = |to: &str, size: usize| json!({ "to": to, "size": size, "chunks": size.div_ceil(MIB).max(1) });

    let r = h.post("/v1/shares", Some(&a.token), create(&b.account_id, (25 << 20) + 1)).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::PAYLOAD_TOO_LARGE, json!("too_large")));
    let r = h.post("/v1/shares", Some(&a.token), json!({ "to": b.account_id, "size": 10, "chunks": 2 })).await;
    assert_eq!(r.status, StatusCode::BAD_REQUEST, "the chunk count follows the size");

    let mut ids = Vec::new();
    for to in [&b, &b, &b, &e] {
        let r = h.post("/v1/shares", Some(&a.token), create(&to.account_id, 25 << 20)).await;
        assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
        ids.push(r.json()["share_id"].as_str().unwrap().to_string());
    }
    let r = h.post("/v1/shares", Some(&a.token), create(&e.account_id, MIB)).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::PAYLOAD_TOO_LARGE, json!("quota_exceeded")), "101 MiB in flight");
    assert_eq!(h.delete(&format!("/v1/shares/{}", ids[3]), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    let r = h.post("/v1/shares", Some(&a.token), create(&b.account_id, 1)).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::PAYLOAD_TOO_LARGE, json!("quota_exceeded")), "3 per friend");

    // Server-wide: 75 MiB stored, 120 MiB allowed: 25 MiB more fit, 50 do not.
    let r = h.post("/v1/shares", Some(&f.token), create(&b.account_id, 25 << 20)).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let r = h.post("/v1/shares", Some(&f.token), create(&b.account_id, 25 << 20)).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::INSUFFICIENT_STORAGE, json!("storage_full")));

    // Chunks of a 25 MiB share: 25 chunks of 1 MiB + 16.
    let id = &ids[0];
    assert_eq!(put_chunk(&h, &a.token, id, 25, sealed(MIB + 16)).await.status, StatusCode::BAD_REQUEST, "out of range");
    assert_eq!(put_chunk(&h, &a.token, id, 0, sealed(MIB + 17)).await.status, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(put_chunk(&h, &a.token, id, 0, sealed(MIB)).await.status, StatusCode::BAD_REQUEST, "not the expected length");
    let mut zip = sealed(MIB + 16);
    zip[..4].copy_from_slice(b"PK\x03\x04");
    let r = put_chunk(&h, &a.token, id, 0, zip).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::BAD_REQUEST, json!("not_encrypted")));
    assert_eq!(put_chunk(&h, &a.token, id, 0, sealed(MIB + 16)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(put_chunk(&h, &a.token, id, 0, sealed(MIB + 16)).await.status, StatusCode::NO_CONTENT, "a resumed chunk");
    let r = h.post(&format!("/v1/shares/{id}/ready"), Some(&a.token), json!({})).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::CONFLICT, json!("incomplete")));
    let r = h
        .send(
            Request::builder()
                .method(Method::PUT)
                .uri(format!("/v1/shares/{id}/chunks/1"))
                .header(header::AUTHORIZATION, format!("Bearer {}", a.token))
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await;
    assert_eq!(r.status, StatusCode::UNSUPPORTED_MEDIA_TYPE);
}

/// 9. Rooms: C is refused; a forged `from` is rewritten; a member cannot write to another
/// member; a removed member is out within 1 s; a non-friend cannot be added; another
/// account's room is a 404. Without `TEKCONNECT_ROOMS=1`, the routes do not exist.
#[tokio::test]
async fn t09_rooms_relay_between_host_and_members_only() {
    let off = H::new();
    let u = off.signup("Alice").await;
    assert_eq!(off.post("/v1/rooms", Some(&u.token), json!({})).await.status, StatusCode::NOT_FOUND);
    assert_eq!(off.get("/v1/rooms", Some(&u.token)).await.status, StatusCode::NOT_FOUND);

    let h = H::with(rooms_config());
    let (a, b, e, c) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Eve").await, h.signup("Carol").await);
    h.befriend(&a, &b).await;
    h.befriend(&a, &e).await;
    let r = h.post("/v1/rooms", Some(&a.token), json!({})).await;
    assert_eq!(r.status, StatusCode::CREATED);
    let room = r.json()["room_id"].as_str().unwrap().to_string();
    assert_eq!(r.json()["host"], true);
    let members = format!("/v1/rooms/{room}/members");
    assert_eq!(h.post(&members, Some(&a.token), json!({ "account_id": c.account_id })).await.status, StatusCode::NOT_FOUND, "not a friend");
    for m in [&b, &e] {
        assert_eq!(h.post(&members, Some(&a.token), json!({ "account_id": m.account_id })).await.status, StatusCode::NO_CONTENT);
    }
    assert_eq!(h.get("/v1/notifications", Some(&b.token)).await.json()[0]["payload"]["room_id"], room.as_str());
    let seen_by_b = h.get("/v1/rooms", Some(&b.token)).await.json();
    assert_eq!(seen_by_b[0]["members"], json!([b.account_id]), "a member does not see the others");
    // Someone else's room: 404 for every action.
    assert_eq!(h.post(&members, Some(&b.token), json!({ "account_id": e.account_id })).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.delete(&format!("/v1/rooms/{room}"), Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.delete(&format!("{members}/{}", e.account_id), Some(&b.token)).await.status, StatusCode::NOT_FOUND);
    assert_eq!(h.post("/v1/rooms", Some(&a.token), json!({})).await.status, StatusCode::CREATED);
    assert_eq!(h.post("/v1/rooms", Some(&a.token), json!({})).await.json()["error"], "too_many_rooms");

    let addr = serve(&h).await;
    let (mut wc, first) = room_ws(addr, &room, &c.token).await;
    assert_eq!(first["error"], "not_found");
    assert!(closes_within(&mut wc, 1000).await, "a stranger is closed");
    let (mut wa, ready) = room_ws(addr, &room, &a.token).await;
    assert_eq!((ready["type"].as_str(), ready["host"].as_str()), (Some("ready"), Some(a.account_id.as_str())));
    let (mut wb, _) = room_ws(addr, &room, &b.token).await;
    let (mut we, _) = room_ws(addr, &room, &e.token).await;
    assert_eq!(until(&mut wa, "join").await.unwrap()["account_id"], b.account_id.as_str());

    let d = crypto::b64(b"TKR1 frame");
    wsend(&mut wb, json!({ "from": c.account_id, "d": d })).await;
    let got = loop {
        let m = next_within(&mut wa, 3000).await.unwrap();
        if m.get("d").is_some() {
            break m;
        }
    };
    assert_eq!(got, json!({ "from": b.account_id, "d": d }), "the server sets from");

    wsend(&mut wb, json!({ "to": e.account_id, "d": d })).await;
    assert_eq!(next_within(&mut wb, 3000).await.unwrap()["error"], "forbidden");
    assert!(next_within(&mut we, 300).await.is_none(), "a member never reaches another member");

    wsend(&mut wa, json!({ "to": e.account_id, "d": d })).await;
    assert_eq!(next_within(&mut we, 3000).await.unwrap(), json!({ "from": a.account_id, "d": d }));

    let start = Instant::now();
    assert_eq!(h.delete(&format!("{members}/{}", b.account_id), Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert!(closes_within(&mut wb, 1000).await, "removed, cut within a second");
    assert!(start.elapsed() < Duration::from_secs(1));
    let (mut wb2, again) = room_ws(addr, &room, &b.token).await;
    assert_eq!(again["error"], "not_found");
    assert!(closes_within(&mut wb2, 1000).await);
    // Ending the friendship takes Eve out of Alice's room too.
    assert_eq!(h.post("/v1/blocks", Some(&e.token), json!({ "account_id": a.account_id })).await.status, StatusCode::NO_CONTENT);
    assert!(closes_within(&mut we, 1000).await);
    assert_eq!(h.count("SELECT COUNT(*) FROM room_members"), 0);
}

/// 10. C never gets A's avatar, activity or status text.
#[tokio::test]
async fn t10_a_stranger_never_sees_the_profile() {
    let h = H::new();
    let (a, b, c) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Carol").await);
    h.befriend(&a, &b).await;
    let addr = serve(&h).await;
    let mut wb = presence_ws(addr, &b.token, None).await;
    let mut wc = presence_ws(addr, &c.token, None).await;

    let profile = json!({ "avatar": "s1h2c3o0p4a1", "status_text": "En plein Corewar", "status_until": h.clock.now() + 3600 });
    assert_eq!(h.call(Method::PUT, "/v1/me/profile", Some(&a.token), Some(profile)).await.status, StatusCode::NO_CONTENT);
    let p = until(&mut wb, "profile").await.unwrap();
    assert_eq!((p["avatar"].as_str(), p["status_text"].as_str()), (Some("s1h2c3o0p4a1"), Some("En plein Corewar")));
    let mut wa = presence_ws(addr, &a.token, Some("coding")).await;
    let pr = until(&mut wb, "presence").await.unwrap();
    assert_eq!((pr["status"].as_str(), pr["activity"].as_str()), (Some("online"), Some("coding")));
    wsend(&mut wa, json!({ "type": "ping", "activity": "dnd" })).await;
    let pr = until(&mut wb, "presence").await.unwrap();
    assert_eq!((pr["status"].as_str(), pr["activity"].as_str()), (Some("busy"), Some("dnd")));
    wsend(&mut wa, json!({ "type": "ping", "activity": "<b>hack</b>" })).await;
    assert_eq!(until(&mut wa, "pong").await.unwrap()["type"], "pong", "an unknown activity is ignored");

    let f = h.get("/v1/friends", Some(&b.token)).await.json();
    let fa = &f["friends"][0];
    assert_eq!((fa["avatar"].as_str(), fa["status_text"].as_str(), fa["activity"].as_str()), (Some("s1h2c3o0p4a1"), Some("En plein Corewar"), Some("dnd")));

    // Carol: nothing, anywhere.
    assert!(next_within(&mut wc, 300).await.is_none(), "no push to a stranger");
    let mut seen = String::new();
    seen += &h.get("/v1/friends", Some(&c.token)).await.text();
    seen += &h.get("/v1/presence", Some(&c.token)).await.text();
    seen += &h.get(&format!("/v1/accounts/{}/keys", a.account_id), Some(&c.token)).await.text();
    let inv = h.post("/v1/invites", Some(&a.token), json!({ "kind": "friend", "preview": { "show_name": true } })).await.json();
    let inv_id = inv["id"].as_str().unwrap();
    seen += &h.get(&format!("/v1/invites/{inv_id}"), Some(&c.token)).await.text();
    seen += &h.get(&format!("/i/{inv_id}"), None).await.text();
    assert_eq!(h.post("/v1/friends/requests", Some(&a.token), json!({ "to": c.account_id })).await.status, StatusCode::ACCEPTED);
    seen += &h.get("/v1/notifications", Some(&c.token)).await.text();
    for secret in ["s1h2c3o0p4a1", "Corewar", "dnd", "coding"] {
        assert!(!seen.contains(secret), "{secret} leaked to a stranger");
    }

    // The status text ends on time; then B blocks A: B no longer sees A at all.
    h.clock.advance(3601);
    let fa = h.get("/v1/friends", Some(&b.token)).await.json()["friends"][0].clone();
    assert_eq!((fa["status_text"].clone(), fa["avatar"].as_str()), (Value::Null, Some("s1h2c3o0p4a1")));
    assert_eq!(h.post("/v1/blocks", Some(&b.token), json!({ "account_id": a.account_id })).await.status, StatusCode::NO_CONTENT);
    assert!(h.get("/v1/friends", Some(&b.token)).await.json()["friends"].as_array().unwrap().is_empty());
}

/// 11. Deleting A empties every new table of A.
#[tokio::test]
async fn t11_deleting_an_account_empties_the_new_tables() {
    let h = H::with(rooms_config());
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, db) = (desk(&a), desk(&b));
    for d in [&da, &db] {
        assert_eq!(put_key(&h, d, 1).await.status, StatusCode::NO_CONTENT);
    }
    let profile = json!({ "avatar": "a1", "status_text": "Disponible pour aider", "status_until": null });
    assert_eq!(h.call(Method::PUT, "/v1/me/profile", Some(&a.token), Some(profile)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await.status, StatusCode::CREATED);
    assert_eq!(send_msg(&h, &db, &a.account_id, &crypto::new_id(), &[(&da.device_id, 1)]).await.status, StatusCode::CREATED);
    ready_share(&h, &da, &b.account_id, 100).await;
    ready_share(&h, &db, &a.account_id, 100).await;
    let ra = h.post("/v1/rooms", Some(&a.token), json!({})).await.json()["room_id"].as_str().unwrap().to_string();
    let rb = h.post("/v1/rooms", Some(&b.token), json!({})).await.json()["room_id"].as_str().unwrap().to_string();
    h.post(&format!("/v1/rooms/{ra}/members"), Some(&a.token), json!({ "account_id": b.account_id })).await;
    h.post(&format!("/v1/rooms/{rb}/members"), Some(&b.token), json!({ "account_id": a.account_id })).await;

    assert_eq!(h.delete("/v1/account", Some(&a.token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(h.count("SELECT COUNT(*) FROM mailbox"), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM shares") + h.count("SELECT COUNT(*) FROM share_chunks"), 0);
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM msg_keys WHERE account_id = '{}'", a.account_id)), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM msg_keys"), 1, "B's key stays");
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM rooms WHERE id = '{ra}'")), 0);
    assert_eq!(h.count("SELECT COUNT(*) FROM room_members"), 0);
    assert!(h.db_contains(a.account_id.as_bytes()).is_none(), "A's id is nowhere");
    assert!(h.db_contains(b"Disponible pour aider").is_none());
}

/// 12. 1000 messages from A make one unread notification for B, with no ciphertext in it.
#[tokio::test]
async fn t12_a_thousand_messages_make_one_notification() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, db) = (desk(&a), desk(&b));
    assert_eq!(put_key(&h, &db, 1).await.status, StatusCode::NO_CONTENT);
    for i in 0..1000 {
        h.clock.advance(1); // within the `msg` bucket (60 a minute)
        let r = send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await;
        assert_eq!(r.status, StatusCode::CREATED, "message {i}: {}", r.text());
    }
    let notes = h.get("/v1/notifications", Some(&b.token)).await.json();
    let msgs: Vec<&Value> = notes.as_array().unwrap().iter().filter(|n| n["kind"] == "message").collect();
    assert_eq!(msgs.len(), 1);
    assert_eq!(msgs[0]["read"], false);
    let person = h.get("/v1/friends", Some(&b.token)).await.json()["friends"][0].clone();
    assert_eq!(
        msgs[0]["payload"],
        json!({ "from": { "account_id": a.account_id, "display_name": "Alice", "fingerprint": person["fingerprint"] } }),
        "built by the server: no ciphertext, no text"
    );
    // Read: the next message makes a new one.
    assert_eq!(h.post("/v1/notifications/read", Some(&b.token), json!({ "all": true })).await.status, StatusCode::NO_CONTENT);
    h.clock.advance(1);
    let r = send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::TOO_MANY_REQUESTS, json!("mailbox_full")), "1000 waiting");
    assert_eq!(h.post("/v1/mailbox/ack", Some(&b.token), json!({ "upto": i64::MAX })).await.status, StatusCode::NO_CONTENT);
    let r = send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(h.count("SELECT COUNT(*) FROM notifications WHERE kind = 'message' AND read_at IS NULL"), 1);
    assert_eq!(h.count("SELECT COUNT(*) FROM notifications WHERE kind = 'message'"), 2);
}

/// 13. The logs carry neither a body nor a `msg_id` (nor a share id).
#[tokio::test]
async fn t13_logs_carry_no_body_and_no_ids() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, db) = (desk(&a), desk(&b));
    assert_eq!(put_key(&h, &db, 1).await.status, StatusCode::NO_CONTENT);
    let id = crypto::new_id();
    let items = json!([{ "device": db.device_id, "epoch": 1, "body": envelope(&da.device_id, &db.device_id, 1, &id) }]);
    let body = items[0]["body"].as_str().unwrap().to_string();
    assert_eq!(h.post("/v1/messages", Some(&a.token), json!({ "to": b.account_id, "msg_id": id, "items": items })).await.status, StatusCode::CREATED);
    h.get("/v1/mailbox", Some(&b.token)).await;
    send_msg(&h, &da, &b.account_id, &id, &[(&db.device_id, 9)]).await; // a refused one too
    let share = ready_share(&h, &da, &b.account_id, 64).await;
    h.get(&format!("/v1/shares/{share}/chunks/0"), Some(&b.token)).await;
    h.delete(&format!("/v1/shares/{share}"), Some(&b.token)).await;
    let logs = h.logs.lines().join("\n");
    assert!(logs.contains("POST /v1/messages 201"), "{logs}");
    assert!(logs.contains("GET /v1/shares/{id}/chunks/{n} 200"), "the route template only");
    for needle in [id.as_str(), &body[..24], share.as_str(), &id[..12], &share[..12]] {
        assert!(!logs.contains(needle), "{needle} in the logs");
    }
}

/// 14. 31 messages in a burst: the 31st is 429; a full mailbox is 429 `mailbox_full`.
#[tokio::test]
async fn t14_message_rate_and_full_mailbox() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, db) = (desk(&a), desk(&b));
    assert_eq!(put_key(&h, &db, 1).await.status, StatusCode::NO_CONTENT);
    for i in 0..30 {
        let r = send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await;
        assert_eq!(r.status, StatusCode::CREATED, "message {i}");
    }
    let r = send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::TOO_MANY_REQUESTS, json!("rate_limited")));
    assert_eq!(h.post("/v1/mailbox/ack", Some(&b.token), json!({ "upto": i64::MAX })).await.status, StatusCode::NO_CONTENT, "B's own routes still work");

    // Fill B's mailbox to 1000 (directly), then one more: mailbox_full.
    h.state.db.with(|c| {
        let mut q = c
            .prepare(
                "INSERT INTO mailbox (to_device, to_account, from_account, from_device, msg_id, body, created_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, x'00', 1, 99999999999)",
            )
            .unwrap();
        for _ in 0..1000 {
            q.execute([&db.device_id, &b.account_id, &a.account_id, &da.device_id, &crypto::new_id()]).unwrap();
        }
    });
    h.clock.advance(60);
    let r = send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await;
    assert_eq!((r.status, r.json()["error"].clone()), (StatusCode::TOO_MANY_REQUESTS, json!("mailbox_full")));
}

// ---- profile, pushes, purge ----

#[tokio::test]
async fn profile_is_checked_and_pushed_to_friends() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let put = |v: Value| h.call(Method::PUT, "/v1/me/profile", Some(&a.token), Some(v));
    let now = h.clock.now();
    for (body, code) in [
        (json!({ "avatar": "S1", "status_text": null }), "invalid_avatar"),
        (json!({ "avatar": "a1b2c3d4e5f6g7h8i9", "status_text": null }), "invalid_avatar"),
        (json!({ "avatar": null, "status_text": "x".repeat(61) }), "text_too_long"),
        (json!({ "avatar": null, "status_text": "Cookie: user=abc" }), "secret_refused"),
        (json!({ "avatar": null, "status_text": "ok", "status_until": now + 8 * 86400 }), "invalid_until"),
        (json!({ "avatar": null, "status_text": "ok", "status_until": now }), "invalid_until"),
        (json!({ "avatar": null, "status_text": null, "status_until": now + 60 }), "invalid_until"),
    ] {
        let r = put(body).await;
        assert_eq!((r.status, r.json()["error"].as_str().map(String::from)), (StatusCode::BAD_REQUEST, Some(code.to_string())));
    }
    assert_eq!(put(json!({ "avatar": null, "status_text": null, "extra": 1 })).await.status, StatusCode::BAD_REQUEST);
    assert_eq!(put(json!({ "avatar": "s12h3", "status_text": "  Sur le Corewar  " })).await.status, StatusCode::NO_CONTENT);
    let fa = h.get("/v1/friends", Some(&b.token)).await.json()["friends"][0].clone();
    assert_eq!((fa["avatar"].as_str(), fa["status_text"].as_str(), fa["status"].as_str()), (Some("s12h3"), Some("Sur le Corewar"), Some("offline")));
    assert_eq!(put(json!({ "avatar": null, "status_text": "" })).await.status, StatusCode::NO_CONTENT);
    let fa = h.get("/v1/friends", Some(&b.token)).await.json()["friends"][0].clone();
    assert_eq!((fa["avatar"].clone(), fa["status_text"].clone()), (Value::Null, Value::Null));
}

#[tokio::test]
async fn mail_keys_and_profile_are_pushed_to_the_right_places() {
    let h = H::new();
    let (a, b, c) = (h.signup("Alice").await, h.signup("Bob").await, h.signup("Carol").await);
    h.befriend(&a, &b).await;
    let (da, b1) = (desk(&a), desk(&b));
    let b2 = link_desktop(&h, &b).await;
    assert_eq!(put_key(&h, &b1, 1).await.status, StatusCode::NO_CONTENT);
    let addr = serve(&h).await;
    let mut w1 = presence_ws(addr, &b1.token, None).await;
    let mut w2 = presence_ws(addr, &b2.token, None).await;
    let mut wc = presence_ws(addr, &c.token, None).await;

    assert_eq!(send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&b1.device_id, 1)]).await.status, StatusCode::CREATED);
    let mail = until(&mut w1, "mail").await.unwrap();
    let seq = h.get("/v1/mailbox", Some(&b1.token)).await.json()["items"][0]["seq"].clone();
    assert_eq!(mail, json!({ "type": "mail", "seq": seq }));
    let n = until(&mut w1, "notification").await.unwrap();
    assert_eq!(n["kind"], "message");
    // B2 hears the notification (account-wide) but no mail for B1's item.
    let n2 = until(&mut w2, "notification").await.unwrap();
    assert_eq!(n2["kind"], "message");
    assert!(next_within(&mut w2, 300).await.is_none());

    assert_eq!(put_key(&h, &da, 1).await.status, StatusCode::NO_CONTENT);
    assert_eq!(until(&mut w1, "keys").await.unwrap(), json!({ "type": "keys", "account_id": a.account_id }));
    assert_eq!(h.call(Method::PATCH, "/v1/me", Some(&a.token), Some(json!({ "display_name": "Alice B." }))).await.status, StatusCode::NO_CONTENT);
    assert_eq!(until(&mut w1, "profile").await.unwrap()["display_name"], "Alice B.");
    assert!(next_within(&mut wc, 300).await.is_none(), "nothing reaches a stranger");
}

#[tokio::test]
async fn purge_follows_the_injected_clock() {
    let h = H::with(rooms_config());
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let (da, db) = (desk(&a), desk(&b));
    assert_eq!(put_key(&h, &db, 1).await.status, StatusCode::NO_CONTENT); // not_after = now + 30 days
    assert_eq!(send_msg(&h, &da, &b.account_id, &crypto::new_id(), &[(&db.device_id, 1)]).await.status, StatusCode::CREATED);
    ready_share(&h, &da, &b.account_id, 10).await;
    let r = h.post("/v1/shares", Some(&a.token), json!({ "to": b.account_id, "size": 10, "chunks": 1 })).await;
    assert_eq!(r.status, StatusCode::CREATED);
    assert_eq!(h.post("/v1/rooms", Some(&a.token), json!({})).await.status, StatusCode::CREATED);
    let run = |h: &H| {
        let now = h.clock.now();
        h.state.db.with(|c| purge::purge(c, now).unwrap())
    };
    let count = |t: &str| h.count(&format!("SELECT COUNT(*) FROM {t}"));

    h.clock.advance(12 * 3600 - 10);
    let p = run(&h);
    assert_eq!((p.shares, p.rooms, p.mailbox, p.msg_keys), (0, 0, 0, 0));
    h.clock.advance(20);
    assert_eq!(run(&h).rooms, 1, "a room idle for 12 hours");
    h.clock.advance(12 * 3600);
    assert_eq!(run(&h).shares, 1, "an upload abandoned for 24 hours");
    assert_eq!(count("shares"), 1);
    h.clock.advance(6 * 86400);
    assert_eq!(run(&h).shares, 1, "a share after 7 days");
    assert_eq!(count("share_chunks"), 0);
    assert_eq!(count("mailbox"), 1);
    h.clock.advance(7 * 86400);
    assert_eq!(run(&h).mailbox, 1, "a message after 14 days");
    // Now T0 + 14 days. The key's not_after is T0 + 30 days; it goes 15 days later.
    h.clock.advance(31 * 86400 - 20);
    assert_eq!(run(&h).msg_keys, 0, "kept 15 days past not_after");
    h.clock.advance(20);
    assert_eq!(run(&h).msg_keys, 1);
}

#[tokio::test]
async fn t15_a_recovery_drops_the_old_desktops_keys_and_mail_and_tells_friends() {
    let h = H::new();
    let (a, rec) = common::signup_with_recovery(&h, "Alice").await;
    let b = h.signup("Bob").await;
    h.befriend(&a, &b).await;
    assert_eq!(put_key(&h, &desk(&a), 1).await.status, StatusCode::NO_CONTENT);
    let r = send_msg(&h, &desk(&b), &a.account_id, &crypto::new_id(), &[(&a.device_id, 1)]).await;
    assert_eq!(r.status, StatusCode::CREATED, "{}", r.text());
    let addr = serve(&h).await;
    let mut bws = presence_ws(addr, &b.token, None).await;

    let new_key = key();
    let r = common::recover(&h, &rec, &rec, &new_key, &new_key).await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let acc = &a.account_id;
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM msg_keys WHERE account_id = '{acc}'")), 0);
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM mailbox WHERE to_account = '{acc}'")), 0);
    let keys = h.get(&format!("/v1/accounts/{acc}/keys"), Some(&b.token)).await.json();
    assert_eq!(keys["msg_keys"].as_array().map(Vec::len), Some(0));
    let pushed = until(&mut bws, "keys").await.expect("the friend is told to fetch the keys again");
    assert_eq!(pushed["account_id"], acc.as_str());
}

#[tokio::test]
async fn t16_a_ping_flood_does_not_fan_out_to_friends() {
    let h = H::new();
    let (a, b) = (h.signup("Alice").await, h.signup("Bob").await);
    h.befriend(&a, &b).await;
    let addr = serve(&h).await;
    let mut bws = presence_ws(addr, &b.token, None).await;
    let mut aws = presence_ws(addr, &a.token, None).await;
    until(&mut bws, "presence").await; // A came online
    for i in 0..40 {
        let status = if i % 2 == 0 { "away" } else { "online" };
        wsend(&mut aws, json!({ "type": "ping", "status": status })).await;
    }
    let end = Instant::now() + Duration::from_millis(500);
    let mut seen = 0;
    while let Some(m) = next_within(&mut bws, end.saturating_duration_since(Instant::now()).as_millis() as u64 + 1).await {
        if m["type"] == "presence" && m["account_id"] == a.account_id.as_str() {
            seen += 1;
        }
        if Instant::now() >= end {
            break;
        }
    }
    assert!((1..=12).contains(&seen), "{seen} presence messages for 40 pings");
}
