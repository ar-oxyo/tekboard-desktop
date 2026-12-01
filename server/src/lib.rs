//! TekConnect Cloud server (alpha). See `docs/alpha/TEKCONNECT.md` and
//! `docs/alpha/THREAT-MODEL.md`.

pub mod api;
pub mod clock;
pub mod config;
pub mod crypto;
pub mod db;
pub mod devlog;
pub mod error;
pub mod extract;
pub mod guard;
pub mod log;
pub mod presence;
pub mod purge;
pub mod msgkey;
pub mod ratelimit;
pub mod rooms;
pub mod routes;
pub mod shell;
pub mod social;

use std::sync::Arc;

use axum::extract::DefaultBodyLimit;
use axum::handler::Handler as _;
use axum::middleware::from_fn_with_state;
use axum::routing::{delete, get, post, put};
use axum::Router;

use crate::clock::Clock;
use crate::config::Config;
use crate::db::Db;
use crate::log::Logger;
use crate::presence::Presence;
use crate::ratelimit::{Limiters, RateLimiter};
use crate::routes::{account, auth, devlog as devlog_routes, invites, keys, messages, pair, relations, rooms as room_routes, session, shares, sync, ws};

/// Largest JSON body accepted anywhere.
pub const JSON_LIMIT: usize = 16 * 1024;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub cfg: Arc<Config>,
    pub clock: Arc<dyn Clock>,
    pub log: Logger,
    pub presence: Arc<Presence>,
    pub limits: Arc<Limiters>,
    /// Live connections of the relayed rooms (Dev channel).
    pub rooms: Arc<rooms::Hub>,
    /// The phone's page under `/m/`, when `TEKCONNECT_SHELL_DIR` is set and checks out.
    pub shell: Arc<Option<shell::Shell>>,
}

impl AppState {
    pub fn new(cfg: Config, db: Db, clock: Arc<dyn Clock>, log: Logger) -> Self {
        let limits = Limiters {
            global: RateLimiter::new(&cfg.rate_global, clock.clone()),
            ip_authed: RateLimiter::new(&cfg.rate_ip_authed, clock.clone()),
            account: RateLimiter::new(&cfg.rate_account, clock.clone()),
            public: RateLimiter::new(&cfg.rate_public, clock.clone()),
            write: RateLimiter::new(&cfg.rate_write, clock.clone()),
            msg: RateLimiter::new(&cfg.rate_msg, clock.clone()),
            chunk: RateLimiter::new(&cfg.rate_chunk, clock.clone()),
        };
        Self {
            db,
            cfg: Arc::new(cfg),
            rooms: Arc::new(rooms::Hub::new(clock.clone())),
            clock,
            log,
            presence: Arc::new(Presence::default()),
            limits: Arc::new(limits),
            shell: Arc::new(None),
        }
    }

    pub fn with_shell(mut self, s: shell::Shell) -> Self {
        self.shell = Arc::new(Some(s));
        self
    }
}

pub fn router(state: AppState) -> Router {
    // Unauthenticated routes that deserve a tighter limit per address.
    let public = Router::new()
        .route("/v1/auth/challenge", post(auth::challenge))
        .route("/v1/auth/login", post(auth::login))
        .route("/v1/auth/recover", post(auth::recover))
        .route("/v1/pair/{id}/offer", post(pair::offer))
        .route("/i/{id}", get(invites::preview_page))
        .route_layer(from_fn_with_state(state.clone(), ratelimit::public));

    let api = Router::new()
        .route("/healthz", get(|| async { "ok" }))
        .route("/v1/version", get(session::version))
        // Public, but under the general limit only: a refresh needs a 256-bit token and a
        // signature of the phone's key (nothing to guess), and the phones of a whole campus
        // may share one address.
        .route("/v1/session/refresh", post(session::refresh))
        // Same reasoning for the claim, which the phone polls every 2 s until the desktop
        // confirms: it needs the 256-bit claim secret, and the public limit (20 a minute)
        // would cut a pairing off after some 20 seconds.
        .route("/v1/pair/{id}/claim", post(pair::claim))
        .route("/m", get(shell::root))
        .route("/m/", get(shell::index))
        .route("/m/{*path}", get(shell::file))
        .route("/v1/auth/logout", post(auth::logout))
        .route("/v1/me", get(account::me).patch(account::patch_me))
        .route("/v1/me/profile", put(account::put_profile))
        .route("/v1/account", delete(account::delete_account))
        .route("/v1/devices", get(account::devices))
        .route("/v1/devices/{id}", delete(account::revoke_device).patch(account::patch_device))
        .route("/v1/devices/log", get(devlog_routes::list).post(devlog_routes::append))
        .route("/v1/devices/{id}/wrapped-key", put(account::put_wrapped_key))
        .route("/v1/friends", get(relations::friends))
        .route("/v1/friends/requests", post(relations::request))
        .route("/v1/friends/requests/{id}", delete(relations::cancel_request))
        .route("/v1/friends/requests/{id}/accept", post(relations::accept_request))
        .route("/v1/friends/requests/{id}/decline", post(relations::decline_request))
        .route("/v1/friends/{account}", delete(relations::remove_friend))
        .route("/v1/blocks", get(relations::blocks).post(relations::block))
        .route("/v1/blocks/{account}", delete(relations::unblock))
        .route("/v1/notifications", get(relations::notifications).delete(relations::clear_notifications))
        .route("/v1/notifications/read", post(relations::read_notifications))
        .route("/v1/presence", get(relations::presence))
        .route("/v1/ws", get(ws::upgrade))
        .route("/v1/keys/msg", put(keys::put_msg_key))
        .route("/v1/accounts/{id}/keys", get(keys::account_keys))
        .route("/v1/messages", post(messages::send.layer(DefaultBodyLimit::max(messages::MAX_SEND_BODY))))
        .route("/v1/mailbox", get(messages::mailbox))
        .route("/v1/mailbox/ack", post(messages::ack))
        .route("/v1/shares", get(shares::list).post(shares::create))
        .route("/v1/shares/{id}", delete(shares::delete))
        .route("/v1/shares/{id}/ready", post(shares::ready))
        .route(
            "/v1/shares/{id}/chunks/{n}",
            put(shares::put_chunk.layer(DefaultBodyLimit::max((shares::CHUNK + shares::TAG) as usize))).get(shares::get_chunk),
        )
        .route("/v1/invites", get(invites::list).post(invites::create))
        .route("/v1/invites/{id}", get(invites::details).delete(invites::revoke))
        .route("/v1/invites/{id}/accept", post(invites::accept))
        .route("/v1/pair", post(pair::create))
        .route("/v1/pair/{id}", get(pair::state).delete(pair::cancel))
        .route("/v1/pair/{id}/confirm", post(pair::confirm))
        .route("/v1/sync", get(sync::list).delete(sync::delete_all))
        .route("/v1/sync/key", get(sync::key))
        .route(
            "/v1/sync/{cat}",
            put(sync::put.layer(DefaultBodyLimit::max(sync::MAX_BLOB)))
                .get(sync::get)
                .delete(sync::delete),
        );

    // Relayed TekSpace rooms (Dev channel): absent, so 404, unless `TEKCONNECT_ROOMS=1`.
    let api = if state.cfg.rooms {
        api.route("/v1/rooms", get(room_routes::list).post(room_routes::create))
            .route("/v1/rooms/{id}", delete(room_routes::delete))
            .route("/v1/rooms/{id}/members", post(room_routes::add_member))
            .route("/v1/rooms/{id}/members/{account}", delete(room_routes::remove_member))
            .route("/v1/rooms/{id}/ws", get(room_routes::upgrade))
    } else {
        api
    };

    Router::new()
        .merge(public)
        .merge(api)
        .fallback(|| async { error::ApiError::NotFound })
        .layer(DefaultBodyLimit::max(JSON_LIMIT))
        .layer(axum::middleware::from_fn(security_headers))
        .layer(from_fn_with_state(state.clone(), ratelimit::global))
        .layer(from_fn_with_state(state.clone(), log::access_log))
        .with_state(state)
}

/// Defaults for every response: no sniffing, no caching, no framing, no referrer.
async fn security_headers(req: axum::extract::Request, next: axum::middleware::Next) -> axum::response::Response {
    use axum::http::{header, HeaderValue};
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.entry(header::X_CONTENT_TYPE_OPTIONS).or_insert(HeaderValue::from_static("nosniff"));
    h.entry(header::CACHE_CONTROL).or_insert(HeaderValue::from_static("no-store"));
    h.entry(header::REFERRER_POLICY).or_insert(HeaderValue::from_static("no-referrer"));
    h.entry(header::X_FRAME_OPTIONS).or_insert(HeaderValue::from_static("DENY"));
    res
}
