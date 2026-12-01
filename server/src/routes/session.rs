//! Persistent phone sessions (Lot 3b), and the public version of the server.
//!
//! A phone paired with a proof key gets a short **access token** (15 minutes, an ordinary
//! `sessions` row tied to a family, kept in the phone's memory only) and a **refresh
//! token** that rotates at every use. One family per phone. A refresh must be signed by
//! the phone's non-extractable ECDSA P-256 key, over a message bound to this server, this
//! very token, the time (± 2 minutes) and a single-use nonce: a refresh token stolen
//! alone is useless. A spent token presented again revokes the whole family and notifies
//! the account (`device_reuse`), except for the immediate predecessor within 60 seconds
//! (a response lost on a mobile network, retried). The family ends after the account's
//! inactivity limit (30, 90 or 180 days without a refresh) and with the phone's revocation.
//!
//! Errors the page acts on: `session_expired` (401, on a known access token past its
//! expiry: refresh), `reauth_required` (401: pair again), `device_revoked` (403),
//! `clock_skew` (401: the phone's clock is off, it corrects its offset and retries).
//! A request without a valid proof changes nothing on the server.

use axum::extract::State;
use axum::Json;
use rusqlite::{params, Connection, OptionalExtension};

use crate::api::{RefreshReq, RefreshRes, VersionRes};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::ApiJson;
use crate::{social, AppState};

/// Lifetime of a phone's access token.
pub const ACCESS_TTL: i64 = 15 * 60;
/// The immediate predecessor of the live refresh token may be retried this long after
/// its rotation (the phone did not receive the answer).
pub const REFRESH_GRACE: i64 = 60;
/// Accepted gap between the phone's timestamp and the server's clock.
pub const PROOF_WINDOW: i64 = 120;
/// A nonce is remembered longer than any timestamp it could be accepted with.
pub const NONCE_TTL: i64 = 2 * PROOF_WINDOW + 60;
const DAY: i64 = 24 * 3600;
/// Access tokens kept per family (the newest; older ones answer a plain 401).
pub const MAX_ACCESS_PER_FAMILY: i64 = 3;
/// Spent refresh tokens kept per family for reuse detection (the newest; a phone that
/// renews every 15 minutes while open spends far fewer in a day). Bounds the rows a
/// renewal loop can leave behind.
pub const MAX_SPENT_PER_FAMILY: i64 = 100;

const REAUTH: ApiError = ApiError::Auth("reauth_required");

pub struct Issued {
    pub access_token: String,
    pub expires_at: i64,
    pub refresh_token: String,
    pub idle_days: i64,
}

fn idle_days(c: &Connection, account: &str) -> ApiResult<i64> {
    Ok(c.query_row("SELECT phone_idle_days FROM accounts WHERE id = ?1", [account], |r| r.get(0))?)
}

/// A short access token for a phone of `family` (only its hash is stored).
fn issue_access(c: &Connection, account: &str, device: &str, family: &str, now: i64) -> ApiResult<(String, i64)> {
    let (token, hash) = crypto::new_token();
    let expires_at = now + ACCESS_TTL;
    c.execute(
        "INSERT INTO sessions (token_hash, account_id, device_id, scope, created_at, expires_at, absolute_expires_at, family_id)
         VALUES (?1, ?2, ?3, 'sync_read', ?4, ?5, ?5, ?6)",
        params![hash.as_slice(), account, device, now, expires_at, family],
    )?;
    c.execute(
        "DELETE FROM sessions WHERE family_id = ?1 AND token_hash NOT IN
           (SELECT token_hash FROM sessions WHERE family_id = ?1 ORDER BY created_at DESC, rowid DESC LIMIT ?2)",
        params![family, MAX_ACCESS_PER_FAMILY],
    )?;
    Ok((token, expires_at))
}

/// The new live refresh token of `family` (only its hash is stored).
fn issue_refresh(c: &Connection, family: &str, now: i64) -> ApiResult<String> {
    let (token, hash) = crypto::new_refresh_token();
    c.execute(
        "INSERT INTO refresh_tokens (token_hash, family_id, issued_at) VALUES (?1, ?2, ?3)",
        params![hash.as_slice(), family, now],
    )?;
    c.execute(
        "DELETE FROM refresh_tokens WHERE family_id = ?1 AND used_at IS NOT NULL AND token_hash NOT IN
           (SELECT token_hash FROM refresh_tokens WHERE family_id = ?1 AND used_at IS NOT NULL
            ORDER BY used_at DESC, rowid DESC LIMIT ?2)",
        params![family, MAX_SPENT_PER_FAMILY],
    )?;
    Ok(token)
}

/// At the claim of a phone that offered a proof key: its family, first refresh token and
/// first access token.
pub fn start_family(c: &Connection, account: &str, device: &str, now: i64) -> ApiResult<Issued> {
    let family = crypto::new_id();
    c.execute(
        "INSERT INTO refresh_families (id, account_id, device_id, created_at, last_used_at, rotated_at)
         VALUES (?1, ?2, ?3, ?4, ?4, ?4)",
        params![family, account, device, now],
    )?;
    let refresh_token = issue_refresh(c, &family, now)?;
    let (access_token, expires_at) = issue_access(c, account, device, &family, now)?;
    Ok(Issued { access_token, expires_at, refresh_token, idle_days: idle_days(c, account)? })
}

/// Ends a family: no live refresh token remains and its access tokens stop at once.
fn end_family(c: &Connection, family: &str, reason: &str, now: i64) -> ApiResult<()> {
    c.execute(
        "UPDATE refresh_families SET revoked_at = ?1, revoked_reason = ?2 WHERE id = ?3 AND revoked_at IS NULL",
        params![now, reason, family],
    )?;
    c.execute("UPDATE refresh_tokens SET used_at = ?1 WHERE family_id = ?2 AND used_at IS NULL", params![now, family])?;
    c.execute("DELETE FROM sessions WHERE family_id = ?1", [family])?;
    Ok(())
}

/// The phone signs out (it forgets its keys): the family of its access token ends with it.
pub fn end_family_of_access(c: &Connection, access_hash: &[u8; 32], now: i64) -> ApiResult<()> {
    let family: Option<String> = c
        .query_row("SELECT family_id FROM sessions WHERE token_hash = ?1", [access_hash.as_slice()], |r| r.get(0))
        .optional()?
        .flatten();
    if let Some(f) = family {
        end_family(c, &f, "logout", now)?;
    }
    Ok(())
}

struct Found {
    family: String,
    used_at: Option<i64>,
    account: String,
    device: String,
    device_name: String,
    proof: Option<Vec<u8>>,
    device_revoked: bool,
    family_revoked: bool,
    last_used_at: i64,
    rotated_at: i64,
    prev_hash: Option<Vec<u8>>,
    idle_days: i64,
}

fn find(c: &Connection, hash: &[u8; 32]) -> ApiResult<Option<Found>> {
    Ok(c.query_row(
        "SELECT f.id, t.used_at, f.account_id, d.id, d.name, d.proof_pubkey, d.revoked_at, f.revoked_at,
                f.last_used_at, f.rotated_at, f.prev_hash, a.phone_idle_days
         FROM refresh_tokens t
         JOIN refresh_families f ON f.id = t.family_id
         JOIN devices d ON d.id = f.device_id
         JOIN accounts a ON a.id = f.account_id
         WHERE t.token_hash = ?1",
        [hash.as_slice()],
        |r| {
            Ok(Found {
                family: r.get(0)?,
                used_at: r.get(1)?,
                account: r.get(2)?,
                device: r.get(3)?,
                device_name: r.get(4)?,
                proof: r.get(5)?,
                device_revoked: r.get::<_, Option<i64>>(6)?.is_some(),
                family_revoked: r.get::<_, Option<i64>>(7)?.is_some(),
                last_used_at: r.get(8)?,
                rotated_at: r.get(9)?,
                prev_hash: r.get(10)?,
                idle_days: r.get(11)?,
            })
        },
    )
    .optional()?)
}

/// New refresh and access tokens for a family whose presented token was just spent.
fn rotate(c: &Connection, f: &Found, now: i64) -> ApiResult<RefreshRes> {
    let refresh_token = issue_refresh(c, &f.family, now)?;
    let (access_token, expires_at) = issue_access(c, &f.account, &f.device, &f.family, now)?;
    c.execute("UPDATE devices SET last_seen_at = ?1 WHERE id = ?2", params![now, f.device])?;
    Ok(RefreshRes { access_token, expires_at, refresh_token, idle_days: f.idle_days, idle_expires_at: now + f.idle_days * DAY })
}

/// `POST /v1/session/refresh`: public (the access token may be long gone), limited per
/// address like the other public routes.
pub async fn refresh(State(st): State<AppState>, ApiJson(req): ApiJson<RefreshReq>) -> ApiResult<Json<RefreshRes>> {
    if !crypto::is_refresh_token(&req.refresh_token) {
        return Err(REAUTH);
    }
    let nonce: [u8; 16] = crypto::unb64(&req.nonce).and_then(|v| v.try_into().ok()).ok_or(ApiError::BadRequest("invalid_proof"))?;
    let sig = crypto::unb64(&req.signature).filter(|s| s.len() == 64).ok_or(ApiError::BadRequest("invalid_proof"))?;
    let now = st.clock.now();
    // Stateless, before any lookup: says nothing about the token.
    if req.ts < 0 || (req.ts - now).abs() > PROOF_WINDOW {
        return Err(ApiError::Auth("clock_skew"));
    }
    let hash = crypto::sha256(req.refresh_token.as_bytes());
    let msg = crypto::refresh_message(&st.cfg.public_url, &hash, req.ts as u64, &nonce);
    let (result, push) = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let Some(f) = find(&tx, &hash)? else { return Ok((Err(REAUTH), None)) };
            // The proof first: without the phone's key nothing happens, not even a
            // revocation (a stolen token alone cannot be used to cut the phone off).
            let key = f.proof.as_deref().and_then(crypto::parse_proof_key);
            if !key.is_some_and(|k| crypto::verify_proof(&k, &msg, &sig)) {
                return Ok((Err(REAUTH), None));
            }
            // Single use of the nonce: a replayed request changes nothing.
            let fresh = tx.execute(
                "INSERT OR IGNORE INTO proof_nonces (nonce, expires_at) VALUES (?1, ?2)",
                params![nonce.as_slice(), now + NONCE_TTL],
            )? == 1;
            if !fresh {
                return Ok((Err(REAUTH), None));
            }
            let mut push = None;
            let outcome = if f.device_revoked {
                Err(ApiError::Forbidden("device_revoked"))
            } else if f.family_revoked {
                Err(REAUTH)
            } else if now - f.last_used_at > f.idle_days * DAY {
                end_family(&tx, &f.family, "idle", now)?;
                Err(REAUTH)
            } else if f.used_at.is_none() {
                // The live token: spend it, remember it as the predecessor.
                tx.execute("UPDATE refresh_tokens SET used_at = ?1 WHERE token_hash = ?2", params![now, hash.as_slice()])?;
                tx.execute(
                    "UPDATE refresh_families SET prev_hash = ?1, rotated_at = ?2, last_used_at = ?2 WHERE id = ?3",
                    params![hash.as_slice(), now, f.family],
                )?;
                Ok(rotate(&tx, &f, now)?)
            } else if now - f.rotated_at <= REFRESH_GRACE && f.prev_hash.as_deref().is_some_and(|p| crypto::ct_eq(p, &hash)) {
                // The answer was lost and the phone retries: the unseen live token is
                // spent (presenting it later is a reuse) and a new one replaces it. The
                // grace window does not move.
                tx.execute("UPDATE refresh_tokens SET used_at = ?1 WHERE family_id = ?2 AND used_at IS NULL", params![now, f.family])?;
                tx.execute("UPDATE refresh_families SET last_used_at = ?1 WHERE id = ?2", params![now, f.family])?;
                Ok(rotate(&tx, &f, now)?)
            } else {
                // A spent token, signed by the phone's key: someone else holds a copy of
                // the session. The whole family ends and the account is told.
                end_family(&tx, &f.family, "reuse", now)?;
                let payload = serde_json::json!({ "device_id": f.device, "device_name": f.device_name });
                push = Some((f.account.clone(), social::notify(&tx, &f.account, "device_reuse", payload, now)?));
                Err(REAUTH)
            };
            tx.commit()?;
            Ok((outcome, push))
        })
        .await?;
    if let Some(p) = push {
        social::push_all(&st, vec![p]);
    }
    result.map(Json)
}

/// `GET /v1/version`: tells a TekConnect server from any other web server, for the
/// desktop's connection test. No account, nothing secret.
pub async fn version() -> Json<VersionRes> {
    Json(VersionRes { service: "tekconnect".into(), version: env!("CARGO_PKG_VERSION").into(), api: 1 })
}
