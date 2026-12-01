//! Activities open to registration, read only: the sessions MY Epitech lists for the student's
//! own modules over the next three weeks, with seats, state, room, type and slots.
//!
//! Nothing here writes, so it is compiled in every build (the writes are in `mywrite`, behind
//! the `my-write` feature). The list reads the very answers the sync already reads,
//! `GET /events?startDate&endDate` (its `audience` is `mine` by default in the site's API
//! description: sessions of the modules followed, and the ones registered to) and the same with
//! `registered=me`, again when they are older than two minutes. Room names come from the
//! session's `rooms` when the answer has them, else from `GET /campus/rooms/by-user` (once a day,
//! in memory). Slots: `GET /events/{id}/slots`, on demand, kept two minutes in memory.
//!
//! Every text from the site is cut, stripped of control characters and of anything shaped like
//! a token; numbers are checked. Nothing from here goes to Artix.

use crate::mydata::{EVENTS, MY_EVENTS};
use rusqlite::{params, Connection};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;

/// Answers younger than this are not read again (short cache, no hammering).
pub const TTL_SECS: i64 = 120;
/// Days listed ahead.
pub const WINDOW_DAYS: i64 = 21;
/// A registration that closes within a day is "closing soon".
pub const SOON_SECS: i64 = 24 * 3600;
pub const ROOMS: &str = "/campus/rooms/by-user";
const ROOMS_TTL_SECS: i64 = 24 * 3600;
const MAX_LISTED: usize = 200;
const MAX_SLOTS: usize = 200;
const MAX_TEXT: usize = 200;
const MAX_CODE: usize = 40;
const MAX_ROOM: usize = 80;
const MAX_ROOMS: usize = 4;
const MAX_CACHED_SLOT_LISTS: usize = 40;

// ───────────────────────────── reading ─────────────────────────────

/// Where reads go: the real site, or a scripted answer in tests. GET only, by construction.
pub trait Reader {
    /// `route` under the API root (`{from}` / `{to}` are expanded like the sync does).
    fn get(&self, route: &str) -> (i64, String);
    /// Spacing between two reads of one refresh (the sync keeps 500 ms too).
    fn pause(&self) {
        std::thread::sleep(std::time::Duration::from_millis(500));
    }
}

/// The real site, with the student session's token.
pub struct Live<'a>(pub &'a str);

impl Reader for Live<'_> {
    fn get(&self, route: &str) -> (i64, String) {
        // Tests never reach the network.
        if cfg!(test) {
            return (0, "network disabled in tests".into());
        }
        crate::myepitech::fetch_routes(self.0, &[route]).pop().map(|f| (f.status, f.body)).unwrap_or((0, String::new()))
    }
}

/// A text from the site: no control character, no token, cut, never empty.
pub fn clean(s: &str, max: usize) -> Option<String> {
    let flat: String = s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let t: String = crate::ai::secrets::mask_jwts(flat.trim()).chars().take(max).collect();
    let t = t.trim().to_string();
    (!t.is_empty()).then_some(t)
}

fn instant(iso: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(iso).ok().map(|d| d.timestamp())
}

// ───────────────────────────── one activity ─────────────────────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Activity {
    /// The session (MY Epitech event) id.
    pub id: i64,
    /// The activity it belongs to (several sessions can share one).
    pub activity_id: Option<i64>,
    pub title: String,
    pub module: Option<String>,
    pub module_name: Option<String>,
    /// `exam`, `defense`, `review`, `kickoff`, `followup`, `workshop`, `talk` or `session`.
    pub kind: &'static str,
    pub start: String,
    pub end: Option<String>,
    pub rooms: Vec<String>,
    pub registrations: Option<i64>,
    pub capacity: Option<i64>,
    pub seats_left: Option<i64>,
    /// `open`, `soon` (closes within a day), `full` or `closed` (registration deadline passed).
    pub state: &'static str,
    /// When registration closes (Unix seconds): the start, minus `registrationDeadlineHours`.
    pub closes_at: i64,
    pub deadline_hours: Option<i64>,
    pub slots: bool,
    pub slots_count: Option<i64>,
    /// From the sync's `registered=me` list (or the slot MY Epitech says is mine).
    pub registered: Option<bool>,
    pub my_slot_start: Option<String>,
    pub my_slot_end: Option<String>,
    pub exam: bool,
    /// Open, before the deadline, not full, not registered: a registration may be asked.
    pub eligible: bool,
}

/// No "type" field exists: it is read from the exam flag and the usual words of the titles.
fn kind_of(v: &Value, title: &str) -> &'static str {
    if v["isExam"].as_bool() == Some(true) {
        return "exam";
    }
    let low = format!("{} {}", title, v["activityName"].as_str().unwrap_or("")).to_lowercase();
    let tokens: Vec<&str> = low.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    // A single word must be a whole word ("exam", not "example"); a phrase is looked for as is.
    let has = |words: &[&str]| words.iter().any(|w| if w.contains([' ', '-']) { low.contains(w) } else { tokens.contains(w) });
    if has(&["exam", "examen", "partiel"]) {
        "exam"
    } else if has(&["defense", "défense", "soutenance", "keynote"]) {
        "defense"
    } else if has(&["review", "revue"]) {
        "review"
    } else if has(&["kick-off", "kickoff", "kick off", "lancement"]) {
        "kickoff"
    } else if has(&["follow-up", "follow up", "followup", "suivi"]) {
        "followup"
    } else if has(&["workshop", "atelier", "bootstrap", "hands-on"]) {
        "workshop"
    } else if has(&["talk", "conférence", "conference", "masterclass"]) {
        "talk"
    } else {
        "session"
    }
}

/// When registration closes: `registrationDeadlineHours` before the start (before the end for a
/// session with slots, whose last slot is the latest one could take). `0` means no limit: the start.
pub fn closes_at(start: i64, end: Option<i64>, deadline_hours: Option<i64>, slots: bool) -> i64 {
    let anchor = if slots { end.unwrap_or(start) } else { start };
    anchor - deadline_hours.unwrap_or(0).clamp(0, 24 * 60) * 3600
}

pub fn state_of(now: i64, closes_at: i64, full: bool) -> &'static str {
    if now >= closes_at {
        "closed"
    } else if full {
        "full"
    } else if closes_at - now <= SOON_SECS {
        "soon"
    } else {
        "open"
    }
}

fn count(v: &Value) -> Option<i64> {
    v.as_i64().filter(|n| (0..=100_000).contains(n))
}

/// One session of the answer, or `None` when it is not a session (calendar entry, no id, no
/// readable start). Rooms by name from the answer, else through `rooms` (id → name).
pub fn activity_of(v: &Value, now: i64, rooms: &HashMap<i64, String>) -> Option<Activity> {
    if v["isCalendarEvent"].as_bool() == Some(true) {
        return None;
    }
    let id = v["id"].as_i64().filter(|i| *i > 0)?;
    let start = v["startDate"].as_str().filter(|s| instant(s).is_some())?.to_string();
    let start_at = instant(&start)?;
    let text = |k: &str, n: usize| v[k].as_str().and_then(|s| clean(s, n));
    let end = v["endDate"].as_str().filter(|s| instant(s).is_some()).map(str::to_string);
    let title = text("fullTitle", MAX_TEXT).or_else(|| text("title", MAX_TEXT)).or_else(|| text("activityName", MAX_TEXT)).unwrap_or_else(|| format!("#{id}"));
    let mut names: Vec<String> = v["rooms"].as_array().into_iter().flatten().filter_map(|r| r["name"].as_str().or(r.as_str()).and_then(|s| clean(s, MAX_ROOM))).collect();
    if names.is_empty() {
        names = v["roomIds"].as_array().into_iter().flatten().filter_map(Value::as_i64).filter_map(|i| rooms.get(&i).cloned()).collect();
    }
    names.dedup();
    names.truncate(MAX_ROOMS);
    let registrations = count(&v["registrationsCount"]);
    let capacity = count(&v["maxCapacity"]).or_else(|| count(&v["maxRegistrations"])).filter(|c| *c > 0);
    let seats_left = registrations.zip(capacity).map(|(r, c)| (c - r).max(0));
    let full = seats_left == Some(0);
    let slots = v["activitySlotsEnabled"].as_bool() == Some(true);
    let deadline_hours = v["registrationDeadlineHours"].as_i64().filter(|h| *h > 0);
    let closes = closes_at(start_at, end.as_deref().and_then(instant), deadline_hours, slots);
    let state = state_of(now, closes, full && !slots);
    let my_slot_start = v["mySlotStartDate"].as_str().filter(|s| instant(s).is_some()).map(str::to_string);
    let my_slot_end = v["mySlotEndDate"].as_str().filter(|s| instant(s).is_some()).map(str::to_string);
    Some(Activity {
        id,
        activity_id: v["activityInstanceId"].as_i64().filter(|i| *i > 0),
        kind: kind_of(v, &title),
        title,
        module: text("unitCode", MAX_CODE),
        module_name: text("unitName", MAX_TEXT),
        start,
        end,
        rooms: names,
        registrations,
        capacity,
        seats_left,
        state,
        closes_at: closes,
        deadline_hours,
        slots,
        slots_count: count(&v["slotsCount"]),
        registered: my_slot_start.is_some().then_some(true),
        my_slot_start,
        my_slot_end,
        exam: v["isExam"].as_bool() == Some(true),
        eligible: false,
    })
}

// ───────────────────────────── the list ─────────────────────────────

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ActivityList {
    pub activities: Vec<Activity>,
    /// When the answers were read (the oldest of the two).
    pub fetched_at: Option<i64>,
    pub window_days: i64,
    /// A student session is open (reads possible).
    pub connected: bool,
    /// What could not be read, in plain words (`never synced`, `HTTP 403`…).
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

/// Sessions from now to `WINDOW_DAYS` ahead, nearest first, from the cached answers.
pub fn list(conn: &Connection, now: i64, rooms: &HashMap<i64, String>) -> ActivityList {
    let mut out = ActivityList { window_days: WINDOW_DAYS, ..Default::default() };
    let listed = cached(conn, EVENTS);
    let mine = cached(conn, MY_EVENTS);
    if let Err(why) = &listed {
        out.notes.push(format!("sessions of your modules: {why}"));
    }
    if let Err(why) = &mine {
        out.notes.push(format!("sessions you are registered to: {why}"));
    }
    out.fetched_at = [listed.as_ref().ok().map(|x| x.1), mine.as_ref().ok().map(|x| x.1)].into_iter().flatten().min();
    let registered: Option<HashMap<i64, Value>> = mine.as_ref().ok().map(|(v, _)| v.as_array().into_iter().flatten().filter_map(|e| e["id"].as_i64().map(|i| (i, e.clone()))).collect());
    let horizon = now + WINDOW_DAYS * 86_400;
    let mut seen = std::collections::HashSet::new();
    for (v, _) in [listed.ok(), mine.ok()].into_iter().flatten() {
        for e in v.as_array().into_iter().flatten() {
            let Some(mut a) = activity_of(e, now, rooms) else { continue };
            let Some(s) = instant(&a.start) else { continue };
            if s <= now || s > horizon || !seen.insert(a.id) {
                continue;
            }
            if let Some(reg) = &registered {
                let me = reg.get(&a.id);
                a.registered = Some(me.is_some());
                // The `registered=me` answer carries my slot.
                if let Some(m) = me {
                    a.my_slot_start = a.my_slot_start.or_else(|| m["mySlotStartDate"].as_str().filter(|s| instant(s).is_some()).map(str::to_string));
                    a.my_slot_end = a.my_slot_end.or_else(|| m["mySlotEndDate"].as_str().filter(|s| instant(s).is_some()).map(str::to_string));
                }
            }
            a.eligible = matches!(a.state, "open" | "soon") && a.registered != Some(true);
            out.activities.push(a);
        }
    }
    out.activities.sort_by_key(|a| (instant(&a.start).unwrap_or(i64::MAX), a.id));
    out.activities.truncate(MAX_LISTED);
    out
}

/// One activity of the list, by session id.
pub fn find(conn: &Connection, now: i64, id: i64) -> Option<Activity> {
    list(conn, now, &rooms_now(now)).activities.into_iter().find(|a| a.id == id)
}

fn fetched_at(conn: &Connection, route: &str) -> Option<i64> {
    conn.query_row("SELECT fetched_at FROM my_cache WHERE route = ?1 AND status BETWEEN 200 AND 299", [route], |r| r.get(0)).ok()
}

fn upsert(conn: &Connection, route: &str, body: &str, now: i64) {
    let _ = conn.execute(
        "INSERT INTO my_cache (route, fetched_at, status, body) VALUES (?1, ?2, 200, ?3) ON CONFLICT(route) DO UPDATE SET fetched_at = excluded.fetched_at, status = 200, body = excluded.body",
        params![route, now, body],
    );
}

/// Reads the two answers again when they are older than `TTL_SECS` (else nothing at all), then
/// the room names when some session has only room ids. The database is never locked during a
/// request. Returns what went wrong, in plain words; `Err` only when the site refused the session.
pub fn refresh(db: &Mutex<Connection>, reader: &dyn Reader, now: i64) -> std::result::Result<Vec<String>, String> {
    let stale = {
        let conn = db.lock().unwrap_or_else(|e| e.into_inner());
        [EVENTS, MY_EVENTS].into_iter().filter(|r| fetched_at(&conn, r).is_none_or(|at| now - at >= TTL_SECS)).collect::<Vec<_>>()
    };
    let mut notes = Vec::new();
    for (i, route) in stale.iter().enumerate() {
        if i > 0 {
            reader.pause();
        }
        let (status, body) = reader.get(route);
        if status == 401 {
            return Err("MY Epitech refuse la session : reconnecte-toi.".into());
        }
        let parsed = (200..300).contains(&status).then(|| serde_json::from_str::<Value>(&body).ok()).flatten().filter(Value::is_array);
        match parsed {
            Some(_) => upsert(&db.lock().unwrap_or_else(|e| e.into_inner()), route, &body, now),
            None => notes.push(match status {
                0 => "no answer from the site".to_string(),
                s if (200..300).contains(&s) => "unreadable answer".to_string(),
                s => format!("HTTP {s}"),
            }),
        }
    }
    // Room names, only when an answer gives ids without names.
    let needs_rooms = {
        let conn = db.lock().unwrap_or_else(|e| e.into_inner());
        cached(&conn, EVENTS).ok().is_some_and(|(v, _)| v.as_array().into_iter().flatten().any(|e| e["rooms"].as_array().is_none_or(|r| r.is_empty()) && e["roomIds"].as_array().is_some_and(|r| !r.is_empty())))
    };
    if needs_rooms && rooms_stale(now) {
        if !stale.is_empty() {
            reader.pause();
        }
        let (status, body) = reader.get(ROOMS);
        if status == 200 {
            if let Ok(v) = serde_json::from_str::<Value>(&body) {
                set_rooms(rooms_of(&v), now);
            }
        }
    }
    Ok(notes)
}

// ───────────────────────────── rooms ─────────────────────────────

static ROOM_NAMES: Mutex<Option<(i64, HashMap<i64, String>)>> = Mutex::new(None);

/// `[{id, name, …}]` (or `{data: […]}`) → id → name.
pub fn rooms_of(v: &Value) -> HashMap<i64, String> {
    let list = v.as_array().or_else(|| v["data"].as_array());
    list.into_iter().flatten().filter_map(|r| Some((r["id"].as_i64().filter(|i| *i > 0)?, r["name"].as_str().and_then(|s| clean(s, MAX_ROOM))?))).take(5000).collect()
}

fn rooms_stale(now: i64) -> bool {
    ROOM_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_none_or(|(at, _)| now - at >= ROOMS_TTL_SECS)
}

fn set_rooms(map: HashMap<i64, String>, now: i64) {
    *ROOM_NAMES.lock().unwrap_or_else(|e| e.into_inner()) = Some((now, map));
}

/// Room names known (empty until read once).
pub fn rooms_now(_now: i64) -> HashMap<i64, String> {
    ROOM_NAMES.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(_, m)| m.clone()).unwrap_or_default()
}

// ───────────────────────────── slots ─────────────────────────────

#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub id: i64,
    pub start: String,
    pub end: Option<String>,
    /// `Some` only when the answer says it (the site's schema has no registration field).
    pub taken: Option<bool>,
    /// The slot MY Epitech says is the student's.
    pub mine: bool,
    /// Start minus the session's deadline: after it, the slot cannot be taken.
    pub closes_at: i64,
    /// Before its deadline and not known taken.
    pub open: bool,
}

#[derive(Debug, Clone, Serialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct SlotList {
    pub event_id: i64,
    pub slots: Vec<Slot>,
    pub fetched_at: Option<i64>,
    pub note: Option<String>,
}

fn taken_of(s: &Value) -> Option<bool> {
    if let Some(r) = s["registrations"].as_array() {
        return Some(!r.is_empty());
    }
    match s.get("registration") {
        Some(Value::Null) => return Some(false),
        Some(Value::Object(_)) => return Some(true),
        _ => {}
    }
    for k in ["isFull", "full", "taken"] {
        if let Some(b) = s[k].as_bool() {
            return Some(b);
        }
    }
    if let Some(b) = s["available"].as_bool() {
        return Some(!b);
    }
    None
}

/// The slots of one session from its answer, sorted, bounded.
pub fn slots_of(v: &Value, now: i64, deadline_hours: Option<i64>, my_slot_start: Option<&str>) -> Vec<Slot> {
    let mine_at = my_slot_start.and_then(instant);
    let deadline = deadline_hours.unwrap_or(0).clamp(0, 24 * 60) * 3600;
    let mut out: Vec<Slot> = v
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| {
            let id = s["id"].as_i64().filter(|i| *i > 0)?;
            let start = s["startDate"].as_str().filter(|x| instant(x).is_some())?.to_string();
            let at = instant(&start)?;
            let taken = taken_of(s);
            let closes = at - deadline;
            Some(Slot { id, end: s["endDate"].as_str().filter(|x| instant(x).is_some()).map(str::to_string), taken, mine: mine_at == Some(at), closes_at: closes, open: now < closes && taken != Some(true), start })
        })
        .collect();
    out.sort_by_key(|s| (instant(&s.start).unwrap_or(i64::MAX), s.id));
    out.dedup_by_key(|s| s.id);
    out.truncate(MAX_SLOTS);
    out
}

static SLOT_ANSWERS: Mutex<BTreeMap<i64, (i64, String)>> = Mutex::new(BTreeMap::new());

pub fn slots_route(event_id: i64) -> String {
    format!("/events/{event_id}/slots")
}

/// The slots of one session: from memory when read less than `TTL_SECS` ago, else read again.
pub fn slots(reader: &dyn Reader, activity: &Activity, now: i64) -> SlotList {
    let mut out = SlotList { event_id: activity.id, ..Default::default() };
    let kept = SLOT_ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).get(&activity.id).cloned().filter(|(at, _)| now - at < TTL_SECS);
    let (at, body) = match kept {
        Some(k) => k,
        None => {
            let (status, body) = reader.get(&slots_route(activity.id));
            if !(200..300).contains(&status) || serde_json::from_str::<Value>(&body).ok().filter(Value::is_array).is_none() {
                out.note = Some(match status {
                    0 => "no answer from the site".into(),
                    401 => "session refused".into(),
                    s if (200..300).contains(&s) => "unreadable answer".into(),
                    s => format!("HTTP {s}"),
                });
                return out;
            }
            remember_slots(activity.id, now, &body);
            (now, body)
        }
    };
    let v: Value = serde_json::from_str(&body).unwrap_or(Value::Null);
    out.slots = slots_of(&v, now, activity.deadline_hours, activity.my_slot_start.as_deref());
    out.fetched_at = Some(at);
    out
}

/// Keeps a slots answer read elsewhere (before a write), like one read here.
pub fn remember_slots(event_id: i64, now: i64, body: &str) {
    let mut m = SLOT_ANSWERS.lock().unwrap_or_else(|e| e.into_inner());
    m.insert(event_id, (now, body.to_string()));
    while m.len() > MAX_CACHED_SLOT_LISTS {
        let Some(oldest) = m.iter().min_by_key(|(_, (at, _))| *at).map(|(k, _)| *k) else { break };
        m.remove(&oldest);
    }
}

/// Slots read for this session in the last `TTL_SECS`, if any (used before a write).
pub fn known_slots(activity: &Activity, now: i64) -> Option<Vec<Slot>> {
    known_slots_of(activity.id, activity.deadline_hours, activity.my_slot_start.as_deref(), now)
}

/// The slots answer read for this session in the last `TTL_SECS`, parsed for its deadline.
pub fn known_slots_of(event_id: i64, deadline_hours: Option<i64>, my_slot_start: Option<&str>, now: i64) -> Option<Vec<Slot>> {
    let (at, body) = SLOT_ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).get(&event_id).cloned()?;
    (now - at < TTL_SECS).then(|| slots_of(&serde_json::from_str(&body).unwrap_or(Value::Null), now, deadline_hours, my_slot_start))
}

/// Forgets what was read about one session's slots (after a write on it).
pub fn forget_slots(event_id: i64) {
    SLOT_ANSWERS.lock().unwrap_or_else(|e| e.into_inner()).remove(&event_id);
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::db;

    pub const NOW: i64 = 1_795_000_000; // 2026-11-17 (Tuesday)

    pub fn iso(t: i64) -> String {
        chrono::DateTime::from_timestamp(t, 0).unwrap().to_rfc3339()
    }

    /// Answers from a script (route prefix → status, body), and every route asked for.
    #[derive(Default)]
    pub struct Script {
        pub answers: Mutex<Vec<(String, i64, String)>>,
        pub asked: Mutex<Vec<String>>,
    }

    impl Script {
        pub fn on(&self, route: &str, status: i64, body: &str) {
            self.answers.lock().unwrap().push((route.to_string(), status, body.to_string()));
        }
        pub fn asked(&self) -> Vec<String> {
            self.asked.lock().unwrap().clone()
        }
    }

    impl Reader for Script {
        fn get(&self, route: &str) -> (i64, String) {
            self.asked.lock().unwrap().push(route.to_string());
            let a = self.answers.lock().unwrap();
            a.iter().find(|(r, _, _)| r == route).map(|(_, s, b)| (*s, b.clone())).unwrap_or((0, String::new()))
        }
        fn pause(&self) {}
    }

    /// A recorded-shaped answer of `GET /events` (field names as the site sends them).
    pub fn recorded_events() -> Value {
        serde_json::json!([
            {"id": 701, "title": "Kick-off", "fullTitle": "Kick-off - Bistro-matic", "activityName": "Kick-off", "activityInstanceId": 31, "startDate": iso(NOW + 3 * 86_400), "endDate": iso(NOW + 3 * 86_400 + 3600), "unitCode": "G-CPE-110", "unitName": "Elementary programming in C", "registrationsCount": 12, "maxCapacity": 30, "maxRegistrations": null, "registrationDeadlineHours": 0, "activitySlotsEnabled": false, "isExam": false, "isCalendarEvent": false, "rooms": [{"id": 4, "name": "Turing"}], "roomIds": [4]},
            {"id": 702, "fullTitle": "Follow-up - Minishell", "activityInstanceId": 32, "startDate": iso(NOW + 4 * 86_400), "endDate": iso(NOW + 4 * 86_400 + 7200), "unitCode": "G-PSU-100", "registrationsCount": 24, "maxCapacity": 24, "isExam": false, "roomIds": [7]},
            {"id": 703, "fullTitle": "Review - Setting up", "activityInstanceId": 33, "startDate": iso(NOW + 20 * 3600), "endDate": iso(NOW + 22 * 3600), "unitCode": "G-PSU-100", "registrationsCount": 2, "maxCapacity": 10, "registrationDeadlineHours": 24},
            {"id": 704, "fullTitle": "Workshop pipes", "activityInstanceId": 34, "startDate": iso(NOW + 2 * 86_400), "endDate": iso(NOW + 2 * 86_400 + 3600), "unitCode": "G-PSU-100", "registrationsCount": 3, "maxCapacity": 30, "registrationDeadlineHours": 12},
            {"id": 705, "fullTitle": "Defense - my_sokoban", "activityInstanceId": 35, "startDate": iso(NOW + 6 * 86_400), "endDate": iso(NOW + 6 * 86_400 + 4 * 3600), "unitCode": "G-PSU-100", "activitySlotsEnabled": true, "slotsCount": 16, "registrationDeadlineHours": 24, "registrationsCount": 9, "maxCapacity": 16},
            {"id": 706, "fullTitle": "Exam - C Pool day 2", "startDate": iso(NOW + 8 * 86_400), "unitCode": "G-CPE-100", "isExam": true, "registrationsCount": 61, "maxCapacity": 80},
            {"id": 707, "title": "Holidays", "startDate": iso(NOW + 86_400), "isCalendarEvent": true},
            {"id": 708, "fullTitle": "Too far", "startDate": iso(NOW + 30 * 86_400)},
            {"id": 709, "fullTitle": "Past", "startDate": iso(NOW - 3600)}
        ])
    }

    pub fn seeded() -> Mutex<Connection> {
        let conn = db::open_in_memory().unwrap();
        let mine = serde_json::json!([{"id": 704, "fullTitle": "Workshop pipes", "startDate": iso(NOW + 2 * 86_400), "unitCode": "G-PSU-100"}]);
        for (route, body) in [(EVENTS, recorded_events()), (MY_EVENTS, mine)] {
            conn.execute("INSERT INTO my_cache (route, fetched_at, status, body) VALUES (?1, ?2, 200, ?3)", params![route, NOW - 600, body.to_string()]).unwrap();
        }
        Mutex::new(conn)
    }

    #[test]
    fn the_list_has_the_next_three_weeks_with_seats_state_room_and_type() {
        let db = seeded();
        let rooms: HashMap<i64, String> = [(7, "Lovelace".to_string())].into();
        let l = list(&db.lock().unwrap(), NOW, &rooms);
        let ids: Vec<i64> = l.activities.iter().map(|a| a.id).collect();
        assert_eq!(ids, vec![703, 704, 701, 702, 705, 706], "no calendar entry, nothing past or beyond 21 days");
        let by = |id: i64| l.activities.iter().find(|a| a.id == id).unwrap();
        let k = by(701);
        assert_eq!((k.state, k.seats_left, k.kind, k.rooms.clone(), k.eligible), ("open", Some(18), "kickoff", vec!["Turing".to_string()], true));
        assert_eq!((by(702).state, by(702).rooms.clone(), by(702).eligible), ("full", vec!["Lovelace".to_string()], false), "room by id");
        assert_eq!(by(703).state, "closed", "deadline of 24 h before a start in 20 h");
        assert_eq!((by(704).state, by(704).registered, by(704).eligible), ("open", Some(true), false), "registered: nothing to ask");
        assert_eq!((by(705).kind, by(705).slots, by(705).closes_at), ("defense", true, NOW + 6 * 86_400 + 4 * 3600 - 24 * 3600));
        assert_eq!((by(706).kind, by(706).exam), ("exam", true));
        assert_eq!(l.fetched_at, Some(NOW - 600));
    }

    #[test]
    fn closing_soon_full_and_closed_are_told_apart() {
        assert_eq!(state_of(NOW, NOW + 3600, false), "soon");
        assert_eq!(state_of(NOW, NOW + 3 * 86_400, false), "open");
        assert_eq!(state_of(NOW, NOW + 3 * 86_400, true), "full");
        assert_eq!(state_of(NOW, NOW, false), "closed");
        assert_eq!(state_of(NOW, NOW - 1, true), "closed", "a closed session is closed, full or not");
        assert_eq!(closes_at(NOW, None, Some(0), false), NOW);
        assert_eq!(closes_at(NOW, Some(NOW + 3600), Some(2), true), NOW - 3600);
        assert_eq!(closes_at(NOW, None, Some(i64::MAX), false), NOW - 24 * 60 * 3600, "an absurd deadline is bounded");
    }

    #[test]
    fn what_the_site_sends_is_bounded_and_cleaned() {
        let long = "x".repeat(5000);
        let jwt = "eyJhbGciOiJub25lIn0.eyJsb2dpbiI6ImZha2UifQ.c2ln";
        let v = serde_json::json!({"id": 9, "fullTitle": format!("A\u{0007}\nB {jwt}"), "unitCode": long, "unitName": "  ", "startDate": iso(NOW + 3600), "endDate": "soon", "registrationsCount": -4, "maxCapacity": 10_000_000, "rooms": [{"name": long}, {"name": "B"}, {"name": "C"}, {"name": "D"}, {"name": "E"}]});
        let a = activity_of(&v, NOW, &HashMap::new()).unwrap();
        assert_eq!(a.title, "A  B <jeton masqué>");
        assert_eq!((a.module.as_ref().map(|m| m.chars().count()), a.module_name.clone()), (Some(MAX_CODE), None));
        assert_eq!((a.end.clone(), a.registrations, a.capacity), (None, None, None), "an end that is no date, a negative or absurd count are dropped");
        assert_eq!((a.rooms.len(), a.rooms[0].chars().count()), (MAX_ROOMS, MAX_ROOM));
        assert!(activity_of(&serde_json::json!({"id": 9, "startDate": "tomorrow"}), NOW, &HashMap::new()).is_none());
        assert!(activity_of(&serde_json::json!({"id": "9", "startDate": iso(NOW)}), NOW, &HashMap::new()).is_none());
    }

    #[test]
    fn a_refresh_reads_only_stale_answers_and_never_locks_during_a_request() {
        let db = seeded();
        let s = Script::default();
        set_rooms(HashMap::new(), NOW);
        assert!(refresh(&db, &s, NOW - 600 + 30).unwrap().is_empty());
        assert!(s.asked().is_empty(), "answers 30 s old: nothing read, {:?}", s.asked());
        // Older than the TTL: both read again; an id-only room asks the room list once a day.
        let later = NOW + 10 * 60;
        s.on(EVENTS, 200, &recorded_events().to_string());
        s.on(MY_EVENTS, 200, "[]");
        s.on(ROOMS, 200, r#"[{"id":7,"name":"Lovelace","capacity":30},{"id":"x","name":"bad"}]"#);
        set_rooms(HashMap::new(), later - ROOMS_TTL_SECS);
        refresh(&db, &s, later).unwrap();
        assert!(s.asked().ends_with(&[EVENTS.to_string(), MY_EVENTS.to_string(), ROOMS.to_string()]), "{:?}", s.asked());
        assert_eq!(rooms_now(later).get(&7).map(String::as_str), Some("Lovelace"));
        let l = list(&db.lock().unwrap(), later, &rooms_now(later));
        assert_eq!(l.fetched_at, Some(later));
        assert_eq!(l.activities.iter().find(|a| a.id == 704).unwrap().registered, Some(false), "the fresh answer wins");
        let n = s.asked().len();
        refresh(&db, &s, later + 30).unwrap();
        assert_eq!(s.asked().len(), n, "within two minutes nothing is read again");
    }

    #[test]
    fn a_refused_or_broken_answer_keeps_the_last_good_one() {
        let db = seeded();
        let s = Script::default();
        s.on(EVENTS, 500, "oops");
        s.on(MY_EVENTS, 200, "{\"not\":\"a list\"}");
        let notes = refresh(&db, &s, NOW + 3600).unwrap();
        assert_eq!(notes, vec!["HTTP 500".to_string(), "unreadable answer".to_string()]);
        assert_eq!(list(&db.lock().unwrap(), NOW, &HashMap::new()).activities.len(), 6, "still the cached list");
        let r = Script::default();
        r.on(EVENTS, 401, "");
        assert!(refresh(&db, &r, NOW + 3600).is_err());
    }

    #[test]
    fn slots_are_read_on_demand_kept_two_minutes_and_bounded() {
        let db = seeded();
        let a = list(&db.lock().unwrap(), NOW, &HashMap::new()).activities.into_iter().find(|a| a.id == 705).unwrap();
        let s = Script::default();
        let t0 = NOW + 6 * 86_400;
        s.on(&slots_route(705), 200, &serde_json::json!([
            {"id": 3, "startDate": iso(t0 + 1800), "endDate": iso(t0 + 3600), "eventId": 705},
            {"id": 1, "startDate": iso(t0), "endDate": iso(t0 + 1800), "registrations": [{"id": 5}]},
            {"id": 2, "startDate": iso(t0 + 900), "registration": null},
            {"id": -1, "startDate": iso(t0)},
            {"id": 4, "startDate": "never"}
        ]).to_string());
        let l = slots(&s, &a, NOW);
        let got: Vec<(i64, Option<bool>, bool)> = l.slots.iter().map(|x| (x.id, x.taken, x.open)).collect();
        assert_eq!(got, vec![(1, Some(true), false), (2, Some(false), true), (3, None, true)]);
        assert_eq!(l.slots[0].closes_at, t0 - 24 * 3600);
        slots(&s, &a, NOW + 60);
        assert_eq!(s.asked().len(), 1, "kept two minutes");
        assert_eq!(known_slots(&a, NOW + 60).map(|v| v.len()), Some(3));
        assert!(known_slots(&a, NOW + TTL_SECS).is_none());
        let mut mine = a.clone();
        mine.my_slot_start = Some(iso(t0 + 900));
        assert!(slots_of(&serde_json::json!([{"id": 2, "startDate": iso(t0 + 900)}]), NOW, None, mine.my_slot_start.as_deref())[0].mine);
        forget_slots(705);
        let broken = Script::default();
        broken.on(&slots_route(705), 403, "{}");
        assert_eq!(slots(&broken, &a, NOW).note.as_deref(), Some("HTTP 403"));
    }

    #[test]
    fn the_real_reader_reaches_no_network_in_tests() {
        assert_eq!(Live("eyJa.eyJb.c").get(EVENTS).0, 0);
    }
}
