//! Presence WebSocket. The first message authenticates (`hello` with the token, within
//! the hello timeout): the token never travels in the URL. Then the client sends a
//! `ping` every 25 s; 60 s of silence closes the socket and the account goes offline.
//!
//! Client → server: `hello{token, status?, activity?}`, then `ping{status?, activity?}`;
//! `activity` is one of a fixed list (anything else is ignored).
//! Server → client: `ready{account_id, friends[]}` (each friend with status, activity,
//! display name, avatar and status text), then `presence{account_id, status, activity}`,
//! `profile{account_id, display_name, avatar, status_text, status_until}`,
//! `keys{account_id}`, `mail{seq}` (to the recipient device only), `notification{…}`
//! and `pong`. Profiles and activities only ever reach friends that are not blocked.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::State;
use axum::response::Response;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::json;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::extract::{session_from_token, Scope};
use crate::presence::{Activity, Status};
use crate::{social, AppState};

const MAX_WS_MESSAGE: usize = 4 * 1024;
/// `ping`s a connection may send: bursts of 10, then one every 2 seconds (the heartbeat is
/// every 25 s). Each one costs a database lookup and may fan out to every friend; beyond
/// the budget a `ping` only keeps the socket alive.
const PING_BURST: f64 = 10.0;
const PING_PER_SECOND: f64 = 0.5;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientMsg {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    token: Option<String>,
    #[serde(default)]
    status: Option<Status>,
    /// Filtered by `Activity::parse`: an unknown value is ignored, not echoed.
    #[serde(default)]
    activity: Option<String>,
}

pub async fn upgrade(State(st): State<AppState>, ws: WebSocketUpgrade) -> Response {
    ws.max_message_size(MAX_WS_MESSAGE).max_frame_size(MAX_WS_MESSAGE).on_upgrade(move |socket| run(st, socket))
}

fn parse(m: Message) -> Option<ClientMsg> {
    match m {
        Message::Text(t) => serde_json::from_str(t.as_str()).ok(),
        _ => None,
    }
}

async fn run(st: AppState, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let err = |e: &str| Message::Text(json!({ "type": "error", "error": e }).to_string().into());

    // 1. hello
    let hello = match timeout(st.cfg.ws_hello_timeout, stream.next()).await {
        Ok(Some(Ok(m))) => parse(m),
        _ => None,
    };
    let Some(ClientMsg { token: Some(token), status, activity, .. }) = hello.filter(|h| h.kind == "hello") else {
        let _ = sink.send(err("unauthorized")).await;
        let _ = sink.close().await;
        return;
    };
    let session = match session_from_token(&st, &token).await {
        Ok(s) if s.scope == Scope::Full => s,
        _ => {
            let _ = sink.send(err("unauthorized")).await;
            let _ = sink.close().await;
            return;
        }
    };
    drop(token);

    // 2. register
    let (tx, mut rx) = mpsc::channel::<String>(64);
    let account = session.account_id.clone();
    let initial = status.unwrap_or(Status::Online);
    let activity = activity.as_deref().and_then(Activity::parse);
    let Some((conn, changed)) = st.presence.register_with(&account, &session.device_id, session.token_hash, tx, initial, activity) else {
        let _ = sink.send(err("too_many_connections")).await;
        let _ = sink.close().await;
        return;
    };
    // The friends' current status comes with `ready`; changes are pushed afterwards.
    let acc = account.clone();
    let now = st.clock.now();
    let friends = st
        .db
        .call(move |c| {
            let mut out = Vec::new();
            for f in social::visible_friends(c, &acc)? {
                let p = social::profile_of(c, &f, now)?;
                out.push((f, p));
            }
            Ok(out)
        })
        .await
        .unwrap_or_default();
    let friends: Vec<_> = friends
        .into_iter()
        .map(|(f, p)| {
            let (status, activity) = st.presence.state_of(&f);
            json!({
                "account_id": f,
                "status": status,
                "activity": activity,
                "display_name": p.display_name,
                "avatar": p.avatar,
                "status_text": p.status_text,
                "status_until": p.status_until,
            })
        })
        .collect();
    st.presence.send_to(&account, conn, &json!({ "type": "ready", "account_id": account, "friends": friends }).to_string());
    if changed {
        social::broadcast_presence(&st, &account).await;
    }

    // Writer: ends when every sender is dropped (unregister or kick), which closes the socket.
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if sink.send(Message::Text(m.into())).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    // 3. heartbeat loop
    let mut budget = crate::rooms::Bucket::new(PING_BURST, PING_PER_SECOND, st.clock.now_ms());
    loop {
        let msg = match timeout(st.cfg.ws_idle_timeout, stream.next()).await {
            Err(_) => break, // silence beyond the cut-off
            Ok(None) | Ok(Some(Err(_))) => break,
            Ok(Some(Ok(m))) => m,
        };
        if !st.presence.is_registered(&account, conn) {
            break; // kicked (logout, revocation, deletion)
        }
        match msg {
            Message::Close(_) => break,
            Message::Ping(_) | Message::Pong(_) => continue,
            Message::Binary(_) => break,
            m @ Message::Text(_) => {
                let Some(ClientMsg { kind, token: None, status, activity }) = parse(m) else { break };
                if kind != "ping" {
                    break;
                }
                if !budget.take(1.0, st.clock.now_ms()) {
                    continue;
                }
                // The session may have been revoked since the hello.
                if !session_alive(&st, &session.token_hash).await {
                    break;
                }
                let activity = activity.as_deref().and_then(Activity::parse);
                if st.presence.set_ping(&account, conn, status, activity) {
                    social::broadcast_presence(&st, &account).await;
                }
                st.presence.send_to(&account, conn, r#"{"type":"pong"}"#);
            }
        }
    }

    if st.presence.unregister(&account, conn) {
        social::broadcast_presence(&st, &account).await;
    }
    let _ = timeout(std::time::Duration::from_secs(2), writer).await;
}

/// True when the session behind this hash is still live (also used by the room sockets).
pub(crate) async fn session_alive(st: &AppState, hash: &[u8; 32]) -> bool {
    let hash = *hash;
    let now = st.clock.now();
    st.db
        .call(move |c| {
            let n: i64 = c.query_row(
                "SELECT COUNT(*) FROM sessions s JOIN devices d ON d.id = s.device_id
                 WHERE s.token_hash = ?1 AND s.expires_at > ?2 AND d.revoked_at IS NULL",
                rusqlite::params![hash.as_slice(), now],
                |r| r.get(0),
            )?;
            Ok(n)
        })
        .await
        .is_ok_and(|n| n > 0)
}
