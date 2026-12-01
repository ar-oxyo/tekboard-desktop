//! Relation helpers shared by the routes: friendship, blocking, notifications and
//! presence fan-out. Every query is scoped to the accounts involved.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::{json, Value};

use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::presence::{Activity, Status};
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
    presence_msg_with(account, status, None)
}

pub fn presence_msg_with(account: &str, status: Status, activity: Option<Activity>) -> String {
    json!({ "type": "presence", "account_id": account, "status": status, "activity": activity }).to_string()
}

/// Sends the account's visible status and activity to each friend that is connected.
pub async fn broadcast_presence(st: &AppState, account: &str) {
    let acc = account.to_string();
    let Ok(friends) = st.db.call(move |c| visible_friends(c, &acc)).await else { return };
    let (status, activity) = st.presence.state_of(account);
    let msg = presence_msg_with(account, status, activity);
    for f in friends {
        st.presence.send(&f, &msg);
    }
}

/// True when `b` is a friend of `a` and neither blocked the other: the only accounts that
/// see a profile, an activity or message keys, and that may be written to.
pub fn visible_friend(c: &Connection, a: &str, b: &str) -> ApiResult<bool> {
    Ok(a != b && are_friends(c, a, b)? && !blocked_either(c, a, b)?)
}

/// Friends of `a` that neither blocked nor were blocked by `a`.
pub fn visible_friends(c: &Connection, a: &str) -> ApiResult<Vec<String>> {
    let mut out = Vec::new();
    for f in friends_of(c, a)? {
        if !blocked_either(c, a, &f)? {
            out.push(f);
        }
    }
    Ok(out)
}

/// Avatar descriptor and status text of an account. A status text past its end date is
/// not shown (the purge-free way: it is filtered when read).
pub struct Profile {
    pub display_name: String,
    pub avatar: Option<String>,
    pub status_text: Option<String>,
    pub status_until: Option<i64>,
}

pub fn profile_of(c: &Connection, id: &str, now: i64) -> ApiResult<Profile> {
    let (display_name, avatar, text, until): (String, Option<String>, Option<String>, Option<i64>) = c.query_row(
        "SELECT display_name, avatar, status_text, status_until FROM accounts WHERE id = ?1",
        [id],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
    )?;
    let live = until.is_none_or(|u| u > now);
    let (status_text, status_until) = if live { (text, until) } else { (None, None) };
    Ok(Profile { display_name, avatar, status_text, status_until })
}

/// `{type: profile, account_id, display_name, avatar, status_text, status_until}`.
pub fn profile_msg(c: &Connection, id: &str, now: i64) -> ApiResult<String> {
    let p = profile_of(c, id, now)?;
    Ok(json!({
        "type": "profile",
        "account_id": id,
        "display_name": p.display_name,
        "avatar": p.avatar,
        "status_text": p.status_text,
        "status_until": p.status_until,
    })
    .to_string())
}

/// Sends `msg` to the account's own connections and to its visible friends.
pub async fn broadcast_to_circle(st: &AppState, account: &str, msg: String) {
    let acc = account.to_string();
    let Ok(friends) = st.db.call(move |c| visible_friends(c, &acc)).await else { return };
    st.presence.send(account, &msg);
    for f in friends {
        st.presence.send(&f, &msg);
    }
}

/// `{type: keys, account_id}`: the account's message keys changed, fetch them again.
pub fn keys_msg(account: &str) -> String {
    json!({ "type": "keys", "account_id": account }).to_string()
}

/// A `message` notification, one unread per sender: a new message from someone whose
/// previous notification is still unread only moves that one forward. The payload is
/// built here from the sender's card; nothing of the message is in it.
/// Returns the push for a new notification, `None` when an unread one was reused.
pub fn notify_message(c: &Connection, to: &str, from: &str, now: i64) -> ApiResult<Option<String>> {
    let n = c.execute(
        "UPDATE notifications SET created_at = ?1
         WHERE account_id = ?2 AND kind = 'message' AND read_at IS NULL
           AND json_extract(payload, '$.from.account_id') = ?3",
        params![now, to, from],
    )?;
    if n > 0 {
        return Ok(None);
    }
    Ok(Some(notify(c, to, "message", json!({ "from": person_json(c, from)? }), now)?))
}

/// Cuts everything between two accounts that a friendship allowed: the mailbox between
/// them, their shares (chunks go by cascade), the memberships of each in the other's
/// rooms and the notifications about them. Called when a friend is removed or blocked,
/// inside the caller's transaction. Returns the room memberships removed, whose live
/// connections the caller then closes (`rooms::Hub::kick_member`).
pub fn sever(c: &Connection, a: &str, b: &str) -> ApiResult<Vec<(String, String)>> {
    c.execute(
        "DELETE FROM mailbox WHERE (to_account = ?1 AND from_account = ?2) OR (to_account = ?2 AND from_account = ?1)",
        [a, b],
    )?;
    c.execute("DELETE FROM shares WHERE (from_account = ?1 AND to_account = ?2) OR (from_account = ?2 AND to_account = ?1)", [a, b])?;
    let mut q = c.prepare(
        "SELECT m.room_id, m.account_id FROM room_members m JOIN rooms r ON r.id = m.room_id
         WHERE (r.owner = ?1 AND m.account_id = ?2) OR (r.owner = ?2 AND m.account_id = ?1)",
    )?;
    let gone = q.query_map([a, b], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?.collect::<Result<Vec<_>, _>>()?;
    for (room, acc) in &gone {
        c.execute("DELETE FROM room_members WHERE room_id = ?1 AND account_id = ?2", [room, acc])?;
    }
    c.execute(
        "DELETE FROM notifications WHERE kind IN ('message', 'share', 'room')
           AND ((account_id = ?1 AND instr(payload, ?2) > 0) OR (account_id = ?2 AND instr(payload, ?1) > 0))",
        [a, b],
    )?;
    Ok(gone)
}

/// Pushes queued messages (notifications) after the transaction committed.
pub fn push_all(st: &AppState, msgs: Vec<(String, String)>) {
    for (to, msg) in msgs {
        st.presence.send(&to, &msg);
    }
}
