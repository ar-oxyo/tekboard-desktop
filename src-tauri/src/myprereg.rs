//! Private alpha (Cargo feature `my-write`): pre-registrations to MY Epitech sessions.
//!
//! A pre-registration is one request about one session of the student's own modules (and, for a
//! session with slots, the slots wanted, in order). While TekBoard is open and the MY session is
//! valid, a local scheduler looks at it every 2 to 5 minutes (with jitter, backing off on errors):
//! when a seat frees up before the deadline, it registers once, reads the real state back, then
//! notifies. Without the automatic consent, it only notifies "seat available", and the student
//! confirms through the usual preview.
//!
//! Limits, all enforced here: at most `MAX_ACTIVE` requests; one request gives at most one
//! registration (the other slots are dropped as soon as one is taken); one write per round and
//! never two at once (`WriteState::reserve_write`, the 5 s interval of every write); no write
//! without a read saying "not registered" just before; nothing on a session closed, past its
//! deadline or full; no second request on the same activity (no seat held "just in case"); a
//! refused write is not retried in a loop; no queue is jumped (nothing is sent while full).
//! The automatic consent is per request, dated, and can be withdrawn at any time. A real write
//! still needs the real send armed for the current session, like any other write.

use crate::error::{AppError, Result};
use crate::myactivities::{self, Slot};
use crate::mywrite::{self, Action, Ctx, Request, Target, Token, WriteState};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use serde_json::Value;

pub const MAX_ACTIVE: usize = 10;
/// Seconds between two looks at a request: `POLL_MIN_SECS` plus up to `POLL_JITTER_SECS`.
pub const POLL_MIN_SECS: i64 = 120;
pub const POLL_JITTER_SECS: i64 = 180;
pub const BACKOFF_MAX_SECS: i64 = 1800;
/// Writes one request may send at most (a second only after a read said "not registered").
pub const MAX_SENDS: i64 = 2;
/// Preferred slots of one request at most.
pub const MAX_SLOTS: usize = 5;
/// Finished requests are kept this long, in days.
pub const KEEP_DAYS: i64 = 90;
const ACTIVE: &str = "('waiting','available','registering','full')";

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Prereg {
    pub id: i64,
    pub event_id: i64,
    pub activity_id: Option<i64>,
    pub title: String,
    pub module: Option<String>,
    pub start: String,
    pub end: Option<String>,
    pub closes_at: i64,
    /// Preferred slots, best first (empty for a session without slots).
    pub slot_ids: Vec<i64>,
    /// Lower first.
    pub priority: i64,
    /// Automatic consent: TekBoard registers by itself, then notifies.
    pub auto: bool,
    pub consent_at: Option<i64>,
    /// `waiting`, `available`, `registering`, `registered`, `full`, `expired`, `failed`, `cancelled`.
    pub state: String,
    pub attempts: i64,
    pub sends: i64,
    pub errors: i64,
    pub last_try_at: Option<i64>,
    pub next_try_at: Option<i64>,
    /// Last result, as a code the UI words (`seat_free`, `full`, `registered`, `unknown`, an error kind…).
    pub result: Option<String>,
    /// The slot obtained.
    pub slot_id: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
}

const COLUMNS: &str = "id, event_id, activity_id, title, module, start_iso, end_iso, closes_at, slot_ids, priority, auto, consent_at, state, attempts, sends, errors, last_try_at, next_try_at, result, slot_id, created_at, updated_at";

fn row(r: &rusqlite::Row) -> rusqlite::Result<Prereg> {
    let slots: String = r.get(8)?;
    Ok(Prereg {
        id: r.get(0)?,
        event_id: r.get(1)?,
        activity_id: r.get(2)?,
        title: r.get(3)?,
        module: r.get(4)?,
        start: r.get(5)?,
        end: r.get(6)?,
        closes_at: r.get(7)?,
        slot_ids: serde_json::from_str::<Vec<i64>>(&slots).unwrap_or_default().into_iter().filter(|i| *i > 0).take(MAX_SLOTS).collect(),
        priority: r.get(9)?,
        auto: r.get(10)?,
        consent_at: r.get(11)?,
        state: r.get(12)?,
        attempts: r.get(13)?,
        sends: r.get(14)?,
        errors: r.get(15)?,
        last_try_at: r.get(16)?,
        next_try_at: r.get(17)?,
        result: r.get(18)?,
        slot_id: r.get(19)?,
        created_at: r.get(20)?,
        updated_at: r.get(21)?,
    })
}

/// Every request, active ones first (by priority), then the finished ones, newest first.
pub fn list(conn: &Connection, now: i64) -> Vec<Prereg> {
    let _ = conn.execute(&format!("DELETE FROM my_prereg WHERE state NOT IN {ACTIVE} AND updated_at < ?1"), [now - KEEP_DAYS * 86_400]);
    let sql = format!("SELECT {COLUMNS} FROM my_prereg ORDER BY CASE WHEN state IN {ACTIVE} THEN 0 ELSE 1 END, CASE WHEN state IN {ACTIVE} THEN priority ELSE -updated_at END, id LIMIT 100");
    let Ok(mut stmt) = conn.prepare(&sql) else { return vec![] };
    stmt.query_map([], row).map(|rows| rows.flatten().collect()).unwrap_or_default()
}

pub fn active(conn: &Connection) -> Vec<Prereg> {
    let sql = format!("SELECT {COLUMNS} FROM my_prereg WHERE state IN {ACTIVE} ORDER BY priority, id LIMIT {MAX_ACTIVE}");
    let Ok(mut stmt) = conn.prepare(&sql) else { return vec![] };
    stmt.query_map([], row).map(|rows| rows.flatten().collect()).unwrap_or_default()
}

pub fn get(conn: &Connection, id: i64) -> Option<Prereg> {
    conn.query_row(&format!("SELECT {COLUMNS} FROM my_prereg WHERE id = ?1"), [id], row).optional().ok().flatten()
}

/// Moves an active request to `state`. Finished states (`registered`, `expired`, `failed`,
/// `cancelled`) are final: `false` when the request is no longer active, nothing changed.
fn set_state(conn: &Connection, id: i64, state: &str, result: Option<&str>, now: i64) -> bool {
    conn.execute(&format!("UPDATE my_prereg SET state = ?2, result = COALESCE(?3, result), updated_at = ?4 WHERE id = ?1 AND state IN {ACTIVE}"), params![id, state, result, now]).is_ok_and(|n| n > 0)
}

/// The request as it is in the database right now, fit for an automatic write: still active,
/// consent given, function on, real send armed for this session, not registered yet.
fn may_write(state: &WriteState, conn: &Connection, token: &Token, id: i64) -> bool {
    get(conn, id).is_some_and(|p| ["waiting", "available", "registering", "full"].contains(&p.state.as_str()) && p.auto && p.consent_at.is_some())
        && mywrite::enabled(conn)
        && state.armed_for(Some(token))
}

/// A registration confirmed by hand (or by the scheduler) fulfils the request on that session.
pub fn fulfilled(conn: &Connection, event_id: i64, slot_id: Option<i64>, origin: &str, now: i64) {
    let _ = conn.execute(
        &format!("UPDATE my_prereg SET state = 'registered', slot_id = COALESCE(?2, slot_id), result = ?3, next_try_at = NULL, updated_at = ?4 WHERE event_id = ?1 AND state IN {ACTIVE}"),
        params![event_id, slot_id, if origin == "auto" { "registered" } else { "registered_by_hand" }, now],
    );
}

pub fn cancel(conn: &Connection, id: i64, now: i64) -> Result<()> {
    let n = conn.execute(&format!("UPDATE my_prereg SET state = 'cancelled', result = 'cancelled', next_try_at = NULL, updated_at = ?2 WHERE id = ?1 AND state IN {ACTIVE}"), params![id, now])?;
    if n == 0 {
        return Err(AppError::new("my_prereg_unknown", "Cette préinscription n'est plus active."));
    }
    Ok(())
}

/// Withdraws the automatic consent: the request stays, and only notifies from now on.
pub fn revoke_auto(conn: &Connection, id: i64, now: i64) -> Result<()> {
    let n = conn.execute("UPDATE my_prereg SET auto = 0, consent_at = NULL, updated_at = ?2 WHERE id = ?1", params![id, now])?;
    if n == 0 {
        return Err(AppError::new("my_prereg_unknown", "Préinscription introuvable."));
    }
    Ok(())
}

/// Moves an active request one place up or down (swaps priorities with its neighbour).
pub fn shift(conn: &Connection, id: i64, up: bool, now: i64) -> Result<()> {
    let list = active(conn);
    let Some(i) = list.iter().position(|p| p.id == id) else { return Err(AppError::new("my_prereg_unknown", "Cette préinscription n'est plus active.")) };
    let j = if up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < list.len()) };
    let Some(j) = j else { return Ok(()) };
    let (a, b) = (&list[i], &list[j]);
    let (pa, pb) = if a.priority == b.priority { (b.priority + if up { -1 } else { 1 }, a.priority) } else { (b.priority, a.priority) };
    conn.execute("UPDATE my_prereg SET priority = ?2, updated_at = ?3 WHERE id = ?1", params![a.id, pa, now])?;
    conn.execute("UPDATE my_prereg SET priority = ?2, updated_at = ?3 WHERE id = ?1", params![b.id, pb, now])?;
    Ok(())
}

// ───────────────────────────── creation, through a preview ─────────────────────────────

/// What a confirmed preview creates.
#[derive(Debug, Clone)]
pub struct Draft {
    pub event_id: i64,
    pub activity_id: Option<i64>,
    pub title: String,
    pub module: Option<String>,
    pub start: String,
    pub end: Option<String>,
    pub closes_at: i64,
    pub slot_ids: Vec<i64>,
    pub auto: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreregPreview {
    pub nonce: String,
    pub expires_at: i64,
    pub auto: bool,
    pub activity: myactivities::Activity,
    /// The slots chosen, in order of preference.
    pub slots: Vec<Slot>,
    /// The write that would leave when a seat frees up (first slot, token masked).
    pub request: mywrite::RequestView,
    pub destination: &'static str,
    pub account: Option<String>,
    pub sent_data: Vec<&'static str>,
    /// Consequences, as codes the UI words.
    pub notes: Vec<&'static str>,
    /// Real send armed for this session (else an automatic request only notifies).
    pub armed: bool,
}

/// Checks a request before its preview: a session of the student's own modules, ahead, open,
/// not registered, slots known and open, room left under the cap, no other request on it.
pub fn prepare(state: &WriteState, ctx: &Ctx, event_id: i64, slot_ids: &[i64], auto: bool) -> Result<PreregPreview> {
    let conn = ctx.conn();
    if !mywrite::enabled(&conn) {
        return Err(mywrite::disabled());
    }
    let a = myactivities::find(&conn, ctx.now, event_id).ok_or_else(|| AppError::new("my_prereg_unknown_event", "Cette séance n'est pas dans tes activités disponibles : actualise la liste."))?;
    if a.registered == Some(true) {
        return Err(AppError::new("my_prereg_registered", "Tu es déjà inscrit à cette séance."));
    }
    if a.state == "closed" {
        return Err(AppError::new("my_prereg_closed", "Les inscriptions à cette séance sont fermées : rien à attendre."));
    }
    let actives = active(&conn);
    if actives.len() >= MAX_ACTIVE {
        return Err(AppError::new("my_prereg_cap", format!("{MAX_ACTIVE} préinscriptions actives au plus : annule-en une d'abord.")));
    }
    if actives.iter().any(|p| p.event_id == event_id) {
        return Err(AppError::new("my_prereg_exists", "Une préinscription existe déjà pour cette séance."));
    }
    if a.activity_id.is_some() && actives.iter().any(|p| p.activity_id == a.activity_id) {
        return Err(AppError::new("my_prereg_same_activity", "Une préinscription attend déjà une autre séance de cette activité : une seule à la fois, pour ne pas garder deux places."));
    }
    let mut ids: Vec<i64> = Vec::new();
    for id in slot_ids {
        if *id > 0 && !ids.contains(id) {
            ids.push(*id);
        }
    }
    let slots: Vec<Slot> = match (a.slots, ids.is_empty()) {
        (false, true) => vec![],
        (false, false) => return Err(AppError::new("my_write_invalid", "Cette séance n'a pas de créneaux.")),
        (true, true) => return Err(AppError::new("my_write_slots", "Séance à créneaux : choisis au moins un créneau.")),
        (true, false) => {
            if ids.len() > MAX_SLOTS {
                return Err(AppError::new("my_prereg_slots", format!("{MAX_SLOTS} créneaux au plus par préinscription.")));
            }
            let known = myactivities::known_slots(&a, ctx.now).ok_or_else(|| AppError::new("my_write_unknown_slot", "Créneaux lus il y a trop longtemps : rouvre les créneaux de la séance."))?;
            let mut chosen = Vec::new();
            for id in &ids {
                let s = known.iter().find(|s| s.id == *id).ok_or_else(|| AppError::new("my_write_unknown_slot", "Un des créneaux choisis n'existe plus : rouvre les créneaux."))?;
                if ctx.now >= s.closes_at {
                    return Err(AppError::new("my_prereg_closed", "Un des créneaux choisis est déjà fermé."));
                }
                chosen.push(s.clone());
            }
            chosen
        }
    };
    drop(conn);
    let first = Target { event_id, slot_id: ids.first().copied() };
    let request = Request::for_target(Action::Register, first);
    let mut sent_data = vec!["token", "event_id"];
    if first.slot_id.is_some() {
        sent_data.push("slot_id");
    }
    sent_data.push(if request.body.is_some() { "empty_body" } else { "no_body" });
    sent_data.push("user_agent");
    let mut notes = vec![if auto { "prereg_auto" } else { "prereg_confirm" }, "prereg_reads", "prereg_one"];
    if ids.len() > 1 {
        notes.push("prereg_slots_order");
    }
    notes.extend(["prereg_open_only", "prereg_closed_app", "attendance", "prereg_revocable"]);
    let nonce = mywrite::new_nonce()?;
    let draft = Draft { event_id, activity_id: a.activity_id, title: a.title.clone(), module: a.module.clone(), start: a.start.clone(), end: a.end.clone(), closes_at: a.closes_at, slot_ids: ids, auto };
    state.put_draft(&nonce, ctx.now, draft);
    Ok(PreregPreview {
        nonce,
        expires_at: ctx.now + mywrite::NONCE_TTL_SECS,
        auto,
        activity: a,
        slots,
        request: mywrite::view(&request),
        destination: mywrite::DESTINATION,
        account: ctx.token.and_then(Token::account),
        sent_data,
        notes,
        armed: state.armed_for(ctx.token),
    })
}

/// Creates the request of a confirmed preview (once, within 60 s), last in priority.
pub fn commit(state: &WriteState, ctx: &Ctx, nonce: &str) -> Result<Prereg> {
    let d = state.take_draft(nonce, ctx.now)?;
    let conn = ctx.conn();
    if !mywrite::enabled(&conn) {
        return Err(mywrite::disabled());
    }
    let actives = active(&conn);
    if actives.len() >= MAX_ACTIVE {
        return Err(AppError::new("my_prereg_cap", format!("{MAX_ACTIVE} préinscriptions actives au plus : annule-en une d'abord.")));
    }
    if actives.iter().any(|p| p.event_id == d.event_id || (d.activity_id.is_some() && p.activity_id == d.activity_id)) {
        return Err(AppError::new("my_prereg_exists", "Une préinscription existe déjà pour cette séance ou cette activité."));
    }
    let priority = actives.iter().map(|p| p.priority).max().map_or(0, |m| m + 1);
    conn.execute(
        "INSERT INTO my_prereg (event_id, activity_id, title, module, start_iso, end_iso, closes_at, slot_ids, priority, auto, consent_at, state, next_try_at, created_at, updated_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, 'waiting', ?12, ?12, ?12)",
        params![d.event_id, d.activity_id, d.title, d.module, d.start, d.end, d.closes_at, serde_json::to_string(&d.slot_ids)?, priority, d.auto, d.auto.then_some(ctx.now), ctx.now],
    )?;
    get(&conn, conn.last_insert_rowid()).ok_or_else(|| AppError::new("my_prereg_unknown", "Préinscription introuvable."))
}

// ───────────────────────────── the scheduler ─────────────────────────────

/// Something to tell the student (system notification and in the window).
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: i64,
    pub event_id: i64,
    /// The new state: `registered`, `available`, `expired`, `failed`.
    pub state: &'static str,
    pub title: String,
    /// Why (`no_consent`, `disarmed`, an error kind…), worded by the UI.
    pub reason: Option<String>,
}

#[derive(Debug, Default)]
pub struct Tick {
    pub notices: Vec<Notice>,
    /// When the scheduler should look again (`None`: nothing active).
    pub next_at: Option<i64>,
    /// Why nothing could run: `disabled`, `session`.
    pub wait: Option<&'static str>,
    pub reads: usize,
    pub writes: usize,
    /// The site refused the session (forget it).
    pub unauthorized: bool,
}

/// What a look at one request found.
#[derive(Debug, PartialEq)]
enum Found {
    Session,
    /// A read failed: back off. The kind is an error kind (`server`, `network`, `rate_limited`…).
    Error(&'static str),
    Registered(Option<i64>),
    Closed,
    Full,
    /// Registered to another session of the same activity, as the last sync says.
    OtherSession,
    Free(Target, Option<i64>),
}

fn read_kind(status: u16) -> &'static str {
    match status {
        0 => "network",
        429 => "rate_limited",
        s if s >= 500 => "server",
        403 => "forbidden",
        404 => "not_found",
        _ => "rejected",
    }
}

/// Reads, in order: the session (seats, deadline), the student's registration, then the slots.
/// Never writes. Unknown is never taken as "not registered".
fn look(ctx: &Ctx, token: &Token, p: &Prereg, reads: &mut usize) -> Found {
    let mut get = |req: Request| {
        if *reads > 0 {
            ctx.transport.pause();
        }
        *reads += 1;
        ctx.transport.send(token, &req)
    };
    let r = get(Request::read_event(p.event_id));
    if r.status == 401 {
        return Found::Session;
    }
    if r.status != 200 {
        return Found::Error(read_kind(r.status));
    }
    let Some(e) = serde_json::from_str::<Value>(&r.body).ok().and_then(|v| myactivities::activity_of(&v, ctx.now, &Default::default())).filter(|a| a.id == p.event_id) else {
        return Found::Error("unreadable");
    };
    if e.state == "closed" {
        return Found::Closed;
    }
    // Registered already (by hand, on the site, or before)?
    let (start, end) = (chrono::DateTime::parse_from_rfc3339(&e.start).map(|d| d.timestamp()).unwrap_or(0), e.end.as_deref().and_then(|x| chrono::DateTime::parse_from_rfc3339(x).ok()).map(|d| d.timestamp()));
    let around = (start - 3600, end.unwrap_or(start + 12 * 3600) + 3600);
    if e.slots {
        let m = get(Request::read_mine_around(around.0, around.1));
        if m.status == 401 {
            return Found::Session;
        }
        match (m.status == 200).then(|| mywrite::my_slot_from(&m.body, p.event_id)).flatten() {
            None => return Found::Error(if m.status == 200 { "unknown_state" } else { read_kind(m.status) }),
            Some(Some(t)) => return Found::Registered(Some(t)),
            Some(None) => {}
        }
    } else {
        let m = get(Request::read_back(p.event_id));
        if m.status == 401 {
            return Found::Session;
        }
        match (m.status == 200).then(|| mywrite::registered_from(&m.body, p.event_id)).flatten() {
            None => return Found::Error(if m.status == 200 { "unknown_state" } else { read_kind(m.status) }),
            Some(true) => return Found::Registered(None),
            Some(false) => {}
        }
    }
    if let Some(act) = p.activity_id {
        if registered_elsewhere(ctx, act, p.event_id) {
            return Found::OtherSession;
        }
    }
    if !e.slots {
        return if e.state == "full" { Found::Full } else { Found::Free(Target { event_id: p.event_id, slot_id: None }, None) };
    }
    let s = get(Request::read_slots(p.event_id));
    if s.status == 401 {
        return Found::Session;
    }
    if s.status != 200 {
        return Found::Error(read_kind(s.status));
    }
    myactivities::remember_slots(p.event_id, ctx.now, &s.body);
    let slots = myactivities::slots_of(&serde_json::from_str(&s.body).unwrap_or(Value::Null), ctx.now, e.deadline_hours, None);
    let wanted: Vec<&Slot> = p.slot_ids.iter().filter_map(|id| slots.iter().find(|x| x.id == *id)).collect();
    if wanted.is_empty() || wanted.iter().all(|x| ctx.now >= x.closes_at) {
        return Found::Closed;
    }
    let seats_left = e.seats_left.unwrap_or(1);
    match wanted.into_iter().find(|x| x.open) {
        Some(x) if seats_left > 0 => Found::Free(Target { event_id: p.event_id, slot_id: Some(x.id) }, chrono::DateTime::parse_from_rfc3339(&x.start).ok().map(|d| d.timestamp())),
        _ => Found::Full,
    }
}

/// Registered (as the last sync says) to another session of the same activity.
fn registered_elsewhere(ctx: &Ctx, activity_id: i64, event_id: i64) -> bool {
    let conn = ctx.conn();
    let Ok(body) = conn.query_row("SELECT body FROM my_cache WHERE route = ?1 AND status BETWEEN 200 AND 299", [crate::mydata::MY_EVENTS], |r| r.get::<_, String>(0)) else { return false };
    serde_json::from_str::<Value>(&body).ok().and_then(|v| v.as_array().cloned()).unwrap_or_default().iter().any(|e| e["activityInstanceId"].as_i64() == Some(activity_id) && e["id"].as_i64() != Some(event_id))
}

fn next_poll(now: i64, jitter: &mut dyn FnMut() -> i64) -> i64 {
    now + POLL_MIN_SECS + jitter().clamp(0, POLL_JITTER_SECS)
}

fn backoff(now: i64, errors: i64, jitter: &mut dyn FnMut() -> i64) -> i64 {
    let step = POLL_MIN_SECS.saturating_mul(1 << errors.clamp(0, 10)).min(BACKOFF_MAX_SECS);
    now + step + jitter().clamp(0, POLL_JITTER_SECS)
}

/// One round: expires what is past its deadline (no request), then looks at the requests that
/// are due, best priority first, reading only, and writes at most once. `jitter` gives seconds
/// in `0..=POLL_JITTER_SECS` (injected for tests).
pub fn tick(state: &WriteState, ctx: &Ctx, jitter: &mut dyn FnMut() -> i64) -> Tick {
    let mut t = Tick::default();
    let (on, items) = {
        let conn = ctx.conn();
        (mywrite::enabled(&conn), active(&conn))
    };
    if !on {
        t.wait = Some("disabled");
        return t;
    }
    let now = ctx.now;
    let mut live = Vec::new();
    for p in items {
        if now >= p.closes_at {
            if set_state(&ctx.conn(), p.id, "expired", Some("deadline"), now) {
                t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "expired", title: p.title.clone(), reason: Some("deadline".into()) });
            }
        } else {
            live.push(p);
        }
    }
    if live.is_empty() {
        return t;
    }
    let Some(token) = ctx.token else {
        t.wait = Some("session");
        t.next_at = Some(now + 60);
        return t;
    };
    let armed = state.armed_for(Some(token));
    for p in &live {
        if p.next_try_at.is_some_and(|n| n > now) {
            continue;
        }
        // One write per round: the rest waits for the next one.
        if t.writes > 0 {
            break;
        }
        let found = look(ctx, token, p, &mut t.reads);
        let conn = || ctx.conn();
        // `false`: the request is no longer active (cancelled meanwhile…): this round leaves it alone.
        let tried = |state: &str, result: &str, next: Option<i64>, errors: i64| {
            conn()
                .execute(
                    &format!("UPDATE my_prereg SET state = ?2, result = ?3, next_try_at = ?4, errors = ?5, attempts = attempts + 1, last_try_at = ?6, updated_at = ?6 WHERE id = ?1 AND state IN {ACTIVE}"),
                    params![p.id, state, result, next, errors, now],
                )
                .is_ok_and(|n| n > 0)
        };
        match found {
            Found::Session => {
                t.wait = Some("session");
                t.unauthorized = true;
                t.next_at = Some(now + 60);
                return t;
            }
            Found::Error(kind) => {
                tried(if p.state == "registering" { "registering" } else { "waiting" }, kind, Some(backoff(now, p.errors + 1, jitter)), p.errors + 1);
            }
            Found::Registered(at) => {
                let slot = at.and_then(|at| myactivities::known_slots_of(p.event_id, None, None, now).and_then(|v| v.into_iter().find(|s| chrono::DateTime::parse_from_rfc3339(&s.start).ok().map(|d| d.timestamp()) == Some(at))).map(|s| s.id));
                let _ = conn().execute("UPDATE my_prereg SET slot_id = COALESCE(?2, slot_id) WHERE id = ?1 AND state IN ('registering','waiting','available','full')", params![p.id, slot]);
                if !tried("registered", if p.sends > 0 { "registered" } else { "already" }, None, 0) {
                    continue;
                }
                t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "registered", title: p.title.clone(), reason: None });
            }
            Found::Closed => {
                if tried("expired", "deadline", None, 0) {
                    t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "expired", title: p.title.clone(), reason: Some("deadline".into()) });
                }
            }
            Found::Full => {
                tried("full", "full", Some(next_poll(now, jitter)), 0);
            }
            Found::OtherSession => {
                if !tried("failed", "other_session", None, 0) {
                    continue;
                }
                t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "failed", title: p.title.clone(), reason: Some("other_session".into()) });
            }
            Found::Free(target, slot_start) => {
                if !p.auto || !armed {
                    if tried("available", "seat_free", Some(next_poll(now, jitter)), 0) && p.state != "available" {
                        t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "available", title: p.title.clone(), reason: Some(if p.auto { "disarmed" } else { "no_consent" }.into()) });
                    }
                    continue;
                }
                if p.sends >= MAX_SENDS {
                    if tried("failed", "too_many_sends", None, 0) {
                        t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "failed", title: p.title.clone(), reason: Some("too_many_sends".into()) });
                    }
                    continue;
                }
                if state.reserve_write(now).is_err() {
                    // Another write just left: this one comes back after the interval.
                    tried(&p.state, "busy", Some(now + mywrite::MIN_INTERVAL_SECS + jitter().clamp(0, 30)), p.errors);
                    continue;
                }
                // The snapshot may be old (a look takes seconds): read the request again, right after
                // taking the right to write, and once more right before the POST.
                if !may_write(state, &conn(), token, p.id) {
                    state.release_write();
                    continue;
                }
                ctx.transport.pause();
                let go = {
                    let c = conn();
                    may_write(state, &c, token, p.id)
                        && c.execute(
                            &format!("UPDATE my_prereg SET state = 'registering', sends = sends + 1, attempts = attempts + 1, last_try_at = ?2, updated_at = ?2 WHERE id = ?1 AND state IN {ACTIVE} AND auto = 1 AND consent_at IS NOT NULL"),
                            params![p.id, now],
                        )
                        .is_ok_and(|n| n > 0)
                };
                if !go {
                    state.release_write();
                    continue;
                }
                let w = mywrite::Write { action: Action::Register, target, slot_start, around: around_of(p), request: Request::for_target(Action::Register, target) };
                let out = mywrite::perform(ctx, token, &w);
                state.release_write();
                t.writes += 1;
                mywrite::settle(state, ctx, "auto", &p.title, &out);
                let kind = out.error.as_ref().map(|e| e.kind);
                if out.confirmed {
                    // `settle` may already have made it `registered`; a cancel during the POST stays cancelled.
                    let _ = conn().execute("UPDATE my_prereg SET errors = 0, next_try_at = NULL, slot_id = ?2 WHERE id = ?1 AND state IN ('registering','registered')", params![p.id, target.slot_id]);
                    t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "registered", title: p.title.clone(), reason: None });
                } else if kind == Some("unauthorized") {
                    let _ = conn().execute(&format!("UPDATE my_prereg SET state = 'waiting', result = 'unauthorized', next_try_at = ?2 WHERE id = ?1 AND state IN {ACTIVE}"), params![p.id, now + 60]);
                    t.wait = Some("session");
                    t.unauthorized = true;
                    t.next_at = Some(now + 60);
                    return t;
                } else if matches!(kind, Some("full")) {
                    let _ = conn().execute(&format!("UPDATE my_prereg SET state = 'full', result = 'full', next_try_at = ?2 WHERE id = ?1 AND state IN {ACTIVE}"), params![p.id, next_poll(now, jitter)]);
                } else if matches!(kind, Some("closed" | "past")) {
                    set_state(&conn(), p.id, "expired", kind, now);
                    t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "expired", title: p.title.clone(), reason: kind.map(str::to_string) });
                } else if matches!(kind, Some("network" | "server" | "rate_limited")) || (kind.is_none() && out.registered.is_none()) {
                    // Maybe sent, maybe not: the next round reads the state before anything else.
                    let _ = conn().execute(
                        &format!("UPDATE my_prereg SET state = 'registering', result = ?2, errors = errors + 1, next_try_at = ?3 WHERE id = ?1 AND state IN {ACTIVE}"),
                        params![p.id, kind.unwrap_or("unknown"), backoff(now, p.errors + 1, jitter)],
                    );
                } else {
                    let reason = kind.unwrap_or("mismatch");
                    let _ = conn().execute(&format!("UPDATE my_prereg SET state = 'failed', result = ?2, next_try_at = NULL, updated_at = ?3 WHERE id = ?1 AND state IN {ACTIVE}"), params![p.id, reason, now]);
                    t.notices.push(Notice { id: p.id, event_id: p.event_id, state: "failed", title: p.title.clone(), reason: Some(reason.into()) });
                }
            }
        }
    }
    t.next_at = active(&ctx.conn()).iter().filter_map(|p| p.next_try_at.or(Some(now)).map(|n| n.min(p.closes_at))).min();
    t
}

fn around_of(p: &Prereg) -> (i64, i64) {
    let at = |s: &str| chrono::DateTime::parse_from_rfc3339(s).ok().map(|d| d.timestamp());
    let start = at(&p.start).unwrap_or(0);
    (start - 3600, p.end.as_deref().and_then(at).unwrap_or(start + 12 * 3600) + 3600)
}

/// Whether a round is due now (an active request whose time came, or whose deadline passed).
pub fn due(conn: &Connection, now: i64) -> bool {
    active(conn).iter().any(|p| p.next_try_at.is_none_or(|n| n <= now) || now >= p.closes_at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::myactivities::tests::{iso, NOW};
    use crate::mywrite::{Response, Transport};
    use std::sync::{Arc, Mutex};

    const FAKE: &str = "eyJhbGciOiJub25lIn0.eyJsb2dpbiI6ImNhbWlsbGUubWFydGluQGVwaXRlY2guZXUifQ.ZmFrZS1zaWduYXR1cmU";

    /// Answers by route (first match on the longest prefix wins), records every request.
    #[derive(Default)]
    struct Site {
        routes: Mutex<Vec<(String, &'static str, u16, String)>>,
        calls: Mutex<Vec<(String, String)>>,
        /// Runs once, at the first read of a session (the student acts while a round looks).
        hook: Mutex<Option<Box<dyn FnOnce() + Send>>>,
    }

    impl Site {
        /// The answer to `method route` from now on (replaces what was scripted for it).
        fn on(&self, method: &'static str, route: &str, status: u16, body: &str) {
            let mut r = self.routes.lock().unwrap();
            r.retain(|(x, m, _, _)| !(x == route && *m == method));
            r.push((route.to_string(), method, status, body.to_string()));
        }
        /// The answer after the current one is used once (the last one stays).
        fn then(&self, method: &'static str, route: &str, status: u16, body: &str) {
            self.routes.lock().unwrap().push((route.to_string(), method, status, body.to_string()));
        }
        fn writes(&self) -> Vec<String> {
            self.calls.lock().unwrap().iter().filter(|(m, _)| m != "GET").map(|(m, r)| format!("{m} {r}")).collect()
        }
        fn reads(&self) -> usize {
            self.calls.lock().unwrap().iter().filter(|(m, _)| m == "GET").count()
        }
    }

    impl Transport for Site {
        fn send(&self, _token: &Token, req: &Request) -> Response {
            self.calls.lock().unwrap().push((req.method.to_string(), req.route.clone()));
            if req.method == "GET" && req.route.starts_with("/events/") {
                let hook = self.hook.lock().unwrap().take();
                if let Some(h) = hook {
                    h();
                }
            }
            let mut routes = self.routes.lock().unwrap();
            let fits = |r: &String, m: &str| m == req.method && (req.route == *r || (r.ends_with('*') && req.route.starts_with(r.trim_end_matches('*'))));
            let Some(key) = routes.iter().filter(|(r, m, _, _)| fits(r, m)).map(|(r, _, _, _)| r.clone()).max_by_key(String::len) else {
                return Response { status: 0, body: "no scripted answer".into() };
            };
            let same: Vec<usize> = routes.iter().enumerate().filter(|(_, (r, m, _, _))| *r == key && *m == req.method).map(|(i, _)| i).collect();
            let (_, _, status, body) = if same.len() > 1 { routes.remove(same[0]) } else { routes[same[0]].clone() };
            Response { status, body }
        }
        fn pause(&self) {}
    }

    fn event(id: i64, count: i64, cap: i64, slots: bool) -> String {
        serde_json::json!({"id": id, "fullTitle": format!("Session {id}"), "activityInstanceId": id * 10, "startDate": iso(NOW + 3 * 86_400), "endDate": iso(NOW + 3 * 86_400 + 4 * 3600), "unitCode": "G-PSU-100", "registrationsCount": count, "maxCapacity": cap, "activitySlotsEnabled": slots, "registrationDeadlineHours": 2}).to_string()
    }

    fn setup() -> Mutex<Connection> {
        let conn = db::open_in_memory().unwrap();
        let listed = serde_json::json!([
            serde_json::from_str::<Value>(&event(801, 30, 30, false)).unwrap(),
            serde_json::from_str::<Value>(&event(802, 30, 30, false)).unwrap(),
            serde_json::from_str::<Value>(&event(803, 5, 16, true)).unwrap(),
        ]);
        for (route, body) in [(crate::mydata::EVENTS, listed), (crate::mydata::MY_EVENTS, serde_json::json!([]))] {
            conn.execute("INSERT INTO my_cache (route, fetched_at, status, body) VALUES (?1, ?2, 200, ?3)", params![route, NOW - 60, body.to_string()]).unwrap();
        }
        mywrite::set_enabled(&conn, &WriteState::default(), true).unwrap();
        Mutex::new(conn)
    }

    fn ctx<'a>(db: &'a Mutex<Connection>, token: Option<&'a Token>, now: i64, t: &'a Site) -> Ctx<'a> {
        Ctx { db, token, now, transport: t }
    }

    /// A request created through its preview, as the UI does.
    fn create(db: &Mutex<Connection>, w: &WriteState, site: &Site, event_id: i64, slots: &[i64], auto: bool) -> Prereg {
        let token = Token::new(FAKE);
        let c = ctx(db, Some(&token), NOW, site);
        let p = prepare(w, &c, event_id, slots, auto).unwrap();
        commit(w, &c, &p.nonce).unwrap()
    }

    fn zero() -> impl FnMut() -> i64 {
        || 0
    }

    fn state_of(db: &Mutex<Connection>, id: i64) -> Prereg {
        get(&db.lock().unwrap(), id).unwrap()
    }

    fn armed(db: &Mutex<Connection>, token: &Token) -> WriteState {
        let w = WriteState::default();
        mywrite::arm(&db.lock().unwrap(), &w, Some(token), true).unwrap();
        w
    }

    /// The student acts (`act`) during the first read of a round; the site answers `get` for the session.
    fn interrupted(get: (u16, String), act: impl FnOnce(&Mutex<Connection>, &WriteState, i64) + Send + 'static) -> (Arc<Mutex<Connection>>, Site, i64) {
        let db = Arc::new(setup());
        let token = Token::new(FAKE);
        let w = Arc::new(armed(&db, &token));
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        site.on("GET", "/events/801", get.0, &get.1);
        site.on("GET", "/events/801/registrations/me", 200, "null");
        site.on("POST", "/events/801/registrations", 201, r#"{"id":5,"eventId":801}"#);
        let (d, ww) = (db.clone(), w.clone());
        *site.hook.lock().unwrap() = Some(Box::new(move || act(&d, &ww, p.id)));
        let t = tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert_eq!(t.writes, 0);
        for k in 1..4 {
            tick(&w, &ctx(&db, Some(&token), NOW + k * 600, &site), &mut zero());
        }
        (db, site, p.id)
    }

    fn free() -> (u16, String) {
        (200, event(801, 29, 30, false))
    }

    #[test]
    fn a_request_cancelled_during_the_round_is_never_written_nor_revived() {
        let sites = [free(), (200, event(801, 30, 30, false)), (503, String::new()), (200, "garbage".into())];
        for get in sites {
            let (db, site, id) = interrupted(get.clone(), |d, _, id| cancel(&d.lock().unwrap(), id, NOW).unwrap());
            assert!(site.writes().is_empty(), "no POST after a cancel ({})", get.0);
            let p = state_of(&db, id);
            assert_eq!((p.state.as_str(), p.next_try_at), ("cancelled", None), "stays cancelled ({})", get.0);
        }
    }

    #[test]
    fn withdrawing_consent_disarming_or_switching_off_during_the_round_sends_nothing() {
        type Act = Box<dyn FnOnce(&Mutex<Connection>, &WriteState, i64) + Send>;
        let acts: Vec<(&str, Act)> = vec![
            ("revoke", Box::new(|d, _, id| revoke_auto(&d.lock().unwrap(), id, NOW).unwrap())),
            ("disarm", Box::new(|d, w, _| mywrite::arm(&d.lock().unwrap(), w, None, false).unwrap())),
            ("switch off", Box::new(|d, w, _| mywrite::set_enabled(&d.lock().unwrap(), w, false).unwrap())),
        ];
        for (name, act) in acts {
            let (db, site, id) = interrupted(free(), act);
            assert!(site.writes().is_empty(), "{name}: no POST");
            let p = state_of(&db, id);
            assert!(!["registered", "registering", "cancelled"].contains(&p.state.as_str()), "{name}: {}", p.state);
            assert_eq!(p.sends, 0, "{name}");
        }
    }

    #[test]
    fn a_manual_registration_during_the_round_gives_no_second_write() {
        let (db, site, id) = interrupted(free(), |d, _, _| fulfilled(&d.lock().unwrap(), 801, None, "manual", NOW));
        assert!(site.writes().is_empty());
        let p = state_of(&db, id);
        assert_eq!((p.state.as_str(), p.result.as_deref()), ("registered", Some("registered_by_hand")));
    }

    #[test]
    fn a_free_seat_gives_one_write_read_back_then_nothing_more() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        assert_eq!((p.state.as_str(), p.auto, p.consent_at), ("waiting", true, Some(NOW)));
        site.on("GET", "/events/801", 200, &event(801, 29, 30, false));
        site.on("GET", "/events/801/registrations/me", 200, "null");
        // The read-back after the write says registered.
        site.then("GET", "/events/801/registrations/me", 200, r#"{"id":5,"eventId":801}"#);
        site.on("POST", "/events/801/registrations", 201, r#"{"id":5,"eventId":801}"#);
        let t = tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert_eq!(t.writes, 1);
        assert_eq!(t.notices.iter().map(|n| n.state).collect::<Vec<_>>(), vec!["registered"]);
        assert_eq!(site.writes(), vec!["POST /events/801/registrations".to_string()]);
        assert_eq!(state_of(&db, p.id).state, "registered");
        // Whatever comes next, never a second registration.
        for k in 1..6 {
            tick(&w, &ctx(&db, Some(&token), NOW + k * 600, &site), &mut zero());
        }
        assert_eq!(site.writes().len(), 1, "one request, one write");
        assert_eq!(state_of(&db, p.id).state, "registered");
        let journal = mywrite::journal_list(&db.lock().unwrap(), NOW + 3600);
        assert_eq!(journal.iter().filter(|j| j.origin == "auto" && j.sent).count(), 1);
    }

    #[test]
    fn a_full_session_is_only_read_until_a_seat_frees_up() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        site.on("GET", "/events/801", 200, &event(801, 30, 30, false));
        site.on("GET", "/events/801/registrations/me", 200, "null");
        let t = tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert_eq!((t.writes, state_of(&db, p.id).state.as_str()), (0, "full"));
        assert_eq!(state_of(&db, p.id).next_try_at, Some(NOW + POLL_MIN_SECS), "2 to 5 minutes later");
        // Not due yet: nothing is read.
        let reads = site.reads();
        tick(&w, &ctx(&db, Some(&token), NOW + 60, &site), &mut zero());
        assert_eq!(site.reads(), reads);
        // A seat frees up.
        site.on("GET", "/events/801", 200, &event(801, 29, 30, false));
        site.on("POST", "/events/801/registrations", 201, "{}");
        site.then("GET", "/events/801/registrations/me", 200, r#"{"id":5,"eventId":801}"#);
        let t = tick(&w, &ctx(&db, Some(&token), NOW + POLL_MIN_SECS, &site), &mut zero());
        assert_eq!(t.writes, 1);
        assert_eq!(state_of(&db, p.id).state, "registered");
        assert_eq!(site.writes(), vec!["POST /events/801/registrations".to_string()]);
    }

    #[test]
    fn errors_back_off_and_unknown_is_never_taken_for_free() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        site.on("GET", "/events/801", 503, "");
        tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        let a = state_of(&db, p.id);
        assert_eq!((a.errors, a.next_try_at, a.result.as_deref()), (1, Some(NOW + 2 * POLL_MIN_SECS), Some("server")));
        tick(&w, &ctx(&db, Some(&token), NOW + 2 * POLL_MIN_SECS, &site), &mut zero());
        assert_eq!(state_of(&db, p.id).next_try_at, Some(NOW + 2 * POLL_MIN_SECS + 4 * POLL_MIN_SECS));
        assert_eq!(backoff(NOW, 9, &mut zero()), NOW + BACKOFF_MAX_SECS, "bounded");
        // The session is free, but the registration state cannot be read: no write.
        site.on("GET", "/events/801", 200, &event(801, 1, 30, false));
        site.on("GET", "/events/801/registrations/me", 200, "<html>");
        tick(&w, &ctx(&db, Some(&token), NOW + 3600, &site), &mut zero());
        assert!(site.writes().is_empty());
        assert_eq!(state_of(&db, p.id).result.as_deref(), Some("unknown_state"));
    }

    #[test]
    fn past_the_deadline_a_request_expires_without_a_request() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        let late = p.closes_at;
        let t = tick(&w, &ctx(&db, Some(&token), late, &site), &mut zero());
        assert_eq!((state_of(&db, p.id).state.as_str(), site.reads()), ("expired", 0));
        assert_eq!(t.notices[0].state, "expired");
        assert!(t.next_at.is_none(), "nothing active: the scheduler sleeps");
    }

    #[test]
    fn an_expired_session_runs_nothing_and_says_why() {
        let db = setup();
        let w = WriteState::default();
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        let t = tick(&w, &ctx(&db, None, NOW, &site), &mut zero());
        assert_eq!((t.wait, site.reads(), state_of(&db, p.id).state.as_str()), (Some("session"), 0, "waiting"));
        // A session refused on the way stops the round too.
        let token = Token::new(FAKE);
        site.on("GET", "/events/801", 401, "");
        let t = tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert!(t.unauthorized && t.wait == Some("session"));
        assert!(site.writes().is_empty());
        // Switch off: nothing at all.
        mywrite::set_enabled(&db.lock().unwrap(), &w, false).unwrap();
        assert_eq!(tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero()).wait, Some("disabled"));
    }

    #[test]
    fn without_consent_or_unarmed_it_only_notifies_once() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], true);
        revoke_auto(&db.lock().unwrap(), p.id, NOW).unwrap();
        assert!(!state_of(&db, p.id).auto && state_of(&db, p.id).consent_at.is_none(), "consent withdrawn");
        site.on("GET", "/events/801", 200, &event(801, 10, 30, false));
        site.on("GET", "/events/801/registrations/me", 200, "null");
        let t = tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert_eq!(t.notices.iter().map(|n| (n.state, n.reason.clone())).collect::<Vec<_>>(), vec![("available", Some("no_consent".to_string()))]);
        let t = tick(&w, &ctx(&db, Some(&token), NOW + 600, &site), &mut zero());
        assert!(t.notices.is_empty(), "said once");
        assert!(site.writes().is_empty());
        assert_eq!(state_of(&db, p.id).state, "available");
        // Consent but the real send not armed: the same, never a write.
        let db2 = setup();
        let w2 = WriteState::default();
        let q = create(&db2, &w2, &site, 801, &[], true);
        let t = tick(&w2, &ctx(&db2, Some(&token), NOW, &site), &mut zero());
        assert_eq!((t.writes, t.notices[0].reason.as_deref()), (0, Some("disarmed")));
        assert_eq!(state_of(&db2, q.id).state, "available");
    }

    #[test]
    fn the_higher_priority_is_served_first_and_only_one_write_per_round() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let a = create(&db, &w, &site, 801, &[], true);
        let b = create(&db, &w, &site, 802, &[], true);
        shift(&db.lock().unwrap(), b.id, true, NOW).unwrap();
        assert_eq!(active(&db.lock().unwrap()).iter().map(|p| p.id).collect::<Vec<_>>(), vec![b.id, a.id]);
        for id in [801, 802] {
            site.on("GET", &format!("/events/{id}"), 200, &event(id, 1, 30, false));
            site.on("GET", &format!("/events/{id}/registrations/me"), 200, "null");
            site.on("POST", &format!("/events/{id}/registrations"), 201, "{}");
        }
        let t = tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert_eq!(t.writes, 1);
        assert_eq!(site.writes(), vec!["POST /events/802/registrations".to_string()], "802 first");
        // Within the 5 s interval the other one waits; after it, it goes.
        tick(&w, &ctx(&db, Some(&token), NOW + 2, &site), &mut zero());
        assert_eq!(site.writes().len(), 1);
        tick(&w, &ctx(&db, Some(&token), NOW + 10, &site), &mut zero());
        assert_eq!(site.writes().last().map(String::as_str), Some("POST /events/801/registrations"));
    }

    #[test]
    fn a_slot_that_frees_up_is_taken_in_order_and_the_others_dropped() {
        let db = setup();
        let token = Token::new(FAKE);
        let w = armed(&db, &token);
        let site = Site::default();
        let t0 = NOW + 3 * 86_400;
        let slots = |a: bool, b: bool| serde_json::json!([
            {"id": 11, "startDate": iso(t0), "endDate": iso(t0 + 1800), "registrations": if a { serde_json::json!([{"id": 1}]) } else { serde_json::json!([]) }},
            {"id": 12, "startDate": iso(t0 + 1800), "endDate": iso(t0 + 3600), "registrations": if b { serde_json::json!([{"id": 2}]) } else { serde_json::json!([]) }},
            {"id": 13, "startDate": iso(t0 + 3600), "endDate": iso(t0 + 5400), "registrations": []}
        ]).to_string();
        // The preview needs the slots as listed to the student.
        let a = myactivities::find(&db.lock().unwrap(), NOW, 803).unwrap();
        let reader = crate::myactivities::tests::Script::default();
        reader.on(&myactivities::slots_route(803), 200, &slots(true, true));
        myactivities::slots(&reader, &a, NOW);
        let p = create(&db, &w, &site, 803, &[12, 11], true);
        assert_eq!(p.slot_ids, vec![12, 11]);
        site.on("GET", "/events/803", 200, &event(803, 5, 16, true));
        site.on("GET", "/events*", 200, "[]");
        site.on("GET", "/events/803/slots", 200, &slots(true, true));
        tick(&w, &ctx(&db, Some(&token), NOW, &site), &mut zero());
        assert_eq!((state_of(&db, p.id).state.as_str(), site.writes().len()), ("full", 0), "both wanted slots taken: 13 is not wanted");
        // Slot 11 frees up (the second choice): taken, and only it.
        site.on("GET", "/events/803/slots", 200, &slots(false, true));
        site.on("POST", "/events/803/slots/11/registrations", 201, "{}");
        site.then("GET", "/events*", 200, &serde_json::json!([{"id": 803, "mySlotStartDate": iso(t0)}]).to_string());
        tick(&w, &ctx(&db, Some(&token), NOW + POLL_MIN_SECS, &site), &mut zero());
        assert_eq!(site.writes(), vec!["POST /events/803/slots/11/registrations".to_string()]);
        assert_eq!((state_of(&db, p.id).state.as_str(), state_of(&db, p.id).slot_id), ("registered", Some(11)), "read back: the student's slot is 11");
        site.on("GET", "/events/803/slots", 200, &slots(false, false));
        for k in 1..4 {
            tick(&w, &ctx(&db, Some(&token), NOW + POLL_MIN_SECS * (2 + k) * 4, &site), &mut zero());
        }
        assert_eq!(site.writes().len(), 1, "slot 12 freeing later changes nothing");
        assert_eq!(state_of(&db, p.id).state, "registered");
    }

    #[test]
    fn creation_refuses_what_is_not_eligible_or_over_the_cap() {
        let db = setup();
        let w = WriteState::default();
        let site = Site::default();
        let token = Token::new(FAKE);
        let c = ctx(&db, Some(&token), NOW, &site);
        assert_eq!(prepare(&w, &c, 999, &[], true).unwrap_err().code(), "my_prereg_unknown_event", "only sessions listed for the student");
        assert_eq!(prepare(&w, &c, 803, &[], true).unwrap_err().code(), "my_write_slots");
        assert_eq!(prepare(&w, &c, 801, &[4], true).unwrap_err().code(), "my_write_invalid");
        let p = prepare(&w, &c, 801, &[], true).unwrap();
        assert_eq!(p.account.as_deref(), Some("camille.martin@epitech.eu"));
        assert!(p.notes.contains(&"prereg_auto") && p.notes.contains(&"prereg_closed_app") && p.sent_data.contains(&"token"));
        assert!(!serde_json::to_string(&p).unwrap().contains("eyJhbGci"), "the token never leaves in a preview");
        commit(&w, &c, &p.nonce).unwrap();
        assert_eq!(commit(&w, &c, &p.nonce).unwrap_err().code(), "my_write_nonce_unknown", "a preview serves once");
        assert_eq!(prepare(&w, &c, 801, &[], false).unwrap_err().code(), "my_prereg_exists");
        // A closed session.
        assert_eq!(prepare(&w, &ctx(&db, Some(&token), NOW + 3 * 86_400 - 3600, &site), 802, &[], true).unwrap_err().code(), "my_prereg_closed");
        // The cap.
        for i in 0..(MAX_ACTIVE as i64) {
            db.lock().unwrap().execute("INSERT INTO my_prereg (event_id, title, start_iso, closes_at, state, created_at, updated_at) VALUES (?1, 'x', ?2, ?3, 'waiting', 1, 1)", params![9000 + i, iso(NOW + 86_400), NOW + 86_400]).unwrap();
        }
        assert_eq!(prepare(&w, &c, 802, &[], true).unwrap_err().code(), "my_prereg_cap");
        // Cancelled: no longer active, and kept with its result.
        let first = active(&db.lock().unwrap())[0].id;
        cancel(&db.lock().unwrap(), first, NOW).unwrap();
        assert_eq!(state_of(&db, first).state, "cancelled");
        assert!(cancel(&db.lock().unwrap(), first, NOW).is_err());
    }

    #[test]
    fn a_registration_made_by_hand_fulfils_the_request() {
        let db = setup();
        let w = WriteState::default();
        let site = Site::default();
        let p = create(&db, &w, &site, 801, &[], false);
        fulfilled(&db.lock().unwrap(), 801, None, "manual", NOW);
        let after = state_of(&db, p.id);
        assert_eq!((after.state.as_str(), after.result.as_deref()), ("registered", Some("registered_by_hand")));
        assert!(!due(&db.lock().unwrap(), NOW));
    }
}
