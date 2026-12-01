//! Login by Ed25519 challenge-response, recovery of a lost desktop key; logout.

use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use rusqlite::{params, OptionalExtension};

use crate::api::{ChallengeReq, ChallengeRes, LoginReq, LoginRes, RecoverReq};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{AnySession, ApiJson, Scope, SESSION_IDLE, SESSION_MAX};
use crate::guard;
use crate::AppState;

pub const CHALLENGE_TTL: i64 = 60;
/// Sessions kept per device (the newest): logging in again in a loop cannot pile up rows.
pub const MAX_SESSIONS_PER_DEVICE: i64 = 5;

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

/// Creates a session for a device and returns the token (shown once). It slides by 30
/// days on use and ends 90 days after this login at the latest.
pub fn create_session(c: &rusqlite::Connection, account: &str, device: &str, scope: Scope, now: i64) -> ApiResult<(String, i64)> {
    let (token, hash) = crypto::new_token();
    let expires_at = now + SESSION_IDLE;
    c.execute(
        "INSERT INTO sessions (token_hash, account_id, device_id, scope, created_at, expires_at, absolute_expires_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![hash.as_slice(), account, device, scope.as_str(), now, expires_at, now + SESSION_MAX],
    )?;
    c.execute(
        "DELETE FROM sessions WHERE device_id = ?1 AND family_id IS NULL AND token_hash NOT IN
           (SELECT token_hash FROM sessions WHERE device_id = ?1 AND family_id IS NULL
            ORDER BY created_at DESC, rowid DESC LIMIT ?2)",
        params![device, MAX_SESSIONS_PER_DEVICE],
    )?;
    Ok((token, expires_at))
}

/// Consumes a challenge (single use, whatever the outcome) and returns its id and nonce
/// when it was issued for `pubkey` and is still valid.
fn take_challenge(c: &mut rusqlite::Connection, challenge_id: &str, pubkey: &[u8; 32], now: i64) -> ApiResult<([u8; 16], [u8; 32])> {
    let tx = c.transaction()?;
    let ch: Option<(Vec<u8>, Vec<u8>, i64)> = tx
        .query_row("SELECT pubkey, nonce, expires_at FROM challenges WHERE id = ?1", [challenge_id], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?))
        })
        .optional()?;
    tx.execute("DELETE FROM challenges WHERE id = ?1", [challenge_id])?;
    tx.commit()?;
    let (ch_pk, nonce, expires_at) = ch.ok_or(ApiError::Unauthorized)?;
    if expires_at <= now || !crypto::ct_eq(&ch_pk, pubkey) {
        return Err(ApiError::Unauthorized);
    }
    let cid: [u8; 16] = hex::decode(challenge_id).ok().and_then(|v| v.try_into().ok()).ok_or(ApiError::Unauthorized)?;
    let nonce: [u8; 32] = nonce.try_into().map_err(|_| ApiError::Unauthorized)?;
    Ok((cid, nonce))
}

/// Whether a key is already known as a desktop key, an account key or a recovery key
/// (revoked ones included: a key is never reused).
fn key_in_use(c: &rusqlite::Connection, pubkey: &[u8]) -> ApiResult<bool> {
    let n: i64 = c.query_row(
        "SELECT (SELECT COUNT(*) FROM devices WHERE pubkey = ?1)
              + (SELECT COUNT(*) FROM accounts WHERE pubkey = ?1 OR recovery_pubkey = ?1)",
        [pubkey],
        |r| r.get(0),
    )?;
    Ok(n > 0)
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
    let recovery = match req.recovery_pubkey.as_deref() {
        Some(k) => Some(decode_pubkey(k)?),
        None => None,
    };
    if recovery.is_some_and(|r| r == pubkey) {
        return Err(ApiError::BadRequest("invalid_key"));
    }
    let res = st
        .db
        .call(move |c| {
            let (cid, nonce) = take_challenge(c, &req.challenge_id, &pubkey, now)?;
            let key = crypto::parse_pubkey(&pubkey).ok_or(ApiError::Unauthorized)?;
            if !crypto::verify(&key, &crypto::auth_message(&origin, &cid, &nonce, &pubkey), &sig) {
                return Err(ApiError::Unauthorized);
            }

            let tx = c.transaction()?;
            // A desktop key, first or linked: the device row says which account it opens.
            let dev: Option<(String, String, Option<i64>)> = tx
                .query_row(
                    "SELECT account_id, id, revoked_at FROM devices WHERE kind = 'desktop' AND pubkey = ?1",
                    [pubkey.as_slice()],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .optional()?;
            let created = dev.is_none();
            let (account_id, device_id) = match dev {
                Some((_, _, Some(_))) => return Err(ApiError::Forbidden("device_revoked")),
                Some((account_id, id, None)) => {
                    tx.execute("UPDATE devices SET name = ?1, last_seen_at = ?2 WHERE id = ?3", params![device_name, now, id])?;
                    (account_id, id)
                }
                None => {
                    // A recovery key never logs in, and no key opens two accounts.
                    if key_in_use(&tx, &pubkey)? {
                        return Err(ApiError::Forbidden("device_revoked"));
                    }
                    // Every new account comes with its recovery kit (decision of 29/11).
                    let Some(r) = recovery else { return Err(ApiError::BadRequest("recovery_required")) };
                    if key_in_use(&tx, &r)? {
                        return Err(ApiError::BadRequest("invalid_key"));
                    }
                    let account_id = crypto::new_id();
                    let device_id = crypto::new_id();
                    tx.execute(
                        "INSERT INTO accounts (id, pubkey, display_name, created_at, recovery_pubkey) VALUES (?1, ?2, ?3, ?4, ?5)",
                        params![account_id, pubkey.as_slice(), display_name, now, r.as_slice()],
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

/// Replaces a lost desktop key with the recovery kit. The recovery key can do nothing
/// else: it registers the new desktop key and revokes every device of the account (the
/// lost desktop held K, so phones and the encrypted copies under it go too). The account,
/// its friends and invitations stay; its public key, hence its fingerprint, changes.
pub async fn recover(State(st): State<AppState>, ApiJson(req): ApiJson<RecoverReq>) -> ApiResult<Json<LoginRes>> {
    if !crypto::is_id(&req.challenge_id) {
        return Err(ApiError::Unauthorized);
    }
    let recovery = decode_pubkey(&req.recovery_pubkey)?;
    let new_key = decode_pubkey(&req.new_pubkey)?;
    if recovery == new_key {
        return Err(ApiError::BadRequest("invalid_key"));
    }
    let rsig = crypto::unb64(&req.recovery_signature).filter(|s| s.len() == 64).ok_or(ApiError::Unauthorized)?;
    let dsig = crypto::unb64(&req.device_signature).filter(|s| s.len() == 64).ok_or(ApiError::Unauthorized)?;
    let device_name = guard::clean_name(&req.device_name)?;
    let now = st.clock.now();
    let origin = st.cfg.public_url.clone();
    let (res, friends) = st
        .db
        .call(move |c| {
            let (cid, nonce) = take_challenge(c, &req.challenge_id, &recovery, now)?;
            let msg = crypto::recover_message(&origin, &cid, &nonce, &recovery, &new_key);
            let rk = crypto::parse_pubkey(&recovery).ok_or(ApiError::Unauthorized)?;
            let nk = crypto::parse_pubkey(&new_key).ok_or(ApiError::Unauthorized)?;
            if !crypto::verify(&rk, &msg, &rsig) || !crypto::verify(&nk, &msg, &dsig) {
                return Err(ApiError::Unauthorized);
            }
            let tx = c.transaction()?;
            let account_id: String = tx
                .query_row("SELECT id FROM accounts WHERE recovery_pubkey = ?1", [recovery.as_slice()], |r| r.get(0))
                .optional()?
                .ok_or(ApiError::Unauthorized)?;
            if key_in_use(&tx, &new_key)? {
                return Err(ApiError::Conflict("key_in_use"));
            }
            tx.execute(
                "UPDATE devices SET revoked_at = ?1, wrapped_key = NULL WHERE account_id = ?2 AND revoked_at IS NULL",
                params![now, account_id],
            )?;
            tx.execute("DELETE FROM sessions WHERE account_id = ?1", [&account_id])?;
            tx.execute(
                "UPDATE refresh_families SET revoked_at = ?1, revoked_reason = 'device' WHERE account_id = ?2 AND revoked_at IS NULL",
                params![now, account_id],
            )?;
            tx.execute("DELETE FROM pairings WHERE account_id = ?1", [&account_id])?;
            tx.execute("DELETE FROM sync_blobs WHERE account_id = ?1", [&account_id])?;
            // The device log was rooted in the lost key: the new desktop starts a new one.
            tx.execute("DELETE FROM device_log WHERE account_id = ?1", [&account_id])?;
            // Like a revocation: the old desktops' message keys and mailboxes go now.
            tx.execute("DELETE FROM msg_keys WHERE account_id = ?1", [&account_id])?;
            tx.execute("DELETE FROM mailbox WHERE to_account = ?1", [&account_id])?;
            tx.execute("UPDATE accounts SET pubkey = ?1 WHERE id = ?2", params![new_key.as_slice(), account_id])?;
            let device_id = crypto::new_id();
            tx.execute(
                "INSERT INTO devices (id, account_id, kind, name, pubkey, created_at, last_seen_at)
                 VALUES (?1, ?2, 'desktop', ?3, ?4, ?5, ?5)",
                params![device_id, account_id, device_name, new_key.as_slice(), now],
            )?;
            let (token, expires_at) = create_session(&tx, &account_id, &device_id, Scope::Full, now)?;
            let friends = crate::social::friends_of(&tx, &account_id)?;
            tx.commit()?;
            Ok((LoginRes { token, account_id, device_id, expires_at, created: false }, friends))
        })
        .await?;
    // Every socket of the account closes, room sockets included: the old keys are revoked.
    st.rooms.kick_account(&res.account_id, None);
    let offline = st.presence.kick(&res.account_id, None, None);
    let keys = crate::social::keys_msg(&res.account_id);
    let msg = crate::social::presence_msg(&res.account_id, crate::presence::Status::Offline);
    for f in friends {
        if offline {
            st.presence.send(&f, &msg);
        }
        st.presence.send(&f, &keys);
    }
    Ok(Json(res))
}

/// Ends the current session (desktop or phone). Its WebSocket is closed too.
pub async fn logout(State(st): State<AppState>, AnySession(s): AnySession) -> ApiResult<StatusCode> {
    let hash = s.token_hash;
    let now = st.clock.now();
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            // A phone bound to its key: its whole refresh family ends too.
            crate::routes::session::end_family_of_access(&tx, &hash, now)?;
            tx.execute("DELETE FROM sessions WHERE token_hash = ?1", [hash.as_slice()])?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    if st.presence.kick(&s.account_id, None, Some(&s.token_hash)) {
        crate::social::broadcast_presence(&st, &s.account_id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}
