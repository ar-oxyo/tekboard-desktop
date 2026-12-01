//! Commands of the TekConnect Cloud alpha (`--features cloud` only; a normal build has
//! none of them, see the `alpha_guard` test in `lib.rs`). They are thin: the flows live
//! in `cloud::service`, the guard in `cloud::guard`.

use tauri::State;

use crate::cloud::dto::{self, Masker};
use crate::cloud::mailbox::ChatMessage;
use crate::cloud::presence::{self, LiveState};
use crate::cloud::servers::{ServerView, Servers};
use crate::cloud::service::{self, AcceptRes, Cloud, Created, DeviceRes, InviteCard, InviteView, Joining, NewInvite, PairPoll, PairStart, RevokeReport, Status, SyncReport};
use crate::cloud::shares::ShareEnv;
use crate::cloud::social::{Friend, FriendCode, Notification, Profile, ProfilePatch, Requests};
use crate::cloud::store::KnownDevice;
use crate::commands::AppState;
use crate::connect::share::{self, Resource, Transfer};
use crate::error::Result;

/// The cloud service of the active server profile (off when TekConnect is turned off).
fn cloud(state: &AppState) -> Cloud {
    Servers::new(&state.data_dir).open(crate::cloud::guard::Guard::of(state))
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
    // One account per server: the profile of this address is made (or found) first.
    Servers::new(&state.data_dir).use_origin(Some(&server))?;
    let r = cloud(&state).create_account(&server, &display_name, &service::device_name())?;
    start_presence();
    Ok(r)
}

#[tauri::command(async)]
pub fn cloud_recover(state: State<'_, AppState>, server: String, code: String) -> Result<Status> {
    Servers::new(&state.data_dir).use_origin(Some(&server))?;
    let r = cloud(&state).recover(&server, &code, &service::device_name())?;
    start_presence();
    Ok(r)
}

#[tauri::command(async)]
pub fn cloud_join_start(state: State<'_, AppState>, link: String) -> Result<Joining> {
    let origin = crate::cloud::invite::parse_pair_link(&link)?.origin;
    Servers::new(&state.data_dir).use_origin(Some(&origin))?;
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

/// The app's state, from the global handle (the presence loop and its helpers have no `State`).
fn app_state() -> Option<tauri::State<'static, AppState>> {
    use tauri::Manager;
    crate::notify::app()?.try_state::<AppState>()
}

/// What the presence loop needs from the app.
struct LiveHost;

impl presence::Host for LiveHost {
    fn session(&self) -> Option<(String, String)> {
        let state = app_state()?;
        let c = cloud(&state);
        let st = c.state();
        Some((st.server.clone()?, c.store.token()?.to_string())).filter(|_| st.signed_in() && c.enabled)
    }
    fn disabled(&self) -> bool {
        app_state().is_some_and(|s| !Servers::new(&s.data_dir).enabled())
    }
    fn activity(&self) -> Option<String> {
        let state = app_state()?;
        cloud(&state).my_activity()
    }
    fn renew(&self) -> Result<()> {
        let state = app_state().ok_or_else(|| crate::error::AppError::new("cloud_signed_out", "TekBoard se ferme."))?;
        cloud(&state).renew_session()
    }
    fn emit(&self, s: &LiveState) {
        crate::notify::emit("cloud-presence", live_of(s.clone()));
    }
    fn notify(&self, n: &serde_json::Value) {
        use crate::cloud::social::{emit_social, notification_of};
        let person = |k: &str| {
            let p = &n["payload"][k];
            (p["account_id"].as_str().unwrap_or("").to_string(), p["display_name"].as_str().unwrap_or("").to_string())
        };
        match n["kind"].as_str().unwrap_or("") {
            "message" | "share" | "room" => {
                if let Some(x) = notification_of(n) {
                    crate::notify::emit("cloud-notification", x);
                }
            }
            "friend_request" => {
                let (id, name) = person("from");
                emit_social("request", &id, &name);
            }
            "friend_accepted" => {
                let (id, name) = person("by");
                emit_social("accepted", &id, &name);
            }
            _ => {}
        }
    }
    fn random(&self) -> f64 {
        let b = crate::cloud::crypto::random::<8>().unwrap_or([7; 8]);
        (u64::from_be_bytes(b) >> 11) as f64 / (1u64 << 53) as f64
    }
    fn on_ready(&self) {
        std::thread::spawn(|| {
            let Some(state) = app_state() else { return };
            let c = cloud(&state);
            // Friends first (their fingerprints are pinned here), then the key, the mailbox, the
            // outbox and the uploads, in that order.
            let _ = c.friends();
            let _ = c.ensure_msg_key();
            let _ = c.receive();
            let _ = c.flush_outbox();
            c.resume_uploads(&ShareEnv::of(&state));
            crate::notify::emit("cloud-presence", live_of(presence::last_state()));
        });
    }
    fn on_frame(&self, f: &presence::Incoming) {
        use presence::Incoming;
        match f {
            Incoming::Mail(_) => {
                std::thread::spawn(|| {
                    if let Some(state) = app_state() {
                        let c = cloud(&state);
                        let _ = c.receive();
                        let _ = c.flush_outbox();
                    }
                });
            }
            Incoming::Profile(v) => {
                crate::cloud::social::emit_social("profile", v["account_id"].as_str().unwrap_or(""), v["display_name"].as_str().unwrap_or(""));
            }
            Incoming::Keys(account) => {
                let account = account.clone();
                std::thread::spawn(move || {
                    if let Some(state) = app_state() {
                        let c = cloud(&state);
                        // The mailbox is emptied first, inside `refresh_keys`.
                        if let Ok(social) = c.social() {
                            let _ = c.refresh_friend_keys(&social, &account);
                        }
                    }
                });
            }
            _ => {}
        }
    }
}

/// The live state with the unread count (read from the local history).
fn live_of(mut s: LiveState) -> LiveState {
    if let Some(state) = app_state() {
        let c = cloud(&state);
        if !c.enabled {
            s = LiveState { state: "disabled".into(), ..Default::default() };
        }
        s.unread = c.social().map(|x| x.unread_total()).unwrap_or(0);
    }
    s
}

fn start_presence() {
    presence::start(std::sync::Arc::new(LiveHost));
}

/// Every minute the outbox is tried again and the uploads resume; every 15 minutes the enabled
/// categories are sent again (nothing when TekConnect is off, all are off, or no account exists:
/// no request at all).
pub fn start_background(app: tauri::AppHandle) {
    use tauri::Manager;
    // Live presence, only with an account (no connection at all otherwise).
    if app.try_state::<AppState>().is_some_and(|s| cloud(&s).state().signed_in()) {
        start_presence();
    }
    std::thread::spawn(move || {
        let mut tick = 0u32;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(60));
            tick += 1;
            let Some(state) = app.try_state::<AppState>() else { continue };
            let c = cloud(&state);
            let st = c.state();
            if !c.enabled || !st.signed_in() {
                continue;
            }
            if presence::last_state().state == "online" {
                let _ = c.flush_outbox();
                c.resume_uploads(&ShareEnv::of(&state));
            }
            // Every hour: the retention (90 days, uploads after 8) and the key rotation, even
            // for a desktop whose connection never drops.
            if tick % 60 == 0 {
                let _ = c.ensure_msg_key();
            }
            if tick % 15 == 0 && st.categories.values().any(|on| *on) {
                let _ = c.sync(None, &|cat, m| build(&state, cat, m));
            }
        }
    });
}

// ───────────────────────────── servers, profile, friends ─────────────────────────────

#[tauri::command(async)]
pub fn cloud_servers(state: State<'_, AppState>) -> Vec<ServerView> {
    Servers::new(&state.data_dir).views()
}

/// Switches to another server (`None` or empty: the official one). One account per server.
#[tauri::command(async)]
pub fn cloud_server_use(state: State<'_, AppState>, origin: Option<String>) -> Result<Status> {
    Servers::new(&state.data_dir).use_origin(origin.as_deref())?;
    presence::stop();
    let c = cloud(&state);
    if c.state().signed_in() && c.enabled {
        start_presence();
    }
    Ok(c.status())
}

/// Turns TekConnect on or off. Off: no connection, no request, nothing in the background; the
/// local data stay.
#[tauri::command(async)]
pub fn cloud_set_enabled(state: State<'_, AppState>, enabled: bool) -> Result<()> {
    Servers::new(&state.data_dir).set_enabled(enabled)?;
    presence::stop();
    if enabled {
        if cloud(&state).state().signed_in() {
            start_presence();
        }
    } else {
        crate::notify::emit("cloud-presence", LiveState { state: "disabled".into(), ..Default::default() });
    }
    Ok(())
}

#[tauri::command(async)]
pub fn cloud_profile(state: State<'_, AppState>) -> Result<Profile> {
    cloud(&state).profile()
}

#[tauri::command(async)]
pub fn cloud_profile_set(state: State<'_, AppState>, display_name: Option<String>, avatar: Option<String>, activity: Option<String>, status_text: Option<String>, status_until: Option<i64>) -> Result<Profile> {
    cloud(&state).profile_set(&ProfilePatch { display_name, avatar, activity, status_text, status_until })
}

#[tauri::command(async)]
pub fn cloud_friends(state: State<'_, AppState>) -> Result<Vec<Friend>> {
    cloud(&state).friends()
}

#[tauri::command(async)]
pub fn cloud_requests(state: State<'_, AppState>) -> Result<Requests> {
    cloud(&state).requests()
}

#[tauri::command(async)]
pub fn cloud_friend_request(state: State<'_, AppState>, account_id: String) -> Result<()> {
    cloud(&state).friend_request(&account_id)
}

#[tauri::command(async)]
pub fn cloud_friend_answer(state: State<'_, AppState>, request_id: String, accept: bool) -> Result<()> {
    cloud(&state).friend_answer(&request_id, accept)
}

#[tauri::command(async)]
pub fn cloud_friend_remove(state: State<'_, AppState>, account_id: String) -> Result<()> {
    cloud(&state).friend_remove(&account_id)
}

#[tauri::command(async)]
pub fn cloud_block(state: State<'_, AppState>, account_id: String, blocked: bool) -> Result<()> {
    cloud(&state).block(&account_id, blocked)
}

#[tauri::command(async)]
pub fn cloud_friend_code(state: State<'_, AppState>, account_id: String) -> Result<FriendCode> {
    cloud(&state).friend_code(&account_id)
}

#[tauri::command(async)]
pub fn cloud_friend_verify(state: State<'_, AppState>, account_id: String) -> Result<()> {
    cloud(&state).friend_verify(&account_id)
}

// ───────────────────────────── conversations ─────────────────────────────

#[tauri::command(async)]
pub fn cloud_messages(state: State<'_, AppState>, account_id: String, before: Option<i64>, limit: u32) -> Result<Vec<ChatMessage>> {
    // The card of a share shows the transfer's own state (it moves when the file is put away).
    let status = |id: &str| share::get(&state.conn(), id).ok().flatten().map(|t| t.status);
    cloud(&state).messages(&account_id, before, limit, &status)
}

#[tauri::command(async)]
pub fn cloud_send(state: State<'_, AppState>, account_id: String, text: String) -> Result<ChatMessage> {
    cloud(&state).send_text(&account_id, &text)
}

#[tauri::command(async)]
pub fn cloud_nudge(state: State<'_, AppState>, account_id: String, kind: String) -> Result<()> {
    // The sealed message is the unit variant `Kind::Nudge` ("kind":"nudge"): the format carries no
    // kind, and a new field or variant would be rejected by clients already installed
    // (`deny_unknown_fields`). So every friend nudge is a wave, whatever the UI asks for.
    let _ = kind;
    cloud(&state).nudge(&account_id)
}

#[tauri::command(async)]
pub fn cloud_react(state: State<'_, AppState>, account_id: String, msg_id: String, e: String) -> Result<()> {
    cloud(&state).react(&account_id, &msg_id, &e)
}

#[tauri::command(async)]
pub fn cloud_mark_read(state: State<'_, AppState>, account_id: String) -> Result<()> {
    cloud(&state).mark_read(&account_id)
}

#[tauri::command(async)]
pub fn cloud_clear_conversation(state: State<'_, AppState>, account_id: String) -> Result<()> {
    cloud(&state).clear_conversation(&account_id)
}

#[tauri::command(async)]
pub fn cloud_share_send(state: State<'_, AppState>, account_id: String, resource: Resource, confirmed_school: bool) -> Result<Transfer> {
    cloud(&state).share_send(&state, &account_id, &resource, confirmed_school)
}

#[tauri::command(async)]
pub fn cloud_share_answer(state: State<'_, AppState>, transfer_id: String, accept: bool) -> Result<Transfer> {
    cloud(&state).share_answer(&ShareEnv::of(&state), &transfer_id, accept)
}

#[tauri::command(async)]
pub fn cloud_notifications(state: State<'_, AppState>) -> Result<Vec<Notification>> {
    cloud(&state).notifications()
}

#[tauri::command(async)]
pub fn cloud_notifications_read(state: State<'_, AppState>, ids: Vec<String>) -> Result<()> {
    cloud(&state).notifications_read(&ids)
}

/// The live state with the unread count: `disabled` when TekConnect is off.
#[tauri::command(async)]
pub fn cloud_live(state: State<'_, AppState>) -> LiveState {
    let c = cloud(&state);
    let mut s = if c.enabled { presence::last_state() } else { LiveState { state: "disabled".into(), ..Default::default() } };
    s.unread = if c.state().signed_in() { c.social().map(|x| x.unread_total()).unwrap_or(0) } else { 0 };
    s
}

/// Tries to connect now, and sends what waits.
#[tauri::command(async)]
pub fn cloud_retry_now(state: State<'_, AppState>) -> Result<()> {
    let c = cloud(&state);
    c.ensure_enabled_pub()?;
    presence::retry_now();
    c.flush_soon();
    Ok(())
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

// ───────────────────────────── relayed TekSpace rooms (Dev channel) ─────────────────────────────

use crate::cloud::room::{self, RoomEvent, RoomInfo};
use crate::cloud::seal::RoomKey;

/// What the room client needs from the app.
struct LiveRoomHost;

impl room::RoomHost for LiveRoomHost {
    fn session(&self) -> Option<(String, String)> {
        presence::Host::session(&LiveHost)
    }
    fn renew(&self) -> Result<()> {
        presence::Host::renew(&LiveHost)
    }
    fn my_fp(&self) -> Option<[u8; 32]> {
        let state = app_state()?;
        cloud(&state).me_fp().ok()
    }
    fn friend_fp(&self, account: &str) -> Option<[u8; 32]> {
        let state = app_state()?;
        cloud(&state).room_friend_fp(account)
    }
    fn send_key(&self, account: &str, room_id: &str, epoch: u32, key: &RoomKey) -> Result<()> {
        let state = app_state().ok_or_else(|| crate::error::AppError::new("cloud_signed_out", "TekBoard se ferme."))?;
        cloud(&state).room_send_key(account, room_id, epoch, key)
    }
    fn emit(&self, e: &RoomEvent) {
        crate::notify::emit("cloud-room", e.clone());
    }
    fn random(&self) -> f64 {
        presence::Host::random(&LiveHost)
    }
}

/// Opens (or reopens) my own room and starts its client: I am the host.
#[tauri::command(async)]
pub fn cloud_room_open(state: State<'_, AppState>) -> Result<RoomInfo> {
    room::require_dev()?;
    let info = cloud(&state).room_prepare_open()?;
    room::start(std::sync::Arc::new(LiveRoomHost), room::Spec { room_id: info.room_id.clone(), role: room::Role::Host })?;
    Ok(info)
}

/// Adds a friend to my room and invites them (the key follows when they join).
#[tauri::command(async)]
pub fn cloud_room_invite(state: State<'_, AppState>, room_id: String, account_id: String) -> Result<()> {
    room::require_dev()?;
    cloud(&state).room_invite(&room_id, &account_id)
}

/// Joins a room I was invited to.
#[tauri::command(async)]
pub fn cloud_room_join(state: State<'_, AppState>, room_id: String) -> Result<RoomInfo> {
    room::require_dev()?;
    let info = cloud(&state).room_prepare_join(&room_id)?;
    room::start(std::sync::Arc::new(LiveRoomHost), room::Spec { room_id: info.room_id.clone(), role: room::Role::Member(info.host_account.clone()) })?;
    Ok(info)
}

/// A Space message (JSON) to the host, or from the host to `to` (everybody linked when absent).
#[tauri::command]
pub fn cloud_room_send(room_id: String, to: Option<String>, msg: serde_json::Value) -> Result<()> {
    room::send(&room_id, to, msg)
}

#[tauri::command(async)]
pub fn cloud_room_leave(state: State<'_, AppState>, room_id: String, host: bool) -> Result<()> {
    room::require_dev()?;
    room::leave(&room_id);
    cloud(&state).room_close(&room_id, host)
}
