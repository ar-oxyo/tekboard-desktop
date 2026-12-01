//! Presence over a real WebSocket: authentication by first message, heartbeat,
//! cut-off on silence, visibility to friends only, closing on logout.

mod common;

use std::net::SocketAddr;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::{connect_async, MaybeTlsStream, WebSocketStream};

use common::H;
use tekconnect_server::router;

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

async fn open(addr: SocketAddr) -> Ws {
    connect_async(format!("ws://{addr}/v1/ws")).await.unwrap().0
}

async fn send(ws: &mut Ws, v: Value) {
    ws.send(Message::Text(v.to_string().into())).await.unwrap();
}

/// Next JSON text message, or None when the socket closed or nothing came in time.
async fn next(ws: &mut Ws) -> Option<Value> {
    loop {
        match tokio::time::timeout(Duration::from_secs(3), ws.next()).await {
            Ok(Some(Ok(Message::Text(t)))) => return serde_json::from_str(t.as_str()).ok(),
            Ok(Some(Ok(Message::Ping(_) | Message::Pong(_)))) => continue,
            _ => return None,
        }
    }
}

/// Reads until a message of `kind` arrives (other kinds are skipped).
async fn until(ws: &mut Ws, kind: &str) -> Option<Value> {
    loop {
        let m = next(ws).await?;
        if m["type"] == kind {
            return Some(m);
        }
    }
}

async fn hello(addr: SocketAddr, token: &str) -> Ws {
    let mut ws = open(addr).await;
    send(&mut ws, json!({ "type": "hello", "token": token })).await;
    assert_eq!(until(&mut ws, "ready").await.unwrap()["type"], "ready");
    ws
}

#[tokio::test]
async fn presence_reaches_friends_only_and_follows_heartbeat() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let stranger = h.signup("Eve").await;
    h.befriend(&a, &b).await;
    let addr = serve(&h).await;

    let mut wb = hello(addr, &b.token).await;
    let mut we = hello(addr, &stranger.token).await;
    let mut wa = open(addr).await;
    send(&mut wa, json!({ "type": "hello", "token": a.token })).await;
    let ready = until(&mut wa, "ready").await.unwrap();
    assert_eq!(
        ready["friends"],
        json!([{
            "account_id": b.account_id, "status": "online", "activity": null, "display_name": "Bob",
            "avatar": null, "status_text": null, "status_until": null,
        }]),
        "only friends, with status and profile (Lot 4)"
    );

    let p = until(&mut wb, "presence").await.unwrap();
    assert_eq!(p["account_id"], a.account_id);
    assert_eq!(p["status"], "online");
    assert_eq!(h.get("/v1/presence", Some(&b.token)).await.json()[0]["status"], "online");

    send(&mut wa, json!({ "type": "ping", "status": "busy" })).await;
    assert_eq!(until(&mut wa, "pong").await.unwrap()["type"], "pong");
    assert_eq!(until(&mut wb, "presence").await.unwrap()["status"], "busy");

    send(&mut wa, json!({ "type": "ping", "status": "invisible" })).await;
    assert_eq!(until(&mut wb, "presence").await.unwrap()["status"], "offline", "invisible looks offline");
    send(&mut wa, json!({ "type": "ping", "status": "online" })).await;
    assert_eq!(until(&mut wb, "presence").await.unwrap()["status"], "online");

    send(&mut wb, json!({ "type": "ping" })).await;
    // Eve is not a friend: she hears nothing about Alice.
    let heard = tokio::time::timeout(Duration::from_millis(300), we.next()).await;
    assert!(heard.is_err(), "stranger got {heard:?}");

    // Alice goes silent past the cut-off (800 ms in tests): closed, offline for Bob.
    // Bob keeps pinging meanwhile.
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_millis(400)).await;
        send(&mut wb, json!({ "type": "ping" })).await;
    }
    assert_eq!(until(&mut wb, "presence").await.unwrap()["status"], "offline");
    assert!(until(&mut wa, "never").await.is_none(), "Alice's socket was closed");
}

#[tokio::test]
async fn unauthenticated_or_silent_sockets_are_closed() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let addr = serve(&h).await;

    let mut ws = open(addr).await;
    send(&mut ws, json!({ "type": "hello", "token": "tkc_faux" })).await;
    assert_eq!(next(&mut ws).await.unwrap()["error"], "unauthorized");
    assert!(next(&mut ws).await.is_none());

    // No hello within the timeout.
    let mut ws = open(addr).await;
    assert_eq!(next(&mut ws).await.unwrap()["error"], "unauthorized");

    // Unknown fields in the first message.
    let mut ws = open(addr).await;
    send(&mut ws, json!({ "type": "hello", "token": a.token, "x": 1 })).await;
    assert_eq!(next(&mut ws).await.unwrap()["error"], "unauthorized");

    // A phone (read-only) token does not open presence.
    let (phone, _) = h.pair_phone(&a).await;
    let mut ws = open(addr).await;
    send(&mut ws, json!({ "type": "hello", "token": phone })).await;
    assert_eq!(next(&mut ws).await.unwrap()["error"], "unauthorized");
}

#[tokio::test]
async fn logout_closes_the_socket_and_notifications_are_pushed() {
    let h = H::new();
    let a = h.signup("Alice").await;
    let b = h.signup("Bob").await;
    let addr = serve(&h).await;
    let mut wa = hello(addr, &a.token).await;

    h.post("/v1/friends/requests", Some(&b.token), json!({ "to": a.account_id })).await;
    let n = until(&mut wa, "notification").await.unwrap();
    assert_eq!(n["kind"], "friend_request");
    assert_eq!(n["payload"]["from"]["account_id"], b.account_id);

    assert_eq!(h.post("/v1/auth/logout", Some(&a.token), json!({})).await.status, axum::http::StatusCode::NO_CONTENT);
    assert!(until(&mut wa, "never").await.is_none(), "socket closed after logout");
    assert_eq!(h.state.presence.status_of(&a.account_id), tekconnect_server::presence::Status::Offline);
}
