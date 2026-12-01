//! Messages between friends, through the server's mailbox (Lot 4).
//!
//! **Sending**: a message is written to `social.db` and to the outbox (one row per `msg_id`, so
//! writing it twice or sending it twice changes nothing: the server also answers 200 for a
//! `msg_id` it already has). The envelope is sealed at send time, once per trusted desktop of the
//! friend and once per other desktop of mine (the « sent » copy), then `POST /v1/messages`.
//! A `409 stale_key` (or `400 invalid_device`) means a key moved: the keys are fetched again and
//! the message is sealed again, once. A `429` waits. A friend whose key changed gets nothing
//! until `cloud_friend_verify`. A message the server keeps refusing waits without holding the
//! others back and fails after `OUTBOX_MAX_TRIES`; any message fails after `OUTBOX_MAX_AGE_S`
//! (7 days: the friend would refuse it after 15). `failed` is shown as « Non envoyé ».
//!
//! **Receiving**: `GET /v1/mailbox?after=` until it is empty. One page is one SQLite
//! transaction: the message is opened (`seal::open_message`, whose replay check is the atomic
//! `SeenDb`), written, the cursor moved, and only after the `COMMIT` is the page acknowledged
//! (`POST /v1/mailbox/ack`). A crash before the commit rolls the seen ids back with the messages,
//! so nothing is lost; a crash after it costs nothing either (the replay is refused). Receipts
//! (`delivered`, then `read`) go back through the outbox.
//!
//! **Keys of a friend**: refreshing them raises the epoch floor, so `refresh_keys` always empties
//! the mailbox first. A message whose sender key is not known yet is parked (in the same
//! transaction, before the acknowledgement), the keys are fetched, and the parked messages are
//! opened once more.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::sync::Mutex;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::client::status_error;
use super::devlog::{hex, unhex16};
use super::peers;
use super::seal::{self, Envelope, Identity, Kind, MsgSecret, Received, ReceiptState};
use super::service::{not_signed_in, now, Cloud};
use super::social::{contact_get, ident_ok, key_changed_error, now_ms, SeenDb, Social};
use crate::error::{AppError, Result};

const PAGE: u32 = 50;
/// A message still in the outbox after this long fails (`failed`, « Non envoyé ») instead of
/// leaving late: the friend's desktop refuses a message older than 15 days, and the server
/// keeps a mailbox item 14 days.
pub const OUTBOX_MAX_AGE_S: i64 = 7 * 86_400;
/// A message the server keeps refusing for a reason of its own fails after this many tries.
pub const OUTBOX_MAX_TRIES: i64 = 12;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatShare {
    pub transfer_id: String,
    pub title: String,
    pub size: u64,
    pub status: String,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub mine: bool,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// Milliseconds.
    pub sent_at: i64,
    pub state: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub share: Option<ChatShare>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reactions: Option<Vec<String>>,
}

/// What `messages.share` holds: the card, and for a received offer the file key (this database
/// is 0600, like `secrets.json`; the key is erased once the file is received).
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ShareRec {
    pub transfer_id: String,
    pub share_id: String,
    pub title: String,
    pub size: u64,
    pub status: String,
    #[serde(default)]
    pub offer: Option<seal::ShareOffer>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct MailItem {
    pub seq: i64,
    pub from: String,
    pub from_device: String,
    pub msg_id: String,
    pub body: String,
    #[serde(default)]
    pub created_at: i64,
}

#[derive(Deserialize)]
struct MailboxRes {
    #[serde(default)]
    items: Vec<MailItem>,
    #[serde(default)]
    more: bool,
}

pub(super) struct MeBase {
    pub account: String,
    pub fp: [u8; 32],
    pub device: [u8; 16],
}

#[derive(Clone, Debug)]
struct OutRow {
    msg_id: String,
    account: String,
    env: String,
    created_at: i64,
    tries: i64,
}

enum Flush {
    Sent,
    /// Left in the outbox for later (rate limit, key changed, nobody ready).
    Later(i64),
    /// Refused by the server for this message: tried again in 5 minutes, counted in `tries`.
    Refused,
    /// Never going to work.
    Dropped,
}

// ───────────────────────────── one worker at a time per profile ─────────────────────────────

/// The running workers, and whether someone asked for one more pass while it ran.
static BUSY: Mutex<Option<HashMap<(PathBuf, &'static str), bool>>> = Mutex::new(None);

struct Busy(PathBuf, &'static str);

impl Busy {
    /// Whether a run was asked (and skipped) since the last call: the worker then goes once
    /// more, so a `mail` push or a message queued during a run is never left waiting.
    fn again(&self) -> bool {
        let mut g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        g.as_mut().and_then(|m| m.get_mut(&(self.0.clone(), self.1))).is_some_and(std::mem::take)
    }
}

impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(set) = BUSY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            set.remove(&(self.0.clone(), self.1));
        }
    }
}

/// One worker of each kind per profile; a second one only leaves a note for the first.
fn busy(dir: &std::path::Path, what: &'static str) -> Option<Busy> {
    let mut g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    match map.get_mut(&(dir.to_path_buf(), what)) {
        Some(asked) => {
            *asked = true;
            None
        }
        None => {
            map.insert((dir.to_path_buf(), what), false);
            Some(Busy(dir.to_path_buf(), what))
        }
    }
}

// ───────────────────────────── rows ─────────────────────────────

const MSG_COLS: &str = "id, mine, kind, text, sent_at, state, share, reactions";

fn msg_row(r: &rusqlite::Row) -> rusqlite::Result<ChatMessage> {
    let share: Option<String> = r.get(6)?;
    let reactions: String = r.get(7)?;
    let rec: Option<ShareRec> = share.and_then(|s| serde_json::from_str(&s).ok());
    let map: BTreeMap<String, String> = serde_json::from_str(&reactions).unwrap_or_default();
    let list: Vec<String> = map.into_values().filter(|e| !e.is_empty()).collect();
    Ok(ChatMessage {
        id: r.get(0)?,
        mine: r.get::<_, i64>(1)? != 0,
        kind: r.get(2)?,
        text: r.get(3)?,
        sent_at: r.get(4)?,
        state: r.get(5)?,
        share: rec.map(|s| ChatShare { transfer_id: s.transfer_id, title: s.title, size: s.size, status: s.status }),
        reactions: (!list.is_empty()).then_some(list),
    })
}

pub fn chat_message(c: &Connection, id: &str) -> Result<Option<ChatMessage>> {
    Ok(c.query_row(&format!("SELECT {MSG_COLS} FROM messages WHERE id = ?1"), [id], msg_row).optional()?)
}

pub fn emit_message(c: &Connection, account: &str, id: &str) {
    if let Ok(Some(m)) = chat_message(c, id) {
        crate::notify::emit("cloud-message", json!({ "accountId": account, "message": m }));
    }
}

fn account_of(c: &Connection, id: &str) -> Option<String> {
    c.query_row("SELECT account FROM messages WHERE id = ?1", [id], |r| r.get(0)).optional().ok().flatten()
}

fn insert_message(c: &Connection, id: &str, account: &str, mine: bool, kind: &str, text: Option<&str>, sent_at: i64, seq: u64, state: &str, unread: bool, share: Option<&ShareRec>) -> Result<bool> {
    let n = c.execute(
        "INSERT OR IGNORE INTO messages(id, account, mine, kind, text, sent_at, seq, state, unread, share, created_at) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        params![id, account, mine, kind, text, sent_at, seq as i64, state, unread, share.map(serde_json::to_string).transpose()?, now()],
    )?;
    Ok(n == 1)
}

/// Updates the card of a share message and tells the window.
pub fn set_share_status(c: &Connection, id: &str, status: &str, erase_key: bool) -> Result<()> {
    let Some(raw): Option<String> = c.query_row("SELECT share FROM messages WHERE id = ?1", [id], |r| r.get(0)).optional()?.flatten() else { return Ok(()) };
    let mut rec: ShareRec = serde_json::from_str(&raw)?;
    rec.status = status.to_string();
    if erase_key {
        rec.offer = None;
    }
    c.execute("UPDATE messages SET share = ?2 WHERE id = ?1", params![id, serde_json::to_string(&rec)?])?;
    if let Some(a) = account_of(c, id) {
        emit_message(c, &a, id);
    }
    Ok(())
}

pub fn share_rec(c: &Connection, id: &str) -> Result<Option<(String, ShareRec)>> {
    let row: Option<(String, Option<String>)> = c.query_row("SELECT account, share FROM messages WHERE id = ?1", [id], |r| Ok((r.get(0)?, r.get(1)?))).optional()?;
    Ok(row.and_then(|(a, s)| Some((a, serde_json::from_str(&s?).ok()?))))
}

fn outbox_add(c: &Connection, msg_id: &str, account: &str, env: &Envelope) -> Result<()> {
    c.execute("INSERT OR IGNORE INTO outbox(msg_id, account, env, created_at) VALUES(?1, ?2, ?3, ?4)", params![msg_id, account, serde_json::to_string(env)?, now()])?;
    Ok(())
}

fn new_id16() -> Result<[u8; 16]> {
    super::crypto::random::<16>()
}

// ───────────────────────────── the flows ─────────────────────────────

impl Cloud {
    pub(super) fn me_base(&self) -> Result<MeBase> {
        let st = self.state();
        Ok(MeBase {
            account: st.account_id.clone().ok_or_else(not_signed_in)?,
            fp: self.account_fp(&st)?,
            device: st.device_id.as_deref().and_then(unhex16).ok_or_else(not_signed_in)?,
        })
    }

    /// This desktop's current message key (published, not retired); published first when missing.
    fn current_key(&self, social: &Social) -> Result<(u64, MsgSecret)> {
        let q = |s: &Social| -> Result<Option<(u64, MsgSecret)>> {
            let row: Option<(i64, Vec<u8>)> = s
                .conn
                .query_row("SELECT epoch, secret FROM msgkeys WHERE published = 1 AND retired_at IS NULL ORDER BY epoch DESC LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            row.map(|(e, b)| Ok((e as u64, MsgSecret::from_bytes(&b)?))).transpose()
        };
        if let Some(k) = q(social)? {
            return Ok(k);
        }
        self.ensure_msg_key()?;
        q(social)?.ok_or_else(|| AppError::new("no_msg_key", "Cet ordinateur n'a pas encore de clé de messagerie."))
    }

    fn secret_of(c: &Connection, epoch: u64) -> Option<MsgSecret> {
        let raw: Vec<u8> = c.query_row("SELECT secret FROM msgkeys WHERE epoch = ?1", [epoch as i64], |r| r.get(0)).optional().ok()??;
        MsgSecret::from_bytes(&raw).ok()
    }

    // ───────── history ─────────

    /// The conversation, oldest first; `before` is the `sentAt` (ms) of the oldest message already shown.
    pub fn messages(&self, account: &str, before: Option<i64>, limit: u32, share_status: &dyn Fn(&str) -> Option<String>) -> Result<Vec<ChatMessage>> {
        ident_ok(account)?;
        if !self.state().signed_in() {
            return Ok(Vec::new());
        }
        let social = self.social()?;
        let mut q = social.conn.prepare(&format!("SELECT {MSG_COLS} FROM messages WHERE account = ?1 AND (?2 IS NULL OR sent_at < ?2) ORDER BY sent_at DESC, seq DESC LIMIT ?3"))?;
        let mut list: Vec<ChatMessage> = q.query_map(params![account, before, limit.clamp(1, 200)], msg_row)?.collect::<std::result::Result<_, _>>()?;
        list.reverse();
        for m in list.iter_mut().filter(|m| m.kind == "share") {
            if let (Some(s), Some(live)) = (m.share.as_mut(), share_status(&m.id)) {
                s.status = live;
            }
        }
        Ok(list)
    }

    // ───────── sending ─────────

    fn friend_for_send(&self, social: &Social, account: &str) -> Result<()> {
        ident_ok(account)?;
        let st = self.state();
        if !st.signed_in() {
            return Err(not_signed_in());
        }
        if st.account_id.as_deref() == Some(account) {
            return Err(AppError::new("msg_recipients", "Destinataire invalide."));
        }
        let c = contact_get(&social.conn, account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        if c.key_changed {
            return Err(key_changed_error());
        }
        Ok(())
    }

    /// Writes an envelope to the outbox after the guard read it, and starts sending.
    fn queue(&self, social: &Social, account: &str, msg_id: &[u8; 16], env: &Envelope) -> Result<()> {
        env.validate()?;
        self.guard.check_json(&serde_json::to_value(env)?).map_err(|b| AppError::new("cloud_blocked", b.to_string()))?;
        outbox_add(&social.conn, &hex(msg_id), account, env)
    }

    /// Sends in the background and tells the window of every message that changed.
    pub fn flush_soon(&self) {
        if !self.enabled {
            return;
        }
        let me = self.clone();
        std::thread::spawn(move || {
            let _ = me.flush_outbox();
        });
    }

    pub fn send_text(&self, account: &str, text: &str) -> Result<ChatMessage> {
        let social = self.social()?;
        self.friend_for_send(&social, account)?;
        let (id, sent_at, seq) = (new_id16()?, now_ms(), social.next_seq());
        let env = Envelope::new(Kind::Text { text: text.to_string() }, account, sent_at, seq);
        // Checked before anything is written: a blocked message leaves no trace.
        env.validate()?;
        self.guard.check_json(&serde_json::to_value(&env)?).map_err(|b| AppError::new("cloud_blocked", b.to_string()))?;
        let hid = hex(&id);
        insert_message(&social.conn, &hid, account, true, "text", Some(text), sent_at, seq, "queued", false, None)?;
        self.queue(&social, account, &id, &env)?;
        self.flush_soon();
        chat_message(&social.conn, &hid)?.ok_or_else(|| AppError::new("database", "Message introuvable."))
    }

    /// A signal that is not a chat line (a room invitation, a room key): queued and sent like a
    /// message, written nowhere in the history. Dev channel only.
    pub fn send_signal(&self, account: &str, kind: Kind) -> Result<()> {
        if !matches!(kind, Kind::SpaceInvite { .. } | Kind::RoomKey { .. }) {
            return Err(AppError::new("msg_invalid", "Signal inconnu."));
        }
        let social = self.social()?;
        self.friend_for_send(&social, account)?;
        let (id, sent_at, seq) = (new_id16()?, now_ms(), social.next_seq());
        let env = Envelope::new(kind, account, sent_at, seq);
        self.queue(&social, account, &id, &env)?;
        self.flush_soon();
        Ok(())
    }

    pub fn nudge(&self, account: &str) -> Result<()> {
        let social = self.social()?;
        self.friend_for_send(&social, account)?;
        let (id, sent_at, seq) = (new_id16()?, now_ms(), social.next_seq());
        let env = Envelope::new(Kind::Nudge, account, sent_at, seq);
        let hid = hex(&id);
        insert_message(&social.conn, &hid, account, true, "nudge", None, sent_at, seq, "queued", false, None)?;
        self.queue(&social, account, &id, &env)?;
        emit_message(&social.conn, account, &hid);
        self.flush_soon();
        Ok(())
    }

    /// `e` empty takes the reaction back.
    pub fn react(&self, account: &str, msg_id: &str, e: &str) -> Result<()> {
        let social = self.social()?;
        self.friend_for_send(&social, account)?;
        if account_of(&social.conn, msg_id).as_deref() != Some(account) {
            return Err(AppError::new("cloud_not_found", "Message introuvable."));
        }
        let (id, sent_at, seq) = (new_id16()?, now_ms(), social.next_seq());
        let env = Envelope::new(Kind::React { target: msg_id.to_string(), e: e.to_string() }, account, sent_at, seq);
        self.queue(&social, account, &id, &env)?;
        let me = self.my_account()?;
        set_reaction(&social.conn, msg_id, &me, e)?;
        emit_message(&social.conn, account, msg_id);
        self.flush_soon();
        Ok(())
    }

    /// Marks the conversation read, and tells the friend (unless read receipts are off).
    pub fn mark_read(&self, account: &str) -> Result<()> {
        ident_ok(account)?;
        let social = self.social()?;
        let ids: Vec<String> = {
            let mut q = social.conn.prepare("SELECT id FROM messages WHERE account = ?1 AND mine = 0 AND unread = 1 ORDER BY sent_at")?;
            let r = q.query_map([account], |r| r.get(0))?.collect::<std::result::Result<_, _>>()?;
            r
        };
        if ids.is_empty() {
            return Ok(());
        }
        social.conn.execute("UPDATE messages SET unread = 0 WHERE account = ?1 AND mine = 0 AND unread = 1", [account])?;
        if social.meta("read_receipts").as_deref() != Some("0") && contact_get(&social.conn, account)?.is_some_and(|c| !c.key_changed) {
            for chunk in ids.chunks(seal::RECEIPT_MAX) {
                let id = new_id16()?;
                let env = Envelope::new(Kind::Receipt { ids: chunk.to_vec(), state: ReceiptState::Read }, account, now_ms(), social.next_seq());
                self.queue(&social, account, &id, &env)?;
            }
            self.flush_soon();
        }
        Ok(())
    }

    pub fn clear_conversation(&self, account: &str) -> Result<()> {
        ident_ok(account)?;
        let social = self.social()?;
        social.conn.execute("DELETE FROM messages WHERE account = ?1", [account])?;
        Ok(())
    }

    /// Whether anything waits to be sent.
    pub fn outbox_len(&self) -> usize {
        self.social().ok().and_then(|s| s.conn.query_row("SELECT COUNT(*) FROM outbox", [], |r| r.get::<_, i64>(0)).ok()).unwrap_or(0) as usize
    }

    /// Sends what waits, oldest first. Stops at a network failure, a server down or a rate
    /// limit; a message the server keeps refusing waits and fails after `OUTBOX_MAX_TRIES`
    /// without holding the others back, and any message fails after `OUTBOX_MAX_AGE_S`.
    /// Returns how many were accepted by the server.
    pub fn flush_outbox(&self) -> Result<u32> {
        self.ensure_enabled()?;
        if !self.state().signed_in() {
            return Ok(0);
        }
        let Some(busy) = busy(self.store.dir(), "flush") else { return Ok(0) };
        let social = self.social()?;
        self.ensure_self_contact(&social)?;
        let me = self.me_base()?;
        let mut sent = 0;
        loop {
            sent += self.flush_pass(&social, &me)?;
            if !busy.again() {
                return Ok(sent);
            }
        }
    }

    fn flush_pass(&self, social: &Social, me: &MeBase) -> Result<u32> {
        let rows: Vec<OutRow> = {
            let mut q = social.conn.prepare("SELECT msg_id, account, env, created_at, tries FROM outbox WHERE next_at <= ?1 ORDER BY created_at, rowid")?;
            let r = q.query_map([now()], |r| Ok(OutRow { msg_id: r.get(0)?, account: r.get(1)?, env: r.get(2)?, created_at: r.get(3)?, tries: r.get(4)? }))?.collect::<std::result::Result<_, _>>()?;
            r
        };
        if rows.is_empty() {
            return Ok(0);
        }
        let key = self.current_key(social)?;
        let mut sent = 0;
        for row in rows {
            let outcome = if now() - row.created_at > OUTBOX_MAX_AGE_S {
                Flush::Dropped
            } else {
                match self.flush_row(social, me, &key, &row) {
                    Ok(o) => o,
                    Err(e) if matches!(e.code(), "cloud_key_changed" | "no_recipient") => Flush::Later(120),
                    Err(e) if matches!(e.code(), "cloud_blocked" | "msg_invalid" | "msg_too_long" | "cloud_not_found" | "json") => Flush::Dropped,
                    // Nothing goes through right now: everything waits, nothing is counted.
                    Err(e) if matches!(e.code(), "cloud_network" | "cloud_server" | "cloud_rate_limited" | "cloud_unauthorized" | "cloud_revoked" | "cloud_forbidden" | "cloud_signed_out" | "cloud_disabled" | "database" | "io") => return Err(e),
                    // Refused for this message only (a key the server and this desktop do not
                    // agree on, unreadable keys of the friend…): the others go on.
                    Err(_) if row.tries + 1 >= OUTBOX_MAX_TRIES => Flush::Dropped,
                    Err(_) => Flush::Refused,
                }
            };
            match outcome {
                Flush::Sent => {
                    sent += 1;
                    social.conn.execute("DELETE FROM outbox WHERE msg_id = ?1", [&row.msg_id])?;
                    if social.conn.execute("UPDATE messages SET state = 'sent' WHERE id = ?1 AND state = 'queued'", [&row.msg_id])? == 1 {
                        emit_message(&social.conn, &row.account, &row.msg_id);
                    }
                }
                Flush::Dropped => {
                    social.conn.execute("DELETE FROM outbox WHERE msg_id = ?1", [&row.msg_id])?;
                    if social.conn.execute("UPDATE messages SET state = 'failed' WHERE id = ?1 AND state = 'queued'", [&row.msg_id])? == 1 {
                        emit_message(&social.conn, &row.account, &row.msg_id);
                    }
                }
                Flush::Refused => {
                    social.conn.execute("UPDATE outbox SET next_at = ?2, tries = tries + 1 WHERE msg_id = ?1", params![row.msg_id, now() + 300])?;
                }
                Flush::Later(secs) => {
                    social.conn.execute("UPDATE outbox SET next_at = ?2 WHERE msg_id = ?1", params![row.msg_id, now() + secs])?;
                    // A rate limit is for everything: do not hammer.
                    if secs == 60 {
                        break;
                    }
                }
            }
        }
        Ok(sent)
    }

    fn flush_row(&self, social: &Social, me: &MeBase, key: &(u64, MsgSecret), row: &OutRow) -> Result<Flush> {
        let env: Envelope = serde_json::from_str(&row.env)?;
        let msg_id = unhex16(&row.msg_id).ok_or_else(|| AppError::new("msg_invalid", "Identifiant de message illisible."))?;
        for attempt in 0..2 {
            let force = attempt > 0;
            let friend = self.directory(social, &row.account, force)?;
            let mine = self.directory(social, &me.account, force)?;
            let rec = peers::recipients(&friend, &mine, &me.device)?;
            let id = Identity { account: &me.account, fp: me.fp, device_id: me.device, epoch: key.0, key: &key.1 };
            let sealed = seal::seal_message(&self.guard, &id, &rec.targets, msg_id, &env)?;
            let items: Vec<Value> = sealed.iter().map(|s| json!({ "device": hex(s.device()), "epoch": s.epoch(), "body": URL_SAFE_NO_PAD.encode(s.body()) })).collect();
            let a = self.call("POST", "/v1/messages", Some(json!({ "to": row.account, "msg_id": row.msg_id, "items": items })))?;
            match (a.status, a.code().as_deref()) {
                (200 | 201, _) => return Ok(Flush::Sent),
                // Sealed again once with fresh keys; refused again, it is this message's problem
                // (`flush_pass` makes it wait, then fail), not the whole outbox's.
                (409, Some("stale_key")) | (400, Some("invalid_device")) if attempt == 0 => continue,
                (404, _) => return Ok(Flush::Dropped),
                (429, _) => return Ok(Flush::Later(60)),
                _ => return Err(status_error(&a)),
            }
        }
        Ok(Flush::Later(30))
    }

    // ───────── receiving ─────────

    /// Empties the mailbox, then opens the parked messages once their senders' keys are known.
    /// Returns how many messages were stored.
    pub fn receive(&self) -> Result<u32> {
        self.drain_inner(true)
    }

    pub(super) fn drain_inner(&self, retry_parked: bool) -> Result<u32> {
        self.ensure_enabled()?;
        if !self.state().signed_in() {
            return Ok(0);
        }
        let Some(busy) = busy(self.store.dir(), "drain") else { return Ok(0) };
        let social = self.social()?;
        self.ensure_self_contact(&social)?;
        let me = self.me_base()?;
        let mut total = 0;
        let mut cursor: i64 = social.meta("cursor").and_then(|c| c.parse().ok()).unwrap_or(0);
        loop {
            let a = self.call("GET", &format!("/v1/mailbox?after={cursor}&limit={PAGE}"), None)?;
            if !(200..300).contains(&a.status) {
                return Err(status_error(&a));
            }
            let page: MailboxRes = a.json()?;
            let Some(last) = page.items.last().map(|i| i.seq) else {
                // Empty: done, unless a push came in meanwhile (its receive was skipped).
                if busy.again() {
                    continue;
                }
                break;
            };
            // A sender this desktop does not know yet is a new friend: their fingerprint is pinned first.
            let me_id = me.account.as_str();
            if page.items.iter().any(|i| i.from != me_id && contact_get(&social.conn, &i.from).ok().flatten().is_none()) {
                let _ = self.sync_friends(&social);
            }
            // Unknown sender key: the message is parked in the same transaction, then acknowledged.
            total += self.process_items(&social, &me, &page.items, true, Some(last))?;
            // The page is committed: only now does the server forget it.
            self.call_ok("POST", "/v1/mailbox/ack", Some(json!({ "upto": last })))?;
            cursor = last;
            if !page.more && !busy.again() {
                break;
            }
        }
        drop(busy);
        if retry_parked {
            self.retry_parked(&social, &me);
        }
        Ok(total)
    }

    /// Opens and stores one page in one transaction.
    fn process_items(&self, social: &Social, me: &MeBase, items: &[MailItem], park: bool, cursor: Option<i64>) -> Result<u32> {
        let tx = social.conn.unchecked_transaction()?;
        let mut fx = Effects::default();
        let mut stored = 0;
        for item in items {
            match self.open_item(&tx, me, item, park) {
                Opened::Message(rec) => {
                    if apply(&tx, me, *rec, &mut fx)? {
                        stored += 1;
                    }
                }
                Opened::Park(h) => {
                    tx.execute(
                        "INSERT OR IGNORE INTO parked(msg_id, account, body, at) VALUES(?1, ?2, ?3, ?4)",
                        params![hex(&h.msg_id), item.from, URL_SAFE_NO_PAD.decode(&item.body).unwrap_or_default(), now()],
                    )?;
                }
                Opened::Dropped => {}
            }
        }
        if let Some(c) = cursor {
            tx.execute("INSERT INTO meta(k, v) VALUES('cursor', ?1) ON CONFLICT(k) DO UPDATE SET v = excluded.v", [c.to_string()])?;
        }
        tx.commit()?;
        // After the commit: what the window and the friends hear about.
        for (account, id) in &fx.emit {
            emit_message(&social.conn, account, id);
        }
        for (account, ids) in &fx.delivered {
            for chunk in ids.chunks(seal::RECEIPT_MAX) {
                if let Ok(id) = new_id16() {
                    let env = Envelope::new(Kind::Receipt { ids: chunk.to_vec(), state: ReceiptState::Delivered }, account, now_ms(), social.next_seq());
                    let _ = self.queue(social, account, &id, &env);
                }
            }
        }
        if fx.shares {
            crate::notify::emit("tekshare-changed", ());
        }
        for (account, room_id) in &fx.invites {
            crate::notify::emit("cloud-room-invite", json!({ "accountId": account, "roomId": room_id }));
        }
        for (account, share_id) in &fx.acked {
            self.upload_received(social, account, share_id);
        }
        Ok(stored)
    }

    fn open_item(&self, tx: &Connection, me: &MeBase, item: &MailItem, park: bool) -> Opened {
        let Ok(body) = URL_SAFE_NO_PAD.decode(&item.body) else { return Opened::Dropped };
        let Ok(h) = seal::parse_header(&body) else { return Opened::Dropped };
        if hex(&h.from_device) != item.from_device || ident_ok(&item.from).is_err() {
            return Opened::Dropped;
        }
        let Ok(Some(contact)) = contact_get(tx, &item.from) else { return Opened::Dropped };
        let Some(secret) = Self::secret_of(tx, h.to_epoch) else { return Opened::Dropped };
        let target = self.cached_directory(&contact).and_then(|d| d.sender(&h.from_device, h.from_epoch));
        let Some(target) = target else {
            return if park { Opened::Park(h) } else { Opened::Dropped };
        };
        let id = Identity { account: &me.account, fp: me.fp, device_id: me.device, epoch: h.to_epoch, key: &secret };
        match seal::open_message(&body, &id, &target, now_ms(), &mut SeenDb(tx)) {
            Ok(r) => Opened::Message(Box::new(r)),
            Err(_) => Opened::Dropped,
        }
    }

    /// The friend has the file: the upload is closed, its file key erased and its zip deleted.
    /// Only an upload to that same friend: an acknowledgement never closes another friend's share.
    fn upload_received(&self, social: &Social, account: &str, share_id: &str) {
        let ids: Vec<String> = social
            .conn
            .prepare("UPDATE uploads SET state = 'acked', fk = zeroblob(32), nonce = zeroblob(7) WHERE account = ?1 AND share_id = ?2 RETURNING transfer_id")
            .and_then(|mut q| q.query_map([account, share_id], |r| r.get::<_, String>(0))?.collect::<std::result::Result<_, _>>())
            .unwrap_or_default();
        for id in ids {
            let _ = std::fs::remove_file(self.upload_path(&id));
        }
    }

    /// Messages that waited for a key: the sender's keys are fetched (the mailbox is empty by
    /// now), then each one is opened once more and removed whatever happens.
    fn retry_parked(&self, social: &Social, me: &MeBase) {
        let accounts: BTreeSet<String> = social
            .conn
            .prepare("SELECT DISTINCT account FROM parked")
            .and_then(|mut q| q.query_map([], |r| r.get::<_, String>(0))?.collect::<std::result::Result<_, _>>())
            .unwrap_or_default();
        for account in accounts {
            let _ = self.refresh_keys(social, &account);
            let rows: Vec<(String, Vec<u8>)> = social
                .conn
                .prepare("SELECT msg_id, body FROM parked WHERE account = ?1")
                .and_then(|mut q| q.query_map([&account], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<std::result::Result<_, _>>())
                .unwrap_or_default();
            let items: Vec<MailItem> = rows
                .iter()
                .filter_map(|(id, body)| {
                    let h = seal::parse_header(body).ok()?;
                    Some(MailItem { seq: 0, from: account.clone(), from_device: hex(&h.from_device), msg_id: id.clone(), body: URL_SAFE_NO_PAD.encode(body), created_at: 0 })
                })
                .collect();
            let _ = self.process_items(social, me, &items, false, None);
            let _ = social.conn.execute("DELETE FROM parked WHERE account = ?1", [&account]);
        }
    }
}

enum Opened {
    Message(Box<Received>),
    Park(seal::Header),
    Dropped,
}

#[derive(Default)]
struct Effects {
    emit: Vec<(String, String)>,
    delivered: BTreeMap<String, Vec<String>>,
    /// (friend, share_id) of the uploads that friend says they received.
    acked: Vec<(String, String)>,
    shares: bool,
    /// (friend, room) of the online-room invitations received.
    invites: Vec<(String, String)>,
}

fn set_reaction(c: &Connection, target: &str, by: &str, e: &str) -> Result<()> {
    let raw: Option<String> = c.query_row("SELECT reactions FROM messages WHERE id = ?1", [target], |r| r.get(0)).optional()?;
    let Some(raw) = raw else { return Ok(()) };
    let mut map: BTreeMap<String, String> = serde_json::from_str(&raw).unwrap_or_default();
    if e.is_empty() {
        map.remove(by);
    } else {
        map.insert(by.to_string(), e.to_string());
    }
    c.execute("UPDATE messages SET reactions = ?2 WHERE id = ?1", params![target, serde_json::to_string(&map)?])?;
    Ok(())
}

/// Stores what an opened message says. `Ok(true)` when it added a message to a conversation.
fn apply(tx: &Connection, me: &MeBase, rec: Received, fx: &mut Effects) -> Result<bool> {
    let id = hex(&rec.msg_id);
    let peer = rec.peer.clone();
    let env = rec.envelope;
    let state_in = if rec.mine { "sent" } else { "delivered" };
    let stored;
    match env.kind {
        Kind::Text { text } => {
            stored = insert_message(tx, &id, &peer, rec.mine, "text", Some(&text), env.sent_at, env.seq, state_in, !rec.mine, None)?;
        }
        Kind::Nudge => {
            stored = insert_message(tx, &id, &peer, rec.mine, "nudge", None, env.sent_at, env.seq, state_in, !rec.mine, None)?;
        }
        Kind::Share(offer) => {
            let card = ShareRec { transfer_id: id.clone(), share_id: offer.share_id.clone(), title: offer.manifest.title.clone(), size: offer.size, status: if rec.mine { "sent".into() } else { "offered".into() }, offer: (!rec.mine).then_some(offer) };
            stored = insert_message(tx, &id, &peer, rec.mine, "share", None, env.sent_at, env.seq, state_in, !rec.mine, Some(&card))?;
            fx.shares |= stored && !rec.mine;
        }
        Kind::React { target, e } => {
            let by = if rec.mine { me.account.clone() } else { peer.clone() };
            if account_of(tx, &target).as_deref() == Some(peer.as_str()) {
                set_reaction(tx, &target, &by, &e)?;
                fx.emit.push((peer.clone(), target));
            }
            return Ok(false);
        }
        Kind::Receipt { ids, state } => {
            let (new, rank) = match state {
                ReceiptState::Delivered => ("delivered", 2),
                ReceiptState::Read => ("read", 3),
            };
            for target in ids {
                if rec.mine {
                    // My other desktop read these: they are read here too.
                    if state == ReceiptState::Read {
                        tx.execute("UPDATE messages SET unread = 0 WHERE id = ?1 AND account = ?2 AND mine = 0", params![target, peer])?;
                    }
                    continue;
                }
                let n = tx.execute(
                    "UPDATE messages SET state = ?3 WHERE id = ?1 AND account = ?2 AND mine = 1
                     AND (CASE state WHEN 'queued' THEN 0 WHEN 'failed' THEN 0 WHEN 'sent' THEN 1 WHEN 'delivered' THEN 2 ELSE 3 END) < ?4",
                    params![target, peer, new, rank],
                )?;
                if n == 1 {
                    fx.emit.push((peer.clone(), target));
                }
            }
            return Ok(false);
        }
        Kind::ShareAck { share_id } => {
            // Only the friend the share was for can close it.
            if !rec.mine {
                fx.acked.push((peer, share_id));
            }
            return Ok(false);
        }
        // Relayed rooms (Dev channel only): an invitation is shown, a key goes to the room client,
        // which only takes it from the room's host. Nothing is written to the history.
        Kind::SpaceInvite { room_id } => {
            if super::room::ENABLED && !rec.mine {
                fx.invites.push((peer, room_id));
            }
            return Ok(false);
        }
        Kind::RoomKey { room_id, epoch, key } => {
            if super::room::ENABLED && !rec.mine {
                super::room::offer_key(&room_id, &peer, epoch, key);
            }
            return Ok(false);
        }
    }
    if stored {
        fx.emit.push((peer.clone(), id.clone()));
        if !rec.mine {
            fx.delivered.entry(peer).or_default().push(id);
        }
    }
    Ok(stored)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::testkit::{signed_in_cloud, MY};

    #[test]
    fn a_jwt_in_a_message_is_refused_before_anything_is_written() {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = signed_in_cloud(tmp.path(), "http://127.0.0.1:9");
        let social = cloud.social().unwrap();
        social.conn.execute("INSERT INTO contacts(account, fp, name, created_at) VALUES('bob', ?1, 'Bob', 1)", [hex(&[3u8; 32])]).unwrap();
        for text in [format!("voici mon jeton {MY}"), "eyJhbGciOiJIUzI1NiJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U".to_string(), "mon dossier /home/alice/tp".to_string()] {
            let e = cloud.send_text("bob", &text).unwrap_err();
            assert_eq!(e.code(), "cloud_blocked", "{text}");
        }
        let n: i64 = social.conn.query_row("SELECT (SELECT COUNT(*) FROM messages) + (SELECT COUNT(*) FROM outbox)", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0, "a blocked message leaves no trace");
    }

    #[test]
    fn a_friend_whose_key_changed_gets_nothing_until_the_code_is_checked() {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = signed_in_cloud(tmp.path(), "http://127.0.0.1:9");
        let social = cloud.social().unwrap();
        social.conn.execute("INSERT INTO contacts(account, fp, served_fp, key_changed, name, created_at) VALUES('bob', ?1, ?2, 1, 'Bob', 1)", params![hex(&[3u8; 32]), hex(&[4u8; 32])]).unwrap();
        assert_eq!(cloud.send_text("bob", "salut").unwrap_err().code(), "cloud_key_changed");
        assert_eq!(cloud.nudge("bob").unwrap_err().code(), "cloud_key_changed");
        assert_eq!(cloud.react("bob", &"ab".repeat(16), "👍").unwrap_err().code(), "cloud_key_changed");
        let code = cloud.friend_code("bob").unwrap();
        assert_eq!(code.code, super::super::crypto::safety_code_of(&[4u8; 32]), "the code to compare is the new key's");
        assert!(!code.verified);
        // Nothing queued before the change leaves either.
        let id = [9u8; 16];
        let env = Envelope::new(Kind::Text { text: "avant".into() }, "bob", now_ms(), 1);
        outbox_add(&social.conn, &hex(&id), "bob", &env).unwrap();
        let e = cloud.directory(&social, "bob", false).unwrap_err();
        assert_eq!(e.code(), "cloud_key_changed");
        // The code was compared: the new key is the trusted one and the conversation opens again.
        cloud.friend_verify("bob").unwrap();
        let c = social.contact("bob").unwrap().unwrap();
        assert!(!c.key_changed && c.verified && c.fp == [4u8; 32] && c.dir.is_none());
        assert!(cloud.send_text("bob", "salut").is_ok());
    }

    // ───────── a small world: me (two desktops), Bob and Carol, with real keys ─────────

    use crate::cloud::devlog::tests::{add_desktop, id, key, push, vouch};
    use crate::cloud::devlog::LogEntry;
    use crate::cloud::seal::{key_not_after, sign_msgkey, MsgKey, PeerKey, Target};
    use crate::cloud::testkit::fake_server;
    use std::sync::{Arc, OnceLock};

    /// One desktop of an account, with its message key (epoch 1).
    struct Desk {
        account: String,
        fp: [u8; 32],
        dev: u8,
        secret: MsgSecret,
    }

    fn secret_of_dev(dev: u8) -> MsgSecret {
        MsgSecret::from_bytes(&[dev; 32]).unwrap()
    }

    /// `GET /v1/accounts/{id}/keys` of an account whose root desktop is `dev` (key `key(dev)`),
    /// plus `others` desktops vouched by it.
    fn keys_answer(root_key: u8, root_dev: u8, others: &[u8]) -> (Value, [u8; 32]) {
        let root = key(root_key);
        let fp = super::super::crypto::sha256(root.verifying_key().as_bytes());
        let mut log: Vec<LogEntry> = Vec::new();
        push(&mut log, &root, add_desktop(root_dev, &root));
        let mut keys: Vec<MsgKey> = vec![sign_msgkey(&root, &fp, &id(root_dev), 1, &secret_of_dev(root_dev), key_not_after(now()))];
        for &d in others {
            push(&mut log, &root, add_desktop(d, &key(d)));
            push(&mut log, &key(d), vouch(root_dev, &root));
            keys.push(sign_msgkey(&key(d), &fp, &id(d), 1, &secret_of_dev(d), key_not_after(now())));
        }
        (json!({ "pubkey": URL_SAFE_NO_PAD.encode(root.verifying_key().to_bytes()), "fingerprint": hex(&fp), "log": log, "msg_keys": keys }), fp)
    }

    struct World {
        _tmp: tempfile::TempDir,
        cloud: Cloud,
        social: Social,
        me: Desk,
        my_other: Desk,
        bob: Desk,
        carol: Desk,
        answers: BTreeMap<String, Value>,
    }

    /// Me: `signed_in_cloud` (root key 5 on device 10) and my other desktop 12; Bob (21) and
    /// Carol (31) are friends whose keys this desktop verified a moment ago.
    fn world(server: &str) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = signed_in_cloud(tmp.path(), server);
        let social = cloud.social().unwrap();
        let me_id = cloud.my_account().unwrap();
        let (mine, my_fp) = keys_answer(5, 10, &[12]);
        assert_eq!(cloud.me_base().unwrap().fp, my_fp, "the test account is the one of `signed_in_cloud`");
        let (b, bob_fp) = keys_answer(21, 21, &[]);
        let (c, carol_fp) = keys_answer(31, 31, &[]);
        social.conn.execute("INSERT INTO msgkeys(epoch, secret, created_at, published) VALUES(1, ?1, ?2, 1)", params![&secret_of_dev(10).to_bytes()[..], now()]).unwrap();
        for (account, fp, name, dir) in [(&me_id, my_fp, "Lou", &mine), (&"bob".to_string(), bob_fp, "Bob", &b), (&"carol".to_string(), carol_fp, "Carol", &c)] {
            social.conn.execute("INSERT INTO contacts(account, fp, name, dir, dir_at, created_at) VALUES(?1, ?2, ?3, ?4, ?5, 1)", params![account, hex(&fp), name, dir.to_string(), now()]).unwrap();
        }
        let answers = BTreeMap::from([(me_id.clone(), mine), ("bob".to_string(), b), ("carol".to_string(), c)]);
        World {
            _tmp: tmp,
            cloud,
            social,
            me: Desk { account: me_id.clone(), fp: my_fp, dev: 10, secret: secret_of_dev(10) },
            my_other: Desk { account: me_id, fp: my_fp, dev: 12, secret: secret_of_dev(12) },
            bob: Desk { account: "bob".into(), fp: bob_fp, dev: 21, secret: secret_of_dev(21) },
            carol: Desk { account: "carol".into(), fp: carol_fp, dev: 31, secret: secret_of_dev(31) },
            answers,
        }
    }

    /// A mailbox item sealed by `from` for `to`, as the server would hand it (`from_account`
    /// is what the server claims: normally `from.account`).
    fn sealed(from: &Desk, from_account: &str, to: &Desk, kind: Kind, conv: &str, seq: i64) -> (MailItem, String) {
        let msg_id = new_id16().unwrap();
        let ident = Identity { account: &from.account, fp: from.fp, device_id: id(from.dev), epoch: 1, key: &from.secret };
        let target = Target { account: to.account.clone(), fp: to.fp, key: PeerKey { device_id: id(to.dev), epoch: 1, public: *to.secret.public(), not_after: key_not_after(now()) } };
        let env = Envelope::new(kind, conv, now_ms(), seq as u64);
        let s = seal::seal_message(&super::super::guard::Guard::default(), &ident, &[target], msg_id, &env).unwrap();
        let item = MailItem { seq, from: from_account.to_string(), from_device: hex(&id(from.dev)), msg_id: hex(&msg_id), body: URL_SAFE_NO_PAD.encode(s[0].body()), created_at: 0 };
        (item, hex(&msg_id))
    }

    fn receive_items(w: &World, items: &[MailItem]) -> u32 {
        w.cloud.process_items(&w.social, &w.cloud.me_base().unwrap(), items, true, items.last().map(|i| i.seq)).unwrap()
    }

    fn state_of(w: &World, id: &str) -> String {
        w.social.conn.query_row("SELECT state FROM messages WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    }

    fn reactions_of(w: &World, id: &str) -> String {
        w.social.conn.query_row("SELECT reactions FROM messages WHERE id = ?1", [id], |r| r.get(0)).unwrap()
    }

    #[test]
    fn a_receipt_or_a_reaction_only_touches_its_own_conversation_and_direction() {
        let w = world("http://127.0.0.1:9");
        let c = &w.social.conn;
        let (to_bob, to_carol, from_carol, from_bob) = ("b1".repeat(16), "c1".repeat(16), "c2".repeat(16), "b2".repeat(16));
        insert_message(c, &to_bob, "bob", true, "text", Some("à Bob"), 1, 1, "sent", false, None).unwrap();
        insert_message(c, &to_carol, "carol", true, "text", Some("à Carol"), 1, 2, "sent", false, None).unwrap();
        insert_message(c, &from_carol, "carol", false, "text", Some("de Carol"), 1, 3, "delivered", true, None).unwrap();
        insert_message(c, &from_bob, "bob", false, "text", Some("de Bob"), 1, 4, "delivered", true, None).unwrap();
        let ids = vec![to_carol.clone(), from_carol.clone(), from_bob.clone(), to_bob.clone()];
        let (r, _) = sealed(&w.bob, "bob", &w.me, Kind::Receipt { ids, state: ReceiptState::Read }, &w.me.account, 1);
        let (r1, _) = sealed(&w.bob, "bob", &w.me, Kind::React { target: to_carol.clone(), e: "👍".into() }, &w.me.account, 2);
        let (r2, _) = sealed(&w.bob, "bob", &w.me, Kind::React { target: from_carol.clone(), e: "👍".into() }, &w.me.account, 3);
        let (r3, _) = sealed(&w.bob, "bob", &w.me, Kind::React { target: to_bob.clone(), e: "🎉".into() }, &w.me.account, 4);
        receive_items(&w, &[r, r1, r2, r3]);
        assert_eq!(state_of(&w, &to_bob), "read", "Bob's receipt counts for my message to Bob");
        assert_eq!(state_of(&w, &to_carol), "sent", "never for a message of another conversation");
        assert_eq!(state_of(&w, &from_carol), "delivered");
        assert_eq!(state_of(&w, &from_bob), "delivered", "never for a message Bob sent himself");
        let unread: i64 = c.query_row("SELECT COUNT(*) FROM messages WHERE unread = 1", [], |r| r.get(0)).unwrap();
        assert_eq!(unread, 2, "a friend's receipt never marks my side read");
        assert_eq!(reactions_of(&w, &to_carol), "{}");
        assert_eq!(reactions_of(&w, &from_carol), "{}");
        assert_eq!(reactions_of(&w, &to_bob), r#"{"bob":"🎉"}"#, "a reaction is Bob's, on Bob's conversation");
    }

    #[test]
    fn only_one_of_my_desktops_makes_a_sent_copy() {
        let w = world("http://127.0.0.1:9");
        // Bob's desktop, and a server that says the item comes from me.
        let (forged, forged_id) = sealed(&w.bob, &w.me.account, &w.me, Kind::Text { text: "envoyé par toi ?".into() }, &w.me.account, 1);
        // The same from Bob, said as it is: Bob's message.
        let (honest, honest_id) = sealed(&w.bob, "bob", &w.me, Kind::Text { text: "salut".into() }, &w.me.account, 2);
        // My other desktop: the « sent » copy of a message to Bob.
        let (copy, copy_id) = sealed(&w.my_other, &w.me.account, &w.me, Kind::Text { text: "ma copie".into() }, "bob", 3);
        assert_eq!(receive_items(&w, &[forged, honest, copy]), 2);
        assert!(chat_message(&w.social.conn, &forged_id).unwrap().is_none(), "Bob's device is not one of mine");
        let m = chat_message(&w.social.conn, &honest_id).unwrap().unwrap();
        assert!(!m.mine);
        assert_eq!(account_of(&w.social.conn, &honest_id).as_deref(), Some("bob"));
        let m = chat_message(&w.social.conn, &copy_id).unwrap().unwrap();
        assert!(m.mine && m.state == "sent");
        assert_eq!(account_of(&w.social.conn, &copy_id).as_deref(), Some("bob"));
        // Carol sealing to me in Bob's name (a copy of Bob's conversation) does not open either.
        let (c, c_id) = sealed(&w.carol, "bob", &w.me, Kind::Text { text: "je suis Bob".into() }, &w.me.account, 4);
        receive_items(&w, &[c]);
        assert!(chat_message(&w.social.conn, &c_id).unwrap().is_none());
    }

    #[test]
    fn a_share_ack_only_counts_for_the_upload_to_that_friend_and_erases_its_key() {
        let w = world("http://127.0.0.1:9");
        let dir = w.cloud.store.dir().join("uploads");
        std::fs::create_dir_all(&dir).unwrap();
        for (t, account, share) in [("t1", "bob", "s1"), ("t2", "carol", "s2")] {
            w.social
                .conn
                .execute("INSERT INTO uploads(transfer_id, account, share_id, size, sha, fk, nonce, manifest, created_at, state) VALUES(?1, ?2, ?3, 1, 'x', x'0101010101010101010101010101010101010101010101010101010101010101', x'01010101010101', '{}', ?4, 'ready')", params![t, account, share, now()])
                .unwrap();
            std::fs::write(dir.join(format!("{t}.zip")), b"zip").unwrap();
        }
        let up = |t: &str| -> (String, Vec<u8>) { w.social.conn.query_row("SELECT state, fk FROM uploads WHERE transfer_id = ?1", [t], |r| Ok((r.get(0)?, r.get(1)?))).unwrap() };
        // Bob acknowledges Carol's share: nothing moves.
        let (a, _) = sealed(&w.bob, "bob", &w.me, Kind::ShareAck { share_id: "s2".into() }, &w.me.account, 1);
        receive_items(&w, &[a]);
        assert_eq!(up("t2"), ("ready".to_string(), vec![1u8; 32]));
        assert!(dir.join("t2.zip").exists());
        // His own: done, and the file key and the zip are gone.
        let (a, _) = sealed(&w.bob, "bob", &w.me, Kind::ShareAck { share_id: "s1".into() }, &w.me.account, 2);
        receive_items(&w, &[a]);
        let (state, fk) = up("t1");
        assert_eq!(state, "acked");
        assert!(fk.iter().all(|b| *b == 0), "the file key is erased once the friend has the file");
        assert!(!dir.join("t1.zip").exists());
    }

    #[test]
    fn the_unread_count_only_counts_friends_still_listed() {
        let w = world("http://127.0.0.1:9");
        insert_message(&w.social.conn, &"b3".repeat(16), "bob", false, "text", Some("lu ?"), 1, 1, "delivered", true, None).unwrap();
        insert_message(&w.social.conn, &"c3".repeat(16), "carol", false, "text", Some("lu ?"), 1, 2, "delivered", true, None).unwrap();
        assert_eq!(w.social.unread_total(), 2);
        // Bob ended the friendship: his conversation is not listed any more, nor counted.
        w.social.conn.execute("DELETE FROM contacts WHERE account = 'bob'", []).unwrap();
        assert_eq!(w.social.unread_total(), 1);
    }

    /// A fake server that knows the keys of the world and answers `POST /v1/messages` with `send`.
    fn world_server(send: impl Fn(&str) -> Reply + Send + Sync + 'static) -> (World, Arc<Mutex<Vec<String>>>) {
        let answers: Arc<OnceLock<BTreeMap<String, Value>>> = Arc::new(OnceLock::new());
        let a2 = answers.clone();
        let (origin, seen) = fake_server(Arc::new(move |method: &str, path: &str, body: &[u8]| {
            if method == "GET" && path.starts_with("/v1/mailbox") {
                return (200, r#"{"items":[],"more":false}"#.into());
            }
            if let Some(account) = path.strip_prefix("/v1/accounts/").and_then(|p| p.strip_suffix("/keys")) {
                return a2.get().and_then(|m| m.get(account)).map(|v| (200, v.to_string())).unwrap_or((404, r#"{"error":"not_found"}"#.into()));
            }
            if method == "POST" && path == "/v1/messages" {
                return send(&String::from_utf8_lossy(body));
            }
            (404, r#"{"error":"not_found"}"#.into())
        }));
        let w = world(&origin);
        let _ = answers.set(w.answers.clone());
        (w, seen)
    }
    use crate::cloud::testkit::Reply;

    fn queue_text(w: &World, account: &str, text: &str, created_at: i64) -> String {
        let id = hex(&new_id16().unwrap());
        insert_message(&w.social.conn, &id, account, true, "text", Some(text), now_ms(), 1, "queued", false, None).unwrap();
        let env = Envelope::new(Kind::Text { text: text.into() }, account, now_ms(), 1);
        outbox_add(&w.social.conn, &id, account, &env).unwrap();
        w.social.conn.execute("UPDATE outbox SET created_at = ?2 WHERE msg_id = ?1", params![id, created_at]).unwrap();
        id
    }

    #[test]
    fn a_message_the_server_keeps_refusing_does_not_block_the_others_and_ends_failed() {
        let (w, _seen) = world_server(|body| if body.contains(r#""to":"bob""#) { (409, r#"{"error":"stale_key","device":"x"}"#.into()) } else { (201, r#"{"created":true}"#.into()) });
        let to_bob = queue_text(&w, "bob", "pour Bob", now() - 10);
        let to_carol = queue_text(&w, "carol", "pour Carol", now() - 5);
        assert_eq!(w.cloud.flush_outbox().unwrap(), 1, "Carol's message leaves even though Bob's is refused");
        assert_eq!(state_of(&w, &to_carol), "sent");
        assert_eq!(state_of(&w, &to_bob), "queued", "tried again later");
        let (tries, next_at): (i64, i64) = w.social.conn.query_row("SELECT tries, next_at FROM outbox WHERE msg_id = ?1", [&to_bob], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!(tries, 1);
        assert!(next_at > now());
        // Refused every time: after the last try it fails, visibly.
        w.social.conn.execute("UPDATE outbox SET tries = ?2, next_at = 0 WHERE msg_id = ?1", params![to_bob, OUTBOX_MAX_TRIES - 1]).unwrap();
        w.cloud.flush_outbox().unwrap();
        assert_eq!(state_of(&w, &to_bob), "failed");
        assert_eq!(w.cloud.outbox_len(), 0);
    }

    #[test]
    fn a_message_that_waited_too_long_fails_instead_of_leaving_late() {
        let w = world("http://127.0.0.1:9");
        w.social.conn.execute("UPDATE contacts SET key_changed = 1, served_fp = ?1 WHERE account = 'bob'", [hex(&[4u8; 32])]).unwrap();
        let old = queue_text(&w, "bob", "il y a longtemps", now() - OUTBOX_MAX_AGE_S - 1);
        let recent = queue_text(&w, "bob", "à l'instant", now());
        w.cloud.flush_outbox().unwrap();
        assert_eq!(state_of(&w, &old), "failed", "past the limit, the friend would refuse it anyway");
        assert_eq!(state_of(&w, &recent), "queued", "the recent one keeps waiting for the code check");
        assert_eq!(w.cloud.outbox_len(), 1);
    }

    #[test]
    fn a_receive_asked_during_a_receive_is_not_lost() {
        let other: Arc<OnceLock<Cloud>> = Arc::new(OnceLock::new());
        let o2 = other.clone();
        let gets = Arc::new(Mutex::new(0u32));
        let g2 = gets.clone();
        let (origin, _seen) = fake_server(Arc::new(move |method: &str, path: &str, _body: &[u8]| {
            if method == "GET" && path.starts_with("/v1/mailbox") {
                let n = {
                    let mut g = g2.lock().unwrap();
                    *g += 1;
                    *g
                };
                // A `mail` push lands while this page is on its way: a second receive starts.
                if n == 1 {
                    if let Some(c) = o2.get() {
                        let _ = c.receive();
                    }
                }
                return (200, r#"{"items":[],"more":false}"#.into());
            }
            (404, r#"{"error":"not_found"}"#.into())
        }));
        let w = world(&origin);
        let _ = other.set(w.cloud.clone());
        w.cloud.receive().unwrap();
        assert_eq!(*gets.lock().unwrap(), 2, "the mailbox is read once more for the push that arrived meanwhile");
    }

    #[test]
    fn uploads_are_forgotten_once_the_server_share_is_gone() {
        let w = world("http://127.0.0.1:9");
        let dir = w.cloud.store.dir().join("uploads");
        std::fs::create_dir_all(&dir).unwrap();
        let t = now();
        for (id, at) in [("old", t - super::super::social::UPLOAD_KEEP_S - 1), ("new", t - 60)] {
            w.social.conn.execute("INSERT INTO uploads(transfer_id, account, share_id, size, sha, fk, nonce, manifest, created_at, state) VALUES(?1, 'bob', ?1, 1, 'x', x'01', x'01', '{}', ?2, 'ready')", params![id, at]).unwrap();
            std::fs::write(dir.join(format!("{id}.zip")), b"zip").unwrap();
        }
        w.social.purge(t).unwrap();
        let left: Vec<String> = w.social.conn.prepare("SELECT transfer_id FROM uploads").unwrap().query_map([], |r| r.get(0)).unwrap().map(|r| r.unwrap()).collect();
        assert_eq!(left, vec!["new".to_string()]);
        assert!(!dir.join("old.zip").exists() && dir.join("new.zip").exists());
    }

    #[test]
    fn the_outbox_holds_a_message_once() {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = signed_in_cloud(tmp.path(), "http://127.0.0.1:9");
        let social = cloud.social().unwrap();
        let env = Envelope::new(Kind::Text { text: "a".into() }, "bob", 1, 1);
        for _ in 0..3 {
            outbox_add(&social.conn, &"ab".repeat(16), "bob", &env).unwrap();
        }
        assert_eq!(cloud.outbox_len(), 1);
    }
}
