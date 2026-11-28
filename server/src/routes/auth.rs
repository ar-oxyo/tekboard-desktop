//! Login by Ed25519 challenge-response; logout.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use rusqlite::{params, OptionalExtension};

use crate::api::{ChallengeReq, ChallengeRes, LoginReq, LoginRes};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{AnySession, ApiJson, Scope};
use crate::guard;
use crate::AppState;

pub const CHALLENGE_TTL: i64 = 60;
pub const SESSION_TTL: i64 = 30 * 24 * 3600;

fn decode_pubkey(s: &str) -> ApiResult<[u8; 32]> {
    let raw = crypto::unb64(s).ok_or(ApiError::BadRequest("invalid_key"))?;
    let key = crypto::parse_pubkey(&raw).ok_or(ApiError::BadRequest("invalid_key"))?;
    Ok(key.to_bytes())
}

pub async fn challenge(State(st): State<AppState>, ApiJson(req): ApiJson<ChallengeReq>) -> ApiResult<Json<ChallengeRes>> {
    let pubkey = decode_pubkey(&req.pubkey)?;
    let id = crypto::random_bytes::<16>();
    let nonce = crypto::random_bytes::<32>();
    let expires_at = st.clock.now() + CHALLENGE_TTL;
    let id_hex = hex::encode(id);
    let row_id = id_hex.clone();
    st.db
        .call(move |c| {
            c.execute(
                "INSERT INTO challenges (id, pubkey, nonce, expires_at) VALUES (?1, ?2, ?3, ?4)",
                params![row_id, pubkey.as_slice(), nonce.as_slice(), expires_at],
            )?;
            Ok(())
        })
        .await?;
    Ok(Json(ChallengeRes { challenge_id: id_hex, nonce: crypto::b64(&nonce), origin: st.cfg.public_url.clone(), expires_at }))
}

/// Creates a session for a device and returns the token (shown once).
pub fn create_session(c: &rusqlite::Connection, account: &str, device: &str, scope: Scope, now: i64) -> ApiResult<(String, i64)> {
    let (token, hash) = crypto::new_token();
    let expires_at = now + SESSION_TTL;
    c.execute(
        "INSERT INTO sessions (token_hash, account_id, device_id, scope, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![hash.as_slice(), account, device, scope.as_str(), now, expires_at],
    )?;
    Ok((token, expires_at))
}

pub async fn login(State(st): State<AppState>, ApiJson(req): ApiJson<LoginReq>) -> ApiResult<Json<LoginRes>> {
    if !crypto::is_id(&req.challenge_id) {
        return Err(ApiError::Unauthorized);
    }
    let pubkey = decode_pubkey(&req.pubkey)?;
    let sig = crypto::unb64(&req.signature).filter(|s| s.len() == 64).ok_or(ApiError::Unauthorized)?;
    let device_name = guard::clean_name(&req.device_name)?;
    let display_name = match req.display_name.as_deref() {
        Some(n) => guard::clean_text(n, 40, false)?,
        None => String::new(),
    };
    let now = st.clock.now();
    let origin = st.cfg.public_url.clone();
    let res = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let ch: Option<(Vec<u8>, Vec<u8>, i64)> = tx
                .query_row(
                    "SELECT pubkey, nonce, expires_at FROM challenges WHERE id = ?1",
                    [&req.challenge_id],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            // Single use, whatever the outcome.
            tx.execute("DELETE FROM challenges WHERE id = ?1", [&req.challenge_id])?;
            tx.commit()?;
            let (ch_pk, nonce, expires_at) = ch.ok_or(ApiError::Unauthorized)?;
            if expires_at <= now || !crypto::ct_eq(&ch_pk, &pubkey) {
                return Err(ApiError::Unauthorized);
            }
            let cid: [u8; 16] = hex::decode(&req.challenge_id).ok().and_then(|v| v.try_into().ok()).ok_or(ApiError::Unauthorized)?;
            let nonce: [u8; 32] = nonce.try_into().map_err(|_| ApiError::Unauthorized)?;
            let key = crypto::parse_pubkey(&pubkey).ok_or(ApiError::Unauthorized)?;
            if !crypto::verify(&key, &crypto::auth_message(&origin, &cid, &nonce, &pubkey), &sig) {
                return Err(ApiError::Unauthorized);
            }

            let tx = c.transaction()?;
            let account: Option<String> =
                tx.query_row("SELECT id FROM accounts WHERE pubkey = ?1", [pubkey.as_slice()], |r| r.get(0)).optional()?;
            let created = account.is_none();
            let (account_id, device_id) = match account {
                Some(account_id) => {
                    let dev: Option<(String, Option<i64>)> = tx
                        .query_row(
                            "SELECT id, revoked_at FROM devices WHERE account_id = ?1 AND kind = 'desktop' AND pubkey = ?2",
                            params![account_id, pubkey.as_slice()],
                            |r| Ok((r.get(0)?, r.get(1)?)),
                        )
                        .optional()?;
                    match dev {
                        Some((_, Some(_))) => return Err(ApiError::Forbidden("device_revoked")),
                        Some((id, None)) => {
                            tx.execute("UPDATE devices SET name = ?1, last_seen_at = ?2 WHERE id = ?3", params![device_name, now, id])?;
                            (account_id, id)
                        }
                        None => return Err(ApiError::Forbidden("device_revoked")),
                    }
                }
                None => {
                    let account_id = crypto::new_id();
                    let device_id = crypto::new_id();
                    tx.execute(
                        "INSERT INTO accounts (id, pubkey, display_name, created_at) VALUES (?1, ?2, ?3, ?4)",
                        params![account_id, pubkey.as_slice(), display_name, now],
                    )?;
                    tx.execute(
                        "INSERT INTO devices (id, account_id, kind, name, pubkey, created_at, last_seen_at)
                         VALUES (?1, ?2, 'desktop', ?3, ?4, ?5, ?5)",
                        params![device_id, account_id, device_name, pubkey.as_slice(), now],
                    )?;
                    (account_id, device_id)
                }
            };
            let (token, expires_at) = create_session(&tx, &account_id, &device_id, Scope::Full, now)?;
            tx.commit()?;
            Ok(LoginRes { token, account_id, device_id, expires_at, created })
        })
        .await?;
    Ok(Json(res))
}

/// Ends the current session (desktop or phone). Its WebSocket is closed too.
pub async fn logout(State(st): State<AppState>, AnySession(s): AnySession) -> ApiResult<StatusCode> {
    let hash = s.token_hash;
    st.db
        .call(move |c| {
            c.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash.as_slice()])?;
            Ok(())
        })
        .await?;
    if st.presence.kick(&s.account_id, None, Some(&s.token_hash)) {
        crate::social::broadcast_presence(&st, &s.account_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
