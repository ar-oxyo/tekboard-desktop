//! Relayed TekSpace rooms (Dev channel). Routes exist only with `TEKCONNECT_ROOMS=1`;
//! otherwise every `/v1/rooms*` path is a 404.
//!
//! A room has an owner (the host) and up to 15 members, friends of the owner that are not
//! blocked. A room of someone else, or one the caller is not in, is a 404.
//!
//! WebSocket `/v1/rooms/{id}/ws`: first `hello{token}`, then frames `{to?, d}` where `d` is
//! an opaque TKR1 frame (base64url, 64 KiB at most). The server forwards `{from, d}`, with
//! `from` set by itself. A member only writes to the host (`to` absent or the host); the
//! host names the member. Also `ping` → `pong`. The host is told `join`/`leave` of members.
//! Limits: a member 20 frames/s (bursts of 40), the host 200/s, 1 MiB/s per room, 64 frames
//! queued per reader (more closes it), 60 s without a frame closes. A member removed (or
//! the room deleted, the friendship ended) is disconnected at once.

use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::Response;
use axum::Json;
use futures_util::{SinkExt, StreamExt};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Deserialize;
use serde_json::json;
use tokio::time::timeout;

use crate::api::{RoomMemberReq, RoomRes};
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, session_from_token, ApiJson, Full, Scope};
use crate::rooms::{self, Bucket, Relay};
use crate::{crypto, social, AppState};

/// Text messages are base64url frames plus a little JSON.
const MAX_WS_MESSAGE: usize = rooms::MAX_FRAME * 4 / 3 + 256;
/// The session behind a room connection is checked again this often.
const SESSION_CHECK_MS: i64 = 30_000;

fn room_res(c: &Connection, id: &str, me: &str) -> ApiResult<RoomRes> {
    let (owner, created_at, active_at): (String, i64, i64) =
        c.query_row("SELECT owner, created_at, active_at FROM rooms WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
    let host = owner == me;
    let members = if host {
        let mut q = c.prepare("SELECT account_id FROM room_members WHERE room_id = ?1 ORDER BY added_at")?;
        let rows = q.query_map([id], |r| r.get::<_, String>(0))?;
        rows.collect::<Result<Vec<_>, _>>()?
    } else {
        vec![me.to_string()]
    };
    Ok(RoomRes { room_id: id.to_string(), owner, host, members, created_at, active_at })
}

/// The owner of a room the caller may enter (owner or member); `None` otherwise.
fn room_owner_for(c: &Connection, id: &str, me: &str) -> ApiResult<Option<String>> {
    Ok(c
        .query_row(
            "SELECT r.owner FROM rooms r WHERE r.id = ?1
               AND (r.owner = ?2 OR EXISTS (SELECT 1 FROM room_members m WHERE m.room_id = r.id AND m.account_id = ?2))",
            [id, me],
            |r| r.get(0),
        )
        .optional()?)
}

/// `POST /v1/rooms`: 201 with the new room; 409 `too_many_rooms` beyond 2.
pub async fn create(State(st): State<AppState>, Full(s): Full) -> ApiResult<(StatusCode, Json<RoomRes>)> {
    let now = st.clock.now();
    let res = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let n: i64 = tx.query_row("SELECT COUNT(*) FROM rooms WHERE owner = ?1", [&s.account_id], |r| r.get(0))?;
            if n >= rooms::MAX_ROOMS_PER_ACCOUNT {
                return Err(ApiError::Conflict("too_many_rooms"));
            }
            let id = crypto::new_id();
            tx.execute("INSERT INTO rooms (id, owner, created_at, active_at) VALUES (?1, ?2, ?3, ?3)", params![id, s.account_id, now])?;
            let res = room_res(&tx, &id, &s.account_id)?;
            tx.commit()?;
            Ok(res)
        })
        .await?;
    Ok((StatusCode::CREATED, Json(res)))
}

/// `GET /v1/rooms`: the rooms I own and those I am a member of.
pub async fn list(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<Vec<RoomRes>>> {
    let res = st
        .db
        .call(move |c| {
            let mut q = c.prepare(
                "SELECT id FROM rooms WHERE owner = ?1
                 UNION SELECT room_id FROM room_members WHERE account_id = ?1",
            )?;
            let ids = q.query_map([&s.account_id], |r| r.get::<_, String>(0))?.collect::<Result<Vec<_>, _>>()?;
            ids.iter().map(|id| room_res(c, id, &s.account_id)).collect::<ApiResult<Vec<_>>>()
        })
        .await?;
    Ok(Json(res))
}

/// `DELETE /v1/rooms/{id}`: the owner only; every connection is closed.
pub async fn delete(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    let room = id.clone();
    st.db
        .call(move |c| {
            if c.execute("DELETE FROM rooms WHERE id = ?1 AND owner = ?2", [&room, &s.account_id])? == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    st.rooms.kick_room(&id);
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/rooms/{id}/members {account_id}`: the owner adds a friend that is not
/// blocked (404 otherwise, like a room that is not theirs); 409 `room_full` beyond 15.
/// The new member gets a `room` notification built here. 204.
pub async fn add_member(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>, ApiJson(req): ApiJson<RoomMemberReq>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    check_id(&req.account_id)?;
    let now = st.clock.now();
    let push = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let me = s.account_id;
            let owned = tx.query_row("SELECT 1 FROM rooms WHERE id = ?1 AND owner = ?2", [&id, &me], |_| Ok(())).optional()?.is_some();
            if !owned || !social::visible_friend(&tx, &me, &req.account_id)? {
                return Err(ApiError::NotFound);
            }
            let n: i64 = tx.query_row("SELECT COUNT(*) FROM room_members WHERE room_id = ?1", [&id], |r| r.get(0))?;
            let added = tx.execute(
                "INSERT INTO room_members (room_id, account_id, added_at)
                 SELECT ?1, ?2, ?3 WHERE ?4 < ?5 AND NOT EXISTS (SELECT 1 FROM room_members WHERE room_id = ?1 AND account_id = ?2)",
                params![id, req.account_id, now, n, rooms::MAX_MEMBERS],
            )?;
            let already = tx
                .query_row("SELECT 1 FROM room_members WHERE room_id = ?1 AND account_id = ?2", [&id, &req.account_id], |_| Ok(()))
                .optional()?
                .is_some();
            if !already {
                return Err(ApiError::Conflict("room_full"));
            }
            let push = if added > 0 {
                let msg = social::notify(&tx, &req.account_id, "room", json!({ "from": social::person_json(&tx, &me)?, "room_id": id }), now)?;
                Some((req.account_id, msg))
            } else {
                None
            };
            tx.commit()?;
            Ok(push)
        })
        .await?;
    social::push_all(&st, push.into_iter().collect());
    Ok(StatusCode::NO_CONTENT)
}

/// `DELETE /v1/rooms/{id}/members/{account}`: the owner removes a member, or a member
/// leaves. The connection is closed at once.
pub async fn remove_member(State(st): State<AppState>, Full(s): Full, Path((id, account)): Path<(String, String)>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    check_id(&account)?;
    let (room, acc) = (id.clone(), account.clone());
    st.db
        .call(move |c| {
            let n = c.execute(
                "DELETE FROM room_members WHERE room_id = ?1 AND account_id = ?2
                   AND (account_id = ?3 OR EXISTS (SELECT 1 FROM rooms WHERE id = ?1 AND owner = ?3))",
                [&room, &acc, &s.account_id],
            )?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    st.rooms.kick_member(&id, &account);
    Ok(StatusCode::NO_CONTENT)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Hello {
    #[serde(rename = "type")]
    kind: String,
    token: String,
}

/// A frame from a client. `from` is accepted and ignored: the server always sets it.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ClientFrame {
    #[serde(default, rename = "type")]
    kind: Option<String>,
    #[serde(default)]
    to: Option<String>,
    #[serde(default)]
    d: Option<String>,
    #[serde(default, rename = "from")]
    _from: Option<serde_json::Value>,
}

pub async fn upgrade(State(st): State<AppState>, Path(id): Path<String>, ws: WebSocketUpgrade) -> ApiResult<Response> {
    check_id(&id)?;
    Ok(ws.max_message_size(MAX_WS_MESSAGE).max_frame_size(MAX_WS_MESSAGE).on_upgrade(move |socket| run(st, id, socket)))
}

async fn touch(st: &AppState, room: &str) {
    let (room, now) = (room.to_string(), st.clock.now());
    let _ = st.db.call(move |c| Ok(c.execute("UPDATE rooms SET active_at = ?1 WHERE id = ?2", params![now, room])?)).await;
}

async fn run(st: AppState, room: String, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let err = |e: &str| Message::Text(json!({ "type": "error", "error": e }).to_string().into());

    // 1. hello, then the membership, from the database.
    let hello = match timeout(st.cfg.ws_hello_timeout, stream.next()).await {
        Ok(Some(Ok(Message::Text(t)))) => serde_json::from_str::<Hello>(t.as_str()).ok().filter(|h| h.kind == "hello"),
        _ => None,
    };
    let session = match hello {
        Some(h) => session_from_token(&st, &h.token).await.ok().filter(|s| s.scope == Scope::Full),
        None => None,
    };
    let Some(session) = session else {
        let _ = sink.send(err("unauthorized")).await;
        let _ = sink.close().await;
        return;
    };
    let me = session.account_id.clone();
    let (r, m) = (room.clone(), me.clone());
    let owner = match st.db.call(move |c| room_owner_for(c, &r, &m)).await {
        Ok(Some(o)) => o,
        _ => {
            let _ = sink.send(err("not_found")).await;
            let _ = sink.close().await;
            return;
        }
    };
    let host = owner == me;

    // 2. join: one connection per account and room.
    let rooms::Joined { id: conn, mut rx, stop } = st.rooms.join(&room, &me, &session.device_id);
    touch(&st, &room).await;
    let connected: Vec<String> = if host { st.rooms.connected(&room).into_iter().filter(|a| *a != me).collect() } else { vec![] };
    let ready = json!({ "type": "ready", "room_id": room, "host": owner, "you": me, "connected": connected }).to_string();
    if sink.send(Message::Text(ready.into())).await.is_err() {
        st.rooms.leave(&room, &me, conn);
        return;
    }
    if !host {
        st.rooms.relay(&room, &owner, json!({ "type": "join", "account_id": me }).to_string(), 64);
    }
    let writer = tokio::spawn(async move {
        while let Some(m) = rx.recv().await {
            if sink.send(Message::Text(m.into())).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
    });

    // 3. frames
    let (burst, rate) = if host { rooms::HOST_RATE } else { rooms::MEMBER_RATE };
    let mut bucket = Bucket::new(burst, rate, st.clock.now_ms());
    let (mut last_touch, mut last_check) = (st.clock.now(), st.clock.now_ms());
    loop {
        let msg = tokio::select! {
            _ = stop.notified() => break,
            r = timeout(st.cfg.ws_idle_timeout, stream.next()) => match r {
                Ok(Some(Ok(m))) => m,
                _ => break,
            },
        };
        if !st.rooms.is_live(&room, &me, conn) {
            break;
        }
        let text = match msg {
            Message::Text(t) => t,
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => break,
        };
        let Ok(frame) = serde_json::from_str::<ClientFrame>(text.as_str()) else { break };
        let now_ms = st.clock.now_ms();
        if now_ms - last_check >= SESSION_CHECK_MS {
            last_check = now_ms;
            if !crate::routes::ws::session_alive(&st, &session.token_hash).await {
                break;
            }
        }
        if st.clock.now() - last_touch >= rooms::TOUCH_EVERY_SECS {
            last_touch = st.clock.now();
            touch(&st, &room).await;
        }
        match (frame.kind.as_deref(), frame.d) {
            (Some("ping"), None) if frame.to.is_none() => {
                st.rooms.relay(&room, &me, r#"{"type":"pong"}"#.into(), 0);
            }
            (None, Some(d)) => {
                if crypto::unb64(&d).is_none_or(|b| b.len() > rooms::MAX_FRAME) {
                    break;
                }
                // Who may be written to: the host names a member, a member only the host.
                let to = match (host, frame.to) {
                    (true, Some(t)) if t != me => t,
                    (false, None) => owner.clone(),
                    (false, Some(t)) if t == owner => t,
                    _ => {
                        st.rooms.relay(&room, &me, json!({ "type": "error", "error": "forbidden" }).to_string(), 0);
                        continue;
                    }
                };
                if !bucket.take(1.0, now_ms) {
                    continue; // over the rate: dropped
                }
                let out = json!({ "from": me, "d": d }).to_string();
                let len = out.len();
                // A reader that cannot keep up (64 frames queued) is closed by the hub;
                // a frame for an absent member or over the room's budget is dropped.
                let _: Relay = st.rooms.relay(&room, &to, out, len);
            }
            _ => break,
        }
    }

    st.rooms.leave(&room, &me, conn);
    if !host {
        st.rooms.relay(&room, &owner, json!({ "type": "leave", "account_id": me }).to_string(), 64);
    }
    touch(&st, &room).await;
    let _ = timeout(std::time::Duration::from_secs(2), writer).await;
}
