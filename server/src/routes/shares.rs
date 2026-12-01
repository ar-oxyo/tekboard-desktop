//! TekShare through the server: a file sealed on the desktop (STREAM-BE32, AES-256-GCM,
//! 1 MiB chunks) is uploaded chunk by chunk, then offered to one friend, who downloads it
//! and deletes it. The server sees sizes and dates, never the key (it travels in a sealed
//! message) nor the content. Neither a share id nor a chunk is ever logged.

use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{Path, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use crate::api::{ShareCreateReq, ShareCreateRes, ShareRes, SharesRes};
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, ApiJson, Full};
use crate::{crypto, social, AppState};

/// Clear bytes per chunk; each stored chunk carries a 16-byte tag on top.
pub const CHUNK: u64 = 1 << 20;
pub const TAG: u64 = 16;
/// Largest file (the zip, in clear).
pub const MAX_SIZE: u64 = 25 << 20;
/// Bytes a sender may have in flight (uploading or waiting to be fetched).
pub const QUOTA_BYTES: u64 = 100 << 20;
/// Open shares per sender, and per sender and recipient.
pub const MAX_OPEN: i64 = 10;
pub const MAX_PER_FRIEND: i64 = 3;
/// A share is kept this long at most.
pub const RETENTION: i64 = 7 * 24 * 3600;
/// A chunk that starts like this is a zip in clear: refused.
pub const ZIP_MAGIC: &[u8; 4] = b"PK\x03\x04";

/// Chunks of a file of `size` clear bytes (an empty file is one empty chunk).
pub fn chunk_count(size: u64) -> u32 {
    size.div_ceil(CHUNK).max(1) as u32
}

/// Stored length of chunk `n`: 1 MiB + 16, the last one shorter.
pub fn chunk_len(size: u64, chunks: u32, n: u32) -> u64 {
    let clear = if n + 1 < chunks { CHUNK } else { size - (chunks as u64 - 1) * CHUNK };
    clear + TAG
}

/// `POST /v1/shares {to, size, chunks}`: 201 `{share_id, expires_at}`; 404 when `to` is
/// not a friend (or a block stands); 413 `too_large` (over 25 MiB) or `quota_exceeded`
/// (100 MiB in flight, 10 open shares, 3 per friend); 507 when the server is full.
pub async fn create(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<ShareCreateReq>) -> ApiResult<(StatusCode, Json<ShareCreateRes>)> {
    check_id(&req.to)?;
    if req.size > MAX_SIZE {
        return Err(ApiError::TooLarge("too_large"));
    }
    if req.chunks != chunk_count(req.size) {
        return Err(ApiError::BadRequest("invalid_chunks"));
    }
    let now = st.clock.now();
    let total_max = st.cfg.share_total_max;
    let me = s.account_id;
    let res = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            if !social::visible_friend(&tx, &me, &req.to)? {
                return Err(ApiError::NotFound);
            }
            let (open, in_flight, to_friend): (i64, i64, i64) = tx.query_row(
                "SELECT COUNT(*), COALESCE(SUM(size), 0), COALESCE(SUM(to_account = ?2), 0) FROM shares WHERE from_account = ?1",
                [&me, &req.to],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )?;
            if open >= MAX_OPEN || to_friend >= MAX_PER_FRIEND || in_flight as u64 + req.size > QUOTA_BYTES {
                return Err(ApiError::TooLarge("quota_exceeded"));
            }
            let total: i64 = tx.query_row("SELECT COALESCE(SUM(size), 0) FROM shares", [], |r| r.get(0))?;
            if total as u64 + req.size > total_max {
                return Err(ApiError::StorageFull);
            }
            let id = crypto::new_id();
            let expires_at = now + RETENTION;
            tx.execute(
                "INSERT INTO shares (id, from_account, to_account, size, chunks, state, created_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'uploading', ?6, ?7)",
                params![id, me, req.to, req.size as i64, req.chunks, now, expires_at],
            )?;
            tx.commit()?;
            Ok(ShareCreateRes { share_id: id, expires_at })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(res)))
}

/// Path `{id}/chunks/{n}`: a share id and a chunk number, anything else is a 404.
fn chunk_path(id: &str, n: &str) -> ApiResult<u32> {
    check_id(id)?;
    if n.is_empty() || n.len() > 4 || !n.bytes().all(|b| b.is_ascii_digit()) {
        return Err(ApiError::NotFound);
    }
    n.parse().map_err(|_| ApiError::NotFound)
}

/// `PUT /v1/shares/{id}/chunks/{n}` (application/octet-stream): the owner only, while
/// uploading, `n < chunks`, exactly the expected length. A chunk may be sent again
/// (resumed upload). 204; 404; 400 `invalid_chunk` or `not_encrypted`; 409 `not_uploading`.
pub async fn put_chunk(
    State(st): State<AppState>,
    Full(s): Full,
    Path((id, n)): Path<(String, String)>,
    headers: HeaderMap,
    body: Result<Bytes, BytesRejection>,
) -> ApiResult<StatusCode> {
    let n = chunk_path(&id, &n)?;
    if !st.limits.chunk.check(&s.account_id) {
        return Err(ApiError::TooManyRequests);
    }
    let ct = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    if ct != "application/octet-stream" {
        return Err(ApiError::UnsupportedMediaType);
    }
    let body = body.map_err(|r| if r.status() == StatusCode::PAYLOAD_TOO_LARGE { ApiError::TooLarge("too_large") } else { ApiError::BadRequest("invalid_body") })?;
    if body.len() as u64 > CHUNK + TAG {
        return Err(ApiError::TooLarge("too_large"));
    }
    if body.starts_with(ZIP_MAGIC) {
        return Err(ApiError::BadRequest("not_encrypted"));
    }
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            let (size, chunks, state): (i64, u32, String) = tx
                .query_row("SELECT size, chunks, state FROM shares WHERE id = ?1 AND from_account = ?2", [&id, &s.account_id], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?
                .ok_or(ApiError::NotFound)?;
            if state != "uploading" {
                return Err(ApiError::Conflict("not_uploading"));
            }
            if n >= chunks || body.len() as u64 != chunk_len(size as u64, chunks, n) {
                return Err(ApiError::BadRequest("invalid_chunk"));
            }
            tx.execute("INSERT OR REPLACE INTO share_chunks (share_id, n, data) VALUES (?1, ?2, ?3)", params![id, n, body.as_ref()])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// `POST /v1/shares/{id}/ready`: the owner, once every chunk is in (409 `incomplete`
/// otherwise). The recipient gets a `share` notification built here. 204, also when it
/// was ready already (no second notification).
pub async fn ready(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    let now = st.clock.now();
    let me = s.account_id;
    let push = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let (to, chunks, state): (String, i64, String) = tx
                .query_row("SELECT to_account, chunks, state FROM shares WHERE id = ?1 AND from_account = ?2", [&id, &me], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                })
                .optional()?
                .ok_or(ApiError::NotFound)?;
            if state == "ready" {
                return Ok(None);
            }
            let have: i64 = tx.query_row("SELECT COUNT(*) FROM share_chunks WHERE share_id = ?1", [&id], |r| r.get(0))?;
            if have != chunks {
                return Err(ApiError::Conflict("incomplete"));
            }
            if !social::visible_friend(&tx, &me, &to)? {
                return Err(ApiError::NotFound);
            }
            tx.execute("UPDATE shares SET state = 'ready' WHERE id = ?1", [&id])?;
            let msg = social::notify(&tx, &to, "share", json!({ "from": social::person_json(&tx, &me)?, "share_id": id }), now)?;
            tx.commit()?;
            Ok(Some((to, msg)))
        })
        .await?;
    social::push_all(&st, push.into_iter().collect());
    Ok(StatusCode::NO_CONTENT)
}

fn present(c: &Connection, id: &str) -> ApiResult<Vec<u32>> {
    let mut q = c.prepare("SELECT n FROM share_chunks WHERE share_id = ?1 ORDER BY n")?;
    let rows = q.query_map([id], |r| r.get::<_, u32>(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

/// `GET /v1/shares`: `{out, in}`. `out`: my shares in any state, with the chunks already
/// stored (to resume). `in`: the shares offered to me, ready only.
pub async fn list(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<SharesRes>> {
    let res = st
        .db
        .call(move |c| {
            let rows = |sql: &str| -> ApiResult<Vec<ShareRes>> {
                let mut q = c.prepare(sql)?;
                let base = q
                    .query_map([&s.account_id], |r| {
                        Ok(ShareRes {
                            share_id: r.get(0)?,
                            account_id: r.get(1)?,
                            size: r.get::<_, i64>(2)? as u64,
                            chunks: r.get(3)?,
                            state: r.get(4)?,
                            present: Vec::new(),
                            created_at: r.get(5)?,
                            expires_at: r.get(6)?,
                        })
                    })?
                    .collect::<Result<Vec<_>, _>>()?;
                base.into_iter().map(|mut sh| -> ApiResult<ShareRes> {
                    sh.present = present(c, &sh.share_id)?;
                    Ok(sh)
                })
                .collect()
            };
            let out = rows(
                "SELECT id, to_account, size, chunks, state, created_at, expires_at FROM shares
                 WHERE from_account = ?1 ORDER BY created_at",
            )?;
            let incoming = rows(
                "SELECT id, from_account, size, chunks, state, created_at, expires_at FROM shares
                 WHERE to_account = ?1 AND state = 'ready' ORDER BY created_at",
            )?;
            Ok(SharesRes { out, incoming })
        })
        .await?;
    Ok(Json(res))
}

/// `GET /v1/shares/{id}/chunks/{n}`: the recipient only, once ready. 404 for anyone else.
pub async fn get_chunk(State(st): State<AppState>, Full(s): Full, Path((id, n)): Path<(String, String)>) -> ApiResult<Response> {
    let n = chunk_path(&id, &n)?;
    if !st.limits.chunk.check(&s.account_id) {
        return Err(ApiError::TooManyRequests);
    }
    let data = st
        .db
        .call(move |c| {
            let data: Option<Vec<u8>> = c
                .query_row(
                    "SELECT k.data FROM share_chunks k JOIN shares sh ON sh.id = k.share_id
                     WHERE sh.id = ?1 AND sh.to_account = ?2 AND sh.state = 'ready' AND k.n = ?3",
                    params![id, s.account_id, n],
                    |r| r.get(0),
                )
                .optional()?;
            data.ok_or(ApiError::NotFound)
        })
        .await?;
    let mut res = data.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    Ok(res)
}

/// `DELETE /v1/shares/{id}`: the owner (cancel) or the recipient (fetched or refused).
pub async fn delete(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    st.db
        .call(move |c| {
            let n = c.execute("DELETE FROM shares WHERE id = ?1 AND (from_account = ?2 OR to_account = ?2)", [&id, &s.account_id])?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunk_arithmetic_matches_the_desktop() {
        assert_eq!(chunk_count(0), 1);
        assert_eq!(chunk_count(1), 1);
        assert_eq!(chunk_count(CHUNK), 1);
        assert_eq!(chunk_count(CHUNK + 1), 2);
        assert_eq!(chunk_count(MAX_SIZE), 25);
        assert_eq!(chunk_len(0, 1, 0), TAG);
        assert_eq!(chunk_len(CHUNK + 1, 2, 0), CHUNK + TAG);
        assert_eq!(chunk_len(CHUNK + 1, 2, 1), 1 + TAG);
        assert_eq!(chunk_len(2 * CHUNK, 2, 1), CHUNK + TAG);
    }

    #[test]
    fn chunk_paths() {
        let id = "0123456789abcdef0123456789abcdef";
        assert_eq!(chunk_path(id, "0").unwrap(), 0);
        assert_eq!(chunk_path(id, "24").unwrap(), 24);
        assert!(chunk_path(id, "-1").is_err());
        assert!(chunk_path(id, "x").is_err());
        assert!(chunk_path(id, "99999").is_err());
        assert!(chunk_path("nope", "1").is_err());
    }
}
