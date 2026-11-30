//! `GET /v1/devices/log` (any session: a phone verifies it too) and `POST /v1/devices/log`
//! (a desktop appends one entry signed with its own key). No route edits or deletes an
//! entry; a trigger refuses any UPDATE. The log goes with the account (cascade) and is
//! reset by a recovery, whose new desktop key starts a new chain.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde::Serialize;

use crate::devlog::{self, LogEntry};
use crate::error::{ApiError, ApiResult};
use crate::extract::{AnySession, ApiJson, Full};
use crate::AppState;

#[derive(Serialize)]
pub struct LogRes {
    pub entries: Vec<LogEntry>,
}

pub async fn list(State(st): State<AppState>, AnySession(s): AnySession) -> ApiResult<Json<LogRes>> {
    let entries = st
        .db
        .call(move |c| {
            let mut q = c.prepare("SELECT body FROM device_log WHERE account_id = ?1 ORDER BY seq")?;
            let rows = q.query_map([&s.account_id], |r| r.get::<_, String>(0))?;
            let mut out = Vec::new();
            for body in rows {
                out.push(serde_json::from_str(&body?).map_err(|_| ApiError::Internal("device log row".into()))?);
            }
            Ok(out)
        })
        .await?;
    Ok(Json(LogRes { entries }))
}

pub async fn append(State(st): State<AppState>, Full(s): Full, ApiJson(entry): ApiJson<LogEntry>) -> ApiResult<StatusCode> {
    let p = devlog::parse(&entry).ok_or(ApiError::BadRequest("invalid_entry"))?;
    let hash = devlog::entry_hash(&p.message, &p.sig);
    let body = serde_json::to_string(&entry).map_err(|_| ApiError::Internal("device log body".into()))?;
    let now = st.clock.now();
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            // Signed by the calling desktop itself: a session cannot speak for another key.
            let own: Option<Vec<u8>> = tx
                .query_row(
                    "SELECT pubkey FROM devices WHERE id = ?1 AND account_id = ?2 AND kind = 'desktop' AND revoked_at IS NULL",
                    [&s.device_id, &s.account_id],
                    |r| r.get(0),
                )
                .optional()?
                .flatten();
            if own.as_deref() != Some(p.signer.as_slice()) {
                return Err(ApiError::Forbidden("not_your_key"));
            }
            let (count, last): (i64, Option<Vec<u8>>) = tx.query_row(
                "SELECT COUNT(*), (SELECT hash FROM device_log WHERE account_id = ?1 ORDER BY seq DESC LIMIT 1)
                 FROM device_log WHERE account_id = ?1",
                [&s.account_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if count >= devlog::MAX_ENTRIES {
                return Err(ApiError::Conflict("log_full"));
            }
            let expected_prev = last.unwrap_or_else(|| vec![0u8; 32]);
            if entry.seq != count as u64 || p.prev.as_slice() != expected_prev.as_slice() {
                return Err(ApiError::Conflict("log_conflict"));
            }
            // The first entry is the account key adding itself.
            if count == 0 {
                let account_key: Vec<u8> = tx.query_row("SELECT pubkey FROM accounts WHERE id = ?1", [&s.account_id], |r| r.get(0))?;
                let ok = p.op == devlog::OP_ADD
                    && p.kind == devlog::KIND_DESKTOP
                    && p.sign_pub.as_ref() == Some(&p.signer)
                    && account_key.as_slice() == p.signer.as_slice()
                    && hex::encode(p.device_id) == s.device_id;
                if !ok {
                    return Err(ApiError::BadRequest("invalid_root"));
                }
            }
            // It names a device of this account (alive or not: a revocation may follow one).
            let known: i64 = tx.query_row(
                "SELECT COUNT(*) FROM devices WHERE id = ?1 AND account_id = ?2",
                params![hex::encode(p.device_id), s.account_id],
                |r| r.get(0),
            )?;
            if known == 0 {
                return Err(ApiError::BadRequest("unknown_device"));
            }
            tx.execute(
                "INSERT INTO device_log (account_id, seq, body, hash, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![s.account_id, count, body, hash.as_slice(), now],
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::CREATED)
}
