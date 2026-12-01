//! Message keys (TKK1): a desktop publishes its own, a friend reads them with the account's
//! device log, so it can check them from the fingerprint it pinned.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use rusqlite::{params, OptionalExtension};

use crate::api::{AccountKeysRes, MsgKeyReq};
use crate::devlog::LogEntry;
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, ApiJson, Full};
use crate::msgkey::{self, MsgKey};
use crate::{crypto, social, AppState};

/// `PUT /v1/keys/msg`: 204, 409 `stale_epoch` (an older or different key at the current
/// epoch), 400 (`invalid_key`, `invalid_not_after`, `bad_signature`). The signature is
/// checked with the session device's own key; the new key is announced (`keys`).
pub async fn put_msg_key(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<MsgKeyReq>) -> ApiResult<StatusCode> {
    let now = st.clock.now();
    let key = MsgKey { device_id: s.device_id.clone(), epoch: req.epoch, public: req.public, not_after: req.not_after, sig: req.sig };
    let (acc, dev) = (s.account_id.clone(), s.device_id.clone());
    let changed = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let (kind, device_pk, account_pk): (String, Option<Vec<u8>>, Vec<u8>) = tx
                .query_row(
                    "SELECT d.kind, d.pubkey, a.pubkey FROM devices d JOIN accounts a ON a.id = d.account_id
                     WHERE d.id = ?1 AND d.account_id = ?2 AND d.revoked_at IS NULL",
                    [&dev, &acc],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?
                .ok_or(ApiError::Unauthorized)?;
            let device_pk = device_pk.filter(|_| kind == "desktop").ok_or(ApiError::Forbidden("not_a_desktop"))?;
            msgkey::check(&key, &account_pk, &device_pk, now).map_err(ApiError::BadRequest)?;
            let body = serde_json::to_string(&key).map_err(|_| ApiError::Internal("msg key body".into()))?;
            let epoch = key.epoch as i64;
            let current: Option<(i64, String)> = tx
                .query_row(
                    "SELECT epoch, body FROM msg_keys WHERE device_id = ?1 ORDER BY epoch DESC LIMIT 1",
                    [&dev],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            match current {
                Some((e, b)) if e == epoch && b == body => return Ok(false),
                Some((e, _)) if e >= epoch => return Err(ApiError::Conflict("stale_epoch")),
                _ => {}
            }
            tx.execute(
                "INSERT INTO msg_keys (device_id, account_id, epoch, body, not_after, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![dev, acc, epoch, body, key.not_after, now],
            )?;
            tx.execute(
                "DELETE FROM msg_keys WHERE device_id = ?1 AND epoch NOT IN
                   (SELECT epoch FROM msg_keys WHERE device_id = ?1 ORDER BY epoch DESC LIMIT ?2)",
                params![dev, msgkey::KEPT_PER_DEVICE],
            )?;
            tx.commit()?;
            Ok(true)
        })
        .await?;
    if changed {
        social::broadcast_to_circle(&st, &s.account_id, social::keys_msg(&s.account_id)).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// `GET /v1/accounts/{id}/keys`: for oneself or a friend (no block either way); 404
/// otherwise. The message keys of the account's active desktops, newest epoch first.
pub async fn account_keys(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<Json<AccountKeysRes>> {
    check_id(&id)?;
    let me = s.account_id;
    let res = st
        .db
        .call(move |c| {
            if id != me && !social::visible_friend(c, &me, &id)? {
                return Err(ApiError::NotFound);
            }
            let pubkey: Vec<u8> = c.query_row("SELECT pubkey FROM accounts WHERE id = ?1", [&id], |r| r.get(0))?;
            let mut q = c.prepare("SELECT body FROM device_log WHERE account_id = ?1 ORDER BY seq")?;
            let log = q
                .query_map([&id], |r| r.get::<_, String>(0))?
                .map(|b| serde_json::from_str::<LogEntry>(&b?).map_err(|_| ApiError::Internal("device log row".into())))
                .collect::<ApiResult<Vec<_>>>()?;
            let mut q = c.prepare(
                "SELECT k.body FROM msg_keys k JOIN devices d ON d.id = k.device_id
                 WHERE k.account_id = ?1 AND d.account_id = ?1 AND d.kind = 'desktop' AND d.revoked_at IS NULL
                 ORDER BY k.device_id, k.epoch DESC",
            )?;
            let msg_keys = q
                .query_map([&id], |r| r.get::<_, String>(0))?
                .map(|b| serde_json::from_str::<MsgKey>(&b?).map_err(|_| ApiError::Internal("msg key row".into())))
                .collect::<ApiResult<Vec<_>>>()?;
            Ok(AccountKeysRes { pubkey: crypto::b64(&pubkey), fingerprint: crypto::fingerprint(&pubkey), log, msg_keys })
        })
        .await?;
    Ok(Json(res))
}
