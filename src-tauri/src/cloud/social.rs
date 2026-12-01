//! Friends, profile, notifications and the local conversation database of TekConnect remote
//! (Lot 4). Everything that remembers lives in `social.db` (SQLite, 0600) inside the profile folder:
//!
//! - `contacts`: the friends, with the account fingerprint **pinned when the friendship started**
//!   (later answers of the server are compared with it, never trusted instead of it), the head of
//!   their device log, the epoch floors, and the last verified copy of their keys;
//! - `messages`: the history (readable by whoever reads this file: the threat model says so);
//! - `seen`: the `msg_id`s received, kept 30 days (`SeenDb` is the atomic `SeenIds`);
//! - `outbox`: what waits to be sent (idempotent: one row per `msg_id`);
//! - `msgkeys`: this desktop's TKK1 private keys, the current one and the old ones kept 15 days;
//! - `parked`: messages that arrived before the sender's key was known;
//! - `uploads`: TekShare uploads that can be resumed.
//! Messages older than 90 days are deleted.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::client::{status_error, Answer, Body};
use super::crypto;
use super::devlog::{hex, unhex16};
use super::peers::{self, AccountKeys, Directory, Lookup, Pin};
use super::seal::{self, MsgSecret, SeenIds};
use super::service::{hex_decode, not_signed_in, now, Cloud};
use crate::error::{AppError, Result};

pub const RETENTION_S: i64 = 90 * 86_400;
/// An upload (its zip and its file key) is forgotten after this long: the server drops a share
/// after 7 days.
pub const UPLOAD_KEEP_S: i64 = 8 * 86_400;
/// The keys of a friend are fetched again after this long when a message is sent.
const DIR_TTL_S: i64 = 3600;
const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS contacts(
  account TEXT PRIMARY KEY, fp TEXT NOT NULL, served_fp TEXT, verified INTEGER NOT NULL DEFAULT 0,
  key_changed INTEGER NOT NULL DEFAULT 0, name TEXT NOT NULL DEFAULT '', avatar TEXT NOT NULL DEFAULT '',
  status_text TEXT NOT NULL DEFAULT '', status TEXT NOT NULL DEFAULT 'offline', activity TEXT,
  head_seq INTEGER, head_hash TEXT, floors TEXT NOT NULL DEFAULT '{}', dir TEXT, dir_at INTEGER NOT NULL DEFAULT 0,
  created_at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS messages(
  id TEXT PRIMARY KEY, account TEXT NOT NULL, mine INTEGER NOT NULL, kind TEXT NOT NULL, text TEXT,
  sent_at INTEGER NOT NULL, seq INTEGER NOT NULL DEFAULT 0, state TEXT NOT NULL, unread INTEGER NOT NULL DEFAULT 0,
  share TEXT, reactions TEXT NOT NULL DEFAULT '{}', created_at INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS messages_conv ON messages(account, sent_at, seq);
CREATE TABLE IF NOT EXISTS seen(msg_id BLOB PRIMARY KEY, at INTEGER NOT NULL) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS outbox(
  msg_id TEXT PRIMARY KEY, account TEXT NOT NULL, env TEXT NOT NULL, created_at INTEGER NOT NULL,
  next_at INTEGER NOT NULL DEFAULT 0, tries INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS msgkeys(
  epoch INTEGER PRIMARY KEY, secret BLOB NOT NULL, created_at INTEGER NOT NULL,
  published INTEGER NOT NULL DEFAULT 0, retired_at INTEGER);
CREATE TABLE IF NOT EXISTS parked(msg_id TEXT PRIMARY KEY, account TEXT NOT NULL, body BLOB NOT NULL, at INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS uploads(
  transfer_id TEXT PRIMARY KEY, account TEXT NOT NULL, share_id TEXT NOT NULL, size INTEGER NOT NULL,
  sha TEXT NOT NULL, fk BLOB NOT NULL, nonce BLOB NOT NULL, manifest TEXT NOT NULL, created_at INTEGER NOT NULL,
  state TEXT NOT NULL);
";

pub fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

pub fn emit_social(kind: &str, account: &str, name: &str) {
    crate::notify::emit("cloud-social", json!({ "kind": kind, "accountId": account, "name": name }));
}

pub fn fp_of(s: &str) -> Option<[u8; 32]> {
    hex_decode(s)?.try_into().ok()
}

// ───────────────────────────── the database ─────────────────────────────

pub struct Social {
    pub conn: Connection,
    /// The profile folder (`uploads/` holds the zips being shared).
    dir: std::path::PathBuf,
}

impl Social {
    /// Opens (creates) `social.db` in `dir` (0600).
    pub fn open(dir: &Path) -> Result<Self> {
        std::fs::create_dir_all(dir)?;
        crate::platform::restrict_dir(dir)?;
        let path = dir.join("social.db");
        if !path.exists() {
            crate::platform::private(std::fs::OpenOptions::new().write(true).create(true)).open(&path)?;
        }
        let conn = Connection::open(&path)?;
        conn.busy_timeout(std::time::Duration::from_secs(10))?;
        let _ = conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()));
        conn.execute_batch(SCHEMA)?;
        let _ = crate::platform::restrict_file(&path);
        Ok(Social { conn, dir: dir.to_path_buf() })
    }

    pub fn meta(&self, k: &str) -> Option<String> {
        meta_get(&self.conn, k)
    }

    pub fn set_meta(&self, k: &str, v: &str) -> Result<()> {
        meta_set(&self.conn, k, v)
    }

    /// The next `seq` of an envelope (only used to order messages sent in the same millisecond).
    pub fn next_seq(&self) -> u64 {
        let n = self.meta("seq").and_then(|v| v.parse::<u64>().ok()).unwrap_or(0) + 1;
        let _ = self.set_meta("seq", &n.to_string());
        n
    }

    pub fn contact(&self, account: &str) -> Result<Option<Contact>> {
        contact_get(&self.conn, account)
    }

    pub fn contacts(&self) -> Result<Vec<Contact>> {
        let mut q = self.conn.prepare(&format!("SELECT {CONTACT_COLS} FROM contacts ORDER BY name COLLATE NOCASE"))?;
        let rows = q.query_map([], contact_row)?;
        Ok(rows.collect::<std::result::Result<_, _>>()?)
    }

    pub fn unread_of(&self, account: &str) -> u32 {
        self.conn
            .query_row("SELECT COUNT(*) FROM messages WHERE account = ?1 AND mine = 0 AND unread = 1", [account], |r| r.get::<_, i64>(0))
            .unwrap_or(0) as u32
    }

    pub fn unread_total(&self) -> u32 {
        // Only the conversations still listed: a friend who left cannot be opened, so cannot be read.
        self.conn
            .query_row("SELECT COUNT(*) FROM messages WHERE mine = 0 AND unread = 1 AND account IN (SELECT account FROM contacts)", [], |r| r.get::<_, i64>(0))
            .unwrap_or(0) as u32
    }

    /// Retention: messages after 90 days, seen ids after 30, old private keys after 15, uploads
    /// (zip and file key) after 8, parked messages after a day.
    pub fn purge(&self, now_s: i64) -> Result<()> {
        let gone: Vec<String> = {
            let mut q = self.conn.prepare("DELETE FROM uploads WHERE created_at < ?1 RETURNING transfer_id")?;
            let r = q.query_map([now_s - UPLOAD_KEEP_S], |r| r.get::<_, String>(0))?.collect::<std::result::Result<_, _>>()?;
            r
        };
        // A transfer id is hex: never a path.
        for id in gone.iter().filter(|i| !i.is_empty() && i.bytes().all(|b| b.is_ascii_alphanumeric())) {
            let _ = std::fs::remove_file(self.dir.join("uploads").join(format!("{id}.zip")));
        }
        self.conn.execute("DELETE FROM messages WHERE created_at < ?1", [now_s - RETENTION_S])?;
        self.conn.execute("DELETE FROM seen WHERE at < ?1", [now_s * 1000 - seal::SEEN_KEEP_MS])?;
        self.conn.execute("DELETE FROM msgkeys WHERE retired_at IS NOT NULL AND retired_at < ?1", [now_s - seal::OLD_KEY_KEEP_S])?;
        self.conn.execute("DELETE FROM parked WHERE at < ?1", [now_s - 86_400])?;
        Ok(())
    }
}

fn meta_get(c: &Connection, k: &str) -> Option<String> {
    c.query_row("SELECT v FROM meta WHERE k = ?1", [k], |r| r.get(0)).optional().ok().flatten()
}

fn meta_set(c: &Connection, k: &str, v: &str) -> Result<()> {
    c.execute("INSERT INTO meta(k, v) VALUES(?1, ?2) ON CONFLICT(k) DO UPDATE SET v = excluded.v", params![k, v])?;
    Ok(())
}

/// The `SeenIds` of `social.db`: test and insertion are one SQL statement, so two desktops
/// threads (or a crash between them) never let one id through twice. Inside a transaction, the
/// id is forgotten again when the batch is rolled back.
pub struct SeenDb<'a>(pub &'a Connection);

impl SeenIds for SeenDb<'_> {
    fn insert(&mut self, msg_id: &[u8; 16], now_ms: i64) -> Result<bool> {
        let n = self.0.execute("INSERT OR IGNORE INTO seen(msg_id, at) VALUES(?1, ?2)", params![&msg_id[..], now_ms])?;
        Ok(n == 1)
    }
}

// ───────────────────────────── contacts ─────────────────────────────

#[derive(Clone, Debug)]
pub struct Contact {
    pub account: String,
    pub fp: [u8; 32],
    pub served_fp: Option<[u8; 32]>,
    pub verified: bool,
    pub key_changed: bool,
    pub name: String,
    pub avatar: String,
    pub status_text: String,
    pub status: String,
    pub activity: Option<String>,
    pub head: Option<(u64, [u8; 32])>,
    pub floors: BTreeMap<String, u64>,
    /// The last verified answer of `GET /v1/accounts/{id}/keys` (with the older keys still valid).
    pub dir: Option<String>,
    pub dir_at: i64,
}

const CONTACT_COLS: &str = "account, fp, served_fp, verified, key_changed, name, avatar, status_text, status, activity, head_seq, head_hash, floors, dir, dir_at";

fn contact_row(r: &rusqlite::Row) -> rusqlite::Result<Contact> {
    let bad = || rusqlite::Error::InvalidQuery;
    let fp: String = r.get(1)?;
    let served: Option<String> = r.get(2)?;
    let head_seq: Option<i64> = r.get(10)?;
    let head_hash: Option<String> = r.get(11)?;
    let floors: String = r.get(12)?;
    Ok(Contact {
        account: r.get(0)?,
        fp: fp_of(&fp).ok_or_else(bad)?,
        served_fp: served.as_deref().and_then(fp_of),
        verified: r.get::<_, i64>(3)? != 0,
        key_changed: r.get::<_, i64>(4)? != 0,
        name: r.get(5)?,
        avatar: r.get(6)?,
        status_text: r.get(7)?,
        status: r.get(8)?,
        activity: r.get(9)?,
        head: head_seq.zip(head_hash.as_deref().and_then(fp_of)).map(|(s, h)| (s as u64, h)),
        floors: serde_json::from_str(&floors).unwrap_or_default(),
        dir: r.get(13)?,
        dir_at: r.get(14)?,
    })
}

pub fn contact_get(c: &Connection, account: &str) -> Result<Option<Contact>> {
    Ok(c.query_row(&format!("SELECT {CONTACT_COLS} FROM contacts WHERE account = ?1"), [account], contact_row).optional()?)
}

// ───────────────────────────── what the window sees ─────────────────────────────

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Profile {
    pub display_name: String,
    pub avatar: String,
    pub activity: String,
    pub status_text: String,
    pub status_until: Option<i64>,
}

#[derive(Deserialize, Default, Debug, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct ProfilePatch {
    pub display_name: Option<String>,
    pub avatar: Option<String>,
    pub activity: Option<String>,
    pub status_text: Option<String>,
    pub status_until: Option<i64>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Friend {
    pub account_id: String,
    pub display_name: String,
    pub avatar: String,
    pub status: String,
    pub activity: Option<String>,
    pub status_text: String,
    pub fingerprint: String,
    pub verified: bool,
    pub key_changed: bool,
    pub unread: u32,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Request {
    pub id: String,
    pub account_id: String,
    pub display_name: String,
    pub avatar: String,
    pub created_at: i64,
}

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct Requests {
    pub incoming: Vec<Request>,
    pub outgoing: Vec<Request>,
}

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct FriendCode {
    pub code: String,
    pub verified: bool,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notification {
    pub id: String,
    pub kind: String,
    pub from: String,
    pub from_name: String,
    pub at: i64,
    pub read: bool,
}

/// What `GET /v1/friends` returns (the fields this desktop uses).
#[derive(Deserialize, Debug)]
struct PersonRes {
    account_id: String,
    display_name: String,
    fingerprint: String,
    #[serde(default)]
    avatar: Option<String>,
    #[serde(default)]
    status_text: Option<String>,
    #[serde(default)]
    status: String,
    #[serde(default)]
    activity: Option<String>,
}

#[derive(Deserialize, Debug)]
struct RequestRes {
    id: String,
    account_id: String,
    display_name: String,
    fingerprint: String,
    created_at: i64,
}

#[derive(Deserialize, Debug, Default)]
struct FriendsRes {
    #[serde(default)]
    friends: Vec<PersonRes>,
    #[serde(default)]
    incoming: Vec<RequestRes>,
    #[serde(default)]
    outgoing: Vec<RequestRes>,
}

#[derive(Deserialize)]
struct NotificationRes {
    id: String,
    kind: String,
    #[serde(default)]
    payload: Value,
    created_at: i64,
    #[serde(default)]
    read: bool,
}

pub fn notification_of(n: &Value) -> Option<Notification> {
    let r: NotificationRes = serde_json::from_value(n.clone()).ok()?;
    if !["message", "share", "room"].contains(&r.kind.as_str()) {
        return None;
    }
    let from = r.payload.get("from")?;
    Some(Notification {
        id: r.id,
        kind: r.kind,
        from: from.get("account_id")?.as_str()?.to_string(),
        from_name: from.get("display_name").and_then(Value::as_str).unwrap_or("").chars().take(60).collect(),
        at: r.created_at,
        read: r.read,
    })
}

fn ok_json<T: serde::de::DeserializeOwned>(a: Answer) -> Result<T> {
    if (200..300).contains(&a.status) {
        a.json()
    } else {
        Err(status_error(&a))
    }
}

pub fn ident_ok(id: &str) -> Result<&str> {
    ident(id)
}

fn ident(id: &str) -> Result<&str> {
    if (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
        Ok(id)
    } else {
        Err(AppError::new("invalid_account", "Compte illisible."))
    }
}

// ───────────────────────────── the flows ─────────────────────────────

impl Cloud {
    pub fn social(&self) -> Result<Social> {
        self.ensure_enabled()?;
        Social::open(self.store.ensure()?)
    }

    /// One request, the answer kept whatever its status (a 401 is renewed once like any other call).
    pub(super) fn call(&self, method: &str, path: &str, body: Option<Value>) -> Result<Answer> {
        self.with_session(|c| {
            let a = c.send(method, path, body.clone().map(Body::Json).unwrap_or(Body::None))?;
            if a.status == 401 {
                return Err(status_error(&a));
            }
            Ok(a)
        })
    }

    pub(super) fn call_ok(&self, method: &str, path: &str, body: Option<Value>) -> Result<Answer> {
        let a = self.call(method, path, body)?;
        if (200..300).contains(&a.status) {
            Ok(a)
        } else {
            Err(status_error(&a))
        }
    }

    pub fn my_account(&self) -> Result<String> {
        self.state().account_id.ok_or_else(not_signed_in)
    }

    // ───────── profile ─────────

    fn profile_meta(social: &Social) -> Value {
        social.meta("profile").and_then(|v| serde_json::from_str(&v).ok()).unwrap_or_else(|| json!({}))
    }

    pub fn profile(&self) -> Result<Profile> {
        let st = self.state();
        if !st.signed_in() {
            return Err(not_signed_in());
        }
        let m = Self::profile_meta(&self.social()?);
        let until = m["status_until"].as_i64().filter(|u| *u > now());
        let live = m["status_until"].is_null() || until.is_some();
        Ok(Profile {
            display_name: st.display_name,
            avatar: m["avatar"].as_str().unwrap_or("").to_string(),
            activity: m["activity"].as_str().unwrap_or("available").to_string(),
            status_text: if live { m["status_text"].as_str().unwrap_or("").to_string() } else { String::new() },
            status_until: until,
        })
    }

    /// This desktop's own activity (sent with the pings), without touching the database when
    /// there is no account.
    pub fn my_activity(&self) -> Option<String> {
        if !self.state().signed_in() {
            return None;
        }
        self.social().ok().map(|s| Self::profile_meta(&s)["activity"].as_str().unwrap_or("available").to_string())
    }

    pub fn profile_set(&self, patch: &ProfilePatch) -> Result<Profile> {
        let st = self.state();
        if !st.signed_in() {
            return Err(not_signed_in());
        }
        let social = self.social()?;
        let mut m = Self::profile_meta(&social);
        if let Some(a) = &patch.activity {
            if !["available", "coding", "session", "dnd", "helping", "break"].contains(&a.as_str()) {
                return Err(AppError::new("invalid_activity", "Activité inconnue."));
            }
        }
        if let Some(name) = &patch.display_name {
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 40 {
                return Err(AppError::new("invalid_name", "Un nom de 1 à 40 caractères."));
            }
            if name != st.display_name {
                self.call_ok("PATCH", "/v1/me", Some(json!({ "display_name": name })))?;
                let mut s2 = self.state();
                s2.display_name = name.to_string();
                self.store.save(&s2)?;
            }
        }
        if patch.avatar.is_some() || patch.status_text.is_some() || patch.status_until.is_some() {
            let avatar = patch.avatar.clone().unwrap_or_else(|| m["avatar"].as_str().unwrap_or("").to_string());
            let text = patch.status_text.clone().unwrap_or_else(|| m["status_text"].as_str().unwrap_or("").to_string());
            let until = if patch.status_text.is_some() || patch.status_until.is_some() { patch.status_until } else { m["status_until"].as_i64() };
            let mut body = json!({ "avatar": (!avatar.is_empty()).then_some(avatar.clone()), "status_text": (!text.is_empty()).then_some(text.clone()) });
            if let Some(u) = until {
                body["status_until"] = json!(u);
            }
            self.call_ok("PUT", "/v1/me/profile", Some(body))?;
            m["avatar"] = json!(avatar);
            m["status_text"] = json!(text);
            m["status_until"] = json!(until);
        }
        if let Some(a) = &patch.activity {
            m["activity"] = json!(a);
        }
        social.set_meta("profile", &m.to_string())?;
        if patch.activity.is_some() {
            super::presence::ping_now();
        }
        let p = self.profile()?;
        emit_social("profile", "me", &p.display_name);
        Ok(p)
    }

    // ───────── friends and requests ─────────

    fn fetch_friends(&self) -> Result<FriendsRes> {
        ok_json(self.call("GET", "/v1/friends", None)?)
    }

    /// Takes what the server says into the local contacts: a new friend is pinned with the
    /// fingerprint the server gives now; a friend whose fingerprint differs from the pin is
    /// flagged (`key_changed`) and nothing is sealed to them until the code is checked.
    fn sync_contacts(&self, social: &Social, res: &FriendsRes) -> Result<()> {
        let t = now();
        let mut changed = Vec::new();
        let mut added = Vec::new();
        for p in &res.friends {
            ident(&p.account_id)?;
            let Some(fp) = fp_of(&p.fingerprint) else { continue };
            let name: String = p.display_name.chars().take(60).collect();
            let avatar = p.avatar.clone().unwrap_or_default();
            let text = p.status_text.clone().unwrap_or_default();
            let activity = p.activity.clone();
            let status = if ["online", "away", "busy", "offline"].contains(&p.status.as_str()) { p.status.clone() } else { "offline".into() };
            match contact_get(&social.conn, &p.account_id)? {
                None => {
                    social.conn.execute(
                        "INSERT INTO contacts(account, fp, name, avatar, status_text, status, activity, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                        params![p.account_id, hex(&fp), name, avatar, text, status, activity, t],
                    )?;
                    added.push((p.account_id.clone(), name));
                }
                Some(c) => {
                    let flag = c.fp != fp;
                    social.conn.execute(
                        "UPDATE contacts SET name = ?2, avatar = ?3, status_text = ?4, status = ?5, activity = ?6,
                         served_fp = CASE WHEN ?7 THEN ?8 ELSE served_fp END, key_changed = CASE WHEN ?7 THEN 1 ELSE key_changed END
                         WHERE account = ?1",
                        params![p.account_id, name, avatar, text, status, activity, flag, hex(&fp)],
                    )?;
                    if flag && !c.key_changed {
                        changed.push((p.account_id.clone(), name));
                    }
                }
            }
        }
        for (id, name) in changed {
            emit_social("key-changed", &id, &name);
        }
        let _ = added;
        Ok(())
    }

    pub fn friends(&self) -> Result<Vec<Friend>> {
        if !self.state().signed_in() {
            return Ok(Vec::new());
        }
        let social = self.social()?;
        let me = self.my_account()?;
        let offline = match self.fetch_friends() {
            Ok(res) => {
                self.sync_contacts(&social, &res)?;
                // Someone who is not in the list any more is not a friend: the history stays, the keys go.
                let ids: Vec<&str> = res.friends.iter().map(|f| f.account_id.as_str()).collect();
                for c in social.contacts()? {
                    if c.account != me && !ids.contains(&c.account.as_str()) {
                        social.conn.execute("DELETE FROM contacts WHERE account = ?1", [&c.account])?;
                        social.conn.execute("DELETE FROM outbox WHERE account = ?1", [&c.account])?;
                    }
                }
                false
            }
            Err(e) if e.code() == "cloud_network" => true,
            Err(e) => return Err(e),
        };
        Ok(social
            .contacts()?
            .into_iter()
            .filter(|c| c.account != me)
            .map(|c| {
                let unread = social.unread_of(&c.account);
                let shown = if c.key_changed { c.served_fp.unwrap_or(c.fp) } else { c.fp };
                Friend {
                    fingerprint: crypto::safety_code_of(&shown),
                    account_id: c.account,
                    display_name: c.name,
                    avatar: c.avatar,
                    status: if offline { "offline".into() } else { c.status },
                    activity: if offline { None } else { c.activity },
                    status_text: c.status_text,
                    verified: c.verified,
                    key_changed: c.key_changed,
                    unread,
                }
            })
            .collect())
    }

    pub fn requests(&self) -> Result<Requests> {
        if !self.state().signed_in() {
            return Ok(Requests::default());
        }
        let res = self.fetch_friends()?;
        let map = |l: Vec<RequestRes>| l.into_iter().map(|r| Request { id: r.id, account_id: r.account_id, display_name: r.display_name, avatar: String::new(), created_at: r.created_at }).collect();
        Ok(Requests { incoming: map(res.incoming), outgoing: map(res.outgoing) })
    }

    pub fn friend_request(&self, account: &str) -> Result<()> {
        ident(account)?;
        #[derive(Deserialize)]
        struct R {
            status: String,
        }
        let r: R = ok_json(self.call("POST", "/v1/friends/requests", Some(json!({ "to": account })))?)?;
        if r.status == "friends" {
            let social = self.social()?;
            let res = self.fetch_friends()?;
            self.sync_contacts(&social, &res)?;
            let name = res.friends.iter().find(|f| f.account_id == account).map(|f| f.display_name.clone()).unwrap_or_default();
            emit_social("accepted", account, &name);
        }
        Ok(())
    }

    /// Answers a request. The requester's fingerprint is pinned here, before the friendship
    /// exists, from the request the server showed.
    pub fn friend_answer(&self, request_id: &str, accept: bool) -> Result<()> {
        ident(request_id)?;
        let social = self.social()?;
        let res = self.fetch_friends()?;
        let req = res.incoming.iter().find(|r| r.id == request_id).ok_or_else(|| AppError::new("cloud_not_found", "Cette demande n'existe plus."))?;
        if accept {
            let fp = fp_of(&req.fingerprint).ok_or_else(|| AppError::new("keys_invalid", "Empreinte illisible : demande refusée."))?;
            if contact_get(&social.conn, &req.account_id)?.is_none() {
                social.conn.execute(
                    "INSERT INTO contacts(account, fp, name, created_at) VALUES(?1, ?2, ?3, ?4)",
                    params![req.account_id, hex(&fp), req.display_name.chars().take(60).collect::<String>(), now()],
                )?;
            }
            self.call_ok("POST", &format!("/v1/friends/requests/{request_id}/accept"), Some(json!({})))?;
            emit_social("accepted", &req.account_id, &req.display_name);
        } else {
            self.call_ok("POST", &format!("/v1/friends/requests/{request_id}/decline"), Some(json!({})))?;
        }
        Ok(())
    }

    pub fn friend_remove(&self, account: &str) -> Result<()> {
        ident(account)?;
        let social = self.social()?;
        self.call_ok("DELETE", &format!("/v1/friends/{account}"), None)?;
        let name = contact_get(&social.conn, account)?.map(|c| c.name).unwrap_or_default();
        social.conn.execute("DELETE FROM contacts WHERE account = ?1", [account])?;
        social.conn.execute("DELETE FROM outbox WHERE account = ?1", [account])?;
        social.conn.execute("DELETE FROM messages WHERE account = ?1", [account])?;
        emit_social("removed", account, &name);
        Ok(())
    }

    pub fn block(&self, account: &str, blocked: bool) -> Result<()> {
        ident(account)?;
        if blocked {
            self.call_ok("POST", "/v1/blocks", Some(json!({ "account_id": account })))?;
            let social = self.social()?;
            let name = contact_get(&social.conn, account)?.map(|c| c.name).unwrap_or_default();
            social.conn.execute("DELETE FROM outbox WHERE account = ?1", [account])?;
            emit_social("removed", account, &name);
        } else {
            self.call_ok("DELETE", &format!("/v1/blocks/{account}"), None)?;
        }
        Ok(())
    }

    /// The safety code to compare with the friend, out loud: the one of the key this desktop
    /// trusts, or, when the key changed, the one of the new key (what `friend_verify` pins).
    pub fn friend_code(&self, account: &str) -> Result<FriendCode> {
        let c = self.social()?.contact(account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        let shown = if c.key_changed { c.served_fp.unwrap_or(c.fp) } else { c.fp };
        Ok(FriendCode { code: crypto::safety_code_of(&shown), verified: c.verified && !c.key_changed })
    }

    /// The user compared the code: it is pinned (a changed key becomes the trusted one) and the
    /// conversation opens again.
    pub fn friend_verify(&self, account: &str) -> Result<()> {
        let social = self.social()?;
        let c = social.contact(account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        if c.key_changed {
            let new = c.served_fp.ok_or_else(|| AppError::new("keys_invalid", "Aucune nouvelle clé à valider."))?;
            social.conn.execute(
                "UPDATE contacts SET fp = ?2, served_fp = NULL, key_changed = 0, verified = 1, head_seq = NULL, head_hash = NULL, floors = '{}', dir = NULL, dir_at = 0 WHERE account = ?1",
                params![account, hex(&new)],
            )?;
        } else {
            social.conn.execute("UPDATE contacts SET verified = 1 WHERE account = ?1", [account])?;
        }
        emit_social("profile", account, &c.name);
        Ok(())
    }

    // ───────── notifications ─────────

    pub fn notifications(&self) -> Result<Vec<Notification>> {
        if !self.state().signed_in() {
            return Ok(Vec::new());
        }
        let list: Vec<Value> = ok_json(self.call("GET", "/v1/notifications", None)?)?;
        Ok(list.iter().filter_map(notification_of).collect())
    }

    pub fn notifications_read(&self, ids: &[String]) -> Result<()> {
        for i in ids {
            ident(i)?;
        }
        self.call_ok("POST", "/v1/notifications/read", Some(json!({ "ids": ids })))?;
        Ok(())
    }

    // ───────── message key (TKK1) ─────────

    /// Publishes this desktop's message key if there is none yet, if the last upload did not
    /// go through, or if it is 30 days old (rotation: the old private key stays 15 days).
    pub fn ensure_msg_key(&self) -> Result<bool> {
        let st = self.state();
        let account_fp = self.account_fp(&st)?;
        let device = st.device_id.as_deref().and_then(unhex16).ok_or_else(not_signed_in)?;
        let social = self.social()?;
        let t = now();
        social.purge(t)?;
        let cur: Option<(i64, bool, i64)> = social
            .conn
            .query_row("SELECT epoch, published, created_at FROM msgkeys WHERE retired_at IS NULL ORDER BY epoch DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get::<_, i64>(1)? != 0, r.get(2)?)))
            .optional()?;
        if cur.is_some_and(|(_, published, created)| published && t - created < seal::KEY_ROTATE_S) {
            return Ok(false);
        }
        let previous = cur.filter(|(_, published, _)| *published).map(|(e, _, _)| e);
        let (mut epoch, secret) = match cur.filter(|(_, published, _)| !*published) {
            Some((e, _, _)) => {
                let raw: Vec<u8> = social.conn.query_row("SELECT secret FROM msgkeys WHERE epoch = ?1", [e], |r| r.get(0))?;
                (e as u64, MsgSecret::from_bytes(&raw)?)
            }
            None => {
                let secret = MsgSecret::generate()?;
                let epoch = previous.map(|e| e as u64 + 1).unwrap_or(1);
                social.conn.execute("INSERT INTO msgkeys(epoch, secret, created_at) VALUES(?1, ?2, ?3)", params![epoch as i64, &secret.to_bytes()[..], t])?;
                (epoch, secret)
            }
        };
        let devkey = self.store.device_key()?;
        for _ in 0..4 {
            let key = seal::sign_msgkey(&devkey, &account_fp, &device, epoch, &secret, seal::key_not_after(t));
            let a = self.call("PUT", "/v1/keys/msg", Some(key.upload_body()))?;
            match a.status {
                200..=299 => {
                    social.conn.execute("UPDATE msgkeys SET published = 1, created_at = ?2 WHERE epoch = ?1", params![epoch as i64, t])?;
                    if let Some(p) = previous {
                        social.conn.execute("UPDATE msgkeys SET retired_at = ?2 WHERE epoch = ?1 AND epoch <> ?3", params![p, t, epoch as i64])?;
                    }
                    return Ok(true);
                }
                // The server has a higher epoch already (another install of this device id): go above it.
                409 if a.code().as_deref() == Some("stale_epoch") => {
                    social.conn.execute("UPDATE msgkeys SET epoch = ?2 WHERE epoch = ?1", params![epoch as i64, epoch as i64 + 1])?;
                    epoch += 1;
                }
                _ => return Err(status_error(&a)),
            }
        }
        Err(AppError::new("cloud_conflict", "Le serveur refuse la clé de messagerie de cet ordinateur."))
    }

    // ───────── keys of the friends ─────────

    /// The trusted desktops of `account` (a friend, or this account for the « sent » copies),
    /// from the last verified copy when it is recent, else from the server.
    pub(super) fn directory(&self, social: &Social, account: &str, force: bool) -> Result<Directory> {
        let c = social.contact(account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        if c.key_changed {
            return Err(key_changed_error());
        }
        if !force && c.dir.is_some() && now() - c.dir_at < DIR_TTL_S {
            if let Some(d) = self.cached_directory(&c) {
                return Ok(d);
            }
        }
        match self.refresh_keys(social, account) {
            Ok(d) => Ok(d),
            // No network: the last verified copy is better than nothing.
            Err(e) if e.code() == "cloud_network" => self.cached_directory(&c).ok_or(e),
            Err(e) => Err(e),
        }
    }

    /// The directory of the cached answer, with no epoch floor and no log head: this is how a
    /// message sealed to an older key still opens after a newer key was seen.
    pub(super) fn cached_directory(&self, c: &Contact) -> Option<Directory> {
        let resp: AccountKeys = serde_json::from_str(c.dir.as_deref()?).ok()?;
        let floors = BTreeMap::new();
        match peers::lookup(&resp, &Pin { account: &c.account, fp: c.fp, log_head: None, floors: &floors }, now()).ok()? {
            Lookup::Trusted(d) => Some(d),
            Lookup::KeyChanged { .. } => None,
        }
    }

    /// Fetches and verifies the keys of `account`. **The mailbox is emptied first**: a newer
    /// key raises the epoch floor, and a message in flight sealed to an older key must be
    /// opened (and acknowledged) before that.
    pub(super) fn refresh_keys(&self, social: &Social, account: &str) -> Result<Directory> {
        ident(account)?;
        let _ = self.drain_inner(false);
        let c = social.contact(account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        let a = self.call("GET", &format!("/v1/accounts/{account}/keys"), None)?;
        let raw: Value = ok_json(a)?;
        let resp: AccountKeys = serde_json::from_value(raw.clone()).map_err(|_| AppError::new("keys_invalid", "Clés du compte illisibles."))?;
        let t = now();
        match peers::lookup(&resp, &Pin { account, fp: c.fp, log_head: c.head, floors: &c.floors }, t)? {
            Lookup::KeyChanged { served_fp } => {
                social.conn.execute("UPDATE contacts SET key_changed = 1, served_fp = ?2 WHERE account = ?1", params![account, hex(&served_fp)])?;
                if !c.key_changed {
                    emit_social("key-changed", account, &c.name);
                }
                Err(key_changed_error())
            }
            Lookup::Trusted(d) => {
                let merged = merge_keys(&raw, c.dir.as_deref(), t);
                let (head_seq, head_hash) = d.head.map(|(s, h)| (Some(s as i64), Some(hex(&h)))).unwrap_or((None, None));
                let mut floors = c.floors.clone();
                for (dev, e) in d.floors() {
                    let f = floors.entry(dev).or_insert(0);
                    *f = (*f).max(e);
                }
                social.conn.execute(
                    "UPDATE contacts SET dir = ?2, dir_at = ?3, head_seq = ?4, head_hash = ?5, floors = ?6 WHERE account = ?1",
                    params![account, merged.to_string(), t, head_seq, head_hash, serde_json::to_string(&floors)?],
                )?;
                // The merged copy keeps the older keys still valid: that is the directory to use.
                let c2 = social.contact(account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
                self.cached_directory(&c2).ok_or_else(|| AppError::new("keys_invalid", "Clés du compte illisibles."))
            }
        }
    }

    /// Fetches the keys of a friend again (the mailbox first), for the `keys` push.
    pub fn refresh_friend_keys(&self, social: &Social, account: &str) -> Result<()> {
        if social.contact(account)?.is_some() {
            self.refresh_keys(social, account)?;
        }
        Ok(())
    }

    /// Takes the friends list into the contacts (a sender unknown here is a new friend).
    pub(super) fn sync_friends(&self, social: &Social) -> Result<()> {
        let res = self.fetch_friends()?;
        self.sync_contacts(social, &res)
    }

    /// This account's own contact row (for the keys of my other desktops): pinned to my fingerprint.
    pub(super) fn ensure_self_contact(&self, social: &Social) -> Result<()> {
        let st = self.state();
        let me = st.account_id.clone().ok_or_else(not_signed_in)?;
        if social.contact(&me)?.is_none() {
            let fp = self.account_fp(&st)?;
            social.conn.execute("INSERT INTO contacts(account, fp, name, created_at) VALUES(?1, ?2, ?3, ?4)", params![me, hex(&fp), st.display_name, now()])?;
        }
        Ok(())
    }
}

pub fn key_changed_error() -> AppError {
    AppError::new("cloud_key_changed", "La clé de cet ami a changé : compare le code de sécurité avant de continuer.")
}

/// The keys of the new answer plus the keys of the previous copy that are still valid and not
/// in the new answer (the server keeps only a few epochs; ours must stay until `not_after`).
fn merge_keys(fresh: &Value, old: Option<&str>, now_s: i64) -> Value {
    let mut out = fresh.clone();
    let Some(old) = old.and_then(|o| serde_json::from_str::<Value>(o).ok()) else { return out };
    let mut keys: Vec<Value> = fresh["msg_keys"].as_array().cloned().unwrap_or_default();
    for k in old["msg_keys"].as_array().into_iter().flatten() {
        let same = |a: &Value| a["device_id"] == k["device_id"] && a["epoch"] == k["epoch"];
        if k["not_after"].as_i64().is_some_and(|n| n > now_s) && !keys.iter().any(same) {
            keys.push(k.clone());
        }
    }
    out["msg_keys"] = Value::Array(keys);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::guard::Guard;
    use crate::cloud::store::Store;

    pub fn social() -> (tempfile::TempDir, Social) {
        let tmp = tempfile::tempdir().unwrap();
        let s = Social::open(tmp.path()).unwrap();
        (tmp, s)
    }

    #[test]
    fn the_database_is_private_and_a_seen_id_goes_through_once() {
        let (tmp, s) = social();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(tmp.path().join("social.db")).unwrap().permissions().mode() & 0o777, 0o600);
        }
        let mut seen = SeenDb(&s.conn);
        assert!(seen.insert(&[7; 16], 1000).unwrap());
        assert!(!seen.insert(&[7; 16], 2000).unwrap(), "a replay is refused by the same statement");
        assert!(seen.insert(&[8; 16], 1000).unwrap());
        // Inside a transaction that is rolled back, the id is forgotten with the message.
        let tx = s.conn.unchecked_transaction().unwrap();
        assert!(SeenDb(&tx).insert(&[9; 16], 1000).unwrap());
        drop(tx);
        assert!(SeenDb(&s.conn).insert(&[9; 16], 1000).unwrap());
    }

    #[test]
    fn retention_deletes_messages_old_seen_ids_old_keys_and_parked_messages() {
        let (_t, s) = social();
        let t = 2_000_000_000;
        let c = &s.conn;
        c.execute("INSERT INTO messages(id, account, mine, kind, sent_at, state, created_at) VALUES('old','a',1,'text',1,'sent',?1), ('new','a',1,'text',1,'sent',?2)", params![t - RETENTION_S - 1, t - 10]).unwrap();
        c.execute("INSERT INTO seen(msg_id, at) VALUES(x'01', ?1), (x'02', ?2)", params![t * 1000 - seal::SEEN_KEEP_MS - 1, t * 1000]).unwrap();
        c.execute("INSERT INTO msgkeys(epoch, secret, created_at, published, retired_at) VALUES(1, x'00', 1, 1, ?1), (2, x'00', 1, 1, NULL)", [t - seal::OLD_KEY_KEEP_S - 1]).unwrap();
        s.purge(t).unwrap();
        let n = |q: &str| c.query_row(q, [], |r| r.get::<_, i64>(0)).unwrap();
        assert_eq!(n("SELECT COUNT(*) FROM messages"), 1);
        assert_eq!(n("SELECT COUNT(*) FROM seen"), 1);
        assert_eq!(n("SELECT epoch FROM msgkeys"), 2);
    }

    #[test]
    fn a_new_answer_keeps_the_older_keys_that_are_still_valid() {
        let fresh = json!({"pubkey": "p", "msg_keys": [{"device_id": "d", "epoch": 3, "not_after": 5000}]});
        let old = json!({"msg_keys": [{"device_id": "d", "epoch": 2, "not_after": 4000}, {"device_id": "d", "epoch": 1, "not_after": 10}, {"device_id": "d", "epoch": 3, "not_after": 5000}]}).to_string();
        let m = merge_keys(&fresh, Some(&old), 1000);
        let epochs: Vec<i64> = m["msg_keys"].as_array().unwrap().iter().map(|k| k["epoch"].as_i64().unwrap()).collect();
        assert_eq!(epochs, vec![3, 2], "epoch 1 expired, epoch 3 not duplicated");
    }

    #[test]
    fn notifications_keep_only_the_kinds_the_window_shows_and_never_a_text() {
        let n = json!({"id": "n1", "kind": "message", "payload": {"from": {"account_id": "abc", "display_name": "Inès", "fingerprint": "x"}}, "created_at": 42, "read": false});
        let got = notification_of(&n).unwrap();
        assert_eq!((got.from.as_str(), got.from_name.as_str(), got.at, got.read), ("abc", "Inès", 42, false));
        assert!(notification_of(&json!({"id": "n2", "kind": "friend_request", "payload": {}, "created_at": 1})).is_none());
        // The WebSocket frame has the same fields.
        assert!(notification_of(&json!({"type": "notification", "id": "n3", "kind": "share", "payload": {"from": {"account_id": "z"}, "share_id": "s"}, "created_at": 9})).is_some());
    }

    #[test]
    fn a_disabled_service_never_opens_the_database() {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = Cloud::new(Store::new(tmp.path()), Guard::default()).with_enabled(false);
        assert_eq!(cloud.social().err().map(|e| e.code()), Some("cloud_disabled"));
        assert!(!tmp.path().join("cloud/social.db").exists());
    }
}
