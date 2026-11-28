//! Mobile Sync store: one encrypted blob per category. The server sees the category,
//! the size, a version counter and dates; never the content nor K.

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};

use crate::api::{SyncItemRes, SyncKeyRes};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{AnySession, Full};
use crate::guard;
use crate::AppState;

pub const CATEGORIES: [&str; 4] = ["agenda", "projects", "tasks", "stats"];
/// Largest blob per category.
pub const MAX_BLOB: usize = 512 * 1024;

fn check_category(cat: &str) -> ApiResult<()> {
    if CATEGORIES.contains(&cat) {
        Ok(())
    } else {
        Err(ApiError::NotFound)
    }
}

pub async fn list(State(st): State<AppState>, AnySession(s): AnySession) -> ApiResult<Json<Vec<SyncItemRes>>> {
    let list = st
        .db
        .call(move |c| {
            let mut q = c.prepare("SELECT category, size, version, updated_at FROM sync_blobs WHERE account_id = ?1 ORDER BY category")?;
            let rows = q.query_map([&s.account_id], |r| {
                Ok(SyncItemRes { category: r.get(0)?, size: r.get(1)?, version: r.get(2)?, updated_at: r.get(3)? })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(Json(list))
}

pub async fn put(
    State(st): State<AppState>,
    Full(s): Full,
    Path(cat): Path<String>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<Json<SyncItemRes>> {
    check_category(&cat)?;
    let ct = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    if ct != "application/octet-stream" {
        return Err(ApiError::UnsupportedMediaType);
    }
    let body = body.map_err(|r| if r.status() == StatusCode::PAYLOAD_TOO_LARGE { ApiError::PayloadTooLarge } else { ApiError::BadRequest("invalid_body") })?;
    if body.len() > MAX_BLOB {
        return Err(ApiError::PayloadTooLarge);
    }
    if !guard::looks_encrypted(&body) {
        return Err(ApiError::BadRequest("not_encrypted"));
    }
    let now = st.clock.now();
    let res = st
        .db
        .call(move |c| {
            let size = body.len() as i64;
            c.execute(
                "INSERT INTO sync_blobs (account_id, category, data, size, version, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, 1, ?5, ?5)
                 ON CONFLICT (account_id, category) DO UPDATE SET
                   data = excluded.data, size = excluded.size, version = version + 1, updated_at = excluded.updated_at",
                params![s.account_id, cat, body.as_ref(), size, now],
            )?;
            let version: i64 = c.query_row(
                "SELECT version FROM sync_blobs WHERE account_id = ?1 AND category = ?2",
                [&s.account_id, &cat],
                |r| r.get(0),
            )?;
            Ok(SyncItemRes { category: cat, size, version, updated_at: now })
        })
        .await?;
    Ok(Json(res))
}

pub async fn get(State(st): State<AppState>, AnySession(s): AnySession, Path(cat): Path<String>) -> ApiResult<Response> {
    check_category(&cat)?;
    let row = st
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT data, version, updated_at FROM sync_blobs WHERE account_id = ?1 AND category = ?2",
                [&s.account_id, &cat],
                |r| Ok((r.get::<_, Vec<u8>>(0)?, r.get::<_, i64>(1)?, r.get::<_, i64>(2)?)),
            )
            .optional()?)
        })
        .await?;
    let (data, version, updated_at) = row.ok_or(ApiError::NotFound)?;
    let mut res = data.into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-sync-version", HeaderValue::from(version));
    h.insert("x-sync-updated-at", HeaderValue::from(updated_at));
    Ok(res)
}

pub async fn delete(State(st): State<AppState>, Full(s): Full, Path(cat): Path<String>) -> ApiResult<StatusCode> {
    check_category(&cat)?;
    st.db
        .call(move |c| {
            c.execute("DELETE FROM sync_blobs WHERE account_id = ?1 AND category = ?2", [&s.account_id, &cat])?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn delete_all(State(st): State<AppState>, Full(s): Full) -> ApiResult<StatusCode> {
    st.db
        .call(move |c| {
            c.execute("DELETE FROM sync_blobs WHERE account_id = ?1", [&s.account_id])?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// The calling phone's wrapped copy of K.
pub async fn key(State(st): State<AppState>, AnySession(s): AnySession) -> ApiResult<Json<SyncKeyRes>> {
    let dev = s.device_id.clone();
    let wrapped: Option<Vec<u8>> = st
        .db
        .call(move |c| {
            Ok(c.query_row(
                "SELECT wrapped_key FROM devices WHERE id = ?1 AND account_id = ?2 AND kind = 'mobile'",
                [&dev, &s.account_id],
                |r| r.get(0),
            )
            .optional()?
            .flatten())
        })
        .await?;
    let wrapped = wrapped.ok_or(ApiError::NotFound)?;
    Ok(Json(SyncKeyRes { device_id: s.device_id, wrapped_key: crypto::b64(&wrapped) }))
}
