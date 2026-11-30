//! Private alpha (Cargo feature `my-write`): commands of the experimental MY Epitech actions.
//! The logic and its guarantees are in `mywrite`; this layer only reads the token in memory
//! and the clock. None of these commands exists in a normal build.

use crate::commands::{now, AppState};
use crate::error::Result;
use crate::myepitech;
use crate::mywrite::{self, Action, Ctx, EventList, Http, Outcome, Preview, Token, WriteState};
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
        return Err(crate::error::AppError::new("my_write_disabled", "Les actions MY Epitech expérimentales sont désactivées."));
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
pub fn my_write_prepare(state: State<'_, AppState>, w: State<'_, WriteState>, action: Action, event_id: i64) -> Result<Preview> {
    let t = token(&state);
    let out = mywrite::prepare(&w, &Ctx { db: &state.db, token: t.as_ref(), now: now(), transport: &Http }, action, event_id);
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
