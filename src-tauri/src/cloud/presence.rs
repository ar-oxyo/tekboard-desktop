//! Live presence over the server's WebSocket (`/v1/ws`), for a desktop with an account.
//!
//! - The token goes in the first message (`hello`), never in the URL; `wss://` is required
//!   except towards this computer (same rule as `client.rs`).
//! - A `ping` every 25 s (the server cuts at 60 s of silence).
//! - Reconnection: full-jitter backoff, 1 s doubling up to 60 s, reset once the server says
//!   `ready`. Without network, the state says « hors ligne » and when the next try is due;
//!   the server keeps notifications meanwhile and they are read again on reconnection.
//! - An expired session is renewed once by challenge-response; a revoked device stops.
//!
//! Besides the presence of the friends (with their activity), the server pushes `mail` (a message
//! waits for this desktop: the host reads the mailbox), `profile` and `keys` (a friend changed
//! their card or their message keys), and notifications. Right after `ready` the host does its
//! catch-up work (`on_ready`: publish the message key, read the mailbox, send the outbox, resume
//! the uploads). `retry_now` cuts the wait of a back-off, `ping_now` sends the activity at once.
//!
//! The window gets `cloud-presence` events (`LiveState`) and `cloud-notification` ones.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::Message;

use crate::error::{AppError, Result};

pub const HEARTBEAT: Duration = Duration::from_secs(25);
pub const BACKOFF_BASE_MS: u64 = 1_000;
pub const BACKOFF_CAP_MS: u64 = 60_000;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const READY_TIMEOUT: Duration = Duration::from_secs(10);
/// Larger than anything the server sends (it caps messages at 4 KiB on its side).
const MAX_MESSAGE: usize = 64 * 1024;

// ───────────────────────────── pure parts (tested) ─────────────────────────────

/// Full-jitter exponential backoff: the n-th wait is uniform in [0, min(cap, base·2ⁿ)].
#[derive(Debug, Default, Clone)]
pub struct Backoff {
    attempt: u32,
}

impl Backoff {
    /// `r` is a uniform draw in [0, 1).
    pub fn next(&mut self, r: f64) -> Duration {
        let ceiling = BACKOFF_BASE_MS.saturating_mul(1u64 << self.attempt.min(16)).min(BACKOFF_CAP_MS);
        self.attempt = self.attempt.saturating_add(1);
        Duration::from_millis((r.clamp(0.0, 1.0) * ceiling as f64) as u64)
    }
    pub fn reset(&mut self) {
        self.attempt = 0;
    }
    pub fn attempt(&self) -> u32 {
        self.attempt
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct FriendStatus {
    #[serde(alias = "account_id")]
    pub account_id: String,
    pub status: String,
    #[serde(default)]
    pub activity: Option<String>,
}

/// What the window shows: `off` (no account, or stopped), `connecting`, `online`, `offline`.
#[derive(Serialize, Clone, Debug, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct LiveState {
    pub state: String,
    /// Seconds before the next try, when offline.
    pub retry_in: Option<u64>,
    pub friends: Vec<FriendStatus>,
    /// Why the last connection ended, in plain words (no URL, no token).
    pub reason: Option<String>,
    /// Unread messages, all friends together (filled by the command, not by the loop).
    pub unread: u32,
}

#[derive(Debug, PartialEq)]
pub enum Incoming {
    Ready(Vec<FriendStatus>),
    Presence(FriendStatus),
    Notification(Value),
    /// A message waits in this device's mailbox.
    Mail(i64),
    /// A friend (or I) changed profile.
    Profile(Value),
    /// A friend's message keys changed.
    Keys(String),
    Pong,
    Error(String),
    Unknown,
}

pub fn parse_incoming(text: &str) -> Incoming {
    let Ok(v) = serde_json::from_str::<Value>(text) else { return Incoming::Unknown };
    match v.get("type").and_then(Value::as_str) {
        Some("ready") => Incoming::Ready(v.get("friends").and_then(|f| serde_json::from_value(f.clone()).ok()).unwrap_or_default()),
        Some("presence") => match serde_json::from_value::<FriendStatus>(v.clone()) {
            Ok(f) => Incoming::Presence(f),
            Err(_) => Incoming::Unknown,
        },
        Some("notification") => Incoming::Notification(v.get("notification").cloned().unwrap_or(v)),
        Some("mail") => Incoming::Mail(v.get("seq").and_then(Value::as_i64).unwrap_or(0)),
        Some("profile") => Incoming::Profile(v),
        Some("keys") => Incoming::Keys(v.get("account_id").and_then(Value::as_str).unwrap_or("").to_string()),
        Some("pong") => Incoming::Pong,
        Some("error") => Incoming::Error(v.get("error").and_then(Value::as_str).unwrap_or("error").to_string()),
        _ => Incoming::Unknown,
    }
}

/// One friend's change applied to the list (added if new; `offline` stays listed).
pub fn apply(friends: &mut Vec<FriendStatus>, f: FriendStatus) {
    match friends.iter_mut().find(|x| x.account_id == f.account_id) {
        Some(x) => {
            x.status = f.status;
            x.activity = f.activity;
        }
        None => friends.push(f),
    }
}

pub struct Target {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    pub url: String,
}

/// `https://host[:port]` → `wss://host[:port]/v1/ws`; plain `ws://` only for this computer.
pub fn ws_target(origin: &str) -> Result<Target> {
    let origin = super::client::normalize_origin(origin)?;
    let (tls, rest) = if let Some(r) = origin.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = origin.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(AppError::new("cloud_origin", "Adresse du serveur invalide."));
    };
    let port_at = rest.rfind(':').filter(|&i| !rest.ends_with(']') && i + 1 < rest.len() && rest[i + 1..].bytes().all(|c| c.is_ascii_digit()));
    let (host, port) = match port_at {
        Some(i) => (rest[..i].to_string(), rest[i + 1..].parse().map_err(|_| AppError::new("cloud_origin", "Port invalide."))?),
        None => (rest.to_string(), if tls { 443 } else { 80 }),
    };
    let scheme = if tls { "wss" } else { "ws" };
    Ok(Target { url: format!("{scheme}://{rest}/v1/ws"), host: host.trim_start_matches('[').trim_end_matches(']').to_string(), port, tls })
}

// ───────────────────────────── the live loop ─────────────────────────────

/// What the loop needs from the rest of the app, so that it can be tested without Tauri.
pub trait Host: Send + Sync + 'static {
    /// Server origin and token, when an account is active.
    fn session(&self) -> Option<(String, String)>;
    /// Renews the session by challenge-response (blocking); `Err` with `cloud_revoked` stops.
    fn renew(&self) -> Result<()>;
    fn emit(&self, s: &LiveState);
    fn notify(&self, n: &Value);
    fn random(&self) -> f64;
    /// TekConnect is turned off: the loop stops and says `disabled`.
    fn disabled(&self) -> bool {
        false
    }
    /// This desktop's own activity, sent with the pings.
    fn activity(&self) -> Option<String> {
        None
    }
    /// Right after `ready`: the catch-up work (blocking; the loop does not wait for it).
    fn on_ready(&self) {}
    /// `mail`, `profile` and `keys` frames.
    fn on_frame(&self, _frame: &Incoming) {}
}

/// What the status a friend sees follows from the activity.
pub fn status_of(activity: Option<&str>) -> &'static str {
    match activity {
        Some("dnd") => "busy",
        Some("break") => "away",
        _ => "online",
    }
}

static RETRY: tokio::sync::Notify = tokio::sync::Notify::const_new();
static PING: tokio::sync::Notify = tokio::sync::Notify::const_new();

/// Tries to connect now instead of waiting for the back-off.
pub fn retry_now() {
    RETRY.notify_one();
}

/// Sends the activity to the server now (it changed).
pub fn ping_now() {
    PING.notify_one();
}

enum Ended {
    /// The connection worked then closed (server restart, network cut).
    Closed(String),
    Unauthorized,
    Failed(String),
}

/// Running loop, at most one: `start` again replaces it.
static GENERATION: AtomicU64 = AtomicU64::new(0);
static LAST: Mutex<Option<LiveState>> = Mutex::new(None);

pub fn last_state() -> LiveState {
    LAST.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or(LiveState { state: "off".into(), ..Default::default() })
}

fn publish(host: &dyn Host, s: LiveState) {
    *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some(s.clone());
    host.emit(&s);
}

/// Starts (or restarts) the loop on the async runtime.
pub fn start<H: Host>(host: Arc<H>) {
    let gen = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    tauri::async_runtime::spawn(run(host, gen));
}

/// Stops the loop at its next step (leaving, account deleted).
pub fn stop() {
    GENERATION.fetch_add(1, Ordering::SeqCst);
}

fn current(gen: u64) -> bool {
    GENERATION.load(Ordering::SeqCst) == gen
}

pub async fn run<H: Host>(host: Arc<H>, gen: u64) {
    let mut backoff = Backoff::default();
    let mut friends: Vec<FriendStatus> = Vec::new();
    let mut renewed = false;
    while current(gen) {
        if host.disabled() {
            publish(&*host, LiveState { state: "disabled".into(), ..Default::default() });
            return;
        }
        let Some((origin, token)) = host.session() else {
            publish(&*host, LiveState { state: "off".into(), ..Default::default() });
            return;
        };
        publish(&*host, LiveState { state: "connecting".into(), friends: friends.clone(), ..Default::default() });
        let ended = connect_and_run(&*host, &origin, &token, gen, &mut backoff, &mut friends).await;
        if !current(gen) {
            return;
        }
        let reason = match ended {
            Ended::Unauthorized if !renewed => {
                renewed = true;
                let h = host.clone();
                match tokio::task::spawn_blocking(move || h.renew()).await {
                    Ok(Ok(())) => continue,
                    Ok(Err(e)) if e.code() == "cloud_revoked" || e.code() == "cloud_signed_out" => {
                        publish(&*host, LiveState { state: "off".into(), reason: Some(e.to_string()), ..Default::default() });
                        return;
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
        let wait = backoff.next(host.random());
        publish(&*host, LiveState { state: "offline".into(), retry_in: Some(wait.as_secs().max(1)), friends: friends.clone(), reason: Some(reason), ..Default::default() });
        // Sleeps in short steps so that a stop is seen quickly; `retry_now` cuts the wait.
        let until = tokio::time::Instant::now() + wait;
        while tokio::time::Instant::now() < until && current(gen) {
            let step = Duration::from_millis(250).min(until - tokio::time::Instant::now());
            tokio::select! {
                _ = tokio::time::sleep(step) => {}
                _ = RETRY.notified() => break,
            }
        }
    }
}

pub(super) trait Stream: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Stream for T {}

pub(super) async fn open(t: &Target) -> std::result::Result<Box<dyn Stream>, String> {
    let tcp = tokio::time::timeout(CONNECT_TIMEOUT, tokio::net::TcpStream::connect((t.host.as_str(), t.port)))
        .await
        .map_err(|_| "Serveur injoignable (délai dépassé).".to_string())?
        .map_err(|_| "Réseau absent ou serveur injoignable.".to_string())?;
    if !t.tls {
        return Ok(Box::new(tcp));
    }
    let roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
    let cfg = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|_| "TLS indisponible.".to_string())?
        .with_root_certificates(roots)
        .with_no_client_auth();
    let name = rustls::pki_types::ServerName::try_from(t.host.clone()).map_err(|_| "Nom de serveur invalide.".to_string())?;
    let tls = tokio::time::timeout(CONNECT_TIMEOUT, tokio_rustls::TlsConnector::from(Arc::new(cfg)).connect(name, tcp))
        .await
        .map_err(|_| "Serveur injoignable (délai dépassé).".to_string())?
        .map_err(|_| "Connexion sécurisée refusée (certificat).".to_string())?;
    Ok(Box::new(tls))
}

async fn connect_and_run(host: &dyn Host, origin: &str, token: &str, gen: u64, backoff: &mut Backoff, friends: &mut Vec<FriendStatus>) -> Ended {
    let t = match ws_target(origin) {
        Ok(t) => t,
        Err(e) => return Ended::Failed(e.to_string()),
    };
    let stream = match open(&t).await {
        Ok(s) => s,
        Err(r) => return Ended::Failed(r),
    };
    let cfg = WebSocketConfig::default().max_message_size(Some(MAX_MESSAGE)).max_frame_size(Some(MAX_MESSAGE));
    let (mut ws, _) = match tokio_tungstenite::client_async_with_config(t.url.as_str(), stream, Some(cfg)).await {
        Ok(x) => x,
        Err(_) => return Ended::Failed("Le serveur refuse la connexion en direct.".into()),
    };
    let ping_body = |t: &str, host: &dyn Host| {
        let activity = host.activity();
        let mut v = json!({ "type": t, "status": status_of(activity.as_deref()) });
        if let Some(a) = activity {
            v["activity"] = json!(a);
        }
        v
    };
    let mut hello = ping_body("hello", host);
    hello["token"] = json!(token);
    let hello = hello.to_string();
    if ws.send(Message::Text(hello.into())).await.is_err() {
        return Ended::Failed("Connexion coupée.".into());
    }
    // `ready` (or `error`) within a few seconds.
    match tokio::time::timeout(READY_TIMEOUT, ws.next()).await {
        Ok(Some(Ok(Message::Text(m)))) => match parse_incoming(m.as_str()) {
            Incoming::Ready(list) => *friends = list,
            Incoming::Error(e) if e == "unauthorized" => return Ended::Unauthorized,
            Incoming::Error(_) => return Ended::Failed("Trop de connexions ouvertes pour ce compte.".into()),
            _ => return Ended::Failed("Réponse inattendue du serveur.".into()),
        },
        _ => return Ended::Failed("Le serveur ne répond pas.".into()),
    }
    backoff.reset();
    publish(host, LiveState { state: "online".into(), friends: friends.clone(), ..Default::default() });
    host.on_ready();
    let mut beat = tokio::time::interval(HEARTBEAT);
    beat.tick().await;
    let mut check = tokio::time::interval(Duration::from_millis(500));
    loop {
        tokio::select! {
            _ = beat.tick() => {
                if ws.send(Message::Text(ping_body("ping", host).to_string().into())).await.is_err() {
                    return Ended::Closed("Connexion coupée.".into());
                }
            }
            _ = PING.notified() => {
                if ws.send(Message::Text(ping_body("ping", host).to_string().into())).await.is_err() {
                    return Ended::Closed("Connexion coupée.".into());
                }
            }
            _ = check.tick() => {
                if !current(gen) {
                    let _ = ws.close(None).await;
                    return Ended::Closed(String::new());
                }
            }
            m = ws.next() => match m {
                Some(Ok(Message::Text(text))) => match parse_incoming(text.as_str()) {
                    Incoming::Presence(f) => {
                        apply(friends, f);
                        publish(host, LiveState { state: "online".into(), friends: friends.clone(), ..Default::default() });
                    }
                    Incoming::Notification(n) => host.notify(&n),
                    f @ (Incoming::Mail(_) | Incoming::Profile(_) | Incoming::Keys(_)) => host.on_frame(&f),
                    Incoming::Error(e) if e == "unauthorized" => return Ended::Unauthorized,
                    _ => {}
                },
                Some(Ok(Message::Close(_))) | None => return Ended::Closed("Le serveur a fermé la connexion.".into()),
                Some(Ok(_)) => {}
                Some(Err(_)) => return Ended::Closed("Connexion coupée.".into()),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_from_1_s_to_60_s_with_full_jitter_and_resets() {
        let mut b = Backoff::default();
        let ceilings: Vec<u64> = (0..9).map(|_| b.next(0.999_999).as_millis() as u64).collect();
        assert_eq!(ceilings, vec![999, 1999, 3999, 7999, 15999, 31999, 59999, 59999, 59999]);
        b.reset();
        assert_eq!(b.next(0.0), Duration::ZERO, "full jitter: the draw can be zero");
        assert_eq!(b.next(0.5), Duration::from_millis(1000), "half of 2 s");
        assert_eq!(b.attempt(), 2);
        for _ in 0..100 {
            b.next(0.3);
        }
        assert!(b.next(1.0) <= Duration::from_millis(BACKOFF_CAP_MS), "never above the cap, even after many tries");
    }

    #[test]
    fn server_messages_are_read_and_applied() {
        let ready = parse_incoming(r#"{"type":"ready","account_id":"a","friends":[{"account_id":"b","status":"online"}]}"#);
        let Incoming::Ready(mut list) = ready else { panic!("ready") };
        assert_eq!(list, vec![FriendStatus { account_id: "b".into(), status: "online".into(), activity: None }]);
        let Incoming::Presence(p) = parse_incoming(r#"{"type":"presence","account_id":"b","status":"away"}"#) else { panic!("presence") };
        apply(&mut list, p);
        apply(&mut list, FriendStatus { account_id: "c".into(), status: "busy".into(), ..Default::default() });
        assert_eq!(list.iter().map(|f| f.status.as_str()).collect::<Vec<_>>(), vec!["away", "busy"]);
        assert_eq!(parse_incoming(r#"{"type":"error","error":"unauthorized"}"#), Incoming::Error("unauthorized".into()));
        assert_eq!(parse_incoming(r#"{"type":"pong"}"#), Incoming::Pong);
        assert_eq!(parse_incoming("pas du json"), Incoming::Unknown);
        assert!(matches!(parse_incoming(r#"{"type":"notification","notification":{"kind":"friend_request"}}"#), Incoming::Notification(_)));
    }

    #[test]
    fn the_socket_address_follows_the_origin_and_requires_tls_away_from_this_computer() {
        let t = ws_target("https://tekconnect.example").unwrap();
        assert_eq!((t.url.as_str(), t.host.as_str(), t.port, t.tls), ("wss://tekconnect.example/v1/ws", "tekconnect.example", 443, true));
        let t = ws_target("https://tekconnect.example:8443").unwrap();
        assert_eq!((t.url.as_str(), t.port), ("wss://tekconnect.example:8443/v1/ws", 8443));
        let t = ws_target("http://127.0.0.1:8787").unwrap();
        assert_eq!((t.url.as_str(), t.host.as_str(), t.port, t.tls), ("ws://127.0.0.1:8787/v1/ws", "127.0.0.1", 8787, false));
        assert!(ws_target("http://tekconnect.example").is_err(), "plain ws only towards this computer");
        assert!(ws_target("ftp://x").is_err());
    }

    struct Fake {
        session: Mutex<Option<(String, String)>>,
        states: Mutex<Vec<LiveState>>,
    }
    impl Host for Fake {
        fn session(&self) -> Option<(String, String)> {
            self.session.lock().unwrap().clone()
        }
        fn renew(&self) -> Result<()> {
            Err(AppError::new("cloud_revoked", "révoqué"))
        }
        fn emit(&self, s: &LiveState) {
            self.states.lock().unwrap().push(s.clone());
        }
        fn notify(&self, _: &Value) {}
        fn random(&self) -> f64 {
            0.0
        }
    }

    /// Nobody listens on the port: the loop says « hors ligne » with the next try, and goes
    /// « off » as soon as the account is gone.
    #[test]
    fn offline_is_reported_with_the_next_try_and_signing_out_stops_the_loop() {
        let host = Arc::new(Fake { session: Mutex::new(Some(("http://127.0.0.1:9".into(), "tkc_FAKE".into()))), states: Mutex::new(Vec::new()) });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let gen = GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
        let h = host.clone();
        rt.block_on(async move {
            let task = tokio::spawn(run(h.clone(), gen));
            for _ in 0..200 {
                if h.states.lock().unwrap().iter().any(|s| s.state == "offline") {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            *h.session.lock().unwrap() = None;
            tokio::time::timeout(Duration::from_secs(5), task).await.expect("the loop ends").unwrap();
        });
        let states = host.states.lock().unwrap();
        let offline = states.iter().find(|s| s.state == "offline").expect("offline reported");
        assert!(offline.retry_in.is_some() && offline.reason.as_deref().is_some_and(|r| !r.contains("127.0.0.1")), "{offline:?}");
        assert_eq!(states.last().unwrap().state, "off");
        assert_eq!(states[0].state, "connecting");
    }
}
