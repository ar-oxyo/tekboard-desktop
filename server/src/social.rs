//! Relation helpers shared by the routes: friendship, blocking, notifications and
//! presence fan-out. Every query is scoped to the accounts involved.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::presence::Status;
use crate::AppState;

pub const MAX_FRIENDS: i64 = 500;
pub const MAX_PENDING_OUT: i64 = 50;
pub const MAX_NOTIFICATIONS: i64 = 200;

pub fn ordered<'a>(a: &'a str, b: &'a str) -> (&'a str, &'a str) {
    if a < b {
        (a, b)
    } else {
        (b, a)
    }
}

pub fn account_exists(c: &Connection, id: &str) -> ApiResult<bool> {
    Ok(c.query_row("SELECT 1 FROM accounts WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some())
}

pub fn are_friends(c: &Connection, a: &str, b: &str) -> ApiResult<bool> {
    let (x, y) = ordered(a, b);
    Ok(c.query_row("SELECT 1 FROM friendships WHERE a = ?1 AND b = ?2", [x, y], |_| Ok(())).optional()?.is_some())
}

/// True when `blocker` blocked `blocked`.
pub fn has_blocked(c: &Connection, blocker: &str, blocked: &str) -> ApiResult<bool> {
    Ok(c
        .query_row("SELECT 1 FROM blocks WHERE blocker = ?1 AND blocked = ?2", [blocker, blocked], |_| Ok(()))
        .optional()?
        .is_some())
}

pub fn blocked_either(c: &Connection, a: &str, b: &str) -> ApiResult<bool> {
    Ok(has_blocked(c, a, b)? || has_blocked(c, b, a)?)
}

pub fn friend_count(c: &Connection, a: &str) -> ApiResult<i64> {
    Ok(c.query_row("SELECT COUNT(*) FROM friendships WHERE a = ?1 OR b = ?1", [a], |r| r.get(0))?)
}

/// Creates the friendship and removes pending requests in both directions.
pub fn befriend(c: &Connection, a: &str, b: &str, now: i64) -> ApiResult<()> {
    if friend_count(c, a)? >= MAX_FRIENDS || friend_count(c, b)? >= MAX_FRIENDS {
        return Err(ApiError::Conflict("too_many_friends"));
    }
    let (x, y) = ordered(a, b);
    c.execute("INSERT OR IGNORE INTO friendships (a, b, created_at) VALUES (?1, ?2, ?3)", params![x, y, now])?;
    c.execute(
        "DELETE FROM friend_requests WHERE (from_account = ?1 AND to_account = ?2) OR (from_account = ?2 AND to_account = ?1)",
        [a, b],
    )?;
    Ok(())
}

pub fn friends_of(c: &Connection, a: &str) -> ApiResult<Vec<String>> {
    let mut st = c.prepare("SELECT CASE WHEN a = ?1 THEN b ELSE a END FROM friendships WHERE a = ?1 OR b = ?1")?;
    let rows = st.query_map([a], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// Public card of an account: display name and key fingerprint.
pub fn card(c: &Connection, id: &str) -> ApiResult<(String, String)> {
    let (name, pk): (String, Vec<u8>) =
        c.query_row("SELECT display_name, pubkey FROM accounts WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?)))?;
    Ok((name, crypto::fingerprint(&pk)))
}

/// Stores a notification (server-built payload) and keeps the newest ones only.
/// Returns the message to push to open connections.
pub fn notify(c: &Connection, account: &str, kind: &str, payload: Value, now: i64) -> ApiResult<String> {
    let id = crypto::new_id();
    c.execute(
        "INSERT INTO notifications (id, account_id, kind, payload, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
        params![id, account, kind, payload.to_string(), now],
    )?;
    c.execute(
        "DELETE FROM notifications WHERE account_id = ?1 AND id NOT IN
         (SELECT id FROM notifications WHERE account_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT ?2)",
        params![account, MAX_NOTIFICATIONS],
    )?;
    Ok(json!({ "type": "notification", "id": id, "kind": kind, "payload": payload, "created_at": now }).to_string())
}

pub fn person_json(c: &Connection, id: &str) -> ApiResult<Value> {
    let (name, fp) = card(c, id)?;
    Ok(json!({ "account_id": id, "display_name": name, "fingerprint": fp }))
}

pub fn presence_msg(account: &str, status: Status) -> String {
    json!({ "type": "presence", "account_id": account, "status": status }).to_string()
}

/// Sends the account's visible status to each friend that is connected.
pub async fn broadcast_presence(st: &AppState, account: &str) {
    let acc = account.to_string();
    let Ok(friends) = st.db.call(move |c| friends_of(c, &acc)).await else { return };
    let msg = presence_msg(account, st.presence.status_of(account));
    for f in friends {
        st.presence.send(&f, &msg);
    }
}

/// Pushes queued messages (notifications) after the transaction committed.
pub fn push_all(st: &AppState, msgs: Vec<(String, String)>) {
    for (to, msg) in msgs {
        st.presence.send(&to, &msg);
    }
}
