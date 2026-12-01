//! Messages between friends, through the server's mailbox (Lot 4).
//!
//! **Sending**: a message is written to `social.db` and to the outbox (one row per `msg_id`, so
//! writing it twice or sending it twice changes nothing: the server also answers 200 for a
//! `msg_id` it already has). The envelope is sealed at send time, once per trusted desktop of the
//! friend and once per other desktop of mine (the « sent » copy), then `POST /v1/messages`.
//! A `409 stale_key` (or `400 invalid_device`) means a key moved: the keys are fetched again and
//! the message is sealed again, once. A `429` waits. A friend whose key changed gets nothing
//! until `cloud_friend_verify`.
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

use std::collections::{BTreeMap, BTreeSet, HashSet};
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
}

enum Flush {
    Sent,
    /// Left in the outbox for later (rate limit, key changed, nobody ready).
    Later(i64),
    /// Never going to work.
    Dropped,
}

// ───────────────────────────── one worker at a time per profile ─────────────────────────────

static BUSY: Mutex<Option<HashSet<(PathBuf, &'static str)>>> = Mutex::new(None);

struct Busy(PathBuf, &'static str);

impl Drop for Busy {
    fn drop(&mut self) {
        if let Some(set) = BUSY.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            set.remove(&(self.0.clone(), self.1));
        }
    }
}

fn busy(dir: &std::path::Path, what: &'static str) -> Option<Busy> {
    let mut g = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let set = g.get_or_insert_with(HashSet::new);
    set.insert((dir.to_path_buf(), what)).then(|| Busy(dir.to_path_buf(), what))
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

    /// Sends what waits, oldest first. Stops at a network failure or a rate limit. Returns how
    /// many were accepted by the server.
    pub fn flush_outbox(&self) -> Result<u32> {
        self.ensure_enabled()?;
        if !self.state().signed_in() {
            return Ok(0);
        }
        let Some(_busy) = busy(self.store.dir(), "flush") else { return Ok(0) };
        let social = self.social()?;
        self.ensure_self_contact(&social)?;
        let me = self.me_base()?;
        let rows: Vec<OutRow> = {
            let mut q = social.conn.prepare("SELECT msg_id, account, env FROM outbox WHERE next_at <= ?1 ORDER BY created_at, rowid")?;
            let r = q.query_map([now()], |r| Ok(OutRow { msg_id: r.get(0)?, account: r.get(1)?, env: r.get(2)? }))?.collect::<std::result::Result<_, _>>()?;
            r
        };
        if rows.is_empty() {
            return Ok(0);
        }
        let key = self.current_key(&social)?;
        let mut sent = 0;
        for row in rows {
            let outcome = match self.flush_row(&social, &me, &key, &row) {
                Ok(o) => o,
                Err(e) if matches!(e.code(), "cloud_key_changed" | "no_recipient") => Flush::Later(120),
                Err(e) if matches!(e.code(), "cloud_blocked" | "msg_invalid" | "msg_too_long" | "cloud_not_found") => Flush::Dropped,
                Err(e) => return Err(e),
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
                Flush::Later(secs) => {
                    social.conn.execute("UPDATE outbox SET next_at = ?2, tries = tries + 1 WHERE msg_id = ?1", params![row.msg_id, now() + secs])?;
                    // A rate limit is for everything: do not hammer.
                    if secs >= 60 && secs != 120 {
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
        let Some(_busy) = busy(self.store.dir(), "drain") else { return Ok(0) };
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
            let Some(last) = page.items.last().map(|i| i.seq) else { break };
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
            if !page.more {
                break;
            }
        }
        drop(_busy);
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
        for share_id in &fx.acked {
            let _ = social.conn.execute("UPDATE uploads SET state = 'acked' WHERE share_id = ?1", [share_id]);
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
    acked: Vec<String>,
    shares: bool,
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
            if !rec.mine {
                fx.acked.push(share_id);
            }
            return Ok(false);
        }
        // The relayed rooms come with the Dev channel's second step.
        Kind::SpaceInvite { .. } | Kind::RoomKey { .. } => return Ok(false),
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
