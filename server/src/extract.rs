//! Extractors: strict JSON bodies and authenticated sessions with their scope.

use axum::extract::{FromRequest, FromRequestParts, Request};
use axum::http::request::Parts;
use axum::http::{header, Method, StatusCode};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::de::DeserializeOwned;

use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::AppState;

/// A JSON body whose rejection is a generic error (no echo of the input).
pub struct ApiJson<T>(pub T);

impl<S: Send + Sync, T: DeserializeOwned> FromRequest<S> for ApiJson<T> {
    type Rejection = ApiError;

    async fn from_request(req: Request, state: &S) -> Result<Self, ApiError> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(Self(v)),
            Err(r) if r.status() == StatusCode::PAYLOAD_TOO_LARGE => Err(ApiError::PayloadTooLarge),
            Err(r) if r.status() == StatusCode::UNSUPPORTED_MEDIA_TYPE => Err(ApiError::UnsupportedMediaType),
            Err(_) => Err(ApiError::BadRequest("invalid_body")),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// The desktop: everything on its own account.
    Full,
    /// A paired phone: read the encrypted copies and its wrapped key. Friends' presence
    /// needs the separate `presence_read` permission of the device.
    SyncRead,
}

impl Scope {
    pub fn as_str(self) -> &'static str {
        match self {
            Scope::Full => "full",
            Scope::SyncRead => "sync_read",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Session {
    pub account_id: String,
    pub device_id: String,
    pub scope: Scope,
    /// `presence_read`: always for a desktop, for a phone only when the user turned it on.
    pub presence_read: bool,
    pub token_hash: [u8; 32],
}

impl Session {
    pub fn scopes(&self) -> Vec<String> {
        match self.scope {
            Scope::Full => vec!["full".into()],
            Scope::SyncRead if self.presence_read => vec!["sync_read".into(), "presence_read".into()],
            Scope::SyncRead => vec!["sync_read".into()],
        }
    }
}

/// Sliding session (desktop, and a phone paired without a proof key): each use pushes
/// the expiry to 30 days from now, never past the absolute limit of 90 days after the
/// login. A phone bound to its key gets short access tokens instead (`routes::session`).
pub const SESSION_IDLE: i64 = 30 * 24 * 3600;
pub const SESSION_MAX: i64 = 90 * 24 * 3600;
/// The expiry is pushed at most once an hour, to keep writes low.
pub const SESSION_RENEW_STEP: i64 = 3600;

/// Resolves a bearer token to a live session (not expired, device not revoked), and
/// slides its expiry.
pub async fn session_from_token(st: &AppState, token: &str) -> ApiResult<Session> {
    if !crypto::is_token(token) {
        return Err(ApiError::Unauthorized);
    }
    let hash = crypto::sha256(token.as_bytes());
    let now = st.clock.now();
    st.db
        .call(move |c| {
            let row = c
                .query_row(
                    "SELECT s.account_id, s.device_id, s.scope, d.last_seen_at, s.expires_at, s.absolute_expires_at, d.presence_read
                     FROM sessions s JOIN devices d ON d.id = s.device_id
                     WHERE s.token_hash = ?1 AND d.revoked_at IS NULL",
                    params![hash.as_slice()],
                    |r| {
                        Ok((
                            r.get::<_, String>(0)?,
                            r.get::<_, String>(1)?,
                            r.get::<_, String>(2)?,
                            r.get::<_, Option<i64>>(3)?,
                            r.get::<_, i64>(4)?,
                            r.get::<_, i64>(5)?,
                            r.get::<_, bool>(6)?,
                        ))
                    },
                )
                .optional()?;
            let (account_id, device_id, scope, last_seen, expires_at, absolute, presence) = row.ok_or(ApiError::Unauthorized)?;
            // Known but over: the holder learns only that its own token expired (a phone
            // then refreshes, a desktop logs in again by challenge).
            if expires_at <= now || absolute <= now {
                return Err(ApiError::Auth("session_expired"));
            }
            let slid = (now + SESSION_IDLE).min(absolute);
            if slid - expires_at >= SESSION_RENEW_STEP {
                c.execute("UPDATE sessions SET expires_at = ?1 WHERE token_hash = ?2", params![slid, hash.as_slice()])?;
            }
            // Last seen, coarse (every 5 minutes) to keep writes and metadata low.
            if last_seen.is_none_or(|t| now - t >= 300) {
                c.execute("UPDATE devices SET last_seen_at = ?1 WHERE id = ?2", params![now, device_id])?;
            }
            let scope = if scope == "full" { Scope::Full } else { Scope::SyncRead };
            let presence_read = scope == Scope::Full || presence;
            Ok(Session { account_id, device_id, scope, presence_read, token_hash: hash })
        })
        .await
}

fn bearer(parts: &Parts) -> Option<&str> {
    let v = parts.headers.get(header::AUTHORIZATION)?.to_str().ok()?;
    v.strip_prefix("Bearer ")
}

async fn authenticate(parts: &Parts, st: &AppState) -> ApiResult<Session> {
    let token = bearer(parts).ok_or(ApiError::Unauthorized)?;
    let s = session_from_token(st, token).await?;
    // Per account, all its devices together: students behind one school NAT do not share
    // a budget, and one account cannot spend another's.
    if !st.limits.account.check(&s.account_id) {
        return Err(ApiError::TooManyRequests);
    }
    let read_only = matches!(parts.method, Method::GET | Method::HEAD | Method::OPTIONS);
    if !read_only && !st.limits.write.check(&s.account_id) {
        return Err(ApiError::TooManyRequests);
    }
    Ok(s)
}

/// A session of the desktop (scope `full`).
pub struct Full(pub Session);

/// Any session, including a paired phone's read-only one.
pub struct AnySession(pub Session);

impl FromRequestParts<AppState> for Full {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, ApiError> {
        let s = authenticate(parts, st).await?;
        if s.scope != Scope::Full {
            return Err(ApiError::Forbidden("read_only_device"));
        }
        Ok(Self(s))
    }
}

/// A session allowed to read friends' presence: a desktop, or a phone with
/// `presence_read`. A phone without it gets 403, like any other missing scope.
pub struct PresenceReader(pub Session);

impl FromRequestParts<AppState> for PresenceReader {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, ApiError> {
        let s = authenticate(parts, st).await?;
        if !s.presence_read {
            return Err(ApiError::Forbidden("presence_not_allowed"));
        }
        Ok(Self(s))
    }
}

impl FromRequestParts<AppState> for AnySession {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &AppState) -> Result<Self, ApiError> {
        Ok(Self(authenticate(parts, st).await?))
    }
}

/// Path ids are 128-bit hex; anything else is a 404 (no hint about the format).
pub fn check_id(id: &str) -> ApiResult<()> {
    if crypto::is_id(id) {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}
