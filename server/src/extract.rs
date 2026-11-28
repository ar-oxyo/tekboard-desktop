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
    /// A paired phone: read the encrypted copies, its wrapped key and presence.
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
    pub token_hash: [u8; 32],
}

/// Resolves a bearer token to a live session (not expired, device not revoked).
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
                    "SELECT s.account_id, s.device_id, s.scope, d.last_seen_at FROM sessions s
                     JOIN devices d ON d.id = s.device_id
                     WHERE s.token_hash = ?1 AND s.expires_at > ?2 AND d.revoked_at IS NULL",
                    params![hash.as_slice(), now],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, Option<i64>>(3)?)),
                )
                .optional()?;
            let (account_id, device_id, scope, last_seen) = row.ok_or(ApiError::Unauthorized)?;
            // Last seen, coarse (every 5 minutes) to keep writes and metadata low.
            if last_seen.is_none_or(|t| now - t >= 300) {
                c.execute("UPDATE devices SET last_seen_at = ?1 WHERE id = ?2", params![now, device_id])?;
            }
            let scope = if scope == "full" { Scope::Full } else { Scope::SyncRead };
            Ok(Session { account_id, device_id, scope, token_hash: hash })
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
