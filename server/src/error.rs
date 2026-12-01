//! API errors: a status and a short code, never an echo of the input or an internal detail.

use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;

#[derive(Debug)]
pub enum ApiError {
    BadRequest(&'static str),
    Unauthorized,
    /// 401 with a precise code the phone acts on: `session_expired` (refresh),
    /// `reauth_required` (pair again), `clock_skew` (fix the clock offset and retry).
    Auth(&'static str),
    Forbidden(&'static str),
    NotFound,
    Gone,
    Conflict(&'static str),
    PayloadTooLarge,
    UnsupportedMediaType,
    TooManyRequests,
    /// 413 with a precise code (`too_large`, `quota_exceeded`).
    TooLarge(&'static str),
    /// 429 with a precise code (`mailbox_full`).
    Limited(&'static str),
    /// 409 `stale_key`: the named device has a newer message key (an id the server checked).
    StaleKey(String),
    /// 507: the server-wide room for shared files, or the database's size limit, is used up.
    StorageFull,
    /// The detail goes to the (redacted) log only, never to the client.
    Internal(String),
}

/// Attached to a 500 response so the access log can record what failed.
#[derive(Clone, Debug)]
pub struct ErrorDetail(pub String);

pub type ApiResult<T> = Result<T, ApiError>;

impl ApiError {
    pub fn status(&self) -> StatusCode {
        match self {
            Self::BadRequest(_) => StatusCode::BAD_REQUEST,
            Self::Unauthorized | Self::Auth(_) => StatusCode::UNAUTHORIZED,
            Self::Forbidden(_) => StatusCode::FORBIDDEN,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::Gone => StatusCode::GONE,
            Self::Conflict(_) | Self::StaleKey(_) => StatusCode::CONFLICT,
            Self::PayloadTooLarge | Self::TooLarge(_) => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::TooManyRequests | Self::Limited(_) => StatusCode::TOO_MANY_REQUESTS,
            Self::StorageFull => StatusCode::INSUFFICIENT_STORAGE,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(c) | Self::Forbidden(c) | Self::Conflict(c) | Self::Auth(c) | Self::TooLarge(c) | Self::Limited(c) => c,
            Self::StaleKey(_) => "stale_key",
            Self::StorageFull => "storage_full",
            Self::Unauthorized => "unauthorized",
            Self::NotFound => "not_found",
            Self::Gone => "gone",
            Self::PayloadTooLarge => "too_large",
            Self::UnsupportedMediaType => "unsupported_media_type",
            Self::TooManyRequests => "rate_limited",
            Self::Internal(_) => "internal",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let body = match &self {
            Self::StaleKey(device) => serde_json::json!({ "error": self.code(), "device": device }),
            _ => serde_json::json!({ "error": self.code() }),
        };
        let mut res = (self.status(), Json(body)).into_response();
        if let Self::Internal(detail) = self {
            res.extensions_mut().insert(ErrorDetail(detail));
        }
        res
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        // The database reached its size limit (`TEKCONNECT_DB_MAX_BYTES`) or the disk is full.
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DiskFull) {
            return Self::StorageFull;
        }
        Self::Internal(format!("sqlite: {e}"))
    }
}
