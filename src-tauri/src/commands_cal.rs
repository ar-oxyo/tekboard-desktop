//! Calendar subscription feeds (`calfeed`): the link (a secret kept in `secrets.json`), its
//! state, and reading it on a click or on its own schedule, apart from the MY Epitech sync.
//! No command hands the link back to the window: only its host and a masked end.

use crate::ai::secrets;
use crate::calfeed::{self, Outcome};
use crate::commands::{now, AppState};
use crate::commands_my::{aer_dir, aer_token, valid_token};
use crate::error::{AppError, Result};
use serde::Serialize;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager, State};

/// One read at a time, asked or in the background.
static BUSY: Mutex<()> = Mutex::new(());

fn link_of(account: &str) -> Option<String> {
    secrets::get(&calfeed::secret_key(account))
}

fn no_feed() -> AppError {
    AppError::new("no_feed", "Aucun lien d'agenda : ajoute-le dans Réglages › Comptes › MY Epitech.")
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeedStatus {
    pub account: &'static str,
    pub configured: bool,
    /// Host of the link and its masked end, never the link.
    pub host: Option<String>,
    pub tail: Option<String>,
    pub fetched_at: Option<i64>,
    pub ok_at: Option<i64>,
    pub error: Option<String>,
    pub failures: i64,
    /// Sessions ahead read from the feed.
    pub events: usize,
    /// A MY Epitech session of this account is in memory: the link can be fetched from it.
    pub can_fetch: bool,
    /// Offered for this account: always for the student one, once added for the AER one.
    pub available: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalStatus {
    pub minutes: u32,
    pub feeds: Vec<FeedStatus>,
}

fn feed_status(state: &AppState, account: &'static str) -> FeedStatus {
    let link = link_of(account);
    let hint = link.as_deref().map(calfeed::hint);
    let (st, events) = {
        let conn = state.conn();
        (calfeed::state(&conn, account).ok().flatten().unwrap_or_default(), calfeed::count_ahead(&conn, account, chrono::Utc::now()).unwrap_or(0))
    };
    let can_fetch = if account == "aer" { aer_token(state).is_some() } else { valid_token(state).is_some() };
    FeedStatus {
        account,
        configured: link.is_some(),
        host: hint.as_ref().map(|h| h.host.clone()),
        tail: hint.map(|h| h.tail),
        fetched_at: st.fetched_at,
        ok_at: st.ok_at,
        error: st.error.map(|e| secrets::scrub(&e)),
        failures: st.failures,
        events,
        can_fetch,
        available: account == "student" || link.is_some() || aer_dir(state).is_dir(),
    }
}

fn statuses(state: &AppState) -> Vec<FeedStatus> {
    calfeed::ACCOUNTS.iter().map(|a| feed_status(state, a)).collect()
}

#[tauri::command(async)]
pub fn cal_status(state: State<'_, AppState>) -> CalStatus {
    CalStatus { minutes: state.settings().map(|s| s.cal_sync_minutes).unwrap_or(30), feeds: statuses(&state) }
}

/// Reads one account's feed: the network part without the database lock. The link is read
/// once `BUSY` is held, so a link removed or replaced meanwhile is never read back in.
pub(crate) fn refresh_one(state: &AppState, account: &str) -> Result<Outcome> {
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    let link = link_of(account).ok_or_else(no_feed)?;
    let previous = calfeed::state(&state.conn(), account)?;
    let at = chrono::Utc::now();
    let read = calfeed::download(&link, previous.as_ref(), &calfeed::Http, at);
    calfeed::commit(&state.conn(), account, read, at)
}

/// Saves a link for an account and reads it at once. A different link starts afresh.
fn save(state: &AppState, account: &'static str, link: &str) -> Result<FeedStatus> {
    {
        let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if link_of(account).as_deref() != Some(link) {
            secrets::set(&calfeed::secret_key(account), Some(link))?;
            calfeed::forget(&state.conn(), account)?;
        }
    }
    // A failed first read is recorded in the state and shown; the link stays saved.
    let _ = refresh_one(state, account);
    Ok(feed_status(state, account))
}

/// The pasted link: `webcal://` read as `https://`, `http://` refused.
#[tauri::command(async)]
pub fn cal_set_link(state: State<'_, AppState>, account: String, link: String) -> Result<FeedStatus> {
    let account = calfeed::account(&account)?;
    let link = calfeed::normalize_link(&link)?;
    save(&state, account, &link)
}

/// Asks MY Epitech for the account's subscription link (one GET, with the token in memory).
#[tauri::command(async)]
pub fn cal_fetch_link(state: State<'_, AppState>, account: String) -> Result<FeedStatus> {
    let account = calfeed::account(&account)?;
    let token = if account == "aer" { aer_token(&state) } else { valid_token(&state) };
    let token = token.ok_or_else(|| AppError::new("not_connected", if account == "aer" { "Connecte d'abord le compte AER, puis réessaie." } else { "Connecte-toi d'abord à MY Epitech, puis réessaie." }))?;
    let link = crate::myepitech::read_calendar_link(&token)?;
    save(&state, account, &link)
}

/// Forgets the link, its state and its sessions.
#[tauri::command(async)]
pub fn cal_remove(state: State<'_, AppState>, account: String) -> Result<()> {
    let account = calfeed::account(&account)?;
    let _one = BUSY.lock().unwrap_or_else(|e| e.into_inner());
    secrets::set(&calfeed::secret_key(account), None)?;
    calfeed::forget(&state.conn(), account)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CalRefresh {
    /// Changes of the sessions ahead (new, moved, other room, cancelled).
    pub changes: usize,
    pub failed: usize,
    pub feeds: Vec<FeedStatus>,
}

/// Reads every configured feed now.
#[tauri::command(async)]
pub fn cal_refresh(state: State<'_, AppState>) -> Result<CalRefresh> {
    let (mut changes, mut failed, mut any) = (0, 0, false);
    for account in calfeed::ACCOUNTS {
        if link_of(account).is_none() {
            continue;
        }
        any = true;
        match refresh_one(&state, account)? {
            Outcome::Updated { changes: c, .. } => changes += c.total(),
            Outcome::Failed(_) => failed += 1,
            Outcome::NotModified => {}
        }
    }
    if !any {
        return Err(no_feed());
    }
    Ok(CalRefresh { changes, failed, feeds: statuses(&state) })
}

/// Background reader, independent of the MY Epitech sync: at startup when the last read is
/// older than the interval, then at the interval set in Settings (`cal_sync_minutes`), waiting
/// longer after each failure (`calfeed::due`). Tells the window about new data (`agenda`)
/// and how many sessions ahead changed (`cal-changed`).
pub fn start_background(app: AppHandle) {
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(8));
        loop {
            let state = app.state::<AppState>();
            let minutes = state.settings().map(|s| s.cal_sync_minutes).unwrap_or(30);
            let (mut read, mut changes) = (false, 0);
            for account in calfeed::ACCOUNTS {
                if link_of(account).is_none() {
                    continue;
                }
                let last = calfeed::state(&state.conn(), account).ok().flatten();
                if !calfeed::due(minutes, last.as_ref(), now()) {
                    continue;
                }
                if let Ok(outcome) = refresh_one(&state, account) {
                    read = true;
                    if let Outcome::Updated { changes: c, .. } = outcome {
                        changes += c.total();
                    }
                }
            }
            if read {
                crate::notify::changed(&["agenda"]);
            }
            if changes > 0 {
                let _ = app.emit("cal-changed", changes);
            }
            std::thread::sleep(std::time::Duration::from_secs(30));
        }
    });
}
