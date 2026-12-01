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
            Self::Conflict(_) => StatusCode::CONFLICT,
            Self::PayloadTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::UnsupportedMediaType => StatusCode::UNSUPPORTED_MEDIA_TYPE,
            Self::TooManyRequests => StatusCode::TOO_MANY_REQUESTS,
            Self::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            Self::BadRequest(c) | Self::Forbidden(c) | Self::Conflict(c) | Self::Auth(c) => c,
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
        let mut res = (self.status(), Json(serde_json::json!({ "error": self.code() }))).into_response();
        if let Self::Internal(detail) = self {
            res.extensions_mut().insert(ErrorDetail(detail));
        }
        res
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(e: rusqlite::Error) -> Self {
        Self::Internal(format!("sqlite: {e}"))
    }
}
