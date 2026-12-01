//! Friends, blocks, notifications and friends' presence.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::json;

use crate::api::{
    BlockReq, BlockRes, FriendRequestReq, FriendRequestRes, FriendsRes, NotificationRes, PersonRes, PresenceRes, ReadReq,
    RequestRes,
};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, ApiJson, Full, PresenceReader};
use crate::presence::Status;
use crate::social::{self, are_friends, befriend, blocked_either, has_blocked, notify, person_json, MAX_PENDING_OUT};
use crate::AppState;

pub async fn friends(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<FriendsRes>> {
    let now = st.clock.now();
    let mut res = st
        .db
        .call(move |c| {
            let me = s.account_id;
            // Friendships only exist without a block, the filter keeps the rule explicit:
            // the profile and the activity are for friends that are not blocked.
            let mut q = c.prepare(
                "SELECT x.id, x.display_name, x.pubkey, f.created_at, x.avatar, x.status_text, x.status_until FROM friendships f
                 JOIN accounts x ON x.id = CASE WHEN f.a = ?1 THEN f.b ELSE f.a END
                 WHERE (f.a = ?1 OR f.b = ?1)
                   AND NOT EXISTS (SELECT 1 FROM blocks k WHERE (k.blocker = ?1 AND k.blocked = x.id) OR (k.blocker = x.id AND k.blocked = ?1))
                 ORDER BY x.display_name",
            )?;
            let friends = q
                .query_map([&me], |r| {
                    let until: Option<i64> = r.get(6)?;
                    let live = until.is_none_or(|u| u > now);
                    Ok(PersonRes {
                        account_id: r.get(0)?,
                        display_name: r.get(1)?,
                        fingerprint: crypto::fingerprint(&r.get::<_, Vec<u8>>(2)?),
                        since: r.get(3)?,
                        avatar: r.get(4)?,
                        status_text: if live { r.get(5)? } else { None },
                        status_until: if live { until } else { None },
                        status: Status::Offline,
                        activity: None,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let reqs = |sql: &str| -> ApiResult<Vec<RequestRes>> {
                let mut q = c.prepare(sql)?;
                let rows = q.query_map([&me], |r| {
                    Ok(RequestRes {
                        id: r.get(0)?,
                        account_id: r.get(1)?,
                        display_name: r.get(2)?,
                        fingerprint: crypto::fingerprint(&r.get::<_, Vec<u8>>(3)?),
                        created_at: r.get(4)?,
                    })
                })?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            };
            let incoming = reqs(
                "SELECT q.id, x.id, x.display_name, x.pubkey, q.created_at FROM friend_requests q
                 JOIN accounts x ON x.id = q.from_account WHERE q.to_account = ?1 ORDER BY q.created_at DESC",
            )?;
            let outgoing = reqs(
                "SELECT q.id, x.id, x.display_name, x.pubkey, q.created_at FROM friend_requests q
                 JOIN accounts x ON x.id = q.to_account WHERE q.from_account = ?1 ORDER BY q.created_at DESC",
            )?;
            Ok(FriendsRes { friends, incoming, outgoing })
        })
        .await?;
    for f in &mut res.friends {
        (f.status, f.activity) = st.presence.state_of(&f.account_id);
    }
    Ok(Json(res))
}

pub async fn request(
    State(st): State<AppState>,
    Full(s): Full,
    ApiJson(req): ApiJson<FriendRequestReq>,
) -> ApiResult<(StatusCode, Json<FriendRequestRes>)> {
    check_id(&req.to)?;
    if req.to == s.account_id {
        return Err(ApiError::BadRequest("self"));
    }
    let now = st.clock.now();
    let (status, pushes) = st
        .db
        .call(move |c| {
            let (me, to) = (s.account_id, req.to);
            let tx = c.transaction()?;
            if !social::account_exists(&tx, &to)? {
                return Err(ApiError::NotFound);
            }
            if has_blocked(&tx, &me, &to)? {
                return Err(ApiError::Conflict("you_blocked"));
            }
            if has_blocked(&tx, &to, &me)? {
                // Never reveal a block: same answer as a pending request, nothing stored.
                return Ok(("pending", vec![]));
            }
            if are_friends(&tx, &me, &to)? {
                return Err(ApiError::Conflict("already_friends"));
            }
            let reverse: Option<String> = tx
                .query_row("SELECT id FROM friend_requests WHERE from_account = ?1 AND to_account = ?2", [&to, &me], |r| r.get(0))
                .optional()?;
            if reverse.is_some() {
                befriend(&tx, &me, &to, now)?;
                let msg = notify(&tx, &to, "friend_accepted", json!({ "by": person_json(&tx, &me)? }), now)?;
                tx.commit()?;
                return Ok(("friends", vec![(to, msg)]));
            }
            let exists = tx
                .query_row("SELECT 1 FROM friend_requests WHERE from_account = ?1 AND to_account = ?2", [&me, &to], |_| Ok(()))
                .optional()?
                .is_some();
            if exists {
                return Ok(("pending", vec![]));
            }
            let pending: i64 = tx.query_row("SELECT COUNT(*) FROM friend_requests WHERE from_account = ?1", [&me], |r| r.get(0))?;
            if pending >= MAX_PENDING_OUT {
                return Err(ApiError::Conflict("too_many_pending"));
            }
            let id = crypto::new_id();
            tx.execute(
                "INSERT INTO friend_requests (id, from_account, to_account, created_at) VALUES (?1, ?2, ?3, ?4)",
                params![id, me, to, now],
            )?;
            let msg = notify(&tx, &to, "friend_request", json!({ "request_id": id, "from": person_json(&tx, &me)? }), now)?;
            tx.commit()?;
            Ok(("pending", vec![(to, msg)]))
        })
        .await?;
    social::push_all(&st, pushes);
    let code = if status == "friends" { StatusCode::OK } else { StatusCode::ACCEPTED };
    Ok((code, Json(FriendRequestRes { status: status.into() })))
}

pub async fn cancel_request(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    st.db
        .call(move |c| {
            let n = c.execute("DELETE FROM friend_requests WHERE id = ?1 AND from_account = ?2", [&id, &s.account_id])?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn accept_request(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    let now = st.clock.now();
    let me = s.account_id.clone();
    let (pushes, from) = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let from: String = tx
                .query_row("SELECT from_account FROM friend_requests WHERE id = ?1 AND to_account = ?2", [&id, &me], |r| r.get(0))
                .optional()?
                .ok_or(ApiError::NotFound)?;
            befriend(&tx, &me, &from, now)?;
            let msg = notify(&tx, &from, "friend_accepted", json!({ "by": person_json(&tx, &me)? }), now)?;
            tx.commit()?;
            Ok((vec![(from.clone(), msg)], from))
        })
        .await?;
    social::push_all(&st, pushes);
    // Each side now sees the other's presence.
    st.presence.send(&from, &social::presence_msg(&s.account_id, st.presence.status_of(&s.account_id)));
    st.presence.send(&s.account_id, &social::presence_msg(&from, st.presence.status_of(&from)));
    Ok(StatusCode::NO_CONTENT)
}

/// Declining is silent for the requester.
pub async fn decline_request(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    st.db
        .call(move |c| {
            let n = c.execute("DELETE FROM friend_requests WHERE id = ?1 AND to_account = ?2", [&id, &s.account_id])?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn remove_friend(State(st): State<AppState>, Full(s): Full, Path(other): Path<String>) -> ApiResult<StatusCode> {
    check_id(&other)?;
    let me = s.account_id.clone();
    let o = other.clone();
    let gone = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let (a, b) = social::ordered(&me, &o);
            let n = tx.execute("DELETE FROM friendships WHERE a = ?1 AND b = ?2", [a, b])?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            let gone = social::sever(&tx, &me, &o)?;
            tx.commit()?;
            Ok(gone)
        })
        .await?;
    for (room, acc) in gone {
        st.rooms.kick_member(&room, &acc);
    }
    st.presence.send(&other, &social::presence_msg(&s.account_id, Status::Offline));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn blocks(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<Vec<BlockRes>>> {
    let list = st
        .db
        .call(move |c| {
            let mut q = c.prepare("SELECT blocked, created_at FROM blocks WHERE blocker = ?1 ORDER BY created_at DESC")?;
            let rows = q.query_map([&s.account_id], |r| Ok(BlockRes { account_id: r.get(0)?, created_at: r.get(1)? }))?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(Json(list))
}

/// Blocking ends the friendship and the requests both ways and hides presence.
pub async fn block(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<BlockReq>) -> ApiResult<StatusCode> {
    check_id(&req.account_id)?;
    if req.account_id == s.account_id {
        return Err(ApiError::BadRequest("self"));
    }
    let now = st.clock.now();
    let (me, other) = (s.account_id.clone(), req.account_id.clone());
    let gone = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            if !social::account_exists(&tx, &other)? {
                return Err(ApiError::NotFound);
            }
            tx.execute("INSERT OR IGNORE INTO blocks (blocker, blocked, created_at) VALUES (?1, ?2, ?3)", params![me, other, now])?;
            let (a, b) = social::ordered(&me, &other);
            tx.execute("DELETE FROM friendships WHERE a = ?1 AND b = ?2", [a, b])?;
            tx.execute(
                "DELETE FROM friend_requests WHERE (from_account = ?1 AND to_account = ?2) OR (from_account = ?2 AND to_account = ?1)",
                [&me, &other],
            )?;
            let gone = social::sever(&tx, &me, &other)?;
            tx.commit()?;
            Ok(gone)
        })
        .await?;
    for (room, acc) in gone {
        st.rooms.kick_member(&room, &acc);
    }
    st.presence.send(&req.account_id, &social::presence_msg(&s.account_id, Status::Offline));
    Ok(StatusCode::NO_CONTENT)
}

pub async fn unblock(State(st): State<AppState>, Full(s): Full, Path(other): Path<String>) -> ApiResult<StatusCode> {
    check_id(&other)?;
    st.db
        .call(move |c| {
            let n = c.execute("DELETE FROM blocks WHERE blocker = ?1 AND blocked = ?2", [&s.account_id, &other])?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn notifications(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<Vec<NotificationRes>>> {
    let list = st
        .db
        .call(move |c| {
            let mut q = c.prepare(
                "SELECT id, kind, payload, created_at, read_at FROM notifications
                 WHERE account_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT 100",
            )?;
            let rows = q.query_map([&s.account_id], |r| {
                let payload: String = r.get(2)?;
                Ok(NotificationRes {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    payload: serde_json::from_str(&payload).unwrap_or(serde_json::Value::Null),
                    created_at: r.get(3)?,
                    read: r.get::<_, Option<i64>>(4)?.is_some(),
                })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(Json(list))
}

pub async fn read_notifications(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<ReadReq>) -> ApiResult<StatusCode> {
    let now = st.clock.now();
    match (req.ids, req.all) {
        (None, Some(true)) => {
            st.db
                .call(move |c| {
                    c.execute(
                        "UPDATE notifications SET read_at = ?1 WHERE account_id = ?2 AND read_at IS NULL",
                        params![now, s.account_id],
                    )?;
                    Ok(())
                })
                .await?
        }
        (Some(ids), None) if !ids.is_empty() && ids.len() <= 200 && ids.iter().all(|i| crypto::is_id(i)) => {
            st.db
                .call(move |c| {
                    let tx = c.transaction()?;
                    for id in ids {
                        tx.execute(
                            "UPDATE notifications SET read_at = ?1 WHERE id = ?2 AND account_id = ?3 AND read_at IS NULL",
                            params![now, id, s.account_id],
                        )?;
                    }
                    tx.commit()?;
                    Ok(())
                })
                .await?
        }
        _ => return Err(ApiError::BadRequest("invalid_body")),
    }
    Ok(StatusCode::NO_CONTENT)
}

pub async fn clear_notifications(State(st): State<AppState>, Full(s): Full) -> ApiResult<StatusCode> {
    st.db
        .call(move |c| {
            c.execute("DELETE FROM notifications WHERE account_id = ?1", [&s.account_id])?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Friends' visible status. Also open to a paired phone (minimal TekConnect tab).
pub async fn presence(State(st): State<AppState>, PresenceReader(s): PresenceReader) -> ApiResult<Json<Vec<PresenceRes>>> {
    let acc = s.account_id.clone();
    let friends = st
        .db
        .call(move |c| {
            let fr = social::friends_of(c, &acc)?;
            // Blocks already removed the friendship; this keeps the rule explicit.
            let mut out = Vec::with_capacity(fr.len());
            for f in fr {
                if !blocked_either(c, &acc, &f)? {
                    out.push(f);
                }
            }
            Ok(out)
        })
        .await?;
    Ok(Json(
        friends
            .into_iter()
            .map(|f| {
                let (status, activity) = st.presence.state_of(&f);
                PresenceRes { status, activity, account_id: f }
            })
            .collect(),
    ))
}
