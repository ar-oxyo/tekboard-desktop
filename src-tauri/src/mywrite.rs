//! Compiled with the Cargo feature `my-write` (in the Release since 1.6.0): registering to, or
//! leaving, one MY Epitech session on the student's own account.
//!
//! Study and sources: `docs/alpha/MY-WRITE.md`. The only writes are the ones the site itself
//! makes when the student clicks: `POST` / `DELETE /events/{id}/registrations`, documented in the
//! site's public API description as "Register / Unregister current user to event".
//!
//! Every write goes through two steps. `prepare` builds the exact preview (what, where, when,
//! consequences, the request with the token masked) and a one-time nonce valid 60 s, kept in
//! memory. `commit` takes that nonce once, after the user confirmed in a dialog. Then a GET
//! reads the real state back. A dry run shows the request and sends nothing. The real send is a
//! switch: armed for one session (`arm`), or kept on across restarts (`REAL_KEY`, set when the
//! user turns the function on). One write every 5 s at most; no batch; Artix has no tool here.
//!
//! The token is a `Token`, which is neither `Serialize` nor printable: it only reaches the
//! `Authorization` header of the real transport. Every text that leaves this module is redacted.

use crate::error::{AppError, Result};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Duration;

/// Runtime switch "actions MY", off unless set to `on` in the settings table.
pub const SETTING_KEY: &str = "my_write_experimental";
/// The real send kept on across restarts (`on`), else armed per session only.
pub const REAL_KEY: &str = "my_write_real";
pub const NONCE_TTL_SECS: i64 = 60;
pub const MIN_INTERVAL_SECS: i64 = 5;
pub const USER_AGENT: &str = "TekBoard (personal desktop client, experimental write)";
pub const MASK: &str = crate::ai::secrets::TOKEN_MASK;
/// Sessions listed at most, nearest first.
const MAX_LISTED: usize = 60;
/// Previews waiting for a confirmation at most (older ones are dropped).
const MAX_PENDING: usize = 8;

// ───────────────────────────── token ─────────────────────────────

/// The MY Epitech access token. Deliberately not `Serialize`, not `Display`, and its `Debug`
/// shows nothing: the only way out is `expose`, used by the real transport for one header.
#[derive(Clone, PartialEq, Eq)]
pub struct Token(String);

impl Token {
    pub fn new(raw: impl Into<String>) -> Self {
        Token(raw.into())
    }
    fn expose(&self) -> &str {
        &self.0
    }
    /// The account the token is for (login or e-mail it carries), shown in the preview.
    pub fn account(&self) -> Option<String> {
        crate::myepitech::token_info(&self.0).and_then(|i| i.account).and_then(|a| crate::myactivities::clean(&a, 120))
    }
    /// Short digest, to tell whether the session changed without keeping a copy of the token.
    fn fingerprint(&self) -> [u8; 8] {
        use sha2::{Digest, Sha256};
        let d = Sha256::digest(self.0.as_bytes());
        let mut out = [0u8; 8];
        out.copy_from_slice(&d[..8]);
        out
    }
}

impl std::fmt::Debug for Token {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Token(<masqué>)")
    }
}

/// Removes the token, anything shaped like a JWT or a bearer value, and the saved API keys.
pub fn redact(text: &str, token: Option<&Token>) -> String {
    let mut out = text.to_string();
    if let Some(t) = token.filter(|t| t.0.len() >= 8) {
        out = out.replace(t.expose(), MASK);
    }
    crate::ai::secrets::scrub(&out)
}

// ───────────────────────────── transport ─────────────────────────────

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    Register,
    Unregister,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: &'static str,
    /// Path under the API root, built from a numeric id only.
    pub route: String,
    pub body: Option<&'static str>,
}

impl Request {
    pub fn write(action: Action, event_id: i64) -> Request {
        let route = format!("/events/{event_id}/registrations");
        match action {
            // The site sends `{}` with a JSON content type; the documentation lists no body.
            Action::Register => Request { method: "POST", route, body: Some("{}") },
            Action::Unregister => Request { method: "DELETE", route, body: None },
        }
    }
    /// A slot of a session: `POST` / `DELETE /events/{id}/slots/{slot}/registrations`, no body
    /// (the site's API description lists none).
    pub fn write_slot(action: Action, event_id: i64, slot_id: i64) -> Request {
        let route = format!("/events/{event_id}/slots/{slot_id}/registrations");
        Request { method: if action == Action::Register { "POST" } else { "DELETE" }, route, body: None }
    }
    pub fn for_target(action: Action, t: Target) -> Request {
        match t.slot_id {
            Some(slot) => Request::write_slot(action, t.event_id, slot),
            None => Request::write(action, t.event_id),
        }
    }
    pub fn read_back(event_id: i64) -> Request {
        Request { method: "GET", route: format!("/events/{event_id}/registrations/me"), body: None }
    }
    /// The session itself, fresh (seats, deadline) before a write.
    pub fn read_event(event_id: i64) -> Request {
        Request { method: "GET", route: format!("/events/{event_id}"), body: None }
    }
    pub fn read_slots(event_id: i64) -> Request {
        Request { method: "GET", route: crate::myactivities::slots_route(event_id), body: None }
    }
    /// The sessions registered to around `[from, to]`: they carry `mySlotStartDate`, the only
    /// documented way to read one's own slot back.
    pub fn read_mine_around(from: i64, to: i64) -> Request {
        let f = |t: i64| chrono::DateTime::from_timestamp(t, 0).map(|d| d.format("%Y-%m-%dT%H:%M:%S.000Z").to_string()).unwrap_or_default();
        Request { method: "GET", route: format!("/events?startDate={}&endDate={}&registered=me", f(from), f(to)), body: None }
    }
}

/// What a write is about: a session, or one slot of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    pub event_id: i64,
    pub slot_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct Response {
    /// HTTP status, or 0 when no answer came back.
    pub status: u16,
    pub body: String,
}

/// Where requests go. The real one is `Http`; tests use a recording mock.
pub trait Transport: Send + Sync {
    fn send(&self, token: &Token, req: &Request) -> Response;
    /// Spacing between two requests of one operation (the sync keeps 500 ms too).
    fn pause(&self) {
        std::thread::sleep(Duration::from_millis(500));
    }
}

pub struct Http;

const MAX_BODY: u64 = 256 * 1024;

impl Ctx<'_> {
    pub(crate) fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Transport for Http {
    fn send(&self, token: &Token, req: &Request) -> Response {
        // Tests never reach the network, whatever a test does by mistake: no read, no write.
        if cfg!(test) {
            return Response { status: 0, body: "network disabled in tests".into() };
        }
        let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).timeout_global(Some(Duration::from_secs(20))).user_agent(USER_AGENT).max_redirects(0).build().into();
        let url = format!("{}{}", crate::myepitech::API, req.route);
        let auth = format!("Bearer {}", token.expose());
        let sent = match req.method {
            "POST" => match req.body {
                Some(body) => agent.post(&url).header("Authorization", &auth).header("Accept", "application/json").header("Content-Type", "application/json").send(body),
                None => agent.post(&url).header("Authorization", &auth).header("Accept", "application/json").send_empty(),
            },
            "DELETE" => agent.delete(&url).header("Authorization", &auth).header("Accept", "application/json").call(),
            _ => agent.get(&url).header("Authorization", &auth).header("Accept", "application/json").call(),
        };
        match sent {
            Ok(mut r) => {
                let status = r.status().as_u16();
                let body = r.body_mut().with_config().limit(MAX_BODY).read_to_string().unwrap_or_default();
                Response { status, body: redact(&body, Some(token)) }
            }
            Err(e) => Response { status: 0, body: redact(&e.to_string(), Some(token)) },
        }
    }
}

/// What the user sees of a request: the token is never in it.
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RequestView {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<String>,
}

pub fn view(req: &Request) -> RequestView {
    let mut headers = vec![("Authorization".to_string(), format!("Bearer {MASK}")), ("Accept".to_string(), "application/json".to_string())];
    if req.body.is_some() {
        headers.push(("Content-Type".to_string(), "application/json".to_string()));
    }
    headers.push(("User-Agent".to_string(), USER_AGENT.to_string()));
    RequestView { method: req.method, url: format!("{}{}", crate::myepitech::API, req.route), headers, body: req.body.map(str::to_string) }
}

// ───────────────────────────── sessions from the cache ─────────────────────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct EventInfo {
    pub id: i64,
    pub title: String,
    pub module: Option<String>,
    pub start: String,
    pub end: Option<String>,
    /// Registrations and cap at the last sync, when MY Epitech gave them.
    pub registrations: Option<i64>,
    pub capacity: Option<i64>,
    pub seats_left: Option<i64>,
    pub full: bool,
    /// Hours before the start after which MY Epitech says registration closes (slots), if set.
    pub deadline_hours: Option<i64>,
    pub exam: bool,
    /// Sessions with slots are left to the site.
    pub slots: bool,
    /// `Some` when known: from the last sync, or read back on the site after a write here.
    pub registered: Option<bool>,
    /// When `registered` was read on the site after a write (Unix seconds), else it is the sync's.
    pub checked_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct EventList {
    pub events: Vec<EventInfo>,
    pub synced_at: Option<i64>,
    /// Why something is missing (`never synced`, `HTTP 403`…), in plain words for the UI.
    pub notes: Vec<String>,
}

fn cached(conn: &Connection, route: &str) -> std::result::Result<(Value, i64), String> {
    let row: Option<(i64, String, i64)> = conn.query_row("SELECT status, body, fetched_at FROM my_cache WHERE route = ?1", [route], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).ok();
    match row {
        None => Err("never synced".into()),
        Some((status, body, at)) if (200..300).contains(&status) => serde_json::from_str(&body).map(|v| (v, at)).map_err(|_| "unreadable answer".into()),
        Some((status, _, _)) => Err(format!("HTTP {status}")),
    }
}

fn instant(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.timestamp())
}

/// Longest title or module code kept from the site (cut, never trusted to be short).
const MAX_TEXT: usize = 200;
const MAX_CODE: usize = 40;

fn event_of(v: &Value) -> Option<EventInfo> {
    let id = v["id"].as_i64().filter(|i| *i > 0)?;
    let start = v["startDate"].as_str()?.to_string();
    instant(&start)?;
    let cut = |s: &str, n: usize| s.chars().take(n).collect::<String>();
    let text = |k: &str| v[k].as_str().and_then(|s| crate::myactivities::clean(s, MAX_TEXT));
    // An end that is not a date is no end (the overlap check reads it).
    let end = v["endDate"].as_str().filter(|s| instant(s).is_some()).map(str::to_string);
    let registrations = v["registrationsCount"].as_i64().filter(|n| *n >= 0);
    let capacity = v["maxCapacity"].as_i64().or_else(|| v["maxRegistrations"].as_i64()).filter(|c| *c > 0);
    let seats_left = registrations.zip(capacity).map(|(r, c)| (c - r).max(0));
    Some(EventInfo {
        id,
        title: text("fullTitle").or_else(|| text("title")).or_else(|| text("activityName")).unwrap_or_else(|| format!("#{id}")),
        module: text("unitCode").map(|m| cut(&m, MAX_CODE)),
        start,
        end,
        registrations,
        capacity,
        seats_left,
        full: seats_left == Some(0),
        deadline_hours: v["registrationDeadlineHours"].as_i64().filter(|h| *h > 0),
        exam: v["isExam"].as_bool() == Some(true),
        slots: v["activitySlotsEnabled"].as_bool() == Some(true),
        registered: None,
        checked_at: None,
    })
}

/// Sessions still ahead, from the last sync: the campus list of the student's modules and the
/// ones they are registered to. Calendar entries (holidays, school events) are not sessions.
pub fn open_events(conn: &Connection, now: i64) -> EventList {
    let mut out = EventList::default();
    let listed = cached(conn, crate::mydata::EVENTS);
    let mine = cached(conn, crate::mydata::MY_EVENTS);
    let registered_ids: Option<Vec<i64>> = mine.as_ref().ok().map(|(v, _)| v.as_array().into_iter().flatten().filter_map(|e| e["id"].as_i64()).collect());
    if let Err(why) = &listed {
        out.notes.push(format!("sessions of your modules: {why}"));
    }
    if let Err(why) = &mine {
        out.notes.push(format!("sessions you are registered to: {why}"));
    }
    out.synced_at = [listed.as_ref().ok().map(|x| x.1), mine.as_ref().ok().map(|x| x.1)].into_iter().flatten().min();
    let mut seen = std::collections::HashSet::new();
    for (v, _) in [mine.ok(), listed.ok()].into_iter().flatten() {
        for e in v.as_array().into_iter().flatten() {
            if e["isCalendarEvent"].as_bool() == Some(true) {
                continue;
            }
            let Some(mut info) = event_of(e) else { continue };
            if instant(&info.start).is_none_or(|s| s <= now) || !seen.insert(info.id) {
                continue;
            }
            info.registered = registered_ids.as_ref().map(|ids| ids.contains(&info.id));
            out.events.push(info);
        }
    }
    out.events.sort_by_key(|e| instant(&e.start).unwrap_or(i64::MAX));
    out.events.truncate(MAX_LISTED);
    out
}

/// Registered sessions overlapping `event` (titles), from the last sync, as the site warns.
fn overlaps(conn: &Connection, event: &EventInfo) -> Vec<String> {
    let (Some(s), Some(e)) = (instant(&event.start), event.end.as_deref().and_then(instant)) else { return vec![] };
    let Ok((mine, _)) = cached(conn, crate::mydata::MY_EVENTS) else { return vec![] };
    mine.as_array()
        .into_iter()
        .flatten()
        .filter_map(event_of)
        .filter(|o| o.id != event.id)
        .filter(|o| matches!((instant(&o.start), o.end.as_deref().and_then(instant)), (Some(os), Some(oe)) if s < oe && os < e))
        .map(|o| o.title)
        .collect()
}

// ───────────────────────────── state ─────────────────────────────

struct Pending {
    action: Action,
    target: Target,
    title: String,
    /// Start of the slot (Unix seconds), to read it back.
    slot_start: Option<i64>,
    /// Window of the `registered=me` read-back of a slot.
    around: (i64, i64),
    created_at: i64,
    dry_run: bool,
    session: Option<[u8; 8]>,
    request: Request,
}

#[derive(Default)]
struct Inner {
    pending: HashMap<String, Pending>,
    /// Fingerprint of the session the real send was armed for. Memory only.
    armed: Option<[u8; 8]>,
    /// The real send kept on (`REAL_KEY`): armed for any session.
    real: bool,
    last_write: Option<i64>,
    /// A write is on its way (by hand or scheduled): never two at once.
    writing: bool,
    /// State read on the site after a write here: event id → (registered, when).
    verified: HashMap<i64, (bool, i64)>,
    /// Pre-registrations waiting for their confirmation: nonce → (created at, draft).
    drafts: HashMap<String, (i64, crate::myprereg::Draft)>,
    /// The pre-registration scheduler: when it looks next, and why it waits.
    sched_next: Option<i64>,
    sched_wait: Option<&'static str>,
}

/// Lives beside `AppState` (managed only when the feature is compiled).
#[derive(Default)]
pub struct WriteState {
    inner: Mutex<Inner>,
}

impl WriteState {
    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }
    /// Everything back to a fresh session: nothing armed, nothing waiting.
    pub fn reset(&self) {
        let mut g = self.lock();
        g.pending.clear();
        g.drafts.clear();
        g.armed = None;
        g.real = false;
    }
    /// Reads the kept switch (at start, and when the function is turned on).
    pub fn load(&self, conn: &Connection) {
        self.lock().real = enabled(conn) && crate::db::get_setting(conn, REAL_KEY).ok().flatten().as_deref() == Some("on");
    }
    pub fn armed_for(&self, token: Option<&Token>) -> bool {
        let g = self.lock();
        match (g.armed, token) {
            (_, None) => false,
            (Some(a), Some(t)) if a == t.fingerprint() => true,
            _ => g.real,
        }
    }
    pub fn last_write(&self) -> Option<i64> {
        self.lock().last_write
    }
    /// Sessions from the cache, with what was read on the site after a write here.
    pub fn merge_verified(&self, list: &mut EventList) {
        let g = self.lock();
        for e in &mut list.events {
            if let Some((registered, at)) = g.verified.get(&e.id) {
                e.registered = Some(*registered);
                e.checked_at = Some(*at);
            }
        }
    }
    /// Takes the right to write now: refused within `MIN_INTERVAL_SECS` of the previous write
    /// or while another one is on its way. `release_write` gives it back.
    pub(crate) fn reserve_write(&self, now: i64) -> Result<()> {
        let mut g = self.lock();
        if g.writing {
            return Err(AppError::new("my_write_busy", "Une autre écriture MY Epitech est en cours : réessaie dans quelques secondes."));
        }
        if let Some(wait) = g.last_write.map(|last| MIN_INTERVAL_SECS - (now - last)).filter(|w| *w > 0) {
            return Err(AppError::new("my_write_rate_limited", format!("Une action toutes les {MIN_INTERVAL_SECS} s au plus : réessaie dans {wait} s.")));
        }
        g.last_write = Some(now);
        g.writing = true;
        Ok(())
    }
    pub(crate) fn release_write(&self) {
        self.lock().writing = false;
    }
    pub(crate) fn put_draft(&self, nonce: &str, now: i64, draft: crate::myprereg::Draft) {
        let mut g = self.lock();
        g.drafts.retain(|_, (at, _)| now - *at <= NONCE_TTL_SECS);
        while g.drafts.len() >= MAX_PENDING {
            let Some(oldest) = g.drafts.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| k.clone()) else { break };
            g.drafts.remove(&oldest);
        }
        g.drafts.insert(nonce.to_string(), (now, draft));
    }
    /// The draft of a confirmed pre-registration preview: once, within `NONCE_TTL_SECS`.
    pub(crate) fn take_draft(&self, nonce: &str, now: i64) -> Result<crate::myprereg::Draft> {
        let Some((at, d)) = self.lock().drafts.remove(nonce) else {
            return Err(AppError::new("my_write_nonce_unknown", "Cet aperçu a déjà servi ou n'existe pas : recommence."));
        };
        if now - at > NONCE_TTL_SECS {
            return Err(AppError::new("my_write_nonce_expired", "Aperçu expiré (plus de 60 s) : recommence."));
        }
        Ok(d)
    }
    pub(crate) fn set_sched(&self, next: Option<i64>, wait: Option<&'static str>) {
        let mut g = self.lock();
        g.sched_next = next;
        g.sched_wait = wait;
    }
    /// When the scheduler looks next, and why it waits (`session`, `disabled`…).
    pub fn sched(&self) -> (Option<i64>, Option<&'static str>) {
        let g = self.lock();
        (g.sched_next, g.sched_wait)
    }
}

pub fn enabled(conn: &Connection) -> bool {
    crate::db::get_setting(conn, SETTING_KEY).ok().flatten().as_deref() == Some("on")
}

/// Turning the function on keeps the real send on (each action still has its preview and its
/// confirmation); turning it off disarms everything and drops every preview.
pub fn set_enabled(conn: &Connection, state: &WriteState, on: bool) -> Result<()> {
    crate::db::set_setting(conn, SETTING_KEY, if on { "on" } else { "off" })?;
    if on {
        crate::db::set_setting(conn, REAL_KEY, "on")?;
        state.load(conn);
    } else {
        state.reset();
    }
    Ok(())
}

pub(crate) fn disabled() -> AppError {
    AppError::new("my_write_disabled", "Les inscriptions depuis TekBoard sont désactivées : active-les dans Planning › Inscriptions.")
}

pub(crate) fn not_connected() -> AppError {
    AppError::new("my_not_connected", "Pas connecté à MY Epitech : synchronise d'abord pour ouvrir une session.")
}

fn unauthorized() -> AppError {
    AppError::new("my_unauthorized", "MY Epitech refuse la session : reconnecte-toi, puis réessaie.")
}

/// The real send on (kept across restarts) or off (dry run, also kept).
pub fn arm(conn: &Connection, state: &WriteState, token: Option<&Token>, on: bool) -> Result<()> {
    if !on {
        crate::db::set_setting(conn, REAL_KEY, "off")?;
        let mut g = state.lock();
        g.armed = None;
        g.real = false;
        return Ok(());
    }
    if !enabled(conn) {
        return Err(disabled());
    }
    let t = token.ok_or_else(not_connected)?;
    crate::db::set_setting(conn, REAL_KEY, "on")?;
    let mut g = state.lock();
    g.armed = Some(t.fingerprint());
    g.real = true;
    Ok(())
}

// ───────────────────────────── prepare ─────────────────────────────

pub struct Ctx<'a> {
    /// Locked only for the reads from the cache, never during a request.
    pub db: &'a Mutex<Connection>,
    pub token: Option<&'a Token>,
    pub now: i64,
    pub transport: &'a dyn Transport,
}

/// Where requests go, shown in the preview.
pub const DESTINATION: &str = "my.epitech.eu";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Preview {
    pub nonce: String,
    pub expires_at: i64,
    pub action: Action,
    /// Shown only: confirming sends nothing.
    pub dry_run: bool,
    pub event: EventInfo,
    /// The slot, for a session with slots.
    pub slot: Option<crate::myactivities::Slot>,
    pub request: RequestView,
    /// Host the request goes to.
    pub destination: &'static str,
    /// Account the session token is for, when it says so.
    pub account: Option<String>,
    /// What leaves TekBoard, as codes the UI words (`token`, `event_id`, `slot_id`, `empty_body`,
    /// `no_body`, `user_agent`).
    pub sent_data: Vec<&'static str>,
    /// Registration state just before: read on the site (real send), or from the last sync.
    pub registered: Option<bool>,
    /// `site`, `sync` or `unknown`.
    pub state_source: &'static str,
    /// Consequences and warnings, as codes the UI words (`deadline`, `exam`, `attendance`…).
    pub notes: Vec<&'static str>,
    /// Registered sessions at the same time (the site asks before going on).
    pub overlaps: Vec<String>,
}

pub(crate) fn new_nonce() -> Result<String> {
    nonce()
}

/// 128 random bits from the system. Fails closed: no nonce, no preview (never a weak one).
fn nonce() -> Result<String> {
    let mut b = [0u8; 16];
    #[cfg(unix)]
    let got = {
        use std::io::Read;
        std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b)).map_err(|e| e.to_string())
    };
    #[cfg(windows)]
    let got = getrandom::fill(&mut b).map_err(|e| e.to_string());
    got.map_err(|e| AppError::new("my_write_random", format!("Aléa système indisponible : {e}")))?;
    if b.iter().all(|x| *x == 0) {
        return Err(AppError::new("my_write_random", "Aléa système indisponible."));
    }
    Ok(b.iter().map(|x| format!("{x:02x}")).collect())
}

/// What `GET …/registrations/me` says for `event_id`: `null` → not registered, the registration
/// (a positive numeric `id`, and the same `eventId` when it gives one) → registered. Anything else,
/// including a registration for another session, is unknown: never taken as a confirmation.
pub(crate) fn registered_from(body: &str, event_id: i64) -> Option<bool> {
    match serde_json::from_str::<Value>(body).ok()? {
        Value::Null => Some(false),
        Value::Object(m) => {
            let id_ok = m.get("id").and_then(Value::as_i64).is_some_and(|i| i > 0);
            let event_ok = match m.get("eventId") {
                None | Some(Value::Null) => true,
                Some(e) => e.as_i64() == Some(event_id),
            };
            (id_ok && event_ok).then_some(true)
        }
        _ => None,
    }
}

/// From a `registered=me` list: `Some(None)` → not registered to `event_id`, `Some(Some(t))` →
/// registered with the slot starting at `t`. Unknown (`None`) when the answer is no list, or the
/// session is there without a slot.
pub(crate) fn my_slot_from(body: &str, event_id: i64) -> Option<Option<i64>> {
    let v: Value = serde_json::from_str(body).ok()?;
    let list = v.as_array()?;
    match list.iter().find(|e| e["id"].as_i64() == Some(event_id)) {
        None => Some(None),
        Some(e) => e["mySlotStartDate"].as_str().and_then(instant).map(Some),
    }
}

/// `registered` for one slot, from `my_slot_from`.
fn slot_state(mine: Option<Option<i64>>, slot_start: i64) -> Option<bool> {
    mine.map(|m| m == Some(slot_start))
}

fn around(event: &EventInfo) -> (i64, i64) {
    let start = instant(&event.start).unwrap_or(0);
    let end = event.end.as_deref().and_then(instant).unwrap_or(start + 12 * 3600);
    (start - 3600, end + 3600)
}

/// First step: the exact preview and a nonce, for a session (no slot).
pub fn prepare(state: &WriteState, ctx: &Ctx, action: Action, event_id: i64) -> Result<Preview> {
    prepare_target(state, ctx, action, Target { event_id, slot_id: None })
}

/// First step: the exact preview and a nonce. Only for a session MY Epitech lists for the
/// student (`audience=mine`, kept by the sync), and to register only while it is open, before
/// its deadline and not full. In a dry run nothing is requested at all; with the real send armed,
/// the current state and the session are read first (no double registration, fresh seats).
pub fn prepare_target(state: &WriteState, ctx: &Ctx, action: Action, target: Target) -> Result<Preview> {
    let event_id = target.event_id;
    if event_id <= 0 || target.slot_id.is_some_and(|s| s <= 0) {
        return Err(AppError::new("my_write_invalid", "Identifiant de séance invalide."));
    }
    let (on, list, overlapping) = {
        let conn = ctx.conn();
        let list = open_events(&conn, ctx.now);
        let overlapping = list.events.iter().find(|e| e.id == event_id).map(|e| overlaps(&conn, e)).unwrap_or_default();
        (enabled(&conn), list, overlapping)
    };
    if !on {
        return Err(disabled());
    }
    let Some(mut event) = list.events.into_iter().find(|e| e.id == event_id) else {
        return Err(AppError::new("my_write_unknown_event", "Cette séance n'est pas (ou plus) dans tes données synchronisées à venir : synchronise, puis réessaie."));
    };
    match (event.slots, target.slot_id) {
        (true, None) => return Err(AppError::new("my_write_slots", "Séance à créneaux : choisis un créneau dans la liste de la séance.")),
        (false, Some(_)) => return Err(AppError::new("my_write_invalid", "Cette séance n'a pas de créneaux.")),
        _ => {}
    }
    let dry_run = !state.armed_for(ctx.token);
    let request = Request::for_target(action, target);
    let window = around(&event);
    // Armed: what MY Epitech says now. A dry run asks nothing and uses what is known.
    let (registered, source) = if dry_run {
        let known = if target.slot_id.is_some() { None } else { event.registered };
        (known, if known.is_some() { "sync" } else { "unknown" })
    } else {
        let token = ctx.token.ok_or_else(not_connected)?;
        let now_state = match target.slot_id {
            None => {
                let r = ctx.transport.send(token, &Request::read_back(event_id));
                if r.status == 401 {
                    return Err(unauthorized());
                }
                (r.status == 200).then(|| registered_from(&r.body, event_id)).flatten()
            }
            Some(_) => {
                let r = ctx.transport.send(token, &Request::read_slots(event_id));
                if r.status == 401 {
                    return Err(unauthorized());
                }
                if r.status == 200 {
                    crate::myactivities::remember_slots(event_id, ctx.now, &r.body);
                }
                ctx.transport.pause();
                let m = ctx.transport.send(token, &Request::read_mine_around(window.0, window.1));
                let mine = (m.status == 200).then(|| my_slot_from(&m.body, event_id)).flatten();
                let start = crate::myactivities::known_slots_of(event_id, event.deadline_hours, None, ctx.now).and_then(|v| v.into_iter().find(|s| Some(s.id) == target.slot_id)).and_then(|s| instant(&s.start));
                if action == Action::Register && matches!(mine, Some(Some(t)) if Some(t) != start) {
                    return Err(AppError::new("my_write_other_slot", "MY Epitech dit que tu as déjà un autre créneau dans cette séance : libère-le d'abord, sur le site ou ici."));
                }
                start.and_then(|s| slot_state(mine, s))
            }
        };
        // The session itself, fresh: seats and deadline as they are now.
        ctx.transport.pause();
        let fresh = ctx.transport.send(token, &Request::read_event(event_id));
        if fresh.status == 200 {
            if let Some(f) = serde_json::from_str::<Value>(&fresh.body).ok().as_ref().and_then(event_of).filter(|f| f.id == event_id) {
                (event.registrations, event.capacity, event.seats_left, event.full, event.deadline_hours) = (f.registrations, f.capacity, f.seats_left, f.full, f.deadline_hours);
            }
        }
        let fallback = if target.slot_id.is_some() { None } else { event.registered };
        (now_state.or(fallback), if now_state.is_some() { "site" } else if fallback.is_some() { "sync" } else { "unknown" })
    };
    match (action, registered, source) {
        (Action::Register, Some(true), "site") => return Err(AppError::new("my_write_already", "MY Epitech dit que tu es déjà inscrit à cette séance : rien à faire.")),
        (Action::Unregister, Some(false), "site") => return Err(AppError::new("my_write_not_registered", "MY Epitech dit que tu n'es pas inscrit à cette séance : rien à faire.")),
        _ => {}
    }
    // The slot asked for, as last read.
    let slot = match target.slot_id {
        None => None,
        Some(id) => {
            let known = crate::myactivities::known_slots_of(event_id, event.deadline_hours, None, ctx.now);
            let Some(s) = known.and_then(|v| v.into_iter().find(|s| s.id == id)) else {
                return Err(AppError::new("my_write_unknown_slot", "Créneau inconnu ou lu il y a trop longtemps : rouvre les créneaux de la séance, puis réessaie."));
            };
            Some(s)
        }
    };
    // Eligibility: never a registration to a session closed, past its deadline, or full.
    if action == Action::Register {
        let start = instant(&event.start).unwrap_or(0);
        let closes = crate::myactivities::closes_at(start, event.end.as_deref().and_then(instant), event.deadline_hours, event.slots);
        match &slot {
            Some(s) if ctx.now >= s.closes_at => return Err(closed()),
            Some(s) if s.taken == Some(true) => return Err(full()),
            None if ctx.now >= closes => return Err(closed()),
            None if event.full => return Err(full()),
            _ => {}
        }
    }
    event.registered = if target.slot_id.is_some() { event.registered.or(registered) } else { registered };
    let mut notes = Vec::new();
    if action == Action::Register {
        if event.deadline_hours.is_some() {
            notes.push("deadline");
        }
        notes.push("attendance");
        notes.push("unregister_limits");
    } else {
        notes.push("unregister_final");
    }
    if event.exam {
        notes.push("exam");
    }
    notes.push("notified");
    let overlaps = if action == Action::Register { overlapping } else { vec![] };
    let mut sent_data = vec!["token", "event_id"];
    if target.slot_id.is_some() {
        sent_data.push("slot_id");
    }
    sent_data.push(if request.body.is_some() { "empty_body" } else { "no_body" });
    sent_data.push("user_agent");
    let nonce = nonce()?;
    let slot_start = slot.as_ref().and_then(|s| instant(&s.start));
    let pending = Pending { action, target, title: event.title.clone(), slot_start, around: window, created_at: ctx.now, dry_run, session: ctx.token.map(Token::fingerprint), request: request.clone() };
    {
        let mut g = state.lock();
        g.pending.retain(|_, p| ctx.now - p.created_at <= NONCE_TTL_SECS);
        while g.pending.len() >= MAX_PENDING {
            let Some(oldest) = g.pending.iter().min_by_key(|(_, p)| p.created_at).map(|(k, _)| k.clone()) else { break };
            g.pending.remove(&oldest);
        }
        g.pending.insert(nonce.clone(), pending);
    }
    Ok(Preview {
        nonce,
        expires_at: ctx.now + NONCE_TTL_SECS,
        action,
        dry_run,
        event,
        slot,
        request: view(&request),
        destination: DESTINATION,
        account: ctx.token.and_then(Token::account),
        sent_data,
        registered,
        state_source: source,
        notes,
        overlaps,
    })
}

fn closed() -> AppError {
    AppError::new("my_write_closed", "Les inscriptions à cette séance sont fermées (date limite passée) : TekBoard n'envoie rien.")
}

fn full() -> AppError {
    AppError::new("my_write_full", "Séance complète : TekBoard n'envoie rien. Une préinscription peut attendre qu'une place se libère.")
}

/// The dialog was closed without confirming: the preview is dropped.
pub fn cancel(state: &WriteState, nonce: &str) {
    state.lock().pending.remove(nonce);
}

// ───────────────────────────── commit ─────────────────────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WriteError {
    /// `unauthorized`, `forbidden`, `not_found`, `already`, `not_registered`, `past`, `closed`,
    /// `forced`, `assessed`, `not_in_module`, `other_session`, `full`, `rate_limited`, `server`,
    /// `network`, `rejected`.
    pub kind: &'static str,
    pub status: u16,
    /// MY Epitech's own message, redacted and cut, for what is not mapped.
    pub server_message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub action: Action,
    pub event_id: i64,
    pub slot_id: Option<i64>,
    pub dry_run: bool,
    /// A request left TekBoard.
    pub sent: bool,
    pub request: RequestView,
    /// HTTP status of the write, when an answer came back.
    pub http_status: Option<u16>,
    pub error: Option<WriteError>,
    /// State read on the site after the write; `None` when it could not be read.
    pub registered: Option<bool>,
    pub checked_at: Option<i64>,
    /// The state read back is the one asked for.
    pub confirmed: bool,
}

/// The server's message, redacted whole first and only then cut: a cut never leaves half a token.
fn server_message(body: &str, token: Option<&Token>) -> Option<String> {
    let v: Value = serde_json::from_str(body).ok()?;
    let m = &v["message"];
    let text = m.as_str().map(str::to_string).or_else(|| m.as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join("; ")))?;
    Some(redact(&text, token).chars().take(200).collect())
}

/// HTTP answer of a write → what the UI says. Messages are the ones the site translates.
pub fn map_error(status: u16, body: &str, token: Option<&Token>) -> Option<WriteError> {
    if (200..300).contains(&status) {
        return None;
    }
    let message = server_message(body, token);
    let low = message.as_deref().unwrap_or("").to_lowercase();
    let has = |s: &str| low.contains(s);
    let kind = match status {
        0 => "network",
        401 => "unauthorized",
        429 => "rate_limited",
        s if s >= 500 => "server",
        _ if has("assessed") => "assessed",
        _ if has("force registered") => "forced",
        _ if has("unregistration period") || has("registration period") || has("closed") => "closed",
        _ if has("past events") => "past",
        _ if has("another session") => "other_session",
        _ if has("already registered") => "already",
        _ if has("not registered to the unit") => "not_in_module",
        _ if has("not registered to this event") || has("registration not found") => "not_registered",
        _ if has("full") || has("capacity") || has("no seat") || has("no more") => "full",
        403 => "forbidden",
        404 => "not_found",
        _ => "rejected",
    };
    Some(WriteError { kind, status, server_message: message })
}

/// What one write is, for `perform`.
pub(crate) struct Write {
    pub action: Action,
    pub target: Target,
    pub slot_start: Option<i64>,
    pub around: (i64, i64),
    pub request: Request,
}

/// Sends one write, then reads the real state back. The caller holds `reserve_write`.
pub(crate) fn perform(ctx: &Ctx, token: &Token, w: &Write) -> Outcome {
    let mut out = Outcome { action: w.action, event_id: w.target.event_id, slot_id: w.target.slot_id, dry_run: false, sent: true, request: view(&w.request), http_status: None, error: None, registered: None, checked_at: None, confirmed: false };
    let answer = ctx.transport.send(token, &w.request);
    out.http_status = (answer.status != 0).then_some(answer.status);
    out.error = map_error(answer.status, &answer.body, Some(token));
    if answer.status != 401 {
        ctx.transport.pause();
        out.registered = match (w.target.slot_id, w.slot_start) {
            (None, _) => {
                let back = ctx.transport.send(token, &Request::read_back(w.target.event_id));
                (back.status == 200).then(|| registered_from(&back.body, w.target.event_id)).flatten()
            }
            (Some(_), Some(start)) => {
                let back = ctx.transport.send(token, &Request::read_mine_around(w.around.0, w.around.1));
                (back.status == 200).then(|| slot_state(my_slot_from(&back.body, w.target.event_id), start)).flatten()
            }
            (Some(_), None) => None,
        };
        out.checked_at = out.registered.map(|_| ctx.now);
    }
    out.confirmed = out.registered == Some(w.action == Action::Register);
    out
}

/// After a write, by hand or scheduled: what was read back, the journal, the pre-registration
/// it fulfils, and the slots to read again.
pub(crate) fn settle(state: &WriteState, ctx: &Ctx, origin: &str, title: &str, out: &Outcome) {
    if let (Some(r), Some(at)) = (out.registered, out.checked_at) {
        // A slot left keeps the session registered only if another slot is held: unknown here.
        if out.slot_id.is_none() || r || out.action == Action::Register {
            state.lock().verified.insert(out.event_id, (r, at));
        }
    }
    let conn = ctx.conn();
    journal(&conn, ctx.now, origin, title, out, ctx.token);
    if out.confirmed && out.action == Action::Register {
        crate::myprereg::fulfilled(&conn, out.event_id, out.slot_id, origin, ctx.now);
    }
    if out.slot_id.is_some() && out.sent {
        crate::myactivities::forget_slots(out.event_id);
    }
}

/// Second step: only with a nonce from `prepare`, once, within 60 s, 5 s after the previous
/// write at least, never during another one. A dry run returns the request it would have sent
/// and calls nothing.
pub fn commit(state: &WriteState, ctx: &Ctx, nonce: &str) -> Result<Outcome> {
    if !enabled(&ctx.conn()) {
        return Err(disabled());
    }
    {
        let g = state.lock();
        if !g.pending.contains_key(nonce) {
            return Err(AppError::new("my_write_nonce_unknown", "Cet aperçu a déjà servi ou n'existe pas : prépare l'action à nouveau."));
        }
    }
    state.reserve_write(ctx.now)?;
    let result = commit_reserved(state, ctx, nonce);
    state.release_write();
    result
}

fn commit_reserved(state: &WriteState, ctx: &Ctx, nonce: &str) -> Result<Outcome> {
    let pending = {
        let mut g = state.lock();
        let Some(p) = g.pending.remove(nonce) else {
            return Err(AppError::new("my_write_nonce_unknown", "Cet aperçu a déjà servi ou n'existe pas : prépare l'action à nouveau."));
        };
        if ctx.now - p.created_at > NONCE_TTL_SECS {
            return Err(AppError::new("my_write_nonce_expired", "Aperçu expiré (plus de 60 s) : prépare l'action à nouveau."));
        }
        p
    };
    if pending.dry_run {
        let out = Outcome { action: pending.action, event_id: pending.target.event_id, slot_id: pending.target.slot_id, dry_run: true, sent: false, request: view(&pending.request), http_status: None, error: None, registered: None, checked_at: None, confirmed: false };
        settle(state, ctx, "manual", &pending.title, &out);
        return Ok(out);
    }
    let token = ctx.token.ok_or_else(not_connected)?;
    if pending.session != Some(token.fingerprint()) {
        return Err(AppError::new("my_write_session_changed", "La session MY Epitech a changé depuis l'aperçu : rien n'a été envoyé, prépare l'action à nouveau."));
    }
    if !state.armed_for(Some(token)) {
        return Err(AppError::new("my_write_disarmed", "L'envoi réel a été désarmé depuis l'aperçu : rien n'a été envoyé."));
    }
    let w = Write { action: pending.action, target: pending.target, slot_start: pending.slot_start, around: pending.around, request: pending.request };
    let out = perform(ctx, token, &w);
    settle(state, ctx, "manual", &pending.title, &out);
    Ok(out)
}

// ───────────────────────────── journal ─────────────────────────────

/// Writes kept in the local journal, in days.
pub const JOURNAL_DAYS: i64 = 90;
const JOURNAL_MAX: u32 = 500;

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct JournalEntry {
    pub id: i64,
    pub at: i64,
    /// `manual` (confirmed in a dialog) or `auto` (a pre-registration with consent).
    pub origin: String,
    pub action: String,
    pub method: String,
    /// Path under the API root (ids only).
    pub route: String,
    pub event_id: i64,
    pub slot_id: Option<i64>,
    pub title: String,
    pub dry_run: bool,
    pub sent: bool,
    pub status: Option<i64>,
    /// `dry_run`, `confirmed`, `unknown` (not read back), `mismatch`, or an error kind.
    pub outcome: String,
    pub detail: Option<String>,
}

/// One line per write (and dry run), redacted; older than `JOURNAL_DAYS` is dropped.
pub(crate) fn journal(conn: &Connection, now: i64, origin: &str, title: &str, out: &Outcome, token: Option<&Token>) {
    let outcome = if out.dry_run {
        "dry_run"
    } else if out.confirmed {
        "confirmed"
    } else if let Some(e) = &out.error {
        e.kind
    } else if out.registered.is_none() {
        "unknown"
    } else {
        "mismatch"
    };
    let route = out.request.url.strip_prefix(crate::myepitech::API).unwrap_or(&out.request.url);
    let r = |s: &str, n: usize| redact(s, token).chars().take(n).collect::<String>();
    let detail = out.error.as_ref().and_then(|e| e.server_message.as_deref()).map(|m| r(m, 200));
    let action = if out.action == Action::Register { "register" } else { "unregister" };
    let _ = conn.execute(
        "INSERT INTO my_write_log (at, origin, action, method, route, event_id, slot_id, title, dry_run, sent, status, outcome, detail) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
        rusqlite::params![now, r(origin, 10), action, out.request.method, r(route, 200), out.event_id, out.slot_id, r(title, 200), out.dry_run, out.sent, out.http_status.map(i64::from), outcome, detail],
    );
    purge_journal(conn, now);
}

pub fn purge_journal(conn: &Connection, now: i64) {
    let _ = conn.execute("DELETE FROM my_write_log WHERE at < ?1", [now - JOURNAL_DAYS * 86_400]);
}

pub fn journal_list(conn: &Connection, now: i64) -> Vec<JournalEntry> {
    purge_journal(conn, now);
    let Ok(mut stmt) = conn.prepare("SELECT id, at, origin, action, method, route, event_id, slot_id, title, dry_run, sent, status, outcome, detail FROM my_write_log ORDER BY at DESC, id DESC LIMIT ?1") else { return vec![] };
    stmt.query_map([JOURNAL_MAX], |r| {
        Ok(JournalEntry { id: r.get(0)?, at: r.get(1)?, origin: r.get(2)?, action: r.get(3)?, method: r.get(4)?, route: r.get(5)?, event_id: r.get(6)?, slot_id: r.get(7)?, title: r.get(8)?, dry_run: r.get(9)?, sent: r.get(10)?, status: r.get(11)?, outcome: r.get(12)?, detail: r.get(13)? })
    })
    .map(|rows| rows.flatten().collect())
    .unwrap_or_default()
}

pub fn journal_clear(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM my_write_log", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;

    const FAKE: &str = "eyJhbGciOiJub25lIn0.eyJsb2dpbiI6ImZha2VAZXhhbXBsZS5pbnZhbGlkIn0.ZmFrZS1zaWduYXR1cmU";

    /// Records every request and answers from a script (`(method, route prefix) → response`).
    #[derive(Default)]
    struct Mock {
        calls: Mutex<Vec<Request>>,
        answers: Mutex<Vec<(&'static str, u16, String)>>,
    }

    impl Mock {
        fn answer(&self, method: &'static str, status: u16, body: &str) {
            self.answers.lock().unwrap().push((method, status, body.to_string()));
        }
        fn calls(&self) -> Vec<Request> {
            self.calls.lock().unwrap().clone()
        }
    }

    impl Transport for Mock {
        fn send(&self, _token: &Token, req: &Request) -> Response {
            self.calls.lock().unwrap().push(req.clone());
            let mut a = self.answers.lock().unwrap();
            match a.iter().position(|(m, _, _)| *m == req.method) {
                Some(i) => {
                    let (_, status, body) = a.remove(i);
                    Response { status, body }
                }
                None => Response { status: 0, body: "no scripted answer".into() },
            }
        }
        fn pause(&self) {}
    }

    const NOW: i64 = 1_795_000_000; // 2026-11-17

    fn iso(t: i64) -> String {
        chrono::DateTime::from_timestamp(t, 0).unwrap().to_rfc3339()
    }

    fn setup() -> Mutex<Connection> {
        let conn = db::open_in_memory().unwrap();
        let events = serde_json::json!([
            {"id": 501, "fullTitle": "Kick-off - Bootstrap", "startDate": iso(NOW + 86_400), "endDate": iso(NOW + 90_000), "unitCode": "G-CPE-100", "registrationsCount": 18, "maxCapacity": 20, "isExam": false, "activitySlotsEnabled": false, "isCalendarEvent": false, "registrationDeadlineHours": 0},
            {"id": 502, "fullTitle": "Follow-up - full", "startDate": iso(NOW + 2 * 86_400), "endDate": iso(NOW + 2 * 86_400 + 3600), "unitCode": "G-PSU-100", "registrationsCount": 30, "maxCapacity": 30, "isExam": true},
            {"id": 503, "fullTitle": "Defense with slots", "startDate": iso(NOW + 3 * 86_400), "activitySlotsEnabled": true},
            {"id": 504, "fullTitle": "Past session", "startDate": iso(NOW - 3600)},
            {"id": 505, "title": "Holidays", "startDate": iso(NOW + 86_400), "isCalendarEvent": true}
        ]);
        let mine = serde_json::json!([{"id": 506, "fullTitle": "Already mine", "startDate": iso(NOW + 86_400 + 600), "endDate": iso(NOW + 88_000), "unitCode": "G-CPE-100"}]);
        for (route, body) in [(crate::mydata::EVENTS, events), (crate::mydata::MY_EVENTS, mine)] {
            conn.execute("INSERT INTO my_cache (route, fetched_at, status, body) VALUES (?1, ?2, 200, ?3)", rusqlite::params![route, NOW - 600, body.to_string()]).unwrap();
        }
        set_enabled(&conn, &WriteState::default(), true).unwrap();
        Mutex::new(conn)
    }

    fn ctx<'a>(db: &'a Mutex<Connection>, token: Option<&'a Token>, now: i64, t: &'a Mock) -> Ctx<'a> {
        Ctx { db, token, now, transport: t }
    }

    #[test]
    fn sessions_ahead_come_from_the_sync_without_calendar_entries_or_past_ones() {
        let conn = setup();
        let list = open_events(&conn.lock().unwrap(), NOW);
        let ids: Vec<i64> = list.events.iter().map(|e| e.id).collect();
        assert_eq!(ids, vec![501, 506, 502, 503]);
        let first = &list.events[0];
        assert_eq!((first.seats_left, first.full, first.registered), (Some(2), false, Some(false)));
        assert!(list.events[1].registered == Some(true) && list.events[2].full && list.events[2].exam && list.events[3].slots);
        assert_eq!(list.synced_at, Some(NOW - 600));
        let empty = open_events(&db::open_in_memory().unwrap(), NOW);
        assert!(empty.events.is_empty() && empty.notes.iter().any(|n| n.contains("never synced")), "absence is said, not hidden");
    }

    #[test]
    fn the_switch_is_off_by_default_and_refuses_everything_while_off() {
        let conn = Mutex::new(db::open_in_memory().unwrap());
        assert!(!enabled(&conn.lock().unwrap()));
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        let c = ctx(&conn, Some(&token), NOW, &t);
        assert_eq!(prepare(&w, &c, Action::Register, 501).unwrap_err().code(), "my_write_disabled");
        assert_eq!(commit(&w, &c, "whatever").unwrap_err().code(), "my_write_disabled");
        assert_eq!(arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap_err().code(), "my_write_disabled");
        assert!(t.calls().is_empty());
    }

    #[test]
    fn turning_the_function_on_keeps_the_real_send_on_across_restarts_until_switched_to_dry_run() {
        let conn = Mutex::new(db::open_in_memory().unwrap());
        let (w, token) = (WriteState::default(), Token::new(FAKE));
        set_enabled(&conn.lock().unwrap(), &w, true).unwrap();
        assert!(w.armed_for(Some(&token)) && !w.armed_for(None), "on, but never without a MY session");
        let restarted = WriteState::default();
        restarted.load(&conn.lock().unwrap());
        assert!(restarted.armed_for(Some(&token)), "kept after a restart");
        arm(&conn.lock().unwrap(), &restarted, Some(&token), false).unwrap();
        assert!(!restarted.armed_for(Some(&token)));
        let again = WriteState::default();
        again.load(&conn.lock().unwrap());
        assert!(!again.armed_for(Some(&token)), "the dry run is kept too");
        set_enabled(&conn.lock().unwrap(), &again, false).unwrap();
        arm(&conn.lock().unwrap(), &again, Some(&token), true).unwrap_err();
        again.load(&conn.lock().unwrap());
        assert!(!again.armed_for(Some(&token)), "off: nothing is armed");
    }

    #[test]
    fn a_dry_run_is_the_default_and_never_calls_the_transport() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        let c = ctx(&conn, Some(&token), NOW, &t);
        let p = prepare(&w, &c, Action::Register, 501).unwrap();
        assert!(p.dry_run && p.state_source == "sync" && p.registered == Some(false));
        assert_eq!((p.request.method, p.request.url.as_str(), p.request.body.as_deref()), ("POST", "https://my.epitech.eu/api/events/501/registrations", Some("{}")));
        assert!(p.notes.contains(&"attendance") && p.notes.contains(&"unregister_limits"));
        assert_eq!(p.overlaps, vec!["Already mine".to_string()], "the site asks about overlapping sessions too");
        let o = commit(&w, &c, &p.nonce).unwrap();
        assert!(o.dry_run && !o.sent && o.error.is_none() && o.registered.is_none());
        assert!(t.calls().is_empty(), "nothing left TekBoard");
    }

    #[test]
    fn a_nonce_serves_once_and_not_after_sixty_seconds() {
        let conn = setup();
        let (w, t) = (WriteState::default(), Mock::default());
        let p = prepare(&w, &ctx(&conn, None, NOW, &t), Action::Register, 501).unwrap();
        assert_eq!(p.expires_at, NOW + 60);
        commit(&w, &ctx(&conn, None, NOW + 1, &t), &p.nonce).unwrap();
        assert_eq!(commit(&w, &ctx(&conn, None, NOW + 10, &t), &p.nonce).unwrap_err().code(), "my_write_nonce_unknown", "reused");
        let late = prepare(&w, &ctx(&conn, None, NOW + 20, &t), Action::Register, 501).unwrap();
        assert_eq!(commit(&w, &ctx(&conn, None, NOW + 81, &t), &late.nonce).unwrap_err().code(), "my_write_nonce_expired");
        assert_eq!(commit(&w, &ctx(&conn, None, NOW + 90, &t), &late.nonce).unwrap_err().code(), "my_write_nonce_unknown", "an expired nonce is gone too");
        assert_eq!(commit(&w, &ctx(&conn, None, NOW + 100, &t), "forged").unwrap_err().code(), "my_write_nonce_unknown");
    }

    #[test]
    fn one_action_every_five_seconds_and_a_refused_one_keeps_its_nonce() {
        let conn = setup();
        let (w, t) = (WriteState::default(), Mock::default());
        let a = prepare(&w, &ctx(&conn, None, NOW, &t), Action::Register, 501).unwrap();
        let b = prepare(&w, &ctx(&conn, None, NOW, &t), Action::Unregister, 506).unwrap();
        commit(&w, &ctx(&conn, None, NOW, &t), &a.nonce).unwrap();
        let err = commit(&w, &ctx(&conn, None, NOW + 4, &t), &b.nonce).unwrap_err();
        assert_eq!(err.code(), "my_write_rate_limited");
        assert!(err.to_string().contains("1 s"));
        assert!(commit(&w, &ctx(&conn, None, NOW + 5, &t), &b.nonce).is_ok());
    }

    #[test]
    fn an_armed_send_reads_the_state_writes_once_then_reads_the_real_state_back() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        let c = ctx(&conn, Some(&token), NOW, &t);
        let p = prepare(&w, &c, Action::Register, 501).unwrap();
        assert!(!p.dry_run && p.state_source == "site" && p.registered == Some(false));
        t.answer("POST", 201, r#"{"id":9,"eventId":501,"studentId":1}"#);
        t.answer("GET", 200, r#"{"id":9,"eventId":501,"studentId":1,"assessmentSessionId":null}"#);
        let o = commit(&w, &c, &p.nonce).unwrap();
        assert!(o.sent && !o.dry_run && o.error.is_none() && o.confirmed && o.registered == Some(true));
        let calls: Vec<(&str, String)> = t.calls().into_iter().map(|r| (r.method, r.route)).collect();
        assert_eq!(calls, vec![("GET", "/events/501/registrations/me".into()), ("GET", "/events/501".into()), ("POST", "/events/501/registrations".into()), ("GET", "/events/501/registrations/me".into())]);
        assert_eq!(o.http_status, Some(201));
        let mut list = open_events(&conn.lock().unwrap(), NOW);
        w.merge_verified(&mut list);
        assert_eq!(list.events[0].checked_at, Some(NOW), "the list shows what the site said, and when");
    }

    #[test]
    fn a_registration_already_made_or_a_session_left_to_the_site_is_not_prepared() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, r#"{"id":3,"eventId":501}"#);
        let c = ctx(&conn, Some(&token), NOW, &t);
        assert_eq!(prepare(&w, &c, Action::Register, 501).unwrap_err().code(), "my_write_already");
        assert_eq!(prepare(&w, &c, Action::Register, 503).unwrap_err().code(), "my_write_slots");
        assert_eq!(prepare(&w, &c, Action::Register, 504).unwrap_err().code(), "my_write_unknown_event", "past");
        assert_eq!(prepare(&w, &c, Action::Register, 999).unwrap_err().code(), "my_write_unknown_event", "only synced sessions");
        assert_eq!(prepare(&w, &c, Action::Register, -1).unwrap_err().code(), "my_write_invalid");
        assert_eq!(t.calls().iter().filter(|r| r.method != "GET").count(), 0);
    }

    #[test]
    fn a_changed_or_disarmed_session_sends_nothing() {
        let conn = setup();
        let (w, t, token, other) = (WriteState::default(), Mock::default(), Token::new(FAKE), Token::new("eyJb.eyJc.another-session"));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        let p = prepare(&w, &ctx(&conn, Some(&token), NOW, &t), Action::Register, 501).unwrap();
        assert_eq!(commit(&w, &ctx(&conn, Some(&other), NOW, &t), &p.nonce).unwrap_err().code(), "my_write_session_changed");
        t.answer("GET", 200, "null");
        let q = prepare(&w, &ctx(&conn, Some(&token), NOW + 10, &t), Action::Register, 501).unwrap();
        arm(&conn.lock().unwrap(), &w, None, false).unwrap();
        assert_eq!(commit(&w, &ctx(&conn, Some(&token), NOW + 10, &t), &q.nonce).unwrap_err().code(), "my_write_disarmed");
        assert!(!w.armed_for(Some(&other)));
        assert!(t.calls().iter().all(|r| r.method == "GET"), "no write left");
        // Turning the switch off drops everything armed or waiting.
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        let r = prepare(&w, &ctx(&conn, None, NOW + 20, &t), Action::Register, 501).unwrap();
        set_enabled(&conn.lock().unwrap(), &w, false).unwrap();
        assert!(!w.armed_for(Some(&token)));
        set_enabled(&conn.lock().unwrap(), &w, true).unwrap();
        assert_eq!(commit(&w, &ctx(&conn, None, NOW + 30, &t), &r.nonce).unwrap_err().code(), "my_write_nonce_unknown");
    }

    #[test]
    fn server_answers_are_mapped_to_what_the_site_says() {
        let e = |status: u16, msg: &str| map_error(status, &serde_json::json!({ "message": msg, "statusCode": status }).to_string(), None).map(|x| x.kind);
        assert_eq!(e(201, ""), None);
        assert_eq!(e(401, "You are not authenticated"), Some("unauthorized"));
        assert_eq!(e(403, "you are not authorized to access this event."), Some("forbidden"));
        assert_eq!(e(409, "already registered to this event"), Some("already"));
        assert_eq!(e(400, "already registered to another session of this exam"), Some("other_session"));
        assert_eq!(e(400, "cannot register to past events"), Some("past"));
        assert_eq!(e(403, "unregistration period is closed"), Some("closed"));
        assert_eq!(e(403, "you cannot unregister from a force registered activity"), Some("forced"));
        assert_eq!(e(409, "you cannot unregister from an event on which you have already been assessed."), Some("assessed"));
        assert_eq!(e(400, "student not registered to the unit"), Some("not_in_module"));
        assert_eq!(e(404, "student not registered to this event"), Some("not_registered"));
        assert_eq!(e(404, "Not Found"), Some("not_found"));
        assert_eq!(e(422, "something new"), Some("rejected"));
        assert_eq!(e(429, "ThrottlerException: Too Many Requests"), Some("rate_limited"));
        assert_eq!(e(502, "bad gateway"), Some("server"));
        assert_eq!(map_error(0, "connection reset", None).map(|x| x.kind), Some("network"));
        let many = map_error(400, r#"{"message":["eventId must be a number","x"]}"#, None).unwrap();
        assert_eq!(many.server_message.as_deref(), Some("eventId must be a number; x"));
    }

    #[test]
    fn a_refused_write_is_reported_with_the_state_read_back() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, r#"{"id":3}"#);
        let c = ctx(&conn, Some(&token), NOW, &t);
        let p = prepare(&w, &c, Action::Unregister, 506).unwrap();
        t.answer("DELETE", 403, r#"{"message":"unregistration period is closed","statusCode":403}"#);
        t.answer("GET", 200, r#"{"id":3}"#);
        let o = commit(&w, &c, &p.nonce).unwrap();
        assert_eq!(o.error.as_ref().map(|e| (e.kind, e.status)), Some(("closed", 403)));
        assert!(o.sent && !o.confirmed && o.registered == Some(true));
    }

    #[test]
    fn the_token_never_leaves_in_a_preview_an_outcome_an_error_or_a_debug_print() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        assert!(!format!("{token:?}").contains(FAKE));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        let c = ctx(&conn, Some(&token), NOW, &t);
        let p = prepare(&w, &c, Action::Register, 501).unwrap();
        // A server that echoes the header back in its error message.
        t.answer("POST", 400, &serde_json::json!({ "message": format!("bad header Bearer {FAKE}") }).to_string());
        t.answer("GET", 500, &format!("{{\"message\":\"{FAKE}\"}}"));
        let o = commit(&w, &c, &p.nonce).unwrap();
        let all = format!("{}{}", serde_json::to_string(&p).unwrap(), serde_json::to_string(&o).unwrap());
        assert!(!all.contains(FAKE) && !all.contains("eyJhbGci"), "{all}");
        assert!(all.contains(MASK) && all.contains("Bearer <jeton masqué>"));
        let err = prepare(&w, &ctx(&conn, Some(&token), NOW + 6, &Mock::default()), Action::Register, 999).unwrap_err();
        assert!(!serde_json::to_string(&err).unwrap().contains(FAKE));
        assert_eq!(redact(&format!("a {FAKE} b eyJx c"), None), format!("a {MASK} b eyJx c"));
        assert_eq!(redact("eyJ", None), "eyJ");
    }

    #[test]
    fn artix_has_no_tool_that_writes_to_my_epitech() {
        let names: Vec<&str> = crate::ai::tools::SPECS.iter().map(|s| s.name).chain(crate::ai::agent_tools::ALL.iter().copied()).collect();
        for n in &names {
            assert!(!["regist", "inscri", "my_write", "unregister", "prereg", "slot"].iter().any(|w| n.contains(w)), "{n}");
        }
        for (file, src) in [("ai/tools.rs", include_str!("ai/tools.rs")), ("ai/agent_tools.rs", include_str!("ai/agent_tools.rs")), ("ai/mcp.rs", include_str!("ai/mcp.rs")), ("ai/ipc.rs", include_str!("ai/ipc.rs")), ("ai/toolloop.rs", include_str!("ai/toolloop.rs"))] {
            assert!(!["mywrite", "my_write", "myprereg", "my_prereg", "my_write_log"].iter().any(|w| src.contains(w)), "{file} reaches the write module");
        }
    }

    #[test]
    fn only_a_registration_for_this_very_session_counts_as_registered() {
        assert_eq!(registered_from("null", 501), Some(false));
        assert_eq!(registered_from(r#"{"id":9,"eventId":501}"#, 501), Some(true));
        assert_eq!(registered_from(r#"{"id":9}"#, 501), Some(true));
        for odd in [r#"{"id":9,"eventId":777}"#, r#"{"id":"9","eventId":501}"#, r#"{"id":0}"#, r#"{"eventId":501}"#, r#"{}"#, "[]", "true", "<html>", ""] {
            assert_eq!(registered_from(odd, 501), None, "{odd}");
        }
        // A read-back about another session never confirms the write.
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        let c = ctx(&conn, Some(&token), NOW, &t);
        let p = prepare(&w, &c, Action::Register, 501).unwrap();
        t.answer("POST", 201, r#"{"id":9,"eventId":501}"#);
        t.answer("GET", 200, r#"{"id":4,"eventId":12}"#);
        let o = commit(&w, &c, &p.nonce).unwrap();
        assert!(o.sent && !o.confirmed && o.registered.is_none() && o.checked_at.is_none());
    }

    #[test]
    fn what_the_site_sends_is_bounded_before_it_is_shown() {
        let long = "x".repeat(5000);
        let v = serde_json::json!({"id": 7, "fullTitle": long, "unitCode": long, "startDate": iso(NOW + 3600), "endDate": "soon", "registrationsCount": -4, "maxCapacity": 10});
        let e = event_of(&v).unwrap();
        assert_eq!((e.title.chars().count(), e.module.as_ref().map(|m| m.chars().count())), (MAX_TEXT, Some(MAX_CODE)));
        assert_eq!((e.end, e.registrations, e.seats_left), (None, None, None), "an end that is no date and a negative count are dropped");
        assert!(event_of(&serde_json::json!({"id": 7, "startDate": "tomorrow"})).is_none());
        assert!(event_of(&serde_json::json!({"id": -7, "startDate": iso(NOW)})).is_none());
    }

    #[test]
    fn a_long_server_message_is_redacted_before_it_is_cut() {
        // The token straddles the 200-character cut: no piece of it may survive.
        let body = serde_json::json!({ "message": format!("{}{FAKE}", "x".repeat(190)) }).to_string();
        for token in [None, Some(Token::new(FAKE))] {
            let m = map_error(400, &body, token.as_ref()).unwrap().server_message.unwrap();
            assert!(m.chars().count() <= 200 && !m.contains("eyJ") && !m.contains("ZmFrZS"), "{m}");
        }
    }

    #[test]
    fn the_real_transport_reaches_no_network_in_tests() {
        let token = Token::new(FAKE);
        for req in [Request::write(Action::Register, 501), Request::write(Action::Unregister, 501), Request::read_back(501)] {
            let r = Http.send(&token, &req);
            assert_eq!(r.status, 0, "{req:?}");
        }
    }

    #[test]
    fn a_nonce_is_128_random_bits_and_never_repeats() {
        let a = nonce().unwrap();
        let b = nonce().unwrap();
        assert!(a.len() == 32 && a.chars().all(|c| c.is_ascii_hexdigit()) && a != b);
    }

    /// A cache with one session per case (the shared `setup` keeps its own list).
    fn setup_with(events: serde_json::Value) -> Mutex<Connection> {
        let conn = db::open_in_memory().unwrap();
        for (route, body) in [(crate::mydata::EVENTS, events), (crate::mydata::MY_EVENTS, serde_json::json!([]))] {
            conn.execute("INSERT INTO my_cache (route, fetched_at, status, body) VALUES (?1, ?2, 200, ?3)", rusqlite::params![route, NOW - 600, body.to_string()]).unwrap();
        }
        set_enabled(&conn, &WriteState::default(), true).unwrap();
        Mutex::new(conn)
    }

    #[test]
    fn a_full_or_closed_session_is_never_prepared_for_registration() {
        let conn = setup_with(serde_json::json!([
            {"id": 601, "fullTitle": "Full", "startDate": iso(NOW + 3 * 86_400), "registrationsCount": 30, "maxCapacity": 30},
            {"id": 602, "fullTitle": "Closed", "startDate": iso(NOW + 86_400), "registrationDeadlineHours": 48, "registrationsCount": 1, "maxCapacity": 30},
            {"id": 603, "fullTitle": "Open", "startDate": iso(NOW + 3 * 86_400), "registrationsCount": 3, "maxCapacity": 30}
        ]));
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        let c = ctx(&conn, Some(&token), NOW, &t);
        assert_eq!(prepare(&w, &c, Action::Register, 601).unwrap_err().code(), "my_write_full", "even a dry run");
        assert_eq!(prepare(&w, &c, Action::Register, 602).unwrap_err().code(), "my_write_closed");
        assert!(prepare(&w, &c, Action::Unregister, 601).is_ok(), "leaving is never blocked here");
        // Armed: the session read now wins over the sync (it filled up meanwhile).
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        t.answer("GET", 200, &serde_json::json!({"id": 603, "startDate": iso(NOW + 3 * 86_400), "registrationsCount": 30, "maxCapacity": 30}).to_string());
        assert_eq!(prepare(&w, &c, Action::Register, 603).unwrap_err().code(), "my_write_full");
        assert!(t.calls().iter().all(|r| r.method == "GET"));
    }

    #[test]
    fn a_slot_is_written_on_its_own_route_and_read_back_through_my_slot() {
        let start = NOW + 3 * 86_400;
        let conn = setup_with(serde_json::json!([{"id": 611, "fullTitle": "Defense", "startDate": iso(start), "endDate": iso(start + 4 * 3600), "activitySlotsEnabled": true, "registrationDeadlineHours": 24, "registrationsCount": 3, "maxCapacity": 16}]));
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        let c = ctx(&conn, Some(&token), NOW, &t);
        let target = Target { event_id: 611, slot_id: Some(7) };
        assert_eq!(prepare_target(&w, &c, Action::Register, target).unwrap_err().code(), "my_write_unknown_slot", "slots never read");
        assert_eq!(prepare(&w, &c, Action::Register, 611).unwrap_err().code(), "my_write_slots");
        let slots = serde_json::json!([{"id": 7, "startDate": iso(start + 1800), "endDate": iso(start + 3600)}, {"id": 8, "startDate": iso(start), "registrations": [{"id": 1}]}]).to_string();
        crate::myactivities::remember_slots(611, NOW, &slots);
        assert_eq!(prepare_target(&w, &c, Action::Register, Target { event_id: 611, slot_id: Some(8) }).unwrap_err().code(), "my_write_full", "a slot taken");
        let p = prepare_target(&w, &c, Action::Register, target).unwrap();
        assert!(p.dry_run && p.slot.as_ref().map(|s| s.id) == Some(7));
        assert_eq!((p.request.method, p.request.url.as_str(), p.request.body.as_deref()), ("POST", "https://my.epitech.eu/api/events/611/slots/7/registrations", None));
        assert!(p.request.headers.iter().all(|(k, _)| k != "Content-Type") && p.sent_data.contains(&"slot_id") && p.sent_data.contains(&"no_body"));
        assert_eq!((p.destination, p.account.as_deref()), ("my.epitech.eu", Some("fake@example.invalid")));
        // Armed: slots, my slot, the session, then the write and the read-back of my slot.
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, &slots);
        t.answer("GET", 200, "[]");
        let p = prepare_target(&w, &c, Action::Register, target).unwrap();
        assert!(!p.dry_run && p.registered == Some(false) && p.state_source == "site");
        t.answer("POST", 201, r#"{"id":40,"slotId":7,"eventId":611}"#);
        t.answer("GET", 200, &serde_json::json!([{"id": 611, "mySlotStartDate": iso(start + 1800)}]).to_string());
        let o = commit(&w, &c, &p.nonce).unwrap();
        assert!(o.confirmed && o.slot_id == Some(7) && o.http_status == Some(201));
        let routes: Vec<String> = t.calls().into_iter().map(|r| format!("{} {}", r.method, r.route.split('?').next().unwrap())).collect();
        assert_eq!(routes, ["GET /events/611/slots", "GET /events", "GET /events/611", "POST /events/611/slots/7/registrations", "GET /events"]);
        assert!(t.calls()[1].route.contains("registered=me") && !t.calls()[1].route.contains('+'), "an instant without `+` in the query");
        // Another slot of mine: a second registration is refused before anything is written.
        t.answer("GET", 200, &slots);
        t.answer("GET", 200, &serde_json::json!([{"id": 611, "mySlotStartDate": iso(start + 1800)}]).to_string());
        let other = Target { event_id: 611, slot_id: Some(8) };
        assert_eq!(prepare_target(&w, &ctx(&conn, Some(&token), NOW + 10, &t), Action::Register, other).unwrap_err().code(), "my_write_other_slot");
    }

    #[test]
    fn a_slot_read_back_is_unknown_unless_the_site_says_which() {
        assert_eq!(my_slot_from("[]", 5), Some(None));
        assert_eq!(my_slot_from(r#"[{"id":5,"mySlotStartDate":"2026-11-20T09:00:00.000Z"}]"#, 5), Some(Some(1_795_165_200)));
        for odd in [r#"[{"id":5}]"#, r#"[{"id":5,"mySlotStartDate":"soon"}]"#, "{}", "null", "<html>"] {
            assert_eq!(my_slot_from(odd, 5), None, "{odd}");
        }
        assert_eq!(slot_state(Some(Some(10)), 10), Some(true));
        assert_eq!(slot_state(Some(Some(11)), 10), Some(false));
        assert_eq!(slot_state(None, 10), None);
    }

    #[test]
    fn two_writes_never_run_at_once() {
        let w = WriteState::default();
        w.reserve_write(NOW).unwrap();
        assert_eq!(w.reserve_write(NOW + 60).unwrap_err().code(), "my_write_busy");
        w.release_write();
        assert!(w.reserve_write(NOW + 60).is_ok());
    }

    #[test]
    fn the_journal_keeps_every_write_redacted_and_forgets_after_ninety_days() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        let c = ctx(&conn, Some(&token), NOW, &t);
        let dry = prepare(&w, &c, Action::Register, 501).unwrap();
        commit(&w, &c, &dry.nonce).unwrap();
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        let c = ctx(&conn, Some(&token), NOW + 10, &t);
        let p = prepare(&w, &c, Action::Register, 501).unwrap();
        t.answer("POST", 400, &serde_json::json!({ "message": format!("bad token {FAKE} / Bearer {FAKE}") }).to_string());
        t.answer("GET", 200, "null");
        commit(&w, &c, &p.nonce).unwrap();
        let j = journal_list(&conn.lock().unwrap(), NOW + 20);
        assert_eq!(j.iter().map(|e| (e.outcome.as_str(), e.dry_run, e.sent, e.status)).collect::<Vec<_>>(), vec![("rejected", false, true, Some(400)), ("dry_run", true, false, None)]);
        assert_eq!((j[0].origin.as_str(), j[0].route.as_str(), j[0].title.as_str()), ("manual", "/events/501/registrations", "Kick-off - Bootstrap"));
        let text = serde_json::to_string(&j).unwrap();
        assert!(!text.contains("eyJhbGci") && !text.contains("ZmFrZS") && text.contains(MASK), "{text}");
        assert!(journal_list(&conn.lock().unwrap(), NOW + (JOURNAL_DAYS + 1) * 86_400).is_empty(), "purged");
    }

    #[test]
    fn a_fake_jwt_never_reaches_the_journal_the_export_the_doctor_or_a_log() {
        let conn = setup();
        let (w, t, token) = (WriteState::default(), Mock::default(), Token::new(FAKE));
        arm(&conn.lock().unwrap(), &w, Some(&token), true).unwrap();
        t.answer("GET", 200, "null");
        let c = ctx(&conn, Some(&token), NOW, &t);
        let p = prepare(&w, &c, Action::Register, 501).unwrap();
        // A server that echoes the token everywhere it can.
        t.answer("POST", 403, &serde_json::json!({ "message": format!("Authorization: Bearer {FAKE}") }).to_string());
        t.answer("GET", 200, &format!("{{\"token\":\"{FAKE}\"}}"));
        let o = commit(&w, &c, &p.nonce).unwrap();
        assert!(!serde_json::to_string(&o).unwrap().contains("eyJhbGci"));
        // The data export holds the whole database: no trace of the token in any file of it.
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("backup.zip");
        crate::datamgmt::export(&conn.lock().unwrap(), dir.path(), &dir.path().join("scratch"), &dest, "test", NOW).unwrap();
        let mut zip = zip::ZipArchive::new(std::fs::File::open(&dest).unwrap()).unwrap();
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut bytes).unwrap();
            let hay = String::from_utf8_lossy(&bytes);
            assert!(!hay.contains("eyJhbGciOiJub25lIn0") && !hay.contains("ZmFrZS1zaWduYXR1cmU"), "{:?} holds the token", f.name());
        }
        // The doctor's report and any message are scrubbed of JWTs whoever they belong to.
        let report = crate::ai::secrets::scrub(&format!("| MY Epitech | connecté | Bearer {FAKE} |"));
        assert!(!report.contains("eyJhbGci") && !report.contains("ZmFrZS"), "{report}");
        // These modules print nothing at all (no log can carry a token).
        for (file, src) in [("mywrite.rs", include_str!("mywrite.rs")), ("myprereg.rs", include_str!("myprereg.rs")), ("myactivities.rs", include_str!("myactivities.rs")), ("commands_mywrite.rs", include_str!("commands_mywrite.rs"))] {
            let code = src.split("#[cfg(test)]").next().unwrap();
            assert!(!["println!", "eprintln!", "dbg!", "log::"].iter().any(|m| code.contains(m)), "{file} prints");
        }
    }
}
