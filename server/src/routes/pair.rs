//! Pairing of a phone (Mobile Sync, read-only) or of a second desktop (`full`, with its
//! own Ed25519 key). The server relays opaque values only: it never sees the QR fragment
//! (ephemeral key, secret), K, or the 6-digit code.
//!
//! open → (phone) offer → (desktop) confirm → (phone) claim = consumed. Valid 5 minutes,
//! one offer, one claim.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{params, OptionalExtension};

use crate::api::{
    PairClaimReq, PairClaimRes, PairConfirmReq, PairConfirmRes, PairCreateReq, PairCreateRes, PairKind, PairOfferReq, PairOfferRes,
    PairStateRes,
};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, ApiJson, Full, Scope};
use crate::routes::account::decode_wrapped_key;
use crate::routes::auth::create_session;
use crate::routes::session;
use crate::{guard, AppState};

pub const PAIR_TTL: i64 = 300;
pub const MAX_OPEN_PAIRINGS: i64 = 3;
/// Active devices of one account (desktops and phones together). Each device has its own
/// mailbox quota, so this also bounds what friends can queue for one account.
pub const MAX_DEVICES: i64 = 10;

/// 409 `too_many_devices` when the account already has `MAX_DEVICES` active devices
/// (a confirmed pairing not claimed yet counts: its device exists).
fn check_device_room(c: &rusqlite::Connection, account: &str) -> ApiResult<()> {
    let n: i64 = c.query_row("SELECT COUNT(*) FROM devices WHERE account_id = ?1 AND revoked_at IS NULL", [account], |r| r.get(0))?;
    if n >= MAX_DEVICES {
        return Err(ApiError::Conflict("too_many_devices"));
    }
    Ok(())
}

struct Pairing {
    account_id: String,
    kind: PairKind,
    device_pubkey: Option<Vec<u8>>,
    proof_pubkey: Option<Vec<u8>>,
    expires_at: i64,
    phone_pubkey: Option<Vec<u8>>,
    mac: Option<Vec<u8>>,
    claim_hash: Option<Vec<u8>>,
    device_id: Option<String>,
    consumed_at: Option<i64>,
}

impl Pairing {
    fn load(c: &rusqlite::Connection, id: &str) -> ApiResult<Option<Self>> {
        Ok(c.query_row(
            "SELECT account_id, expires_at, phone_pubkey, mac, claim_hash, device_id, consumed_at, kind, device_pubkey, proof_pubkey
             FROM pairings WHERE id = ?1",
            [id],
            |r| {
                Ok(Self {
                    account_id: r.get(0)?,
                    expires_at: r.get(1)?,
                    phone_pubkey: r.get(2)?,
                    mac: r.get(3)?,
                    claim_hash: r.get(4)?,
                    device_id: r.get(5)?,
                    consumed_at: r.get(6)?,
                    kind: if r.get::<_, String>(7)? == "desktop" { PairKind::Desktop } else { PairKind::Mobile },
                    device_pubkey: r.get(8)?,
                    proof_pubkey: r.get(9)?,
                })
            },
        )
        .optional()?)
    }

    /// Usable for one more step: not consumed and not expired.
    fn live(&self, now: i64) -> ApiResult<()> {
        if self.consumed_at.is_some() || self.expires_at <= now {
            Err(ApiError::Gone)
        } else {
            Ok(())
        }
    }

    fn state(&self) -> &'static str {
        if self.consumed_at.is_some() {
            "consumed"
        } else if self.device_id.is_some() {
            "confirmed"
        } else if self.phone_pubkey.is_some() {
            "offered"
        } else {
            "open"
        }
    }
}

/// Raw uncompressed P-256 point, as WebCrypto exports it.
fn decode_phone_key(s: &str) -> ApiResult<Vec<u8>> {
    crypto::unb64(s)
        .filter(|k| k.len() == 65 && k[0] == 0x04)
        .ok_or(ApiError::BadRequest("invalid_key"))
}

/// Desktop: opens a pairing. `kind` is fixed here, by the user's intent on the desktop:
/// a phone can never answer a desktop pairing and get a `full` token, nor the reverse.
pub async fn create(
    State(st): State<AppState>,
    Full(s): Full,
    ApiJson(req): ApiJson<PairCreateReq>,
) -> ApiResult<(StatusCode, Json<PairCreateRes>)> {
    let kind = req.kind;
    let now = st.clock.now();
    let res = st
        .db
        .call(move |c| {
            let open: i64 = c.query_row(
                "SELECT COUNT(*) FROM pairings WHERE account_id = ?1 AND consumed_at IS NULL AND expires_at > ?2",
                params![s.account_id, now],
                |r| r.get(0),
            )?;
            if open >= MAX_OPEN_PAIRINGS {
                return Err(ApiError::Conflict("too_many_pairings"));
            }
            check_device_room(c, &s.account_id)?;
            let id = crypto::new_id();
            let expires_at = now + PAIR_TTL;
            c.execute(
                "INSERT INTO pairings (id, account_id, created_at, expires_at, kind) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![id, s.account_id, now, expires_at, kind.as_str()],
            )?;
            Ok(PairCreateRes { pair_id: id, kind, expires_at })
        })
        .await?;
    Ok((StatusCode::CREATED, Json(res)))
}

/// Phone → server, unauthenticated: one offer per pairing.
pub async fn offer(State(st): State<AppState>, Path(id): Path<String>, ApiJson(req): ApiJson<PairOfferReq>) -> ApiResult<Json<PairOfferRes>> {
    check_id(&id)?;
    let phone_key = decode_phone_key(&req.phone_pubkey)?;
    let mac = crypto::unb64(&req.mac).filter(|m| m.len() == 32).ok_or(ApiError::BadRequest("invalid_mac"))?;
    let device_key = match req.device_pubkey.as_deref() {
        Some(k) => Some(
            crypto::unb64(k)
                .and_then(|raw| crypto::parse_pubkey(&raw))
                .map(|k| k.to_bytes().to_vec())
                .ok_or(ApiError::BadRequest("invalid_key"))?,
        ),
        None => None,
    };
    // A phone's proof key: a real P-256 point, or nothing (an older page: sliding session).
    let proof_key = match req.proof_pubkey.as_deref() {
        Some(k) => Some(
            crypto::unb64(k)
                .filter(|raw| crypto::parse_proof_key(raw).is_some())
                .ok_or(ApiError::BadRequest("invalid_key"))?,
        ),
        None => None,
    };
    if device_key.is_some() && proof_key.is_some() {
        return Err(ApiError::BadRequest("wrong_kind"));
    }
    let now = st.clock.now();
    let claim = crypto::random_bytes::<32>();
    let claim_hash = crypto::sha256(&claim);
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            let p = Pairing::load(&tx, &id)?.ok_or(ApiError::NotFound)?;
            p.live(now)?;
            if p.phone_pubkey.is_some() {
                return Err(ApiError::Conflict("already_offered"));
            }
            // A desktop answers with its device key; a phone never does.
            if (p.kind == PairKind::Desktop) != device_key.is_some() {
                return Err(ApiError::BadRequest("wrong_kind"));
            }
            // The proof key is accepted with the single offer and never changed afterwards.
            tx.execute(
                "UPDATE pairings SET phone_pubkey = ?1, mac = ?2, claim_hash = ?3, device_pubkey = ?4, proof_pubkey = ?5 WHERE id = ?6",
                params![phone_key, mac, claim_hash.as_slice(), device_key, proof_key, id],
            )?;
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(Json(PairOfferRes { claim: crypto::b64(&claim) }))
}

/// Desktop: sees the offer to check its HMAC and show the 6-digit code.
pub async fn state(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<Json<PairStateRes>> {
    check_id(&id)?;
    let res = st
        .db
        .call(move |c| {
            let p = Pairing::load(c, &id)?.filter(|p| p.account_id == s.account_id).ok_or(ApiError::NotFound)?;
            Ok(PairStateRes {
                state: p.state().into(),
                kind: p.kind,
                phone_pubkey: p.phone_pubkey.as_deref().map(crypto::b64),
                device_pubkey: p.device_pubkey.as_deref().map(crypto::b64),
                mac: p.mac.as_deref().map(crypto::b64),
                device_id: p.device_id.clone(),
                expires_at: p.expires_at,
            })
        })
        .await?;
    Ok(Json(res))
}

/// Desktop: after the user compared the code, creates the phone (or the second desktop)
/// with K wrapped for it.
pub async fn confirm(
    State(st): State<AppState>,
    Full(s): Full,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<PairConfirmReq>,
) -> ApiResult<Json<PairConfirmRes>> {
    check_id(&id)?;
    let wrapped = decode_wrapped_key(&req.wrapped_key)?;
    let name = guard::clean_name(&req.device_name)?;
    let now = st.clock.now();
    let device_id = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let p = Pairing::load(&tx, &id)?.filter(|p| p.account_id == s.account_id).ok_or(ApiError::NotFound)?;
            p.live(now)?;
            let Some(phone_key) = p.phone_pubkey else { return Err(ApiError::Conflict("not_offered")) };
            if p.device_id.is_some() {
                return Err(ApiError::Conflict("already_confirmed"));
            }
            check_device_room(&tx, &s.account_id)?;
            let device_id = crypto::new_id();
            // A phone is known by its P-256 key; a desktop by the Ed25519 key it logs in with.
            let pubkey = match p.kind {
                PairKind::Mobile => phone_key,
                PairKind::Desktop => {
                    let k = p.device_pubkey.ok_or(ApiError::Conflict("not_offered"))?;
                    let used: i64 = tx.query_row(
                        "SELECT (SELECT COUNT(*) FROM devices WHERE pubkey = ?1)
                              + (SELECT COUNT(*) FROM accounts WHERE pubkey = ?1 OR recovery_pubkey = ?1)",
                        [&k],
                        |r| r.get(0),
                    )?;
                    if used > 0 {
                        return Err(ApiError::Conflict("key_in_use"));
                    }
                    k
                }
            };
            let proof = if p.kind == PairKind::Mobile { p.proof_pubkey } else { None };
            tx.execute(
                "INSERT INTO devices (id, account_id, kind, name, pubkey, wrapped_key, created_at, proof_pubkey)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![device_id, s.account_id, p.kind.as_str(), name, pubkey, wrapped, now, proof],
            )?;
            tx.execute("UPDATE pairings SET device_id = ?1 WHERE id = ?2", params![device_id, id])?;
            tx.commit()?;
            Ok(device_id)
        })
        .await?;
    Ok(Json(PairConfirmRes { device_id }))
}

/// Phone or second desktop: 202 while the desktop has not confirmed, then its token
/// once (read-only for a phone, `full` for a desktop).
pub async fn claim(State(st): State<AppState>, Path(id): Path<String>, ApiJson(req): ApiJson<PairClaimReq>) -> ApiResult<Response> {
    check_id(&id)?;
    let claim = crypto::unb64(&req.claim).filter(|c| c.len() == 32).ok_or(ApiError::Forbidden("invalid_claim"))?;
    let now = st.clock.now();
    let origin = st.cfg.public_url.clone();
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            let p = Pairing::load(&tx, &id)?.ok_or(ApiError::NotFound)?;
            let expected = p.claim_hash.as_deref().ok_or(ApiError::Forbidden("invalid_claim"))?;
            if !crypto::ct_eq(&crypto::sha256(&claim), expected) {
                return Err(ApiError::Forbidden("invalid_claim"));
            }
            p.live(now)?;
            let Some(device_id) = p.device_id else {
                return Ok((StatusCode::ACCEPTED, Json(serde_json::json!({ "state": "pending" }))).into_response());
            };
            let row: Option<(Option<Vec<u8>>, Option<Vec<u8>>)> = tx
                .query_row("SELECT wrapped_key, proof_pubkey FROM devices WHERE id = ?1 AND revoked_at IS NULL", [&device_id], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .optional()?;
            let (wrapped, proof) = row.ok_or(ApiError::Gone)?;
            let wrapped = wrapped.ok_or(ApiError::Gone)?;
            let scope = if p.kind == PairKind::Desktop { Scope::Full } else { Scope::SyncRead };
            // A phone bound to its key: short access token and the first refresh token of
            // its family. Without a key (older page): the sliding 30/90-day session.
            let (token, expires_at, refresh_token, idle_days) = if scope == Scope::SyncRead && proof.is_some() {
                let f = session::start_family(&tx, &p.account_id, &device_id, now)?;
                (f.access_token, f.expires_at, Some(f.refresh_token), Some(f.idle_days))
            } else {
                let (token, expires_at) = create_session(&tx, &p.account_id, &device_id, scope, now)?;
                (token, expires_at, None, None)
            };
            tx.execute("UPDATE pairings SET consumed_at = ?1, claim_hash = NULL WHERE id = ?2", params![now, id])?;
            tx.commit()?;
            let res = PairClaimRes {
                token,
                scope: scope.as_str().into(),
                account_id: p.account_id,
                device_id,
                wrapped_key: crypto::b64(&wrapped),
                expires_at,
                refresh_token,
                origin,
                idle_days,
            };
            Ok(Json(res).into_response())
        })
        .await
}

/// Desktop: abandons a pairing; a phone device that was never claimed goes with it.
pub async fn cancel(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    st.db
        .call(move |c| {
            let tx = c.transaction()?;
            let p = Pairing::load(&tx, &id)?.filter(|p| p.account_id == s.account_id).ok_or(ApiError::NotFound)?;
            if p.consumed_at.is_some() {
                return Err(ApiError::Conflict("already_consumed"));
            }
            tx.execute("DELETE FROM pairings WHERE id = ?1", [&id])?;
            if let Some(dev) = p.device_id {
                tx.execute("DELETE FROM devices WHERE id = ?1 AND account_id = ?2", [&dev, &s.account_id])?;
            }
            tx.commit()?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}
