//! Relayed TekSpace rooms (Dev channel only: `channel::DEV` here, `TEKCONNECT_ROOMS=1` on the
//! server). Nothing in this module runs in a Release build: every entry point starts with
//! `require_dev`.
//!
//! - WebSocket `/v1/rooms/{id}/ws`: `hello{token}`, the server answers `ready`, then frames
//!   `{to?, d}` go out and `{from, d}` come in (`from` is filled by the server), plus `join` and
//!   `leave` (the host hears them), `ping`/`pong`. A member only writes to the host.
//! - Every `d` is a TKR1 frame (`seal::RoomLink`, AES-256-GCM, strictly increasing counter in
//!   each direction, at most 64 KiB). The key K_m belongs to one member and one session: the
//!   host makes it when the member's connection joins and hands it over in a `room_key` message
//!   (end-to-end, through the mailbox). A member that reconnects gets a new key and a higher
//!   epoch; a key of an older session is refused. The server sees who is in the room and the
//!   size of the frames, never their content.
//! - Limits: 64 KiB per frame, an outgoing queue of 256 commands (more is refused, nothing is
//!   dropped silently), a reconnection with the same full-jitter backoff as the presence.
//! - The window gets `cloud-room` events (`RoomEvent`).

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use super::devlog::{hex, unhex16};
use super::presence::{self, Backoff};
use super::seal::{Kind, RoomKey, RoomLink, WireKey, ROOM_FRAME_MAX, ROOM_HEADER_LEN};
use super::service::Cloud;
use super::social::{contact_get, ident_ok};
use crate::error::{AppError, Result};

const HEARTBEAT: Duration = Duration::from_secs(25);
const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// Larger than the base64 of a full frame plus its JSON.
const MAX_MESSAGE: usize = 96 * 1024;
/// Commands waiting for the connection (sends, leave).
const QUEUE: usize = 256;
/// A key that nobody took after this long is forgotten.
const OFFER_TTL: Duration = Duration::from_secs(600);
const OFFER_MAX: usize = 64;
/// A message body, once sealed, must fit a frame.
const MSG_MAX: usize = ROOM_FRAME_MAX - ROOM_HEADER_LEN - 16;

/// The one door: a build without `channel-dev` opens, joins and invites nothing.
pub fn require_dev() -> Result<()> {
    if crate::channel::DEV {
        Ok(())
    } else {
        Err(AppError::new("room_dev_only", "Les salles en ligne n'existent que dans TekBoard Dev."))
    }
}

fn is_room_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}

fn room_bytes(s: &str) -> Result<[u8; 16]> {
    if !is_room_id(s) {
        return Err(AppError::new("room_invalid", "Salle illisible."));
    }
    unhex16(s).ok_or_else(|| AppError::new("room_invalid", "Salle illisible."))
}

// ───────────────────────────── keys received from the host ─────────────────────────────

struct Offer {
    room: String,
    from: String,
    epoch: u32,
    key: WireKey,
    at: Instant,
}

static OFFERS: Mutex<Vec<Offer>> = Mutex::new(Vec::new());

/// A `room_key` message arrived (the mailbox calls this; Dev only). The room client takes it
/// if it comes from the host of that room. For one (room, sender) only the highest epoch stays.
pub fn offer_key(room: &str, from: &str, epoch: u32, key: WireKey) {
    if require_dev().is_err() || !is_room_id(room) {
        return;
    }
    let mut g = OFFERS.lock().unwrap_or_else(|e| e.into_inner());
    g.retain(|o| o.at.elapsed() < OFFER_TTL);
    if g.iter().any(|o| o.room == room && o.from == from && o.epoch >= epoch) {
        return;
    }
    g.retain(|o| !(o.room == room && o.from == from));
    if g.len() >= OFFER_MAX {
        g.remove(0);
    }
    g.push(Offer { room: room.to_string(), from: from.to_string(), epoch, key, at: Instant::now() });
}

fn take_offer(room: &str, from: &str) -> Option<(u32, RoomKey)> {
    let mut g = OFFERS.lock().unwrap_or_else(|e| e.into_inner());
    let i = g.iter().position(|o| o.room == room && o.from == from && o.at.elapsed() < OFFER_TTL)?;
    let o = g.remove(i);
    Some((o.epoch, RoomKey::from_wire(&o.key)))
}

// ───────────────────────────── the keys and counters of one room ─────────────────────────────

#[derive(Clone, Debug, PartialEq)]
pub enum Role {
    Host,
    /// A member, with the account of the room's host.
    Member(String),
}

/// The links of this desktop in one room: one per member for the host, one (to the host) for a
/// member. Pure, so that it is tested without a network.
pub struct Hub {
    room_id: [u8; 16],
    role: Role,
    my_fp: [u8; 32],
    links: HashMap<String, RoomLink>,
    /// The highest epoch installed so far for each sender: a key of an older session is refused.
    floor: HashMap<String, u32>,
    next_epoch: u32,
}

impl Hub {
    /// `first_epoch` is where the host starts counting its sessions (the clock, so that a
    /// restarted host never reuses an epoch).
    pub fn new(room_id: [u8; 16], role: Role, my_fp: [u8; 32], first_epoch: u32) -> Self {
        Hub { room_id, role, my_fp, links: HashMap::new(), floor: HashMap::new(), next_epoch: first_epoch.max(1) }
    }

    /// Host: a member's connection joined. A fresh key, a higher epoch; the previous session
    /// of that member (if any) is over.
    pub fn grant(&mut self, account: &str, member_fp: [u8; 32]) -> Result<(u32, RoomKey)> {
        if self.role != Role::Host {
            return Err(AppError::new("room_role", "Seul l'hôte donne les clés."));
        }
        let epoch = self.next_epoch;
        self.next_epoch = epoch.checked_add(1).ok_or_else(|| AppError::new("room_counter", "Salle épuisée : rouvre-la."))?;
        let key = RoomKey::generate()?;
        self.links.insert(account.to_string(), RoomLink::host(key.clone(), self.room_id, member_fp, epoch));
        Ok((epoch, key))
    }

    /// Member: the host's key for this session. Refused when it is not from the host, or when
    /// its epoch is not above the last one installed (an old session).
    pub fn install(&mut self, from: &str, epoch: u32, key: &RoomKey) -> bool {
        let Role::Member(host) = &self.role else { return false };
        if from != host || self.floor.get(from).is_some_and(|f| epoch <= *f) {
            return false;
        }
        self.floor.insert(from.to_string(), epoch);
        self.links.insert(from.to_string(), RoomLink::member(key.clone(), self.room_id, self.my_fp, epoch));
        true
    }

    /// Member: the connection dropped, the session is over; wait for the next key.
    pub fn end_sessions(&mut self) {
        self.links.clear();
    }

    pub fn drop_link(&mut self, account: &str) {
        self.links.remove(account);
    }

    pub fn linked(&self, account: &str) -> bool {
        self.links.contains_key(account)
    }

    pub fn linked_accounts(&self) -> Vec<String> {
        let mut v: Vec<String> = self.links.keys().cloned().collect();
        v.sort();
        v
    }

    /// The `d` of a frame for `to`.
    pub fn seal(&mut self, to: &str, data: &[u8]) -> Result<String> {
        let link = self.links.get_mut(to).ok_or_else(|| AppError::new("room_no_link", "Pas encore relié : la clé de la salle n'est pas arrivée."))?;
        Ok(URL_SAFE_NO_PAD.encode(link.seal(data)?))
    }

    /// The content of a frame the server says comes from `from`: it must open under that
    /// account's own key, so a frame written by someone else and relabelled fails.
    pub fn open(&mut self, from: &str, d: &str) -> Result<Vec<u8>> {
        let link = self.links.get_mut(from).ok_or_else(|| AppError::new("room_no_link", "Trame d'un compte sans clé."))?;
        let frame = URL_SAFE_NO_PAD.decode(d).map_err(|_| AppError::new("room_frame", "Trame de salle refusée."))?;
        link.open(&frame)
    }
}

// ───────────────────────────── what the server says ─────────────────────────────

#[derive(Debug, PartialEq)]
pub enum Incoming {
    Ready { room_id: String, host: String, you: String, connected: Vec<String> },
    Frame { from: String, d: String },
    Join(String),
    Leave(String),
    Pong,
    Error(String),
    Unknown,
}

pub fn parse_incoming(text: &str) -> Incoming {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Incoming::Unknown };
    let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    match v.get("type").and_then(Value::as_str) {
        Some("ready") => match (s("room_id"), s("host"), s("you")) {
            (Some(room_id), Some(host), Some(you)) => Incoming::Ready {
                room_id,
                host,
                you,
                connected: v.get("connected").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(str::to_string)).collect()).unwrap_or_default(),
            },
            _ => Incoming::Unknown,
        },
        Some("join") => s("account_id").map(Incoming::Join).unwrap_or(Incoming::Unknown),
        Some("leave") => s("account_id").map(Incoming::Leave).unwrap_or(Incoming::Unknown),
        Some("pong") => Incoming::Pong,
        Some("error") => Incoming::Error(s("error").unwrap_or_else(|| "error".into())),
        None => match (s("from"), s("d")) {
            (Some(from), Some(d)) => Incoming::Frame { from, d },
            _ => Incoming::Unknown,
        },
        _ => Incoming::Unknown,
    }
}

/// `https://host[:port]` → `wss://host[:port]/v1/rooms/{id}/ws` (plain `ws://` only for this computer).
pub fn room_target(origin: &str, room_id: &str) -> Result<presence::Target> {
    let mut t = presence::ws_target(origin)?;
    t.url = format!("{}/v1/rooms/{room_id}/ws", t.url.trim_end_matches("/v1/ws"));
    Ok(t)
}

// ───────────────────────────── what the window gets ─────────────────────────────

/// `kind`: `state` (`state`: connecting, online, offline, closed, with `reason` and `retryIn`),
/// `ready` (`host`, `members`), `join` and `leave` (`accountId`, `fp`), `linked` (the key of the
/// host arrived: frames can go both ways), `msg` (`accountId`, `fp`, `msg`), `error` (`reason`).
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct RoomEvent {
    pub room_id: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub retry_in: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub account_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fp: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub msg: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub members: Option<Vec<RoomPeer>>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoomPeer {
    pub account_id: String,
    pub fp: String,
}

fn ev(room: &str, kind: &str) -> RoomEvent {
    RoomEvent { room_id: room.to_string(), kind: kind.to_string(), ..Default::default() }
}

fn state_ev(room: &str, state: &str, reason: Option<String>, retry_in: Option<u64>) -> RoomEvent {
    RoomEvent { state: Some(state.into()), reason, retry_in, ..ev(room, "state") }
}

// ───────────────────────────── the loop ─────────────────────────────

/// What the loop needs from the app, so that it is tested without Tauri.
pub trait RoomHost: Send + Sync + 'static {
    /// Server origin and token, while an account is active.
    fn session(&self) -> Option<(String, String)>;
    /// Renews the session (blocking); `Err` with `cloud_revoked` stops.
    fn renew(&self) -> Result<()>;
    /// This account's fingerprint.
    fn my_fp(&self) -> Option<[u8; 32]>;
    /// A friend's fingerprint, pinned when the friendship started (none when unknown or changed).
    fn friend_fp(&self, account: &str) -> Option<[u8; 32]>;
    /// Hands K_m to a member (end-to-end, through the mailbox).
    fn send_key(&self, account: &str, room_id: &str, epoch: u32, key: &RoomKey) -> Result<()>;
    fn emit(&self, e: &RoomEvent);
    fn random(&self) -> f64;
}

pub enum Cmd {
    /// A member sends to the host; the host sends to `to`, or to every linked member.
    Send { to: Option<String>, msg: Value },
    Leave,
}

pub struct Spec {
    pub room_id: String,
    pub role: Role,
}

struct Handle {
    tx: mpsc::Sender<Cmd>,
    gen: u64,
}

static ROOMS: LazyLock<Mutex<HashMap<String, Handle>>> = LazyLock::new(|| Mutex::new(HashMap::new()));
static GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Starts the client of a room (replacing one already running for it).
pub fn start<H: RoomHost>(host: Arc<H>, spec: Spec) -> Result<()> {
    require_dev()?;
    room_bytes(&spec.room_id)?;
    let (tx, rx) = mpsc::channel(QUEUE);
    let gen = GEN.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
    let old = ROOMS.lock().unwrap_or_else(|e| e.into_inner()).insert(spec.room_id.clone(), Handle { tx, gen });
    if let Some(o) = old {
        let _ = o.tx.try_send(Cmd::Leave);
    }
    tauri::async_runtime::spawn(run(host, spec, rx, gen));
    Ok(())
}

/// Queues a message for the room. A full queue is an error, never a silent loss.
pub fn send(room_id: &str, to: Option<String>, msg: Value) -> Result<()> {
    require_dev()?;
    if serde_json::to_vec(&msg)?.len() > MSG_MAX {
        return Err(AppError::new("room_frame_too_large", "Message de salle trop gros."));
    }
    if let Some(t) = &to {
        ident_ok(t)?;
    }
    let g = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    let h = g.get(room_id).ok_or_else(|| AppError::new("room_closed", "Tu n'es plus dans cette salle."))?;
    h.tx.try_send(Cmd::Send { to, msg }).map_err(|_| AppError::new("room_busy", "La salle est saturée : réessaie dans un instant."))
}

/// Leaves the room (its connection is closed).
pub fn leave(room_id: &str) {
    let h = ROOMS.lock().unwrap_or_else(|e| e.into_inner()).remove(room_id);
    if let Some(h) = h {
        let _ = h.tx.try_send(Cmd::Leave);
    }
}

enum Ended {
    Leave,
    /// The server says the room is not ours (any more).
    Gone,
    Closed(String),
    Unauthorized,
    Failed(String),
}

fn now_secs() -> u32 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as u32).unwrap_or(1)
}

pub async fn run<H: RoomHost>(host: Arc<H>, spec: Spec, mut rx: mpsc::Receiver<Cmd>, gen: u64) {
    let room = spec.room_id.clone();
    let closed = |why: Option<String>| host.emit(&state_ev(&room, "closed", why, None));
    let (Some(my_fp), Ok(rid)) = (host.my_fp(), room_bytes(&room)) else {
        closed(Some("Pas de compte actif.".into()));
        return;
    };
    let mut hub = Hub::new(rid, spec.role.clone(), my_fp, now_secs());
    let mut backoff = Backoff::default();
    let mut renewed = false;
    'outer: loop {
        let Some((origin, token)) = host.session() else {
            closed(Some("TekConnect est arrêté.".into()));
            break;
        };
        host.emit(&state_ev(&room, "connecting", None, None));
        let ended = connect_and_run(&*host, &spec, &mut hub, &mut rx, &origin, &token, &mut backoff).await;
        let reason = match ended {
            Ended::Leave => {
                closed(None);
                break;
            }
            Ended::Gone => {
                closed(Some("La salle n'existe plus, ou tu n'en fais plus partie.".into()));
                break;
            }
            Ended::Unauthorized if !renewed => {
                renewed = true;
                let h = host.clone();
                match tokio::task::spawn_blocking(move || h.renew()).await {
                    Ok(Ok(())) => continue,
                    Ok(Err(e)) if e.code() == "cloud_revoked" || e.code() == "cloud_signed_out" => {
                        closed(Some(e.to_string()));
                        break;
                    }
                    _ => "Session à renouveler.".to_string(),
                }
            }
            Ended::Unauthorized => "Session refusée par le serveur.".to_string(),
            Ended::Closed(r) => {
                renewed = false;
                r
            }
            Ended::Failed(r) => r,
        };
        hub.end_sessions();
        let wait = backoff.next(host.random());
        host.emit(&state_ev(&room, "offline", Some(reason), Some(wait.as_secs().max(1))));
        let until = tokio::time::Instant::now() + wait;
        while tokio::time::Instant::now() < until {
            let step = Duration::from_millis(250).min(until - tokio::time::Instant::now());
            tokio::select! {
                _ = tokio::time::sleep(step) => {}
                c = rx.recv() => match c {
                    // Nothing can be sent while the connection is down: the window sees "offline".
                    Some(Cmd::Send { .. }) => {}
                    Some(Cmd::Leave) | None => {
                        closed(None);
                        break 'outer;
                    }
                },
            }
        }
    }
    let mut g = ROOMS.lock().unwrap_or_else(|e| e.into_inner());
    if g.get(&room).is_some_and(|h| h.gen == gen) {
        g.remove(&room);
    }
}

/// Gives the key to a member that just arrived and tells the window.
fn grant<H: RoomHost + ?Sized>(host: &H, hub: &mut Hub, room: &str, account: &str) {
    let Some(fp) = host.friend_fp(account) else {
        host.emit(&RoomEvent { reason: Some("Cette personne n'est pas (ou plus) dans tes amis de confiance.".into()), account_id: Some(account.into()), ..ev(room, "error") });
        return;
    };
    match hub.grant(account, fp).and_then(|(epoch, key)| host.send_key(account, room, epoch, &key)) {
        Ok(()) => host.emit(&RoomEvent { account_id: Some(account.into()), fp: Some(hex(&fp)), ..ev(room, "join") }),
        Err(e) => {
            hub.drop_link(account);
            host.emit(&RoomEvent { reason: Some(e.to_string()), account_id: Some(account.into()), ..ev(room, "error") });
        }
    }
}

async fn connect_and_run<H: RoomHost + ?Sized>(host: &H, spec: &Spec, hub: &mut Hub, rx: &mut mpsc::Receiver<Cmd>, origin: &str, token: &str, backoff: &mut Backoff) -> Ended {
    let room = spec.room_id.as_str();
    let t = match room_target(origin, room) {
        Ok(t) => t,
        Err(e) => return Ended::Failed(e.to_string()),
    };
    let stream = match presence::open(&t).await {
        Ok(s) => s,
        Err(r) => return Ended::Failed(r),
    };
    let cfg = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    let (mut ws, _) = match tokio_tungstenite::client_async_with_config(t.url.as_str(), stream, Some(cfg)).await {
        Ok(x) => x,
        Err(_) => return Ended::Failed("Le serveur refuse la connexion à la salle.".into()),
    };
    if ws.send(Message::Text(json!({ "type": "hello", "token": token }).to_string().into())).await.is_err() {
        return Ended::Failed("Connexion coupée.".into());
    }
    let connected = match tokio::time::timeout(READY_TIMEOUT, ws.next()).await {
        Ok(Some(Ok(Message::Text(m)))) => match parse_incoming(m.as_str()) {
            Incoming::Ready { room_id, host: owner, connected, .. } if room_id == room => {
                if let Role::Member(expected) = &spec.role {
                    if *expected != owner {
                        return Ended::Gone;
                    }
                }
                connected
            }
            Incoming::Error(e) if e == "unauthorized" => return Ended::Unauthorized,
            Incoming::Error(e) if e == "not_found" => return Ended::Gone,
            Incoming::Error(_) => return Ended::Failed("Le serveur refuse la salle.".into()),
            _ => return Ended::Failed("Réponse inattendue du serveur.".into()),
        },
        _ => return Ended::Failed("Le serveur ne répond pas.".into()),
    };
    backoff.reset();
    hub.end_sessions();
    host.emit(&state_ev(room, "online", None, None));
    let peer = |a: &str| RoomPeer { account_id: a.to_string(), fp: host.friend_fp(a).map(|f| hex(&f)).unwrap_or_default() };
    let host_account = match &spec.role {
        Role::Host => None,
        Role::Member(h) => Some(h.clone()),
    };
    host.emit(&RoomEvent { members: Some(connected.iter().map(|a| peer(a)).collect()), account_id: host_account.clone(), ..ev(room, "ready") });
    if spec.role == Role::Host {
        for a in &connected {
            grant(host, hub, room, a);
        }
    }
    let mut beat = tokio::time::interval(HEARTBEAT);
    beat.tick().await;
    let mut check = tokio::time::interval(Duration::from_millis(300));
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if ws.send(Message::Text(r#"{"type":"ping"}"#.into())).await.is_err() {
                    return Ended::Closed("Connexion coupée.".into());
                }
            }
            _ = check.tick() => {
                // A member waits for the host's key (it also comes while the room is open, for
                // a new session after a reconnection).
                if let Some(h) = &host_account {
                    if let Some((epoch, key)) = take_offer(room, h) {
                        if hub.install(h, epoch, &key) {
                            host.emit(&RoomEvent { account_id: Some(h.clone()), fp: host.friend_fp(h).map(|f| hex(&f)), ..ev(room, "linked") });
                        }
                    }
                }
            }
            c = rx.recv() => match c {
                None | Some(Cmd::Leave) => {
                    let _ = ws.close(None).await;
                    return Ended::Leave;
                }
                Some(Cmd::Send { to, msg }) => {
                    let Ok(bytes) = serde_json::to_vec(&msg) else { continue };
                    let targets: Vec<String> = match (&host_account, to) {
                        (Some(h), _) => vec![h.clone()],
                        (None, Some(t)) => vec![t],
                        (None, None) => hub.linked_accounts(),
                    };
                    for target in targets {
                        match hub.seal(&target, &bytes) {
                            Ok(d) => {
                                let frame = if host_account.is_some() { json!({ "d": d }) } else { json!({ "to": target, "d": d }) };
                                if ws.send(Message::Text(frame.to_string().into())).await.is_err() {
                                    return Ended::Closed("Connexion coupée.".into());
                                }
                            }
                            Err(e) => host.emit(&RoomEvent { reason: Some(e.to_string()), account_id: Some(target), ..ev(room, "error") }),
                        }
                    }
                }
            },
            m = ws.next() => match m {
                Some(Ok(Message::Text(text))) => match parse_incoming(text.as_str()) {
                    Incoming::Frame { from, d } => {
                        // A member only listens to the host.
                        if host_account.as_ref().is_some_and(|h| *h != from) {
                            continue;
                        }
                        // A frame that does not open (another key, a replayed counter, an old
                        // session) is dropped without a word: nothing about it is trusted.
                        let Ok(plain) = hub.open(&from, &d) else { continue };
                        let Ok(msg) = serde_json::from_slice::<Value>(&plain) else { continue };
                        host.emit(&RoomEvent { account_id: Some(from.clone()), fp: host.friend_fp(&from).map(|f| hex(&f)), msg: Some(msg), ..ev(room, "msg") });
                    }
                    Incoming::Join(a) if spec.role == Role::Host => grant(host, hub, room, &a),
                    Incoming::Leave(a) if spec.role == Role::Host => {
                        hub.drop_link(&a);
                        host.emit(&RoomEvent { account_id: Some(a), ..ev(room, "leave") });
                    }
                    Incoming::Error(e) if e == "unauthorized" => return Ended::Unauthorized,
                    Incoming::Error(e) if e == "not_found" => return Ended::Gone,
                    _ => {}
                },
                Some(Ok(Message::Close(_))) | None => return Ended::Closed("Le serveur a fermé la salle.".into()),
                Some(Ok(_)) => {}
                Some(Err(_)) => return Ended::Closed("Connexion coupée.".into()),
            }
        }
    }
}

// ───────────────────────────── the service (HTTP and mailbox) ─────────────────────────────

#[derive(Deserialize)]
struct RoomRes {
    room_id: String,
    owner: String,
    host: bool,
    #[serde(default)]
    members: Vec<String>,
}

/// What the window needs to run a room: who is who, with the fingerprints the Space identities use.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct RoomInfo {
    pub room_id: String,
    pub host: bool,
    pub host_account: String,
    pub host_fp: String,
    pub me: String,
    pub my_fp: String,
    pub members: Vec<RoomPeer>,
}

impl Cloud {
    /// This account's fingerprint.
    pub fn me_fp(&self) -> Result<[u8; 32]> {
        Ok(self.me_base()?.fp)
    }

    /// A friend's pinned fingerprint, unless the friend's key changed.
    pub fn room_friend_fp(&self, account: &str) -> Option<[u8; 32]> {
        let social = self.social().ok()?;
        contact_get(&social.conn, account).ok().flatten().filter(|c| !c.key_changed).map(|c| c.fp)
    }

    fn room_info(&self, r: &RoomRes) -> Result<RoomInfo> {
        let me = self.me_base()?;
        let social = self.social()?;
        let fp_of = |a: &str| contact_get(&social.conn, a).ok().flatten().filter(|c| !c.key_changed).map(|c| hex(&c.fp)).unwrap_or_default();
        let host_fp = if r.host { hex(&me.fp) } else { fp_of(&r.owner) };
        Ok(RoomInfo {
            room_id: r.room_id.clone(),
            host: r.host,
            host_account: r.owner.clone(),
            host_fp,
            me: me.account,
            my_fp: hex(&me.fp),
            members: r.members.iter().filter(|a| **a != r.owner).map(|a| RoomPeer { account_id: a.clone(), fp: fp_of(a) }).collect(),
        })
    }

    /// My own room: the one I already have, or a new one.
    pub fn room_prepare_open(&self) -> Result<RoomInfo> {
        require_dev()?;
        let list: Vec<RoomRes> = self.call_ok("GET", "/v1/rooms", None)?.json()?;
        let r = match list.into_iter().find(|r| r.host) {
            Some(r) => r,
            None => self.call_ok("POST", "/v1/rooms", Some(json!({})))?.json()?,
        };
        self.room_info(&r)
    }

    /// A room I am a member of (the host is told by the server when my connection joins).
    pub fn room_prepare_join(&self, room_id: &str) -> Result<RoomInfo> {
        require_dev()?;
        room_bytes(room_id)?;
        let list: Vec<RoomRes> = self.call_ok("GET", "/v1/rooms", None)?.json()?;
        let r = list.into_iter().find(|r| r.room_id == room_id && !r.host).ok_or_else(|| AppError::new("cloud_not_found", "Cette salle n'existe plus, ou tu n'y es plus invité(e)."))?;
        self.room_info(&r)
    }

    /// Adds a friend to my room and tells them (end-to-end). The key comes later, when their
    /// connection joins.
    pub fn room_invite(&self, room_id: &str, account: &str) -> Result<()> {
        require_dev()?;
        room_bytes(room_id)?;
        ident_ok(account)?;
        let social = self.social()?;
        let c = contact_get(&social.conn, account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        if c.key_changed {
            return Err(super::social::key_changed_error());
        }
        self.call_ok("POST", &format!("/v1/rooms/{room_id}/members"), Some(json!({ "account_id": account })))?;
        self.send_signal(account, Kind::SpaceInvite { room_id: room_id.to_string() })
    }

    pub fn room_send_key(&self, account: &str, room_id: &str, epoch: u32, key: &RoomKey) -> Result<()> {
        require_dev()?;
        self.send_signal(account, Kind::RoomKey { room_id: room_id.to_string(), epoch, key: key.to_wire() })
    }

    /// The host closes the room for everyone; a member only stops listening (the invitation stays).
    pub fn room_close(&self, room_id: &str, host: bool) -> Result<()> {
        require_dev()?;
        room_bytes(room_id)?;
        if host {
            let _ = self.call("DELETE", &format!("/v1/rooms/{room_id}"), None);
        }
        Ok(())
    }
}

// ───────────────────────────── tests ─────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use tokio::net::TcpListener;
    use tokio_tungstenite::accept_async;

    const FP_H: [u8; 32] = [1; 32];
    const FP_A: [u8; 32] = [2; 32];
    const FP_B: [u8; 32] = [3; 32];

    fn ids(n: u8) -> [u8; 16] {
        [n; 16]
    }

    fn pair(room: [u8; 16], epoch: u32, fp: [u8; 32]) -> (Hub, Hub, RoomKey) {
        let mut host = Hub::new(room, Role::Host, FP_H, epoch);
        let mut member = Hub::new(room, Role::Member("host".into()), fp, 1);
        let (e, key) = host.grant("alice", fp).unwrap();
        assert!(member.install("host", e, &key));
        (host, member, key)
    }

    #[test]
    fn a_frame_goes_both_ways_and_the_counters_only_go_up() {
        let (mut host, mut member, _) = pair(ids(1), 10, FP_A);
        let d = member.seal("host", b"{\"hello\":1}").unwrap();
        assert_eq!(host.open("alice", &d).unwrap(), b"{\"hello\":1}");
        let back = host.seal("alice", b"{\"welcome\":1}").unwrap();
        assert_eq!(member.open("host", &back).unwrap(), b"{\"welcome\":1}");
        // The same frame twice: refused. An older frame after a newer one: refused too.
        assert!(host.open("alice", &d).is_err(), "replay");
        let (d1, d2) = (member.seal("host", b"1").unwrap(), member.seal("host", b"2").unwrap());
        assert!(host.open("alice", &d2).is_ok());
        assert!(host.open("alice", &d1).is_err(), "a lower counter");
    }

    #[test]
    fn a_frame_of_another_member_rewritten_is_refused() {
        let room = ids(2);
        let mut host = Hub::new(room, Role::Host, FP_H, 10);
        let mut a = Hub::new(room, Role::Member("host".into()), FP_A, 1);
        let mut b = Hub::new(room, Role::Member("host".into()), FP_B, 1);
        let (ea, ka) = host.grant("alice", FP_A).unwrap();
        let (eb, kb) = host.grant("bob", FP_B).unwrap();
        assert!(a.install("host", ea, &ka) && b.install("host", eb, &kb));
        let from_a = a.seal("host", b"{}").unwrap();
        // The server says it comes from bob: it was sealed under Alice's key and fingerprint.
        assert!(host.open("bob", &from_a).is_err());
        assert!(host.open("alice", &from_a).is_ok());
        // Nobody can speak as the host to a member either: the member's key is its own.
        let to_a = host.seal("alice", b"{}").unwrap();
        assert!(b.open("host", &to_a).is_err());
        // Someone without any key is not listened to.
        assert!(host.open("carol", &from_a).is_err());
    }

    #[test]
    fn a_key_of_an_older_session_is_refused() {
        let room = ids(3);
        let mut host = Hub::new(room, Role::Host, FP_H, 10);
        let mut member = Hub::new(room, Role::Member("host".into()), FP_A, 1);
        let (e1, k1) = host.grant("alice", FP_A).unwrap();
        assert!(member.install("host", e1, &k1));
        // The member reconnects: a new session, a new key, a higher epoch.
        let (e2, k2) = host.grant("alice", FP_A).unwrap();
        assert!(e2 > e1);
        member.end_sessions();
        assert!(!member.install("host", e1, &k1), "the first session's key does not come back");
        assert!(!member.install("host", e1, &k2), "nor does its epoch");
        assert!(member.install("host", e2, &k2));
        // A key that is not from the host is refused, whatever its epoch.
        assert!(!member.install("mallory", e2 + 5, &k2));
        // Frames sealed with the old session no longer open at the host (its link was replaced).
        let mut old_member = Hub::new(room, Role::Member("host".into()), FP_A, 1);
        assert!(old_member.install("host", e1, &k1));
        let stale = old_member.seal("host", b"{}").unwrap();
        assert!(host.open("alice", &stale).is_err());
        let fresh = member.seal("host", b"{}").unwrap();
        assert!(host.open("alice", &fresh).is_ok());
    }

    #[test]
    fn a_frame_over_64_kib_is_refused_before_it_leaves() {
        let (mut host, _, _) = pair(ids(4), 10, FP_A);
        assert!(host.seal("alice", &vec![b'x'; ROOM_FRAME_MAX]).is_err());
        assert!(host.seal("alice", &vec![b'x'; MSG_MAX]).is_ok());
        assert!(host.seal("nobody", b"{}").is_err());
    }

    #[test]
    fn server_messages_are_read() {
        assert_eq!(
            parse_incoming(r#"{"type":"ready","room_id":"r","host":"h","you":"a","connected":["b"]}"#),
            Incoming::Ready { room_id: "r".into(), host: "h".into(), you: "a".into(), connected: vec!["b".into()] }
        );
        assert_eq!(parse_incoming(r#"{"from":"b","d":"xx"}"#), Incoming::Frame { from: "b".into(), d: "xx".into() });
        assert_eq!(parse_incoming(r#"{"type":"join","account_id":"b"}"#), Incoming::Join("b".into()));
        assert_eq!(parse_incoming(r#"{"type":"leave","account_id":"b"}"#), Incoming::Leave("b".into()));
        assert_eq!(parse_incoming(r#"{"type":"error","error":"forbidden"}"#), Incoming::Error("forbidden".into()));
        assert_eq!(parse_incoming("nope"), Incoming::Unknown);
        let t = room_target("http://127.0.0.1:8787", "ab").unwrap();
        assert_eq!(t.url, "ws://127.0.0.1:8787/v1/rooms/ab/ws");
        assert!(room_target("http://example.org", "ab").is_err(), "plain ws only towards this computer");
    }

    #[test]
    fn an_old_offer_is_replaced_only_by_a_higher_epoch() {
        let room = "0f".repeat(16);
        if !crate::channel::DEV {
            offer_key(&room, "host", 5, WireKey::from_bytes(&[9; 32]));
            assert!(take_offer(&room, "host").is_none(), "a Release build keeps no room key");
            return;
        }
        offer_key(&room, "host", 5, WireKey::from_bytes(&[9; 32]));
        offer_key(&room, "host", 4, WireKey::from_bytes(&[8; 32]));
        let (e, _) = take_offer(&room, "host").unwrap();
        assert_eq!(e, 5);
        assert!(take_offer(&room, "host").is_none(), "an offer is taken once");
        assert!(take_offer(&room, "someone-else").is_none());
    }

    // ─────────── a fake relay, like the server's (tokens, `from`, who writes to whom) ───────────

    /// What the relay does with a frame before delivering it: `(from, d)` pairs to deliver.
    type Tamper = Arc<dyn Fn(&str, &str) -> Vec<(String, String)> + Send + Sync>;

    struct Relay {
        port: u16,
        host_account: String,
    }

    type Conns = Arc<tokio::sync::Mutex<HashMap<String, mpsc::UnboundedSender<String>>>>;

    async fn relay(host_account: &str, tamper: Tamper) -> Relay {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let conns: Conns = Arc::new(tokio::sync::Mutex::new(HashMap::new()));
        let owner = host_account.to_string();
        tokio::spawn(async move {
            loop {
                let Ok((tcp, _)) = listener.accept().await else { return };
                let (conns, owner, tamper) = (conns.clone(), owner.clone(), tamper.clone());
                tokio::spawn(async move {
                    let Ok(ws) = accept_async(tcp).await else { return };
                    let (mut sink, mut stream) = ws.split();
                    let Some(Ok(Message::Text(hello))) = stream.next().await else { return };
                    let hello: Value = serde_json::from_str(hello.as_str()).unwrap();
                    // The token is "tkc_<account>".
                    let me = hello["token"].as_str().unwrap_or("").trim_start_matches("tkc_").to_string();
                    let is_host = me == owner;
                    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
                    let connected: Vec<String> = if is_host { conns.lock().await.keys().cloned().collect() } else { vec![] };
                    conns.lock().await.insert(me.clone(), tx);
                    let ready = json!({ "type": "ready", "room_id": "ab".repeat(16), "host": owner, "you": me, "connected": connected });
                    sink.send(Message::Text(ready.to_string().into())).await.unwrap();
                    if !is_host {
                        if let Some(h) = conns.lock().await.get(&owner) {
                            let _ = h.send(json!({ "type": "join", "account_id": me }).to_string());
                        }
                    }
                    tokio::spawn(async move {
                        while let Some(m) = rx.recv().await {
                            if sink.send(Message::Text(m.into())).await.is_err() {
                                break;
                            }
                        }
                    });
                    while let Some(Ok(m)) = stream.next().await {
                        let Message::Text(t) = m else { continue };
                        let v: Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                        if v["type"] == "ping" {
                            continue;
                        }
                        let Some(d) = v["d"].as_str() else { continue };
                        let to = if is_host { v["to"].as_str().unwrap_or("").to_string() } else { owner.clone() };
                        for (from, d) in tamper(&me, d) {
                            if let Some(c) = conns.lock().await.get(&to) {
                                let _ = c.send(json!({ "from": from, "d": d }).to_string());
                            }
                        }
                    }
                    conns.lock().await.remove(&me);
                    if !is_host {
                        if let Some(h) = conns.lock().await.get(&owner) {
                            let _ = h.send(json!({ "type": "leave", "account_id": me }).to_string());
                        }
                    }
                });
            }
        });
        Relay { port, host_account: host_account.to_string() }
    }

    struct TestHost {
        port: u16,
        account: String,
        fp: [u8; 32],
        friends: HashMap<String, [u8; 32]>,
        events: Mutex<Vec<RoomEvent>>,
        keys_sent: Mutex<Vec<(String, u32)>>,
        /// The host's keys go to the registry the mailbox feeds.
        deliver_keys: AtomicBool,
        room: String,
    }

    impl TestHost {
        fn new(r: &Relay, account: &str, fp: [u8; 32], friends: &[(&str, [u8; 32])]) -> Arc<Self> {
            Arc::new(TestHost {
                port: r.port,
                account: account.into(),
                fp,
                friends: friends.iter().map(|(a, f)| (a.to_string(), *f)).collect(),
                events: Mutex::new(vec![]),
                keys_sent: Mutex::new(vec![]),
                deliver_keys: AtomicBool::new(true),
                room: "ab".repeat(16),
            })
        }
        fn msgs(&self) -> Vec<(String, Value)> {
            self.events.lock().unwrap().iter().filter(|e| e.kind == "msg").map(|e| (e.account_id.clone().unwrap(), e.msg.clone().unwrap())).collect()
        }
        fn has(&self, kind: &str) -> bool {
            self.events.lock().unwrap().iter().any(|e| e.kind == kind)
        }
    }

    impl RoomHost for TestHost {
        fn session(&self) -> Option<(String, String)> {
            Some((format!("http://127.0.0.1:{}", self.port), format!("tkc_{}", self.account)))
        }
        fn renew(&self) -> Result<()> {
            Err(AppError::new("cloud_revoked", "révoqué"))
        }
        fn my_fp(&self) -> Option<[u8; 32]> {
            Some(self.fp)
        }
        fn friend_fp(&self, account: &str) -> Option<[u8; 32]> {
            self.friends.get(account).copied()
        }
        fn send_key(&self, account: &str, room_id: &str, epoch: u32, key: &RoomKey) -> Result<()> {
            self.keys_sent.lock().unwrap().push((account.into(), epoch));
            if self.deliver_keys.load(Ordering::SeqCst) {
                // As the mailbox does on the member's side (the sender is this host).
                offer_key(room_id, &self.account, epoch, key.to_wire());
            }
            Ok(())
        }
        fn emit(&self, e: &RoomEvent) {
            self.events.lock().unwrap().push(e.clone());
        }
        fn random(&self) -> f64 {
            0.0
        }
    }

    async fn until(what: &str, mut f: impl FnMut() -> bool) {
        for _ in 0..400 {
            if f() {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        panic!("timeout: {what}");
    }

    fn passthrough() -> Tamper {
        Arc::new(|from: &str, d: &str| vec![(from.to_string(), d.to_string())])
    }

    /// Offers are global: a test that needs the key of its host to reach its member runs alone
    /// on its own room id, so `TestHost::room` (the id the fake relay announces) is shared by
    /// these tests, which therefore take this lock.
    static SERIAL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    #[tokio::test]
    async fn host_and_member_exchange_frames_through_a_relay() {
        if !crate::channel::DEV {
            return;
        }
        let _g = SERIAL.lock().await;
        let r = relay("host", passthrough()).await;
        let h = TestHost::new(&r, "host", FP_H, &[("alice", FP_A)]);
        let a = TestHost::new(&r, "alice", FP_A, &[("host", FP_H)]);
        let room = h.room.clone();
        let (txh, rxh) = mpsc::channel(QUEUE);
        let (txa, rxa) = mpsc::channel(QUEUE);
        tokio::spawn(run(h.clone(), Spec { room_id: room.clone(), role: Role::Host }, rxh, 0));
        until("host online", || h.has("ready")).await;
        tokio::spawn(run(a.clone(), Spec { room_id: room.clone(), role: Role::Member(r.host_account.clone()) }, rxa, 0));
        until("member linked", || a.has("linked")).await;
        until("host knows the member", || h.has("join")).await;
        for i in 0..10 {
            txa.send(Cmd::Send { to: None, msg: json!({ "t": "space.move", "i": i }) }).await.unwrap();
        }
        until("10 frames at the host", || h.msgs().len() == 10).await;
        assert_eq!(h.msgs()[9], ("alice".to_string(), json!({ "t": "space.move", "i": 9 })));
        // Back: to one member, then to everybody linked.
        txh.send(Cmd::Send { to: Some("alice".into()), msg: json!({ "t": "space.welcome" }) }).await.unwrap();
        txh.send(Cmd::Send { to: None, msg: json!({ "t": "space.state" }) }).await.unwrap();
        until("2 frames at the member", || a.msgs().len() == 2).await;
        assert_eq!(a.msgs()[0], ("host".to_string(), json!({ "t": "space.welcome" })));
        // The key went out once per session, as an event nobody else could read.
        assert_eq!(h.keys_sent.lock().unwrap().len(), 1);
        txa.send(Cmd::Leave).await.unwrap();
        until("leave seen by the host", || h.has("leave")).await;
        txh.send(Cmd::Leave).await.unwrap();
        until("closed", || h.events.lock().unwrap().iter().any(|e| e.state.as_deref() == Some("closed"))).await;
    }

    #[tokio::test]
    async fn the_host_drops_a_replayed_frame_and_one_rewritten_as_another_member() {
        if !crate::channel::DEV {
            return;
        }
        let _g = SERIAL.lock().await;
        // The relay delivers every frame of "alice" twice, and one more time claiming "bob".
        let tamper: Tamper = Arc::new(|from, d| {
            if from == "alice" {
                vec![(from.into(), d.into()), (from.into(), d.into()), ("bob".into(), d.into())]
            } else {
                vec![(from.into(), d.into())]
            }
        });
        let r = relay("host", tamper).await;
        let h = TestHost::new(&r, "host", FP_H, &[("alice", FP_A), ("bob", FP_B)]);
        let a = TestHost::new(&r, "alice", FP_A, &[("host", FP_H)]);
        let room = h.room.clone();
        let (_txh, rxh) = mpsc::channel(QUEUE);
        let (txa, rxa) = mpsc::channel(QUEUE);
        tokio::spawn(run(h.clone(), Spec { room_id: room.clone(), role: Role::Host }, rxh, 0));
        until("host online", || h.has("ready")).await;
        tokio::spawn(run(a.clone(), Spec { room_id: room, role: Role::Member("host".into()) }, rxa, 0));
        until("linked", || a.has("linked")).await;
        for i in 0..3 {
            txa.send(Cmd::Send { to: None, msg: json!({ "i": i }) }).await.unwrap();
        }
        until("3 frames", || h.msgs().len() == 3).await;
        tokio::time::sleep(Duration::from_millis(300)).await;
        let got = h.msgs();
        assert_eq!(got.len(), 3, "every frame once: the replays and the relabelled copies are dropped, {got:?}");
        assert!(got.iter().all(|(who, _)| who == "alice"));
    }

    #[tokio::test]
    async fn a_member_without_the_hosts_key_cannot_speak() {
        if !crate::channel::DEV {
            return;
        }
        let _g = SERIAL.lock().await;
        let r = relay("host", passthrough()).await;
        let h = TestHost::new(&r, "host", FP_H, &[("alice", FP_A)]);
        h.deliver_keys.store(false, Ordering::SeqCst);
        let a = TestHost::new(&r, "alice", FP_A, &[("host", FP_H)]);
        let room = h.room.clone();
        let (_txh, rxh) = mpsc::channel(QUEUE);
        let (txa, rxa) = mpsc::channel(QUEUE);
        tokio::spawn(run(h.clone(), Spec { room_id: room.clone(), role: Role::Host }, rxh, 0));
        until("host online", || h.has("ready")).await;
        tokio::spawn(run(a.clone(), Spec { room_id: room.clone(), role: Role::Member("host".into()) }, rxa, 0));
        until("the host gave a key", || !h.keys_sent.lock().unwrap().is_empty()).await;
        txa.send(Cmd::Send { to: None, msg: json!({ "i": 1 }) }).await.unwrap();
        until("an error for the member", || a.has("error")).await;
        assert!(!a.has("linked") && h.msgs().is_empty());
        let epoch = h.keys_sent.lock().unwrap()[0].1;
        let k = RoomKey::generate().unwrap();
        // A key from someone who is not the host is ignored by the member.
        offer_key(&room, "mallory", epoch + 10, k.to_wire());
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!a.has("linked"), "only the host's key counts");
    }

    // ─────────── no room in a Release build ───────────

    /// Built without `channel-dev` (a Release or a plain `cloud` build): nothing opens a room.
    #[cfg(not(feature = "channel-dev"))]
    #[test]
    fn a_build_without_channel_dev_cannot_open_a_room() {
        assert_eq!(require_dev().unwrap_err().code(), "room_dev_only");
        let tmp = tempfile::tempdir().unwrap();
        let cloud = crate::cloud::testkit::signed_in_cloud(tmp.path(), "http://127.0.0.1:9");
        for r in [cloud.room_prepare_open().map(|_| ()), cloud.room_prepare_join(&"ab".repeat(16)).map(|_| ()), cloud.room_invite(&"ab".repeat(16), "bob"), cloud.room_close(&"ab".repeat(16), true)] {
            assert_eq!(r.unwrap_err().code(), "room_dev_only");
        }
        assert_eq!(send(&"ab".repeat(16), None, json!({})).unwrap_err().code(), "room_dev_only");
        struct Nope;
        impl RoomHost for Nope {
            fn session(&self) -> Option<(String, String)> {
                None
            }
            fn renew(&self) -> Result<()> {
                Ok(())
            }
            fn my_fp(&self) -> Option<[u8; 32]> {
                None
            }
            fn friend_fp(&self, _: &str) -> Option<[u8; 32]> {
                None
            }
            fn send_key(&self, _: &str, _: &str, _: u32, _: &RoomKey) -> Result<()> {
                Ok(())
            }
            fn emit(&self, _: &RoomEvent) {}
            fn random(&self) -> f64 {
                0.0
            }
        }
        assert_eq!(start(Arc::new(Nope), Spec { room_id: "ab".repeat(16), role: Role::Host }).unwrap_err().code(), "room_dev_only");
        // And a key received for a room is not kept.
        offer_key(&"cd".repeat(16), "host", 1, WireKey::from_bytes(&[1; 32]));
        assert!(take_offer(&"cd".repeat(16), "host").is_none());
    }
}
