//! Commands of the TekConnect Cloud alpha (`--features cloud` only; a normal build has
//! none of them, see the `alpha_guard` test in `lib.rs`). They are thin: the flows live
//! in `cloud::service`, the guard in `cloud::guard`.

use tauri::State;

use crate::cloud::dto::{self, Masker};
use crate::cloud::presence::{self, LiveState};
use crate::cloud::service::{self, AcceptRes, Cloud, Created, DeviceRes, InviteCard, InviteView, Joining, NewInvite, PairPoll, PairStart, RevokeReport, Status, SyncReport};
use crate::cloud::store::{KnownDevice, Store};
use crate::commands::AppState;
use crate::error::Result;

fn cloud(state: &AppState) -> Cloud {
    Cloud::new(Store::new(&state.data_dir), crate::cloud::guard::Guard::of(state))
}

/// The JSON of one mobile copy, from this computer's data. Every free text goes through
/// the guard (`Masker`); the DTOs name each field they carry.
pub(crate) fn build(state: &AppState, cat: &'static str, m: &mut Masker) -> Result<Vec<u8>> {
    let now = crate::commands::now();
    let local = chrono::Local::now();
    let today = local.date_naive();
    let plan = crate::planner::state(&state.conn(), now)?;
    let json = match cat {
        "agenda" | "projects" => {
            // School data comes from the MY cache; without it, only the planning goes.
            let (school, board) = match crate::commands::load_repos(state) {
                Ok((repos, overview)) => {
                    let board = crate::projects::board(&repos, &overview, chrono::Utc::now());
                    (crate::mydata::agenda(&state.conn(), &overview, &board).items, board)
                }
                Err(_) => (Vec::new(), Vec::new()),
            };
            if cat == "agenda" {
                serde_json::to_vec(&dto::agenda(&school, &plan.events, today, now, m))?
            } else {
                let hub = crate::hub::list(&state.conn()).unwrap_or_default();
                serde_json::to_vec(&dto::projects(&board, &hub, now, m))?
            }
        }
        "tasks" => serde_json::to_vec(&dto::tasks(&plan.tasks, now, m))?,
        "stats" => {
            let midnight = today.and_hms_opt(0, 0, 0).and_then(|d| d.and_local_timezone(chrono::Local).earliest()).map(|d| d.timestamp()).unwrap_or(now - 86_400);
            serde_json::to_vec(&dto::stats(&plan.log, &plan.tasks, midnight, now, dto::rhythm(&crate::logtime::read(&state.conn(), today))))?
        }
        _ => return Err(crate::error::AppError::new("invalid_category", "Catégorie inconnue.")),
    };
    Ok(json)
}

#[tauri::command(async)]
pub fn cloud_status(state: State<'_, AppState>) -> Status {
    cloud(&state).status()
}

#[tauri::command(async)]
pub fn cloud_create(state: State<'_, AppState>, server: String, display_name: String) -> Result<Created> {
    let r = cloud(&state).create_account(&server, &display_name, &service::device_name())?;
    start_presence();
    Ok(r)
}

#[tauri::command(async)]
pub fn cloud_recover(state: State<'_, AppState>, server: String, code: String) -> Result<Status> {
    let r = cloud(&state).recover(&server, &code, &service::device_name())?;
    start_presence();
    Ok(r)
}

#[tauri::command(async)]
pub fn cloud_join_start(state: State<'_, AppState>, link: String) -> Result<Joining> {
    cloud(&state).join_start(&link)
}

#[tauri::command(async)]
pub fn cloud_join_poll(state: State<'_, AppState>) -> Result<Option<Status>> {
    let r = cloud(&state).join_poll()?;
    if r.is_some() {
        start_presence();
    }
    Ok(r)
}

/// Turning a category on sends it at once; turning it off can delete the remote copy.
#[tauri::command(async)]
pub fn cloud_set_category(state: State<'_, AppState>, category: String, enabled: bool, delete_remote: bool) -> Result<Status> {
    let c = cloud(&state);
    let status = c.set_category(&category, enabled, delete_remote)?;
    if enabled {
        c.sync(Some(&category), &|cat, m| build(&state, cat, m))?;
        return Ok(c.status());
    }
    Ok(status)
}

#[tauri::command(async)]
pub fn cloud_sync_now(state: State<'_, AppState>) -> Result<SyncReport> {
    let c = cloud(&state);
    let _ = c.refresh_key();
    c.sync(None, &|cat, m| build(&state, cat, m))
}

#[tauri::command(async)]
pub fn cloud_delete_remote(state: State<'_, AppState>, category: Option<String>) -> Result<Status> {
    let c = cloud(&state);
    match category {
        Some(cat) => c.delete_remote(&cat)?,
        None => c.delete_all_remote()?,
    }
    Ok(c.status())
}

#[tauri::command(async)]
pub fn cloud_pair_start(state: State<'_, AppState>, kind: String) -> Result<PairStart> {
    cloud(&state).pair_start(&kind)
}

#[tauri::command(async)]
pub fn cloud_pair_poll(state: State<'_, AppState>, pair_id: String) -> Result<PairPoll> {
    cloud(&state).pair_poll(&pair_id)
}

#[tauri::command(async)]
pub fn cloud_pair_confirm(state: State<'_, AppState>, pair_id: String, device_name: String) -> Result<KnownDevice> {
    let c = cloud(&state);
    let dev = c.pair_confirm(&pair_id, &device_name)?;
    // The new device finds the enabled copies right away.
    let _ = c.sync(None, &|cat, m| build(&state, cat, m));
    Ok(dev)
}

#[tauri::command(async)]
pub fn cloud_pair_cancel(state: State<'_, AppState>, pair_id: String) -> Result<()> {
    cloud(&state).pair_cancel(&pair_id)
}

#[tauri::command(async)]
pub fn cloud_devices(state: State<'_, AppState>) -> Result<Vec<DeviceRes>> {
    cloud(&state).devices()
}

#[tauri::command(async)]
pub fn cloud_revoke(state: State<'_, AppState>, device_id: String) -> Result<RevokeReport> {
    cloud(&state).revoke(&device_id, &|cat, m| build(&state, cat, m))
}

#[tauri::command(async)]
pub fn cloud_invite_create(state: State<'_, AppState>, invite: NewInvite) -> Result<InviteCard> {
    cloud(&state).invite_create(&invite)
}

#[tauri::command(async)]
pub fn cloud_invites(state: State<'_, AppState>) -> Result<Vec<InviteCard>> {
    cloud(&state).invites()
}

#[tauri::command(async)]
pub fn cloud_invite_revoke(state: State<'_, AppState>, id: String) -> Result<()> {
    cloud(&state).invite_revoke(&id)
}

#[tauri::command(async)]
pub fn cloud_invite_open(state: State<'_, AppState>, link: String) -> Result<InviteView> {
    cloud(&state).invite_open(&link)
}

#[tauri::command(async)]
pub fn cloud_invite_accept(state: State<'_, AppState>, link: String) -> Result<AcceptRes> {
    cloud(&state).invite_accept(&link)
}

#[tauri::command(async)]
pub fn cloud_leave(state: State<'_, AppState>) -> Result<()> {
    presence::stop();
    cloud(&state).leave()
}

#[tauri::command(async)]
pub fn cloud_delete_account(state: State<'_, AppState>) -> Result<()> {
    presence::stop();
    cloud(&state).delete_account()
}

/// Tests a server address before creating an account: reachable, TekConnect, its version,
/// the phone's page. No account, nothing written.
#[tauri::command(async)]
pub fn cloud_server_check(state: State<'_, AppState>, server: String) -> Result<crate::cloud::client::ServerCheck> {
    crate::cloud::client::check_server(&server, crate::cloud::guard::Guard::of(&state))
}

/// The phones' inactivity limit (30, 90 or 180 days): read it, or set it with `days`.
#[tauri::command(async)]
pub fn cloud_phone_idle(state: State<'_, AppState>, days: Option<u32>) -> Result<u32> {
    cloud(&state).phone_idle(days)
}

/// Compares the phone's page served by the server with the one of this build.
#[tauri::command(async)]
pub fn cloud_shell_check(state: State<'_, AppState>) -> Result<service::ShellCheck> {
    cloud(&state).shell_check()
}

/// The live presence state (the window also gets `cloud-presence` events).
#[tauri::command]
pub fn cloud_presence() -> LiveState {
    presence::last_state()
}

/// What the presence loop needs from the app.
struct LiveHost;

impl presence::Host for LiveHost {
    fn session(&self) -> Option<(String, String)> {
        let app = crate::notify::app()?;
        use tauri::Manager;
        let state = app.try_state::<AppState>()?;
        let c = cloud(&state);
        let st = c.state();
        Some((st.server.clone()?, c.store.token()?.to_string())).filter(|_| st.signed_in())
    }
    fn renew(&self) -> Result<()> {
        let app = crate::notify::app().ok_or_else(|| crate::error::AppError::new("cloud_signed_out", "TekBoard se ferme."))?;
        use tauri::Manager;
        let state = app.try_state::<AppState>().ok_or_else(|| crate::error::AppError::new("cloud_signed_out", "TekBoard se ferme."))?;
        cloud(&state).renew_session()
    }
    fn emit(&self, s: &LiveState) {
        crate::notify::emit("cloud-presence", s.clone());
    }
    fn notify(&self, n: &serde_json::Value) {
        crate::notify::emit("cloud-notification", n.clone());
    }
    fn random(&self) -> f64 {
        let b = crate::cloud::crypto::random::<8>().unwrap_or([7; 8]);
        (u64::from_be_bytes(b) >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn start_presence() {
    presence::start(std::sync::Arc::new(LiveHost));
}

/// Every 15 minutes, the enabled categories are sent again (nothing when all are off or
/// no account exists: no request at all).
pub fn start_background(app: tauri::AppHandle) {
    use tauri::Manager;
    // Live presence, only with an account (no connection at all otherwise).
    if app.try_state::<AppState>().is_some_and(|s| cloud(&s).state().signed_in()) {
        start_presence();
    }
    std::thread::spawn(move || loop {
        std::thread::sleep(std::time::Duration::from_secs(15 * 60));
        if let Some(state) = app.try_state::<AppState>() {
            let c = cloud(&state);
            let st = c.state();
            if st.signed_in() && st.categories.values().any(|on| *on) {
                let _ = c.sync(None, &|cat, m| build(&state, cat, m));
            }
        }
    });
}

/// `tekboard://invite/<id>[#prefix]` opened from a browser or a chat: the window shows the
/// invitation card. Anything else is ignored.
pub fn on_deep_link(url: &str) {
    if let Ok(link) = crate::cloud::invite::parse_invite(url) {
        if url.starts_with(&format!("{}://invite/", crate::channel::LINK_SCHEME)) {
            if let Some(app) = crate::notify::app() {
                crate::desktop::show_main(app);
            }
            let fp = link.fp.map(|f| format!("#{f}")).unwrap_or_default();
            crate::notify::emit("cloud-invite", format!("tekboard://invite/{}{fp}", link.id));
        }
    }
}
