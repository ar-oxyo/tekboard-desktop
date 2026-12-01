//! Private alpha (Cargo feature `my-write`): commands of the experimental MY Epitech actions.
//! The logic and its guarantees are in `mywrite`; this layer only reads the token in memory
//! and the clock. None of these commands exists in a normal build.

use crate::commands::{now, AppState};
use crate::error::Result;
use crate::myepitech;
use crate::myprereg::{self, Prereg, PreregPreview};
use crate::mywrite::{self, Action, Ctx, EventList, Http, JournalEntry, Outcome, Preview, Target, Token, WriteState};
use serde::Serialize;
use tauri::State;

/// The student session's token, when it has not expired. Wrapped at once: it is never cloned
/// into anything serializable.
fn token(state: &AppState) -> Option<Token> {
    let raw = state.my.lock().unwrap_or_else(|e| e.into_inner()).token.clone()?;
    let expired = myepitech::token_info(&raw).and_then(|i| i.expires_at).is_some_and(|e| e <= now());
    (!expired).then(|| Token::new(raw))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WriteStatus {
    /// The feature is compiled in (always true here: without it the command does not exist).
    pub available: bool,
    /// Settings switch « Expérimental : actions MY ».
    pub enabled: bool,
    /// Real send armed for the current session; otherwise every action is a dry run.
    pub armed: bool,
    pub connected: bool,
    pub last_write: Option<i64>,
    pub min_interval_secs: i64,
    pub nonce_ttl_secs: i64,
}

fn status_of(state: &AppState, w: &WriteState) -> WriteStatus {
    let t = token(state);
    WriteStatus {
        available: true,
        enabled: mywrite::enabled(&state.conn()),
        armed: w.armed_for(t.as_ref()),
        connected: t.is_some(),
        last_write: w.last_write(),
        min_interval_secs: mywrite::MIN_INTERVAL_SECS,
        nonce_ttl_secs: mywrite::NONCE_TTL_SECS,
    }
}

#[tauri::command(async)]
pub fn my_write_status(state: State<'_, AppState>, w: State<'_, WriteState>) -> WriteStatus {
    status_of(&state, &w)
}

#[tauri::command(async)]
pub fn my_write_set_enabled(state: State<'_, AppState>, w: State<'_, WriteState>, enabled: bool) -> Result<WriteStatus> {
    mywrite::set_enabled(&state.conn(), &w, enabled)?;
    Ok(status_of(&state, &w))
}

#[tauri::command(async)]
pub fn my_write_arm(state: State<'_, AppState>, w: State<'_, WriteState>, armed: bool) -> Result<WriteStatus> {
    mywrite::arm(&state.conn(), &w, token(&state).as_ref(), armed)?;
    Ok(status_of(&state, &w))
}

/// Sessions ahead from the last sync (no request), with what was read back after a write here.
#[tauri::command(async)]
pub fn my_write_events(state: State<'_, AppState>, w: State<'_, WriteState>) -> Result<EventList> {
    if !mywrite::enabled(&state.conn()) {
        return Err(crate::error::AppError::new("my_write_disabled", "Les inscriptions depuis TekBoard sont désactivées : active-les dans Planning › Inscriptions."));
    }
    let mut list = mywrite::open_events(&state.conn(), now());
    w.merge_verified(&mut list);
    Ok(list)
}

fn forget_refused_session(state: &AppState, code: &str) {
    if code == "my_unauthorized" {
        state.my.lock().unwrap_or_else(|e| e.into_inner()).token = None;
    }
}

#[tauri::command(async)]
pub fn my_write_prepare(state: State<'_, AppState>, w: State<'_, WriteState>, action: Action, event_id: i64, slot_id: Option<i64>) -> Result<Preview> {
    let t = token(&state);
    let out = mywrite::prepare_target(&w, &Ctx { db: &state.db, token: t.as_ref(), now: now(), transport: &Http }, action, Target { event_id, slot_id });
    if let Err(e) = &out {
        forget_refused_session(&state, e.code());
    }
    out
}

/// Only after the confirmation dialog: one write, then the real state read back.
#[tauri::command(async)]
pub fn my_write_commit(state: State<'_, AppState>, w: State<'_, WriteState>, nonce: String) -> Result<Outcome> {
    let t = token(&state);
    let out = mywrite::commit(&w, &Ctx { db: &state.db, token: t.as_ref(), now: now(), transport: &Http }, &nonce)?;
    if out.error.as_ref().is_some_and(|e| e.kind == "unauthorized") {
        forget_refused_session(&state, "my_unauthorized");
    }
    Ok(out)
}

#[tauri::command(async)]
pub fn my_write_cancel(w: State<'_, WriteState>, nonce: String) {
    mywrite::cancel(&w, &nonce);
}

// ───────────────────────────── journal ─────────────────────────────

/// The local journal of writes (and dry runs), redacted, newest first, 90 days at most.
#[tauri::command(async)]
pub fn my_write_journal(state: State<'_, AppState>) -> Vec<JournalEntry> {
    mywrite::journal_list(&state.conn(), now())
}

#[tauri::command(async)]
pub fn my_write_journal_clear(state: State<'_, AppState>) -> Result<()> {
    mywrite::journal_clear(&state.conn())
}

// ───────────────────────────── pre-registrations ─────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreregStatus {
    pub items: Vec<Prereg>,
    pub max_active: usize,
    pub enabled: bool,
    pub armed: bool,
    /// The MY session is valid: without it nothing runs.
    pub connected: bool,
    /// When the scheduler looks next, and why it waits (`session`, `disabled`).
    pub next_at: Option<i64>,
    pub wait: Option<&'static str>,
}

#[tauri::command(async)]
pub fn my_prereg_list(state: State<'_, AppState>, w: State<'_, WriteState>) -> PreregStatus {
    let t = token(&state);
    let (next_at, wait) = w.sched();
    let conn = state.conn();
    PreregStatus { items: myprereg::list(&conn, now()), max_active: myprereg::MAX_ACTIVE, enabled: mywrite::enabled(&conn), armed: w.armed_for(t.as_ref()), connected: t.is_some(), next_at, wait }
}

/// The preview of a pre-registration (what, where, which data, which account, consequences).
#[tauri::command(async)]
pub fn my_prereg_prepare(state: State<'_, AppState>, w: State<'_, WriteState>, event_id: i64, slot_ids: Vec<i64>, auto: bool) -> Result<PreregPreview> {
    let t = token(&state);
    myprereg::prepare(&w, &Ctx { db: &state.db, token: t.as_ref(), now: now(), transport: &Http }, event_id, &slot_ids, auto)
}

/// Only after the confirmation dialog: the request is saved (with its dated consent if any).
#[tauri::command(async)]
pub fn my_prereg_commit(state: State<'_, AppState>, w: State<'_, WriteState>, nonce: String) -> Result<Prereg> {
    let t = token(&state);
    let out = myprereg::commit(&w, &Ctx { db: &state.db, token: t.as_ref(), now: now(), transport: &Http }, &nonce)?;
    crate::notify::changed(&["my-prereg"]);
    Ok(out)
}

#[tauri::command(async)]
pub fn my_prereg_cancel(state: State<'_, AppState>, id: i64) -> Result<()> {
    myprereg::cancel(&state.conn(), id, now())
}

/// Withdraws the automatic consent of one request (it keeps notifying).
#[tauri::command(async)]
pub fn my_prereg_revoke(state: State<'_, AppState>, id: i64) -> Result<()> {
    myprereg::revoke_auto(&state.conn(), id, now())
}

#[tauri::command(async)]
pub fn my_prereg_move(state: State<'_, AppState>, id: i64, up: bool) -> Result<()> {
    myprereg::shift(&state.conn(), id, up, now())
}

/// Seconds of jitter, `0..=POLL_JITTER_SECS` (spreads the looks; nothing secret about it).
fn jitter() -> i64 {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0);
    i64::from(nanos) % (myprereg::POLL_JITTER_SECS + 1)
}

/// The pre-registration scheduler: a round every 20 s at most, and only when an active request
/// is due. It lives as long as TekBoard is open (nothing runs when it is closed).
pub fn start_background(app: tauri::AppHandle) {
    use tauri::Manager;
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(20));
        let (Some(state), Some(w)) = (app.try_state::<AppState>(), app.try_state::<WriteState>()) else { continue };
        let at = now();
        let (on, due, next) = {
            let conn = state.conn();
            let next = myprereg::active(&conn).iter().filter_map(|p| p.next_try_at.map(|n| n.min(p.closes_at))).min();
            (mywrite::enabled(&conn), myprereg::due(&conn, at), next)
        };
        let t = token(&state);
        if !on || !due {
            w.set_sched(next, if !on { Some("disabled") } else if t.is_none() && next.is_some() { Some("session") } else { None });
            continue;
        }
        let round = myprereg::tick(&w, &Ctx { db: &state.db, token: t.as_ref(), now: at, transport: &Http }, &mut jitter);
        if round.unauthorized {
            forget_refused_session(&state, "my_unauthorized");
        }
        w.set_sched(round.next_at, round.wait);
        for n in &round.notices {
            crate::notify::emit("my-prereg", n.clone());
            let (title, body) = notice_text(n);
            crate::notify::system(&title, &body);
        }
        if round.reads > 0 || !round.notices.is_empty() {
            crate::notify::changed(&["my-prereg"]);
        }
    });
}

/// The words of a system notification (French: the app's own language for the system).
fn notice_text(n: &myprereg::Notice) -> (String, String) {
    let title: String = n.title.chars().take(80).collect();
    match n.state {
        "registered" => (format!("Inscrit : {title}"), "TekBoard t'a inscrit, et l'a relu sur MY Epitech.".into()),
        "available" if n.reason.as_deref() == Some("disarmed") => (format!("Place disponible : {title}"), "L'envoi réel n'est pas armé : ouvre TekBoard pour confirmer.".into()),
        "available" => (format!("Place disponible : {title}"), "Ouvre TekBoard pour t'inscrire (un aperçu, puis une confirmation).".into()),
        "expired" => (format!("Préinscription expirée : {title}"), "Les inscriptions sont fermées.".into()),
        _ => (format!("Préinscription en échec : {title}"), "MY Epitech a refusé : détails dans TekBoard.".into()),
    }
}
