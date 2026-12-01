//! Sealed messages (TKM1) and the mailbox of each desktop. The server stores one opaque
//! envelope per recipient device and never sees the content or the kind of a message; it
//! checks who may write to whom, the envelope header against the request, and the sizes.
//! Neither a body nor a `msg_id` is ever logged.

use axum::extract::State;
use axum::http::{StatusCode, Uri};
use axum::Json;
use rusqlite::{params, OptionalExtension};
use serde_json::json;

use crate::api::{AckReq, MailItemRes, MailboxRes, SendReq, SendRes};
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, ApiJson, Full};
use crate::{crypto, social, AppState};

/// Largest `POST /v1/messages` body.
pub const MAX_SEND_BODY: usize = 128 * 1024;
/// Largest sealed item, decoded.
pub const MAX_ITEM: usize = 12 * 1024;
/// Recipient devices per message.
pub const MAX_ITEMS: usize = 8;
/// Items waiting in one device's mailbox.
pub const MAX_PENDING: i64 = 1000;
/// An item not fetched and acknowledged within this time is dropped.
pub const MAILBOX_TTL: i64 = 14 * 24 * 3600;
/// Items per `GET /v1/mailbox`.
pub const MAX_PAGE: i64 = 100;

/// TKM1 header: magic (4) ‖ suite (2) ‖ sender device (16) ‖ sender epoch (8) ‖ recipient
/// device (16) ‖ recipient epoch (8) ‖ msg_id (16), then `enc` (65) and the ciphertext.
pub const TKM1_MAGIC: &[u8; 4] = b"TKM1";
pub const TKM1_HEADER: usize = 70;
const TKM1_MIN: usize = TKM1_HEADER + 65 + 16;

/// The envelope says what the request says: suite 1, sent by the session's device, to
/// this device at this epoch, with this message id.
pub fn envelope_matches(body: &[u8], from_device: &[u8; 16], to_device: &[u8; 16], epoch: u64, msg_id: &[u8; 16]) -> bool {
    body.len() >= TKM1_MIN
        && &body[..4] == TKM1_MAGIC
        && body[4..6] == 1u16.to_be_bytes()
        && &body[6..22] == from_device
        && &body[30..46] == to_device
        && body[46..54] == epoch.to_be_bytes()
        && &body[54..70] == msg_id
}

fn id16(s: &str) -> Option<[u8; 16]> {
    crypto::is_id(s).then(|| hex::decode(s).ok()?.try_into().ok()).flatten()
}

/// `POST /v1/messages`: 201 (stored), 200 (this `msg_id` was already stored), 404 (`to` is
/// not a friend, or a block stands), 400 `invalid_device` (not an active desktop of `to`
/// nor another of mine, a phone, the session's own device, or no message key), 409
/// `stale_key{device}`, 429 `mailbox_full` or `rate_limited`, 413 `too_large`.
pub async fn send(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<SendReq>) -> ApiResult<(StatusCode, Json<SendRes>)> {
    if !st.limits.msg.check(&s.account_id) {
        return Err(ApiError::TooManyRequests);
    }
    check_id(&req.to)?;
    let msg_id = id16(&req.msg_id).ok_or(ApiError::BadRequest("invalid_body"))?;
    if req.items.is_empty() || req.items.len() > MAX_ITEMS {
        return Err(ApiError::BadRequest("invalid_body"));
    }
    let from_device = id16(&s.device_id).ok_or(ApiError::Unauthorized)?;
    let mut items = Vec::with_capacity(req.items.len());
    for it in req.items {
        let device = id16(&it.device).ok_or(ApiError::BadRequest("invalid_device"))?;
        if items.iter().any(|(d, _, _): &(String, u64, Vec<u8>)| *d == it.device) {
            return Err(ApiError::BadRequest("invalid_device"));
        }
        let body = crypto::unb64(&it.body).ok_or(ApiError::BadRequest("invalid_body"))?;
        if body.len() > MAX_ITEM {
            return Err(ApiError::TooLarge("too_large"));
        }
        if !envelope_matches(&body, &from_device, &device, it.epoch, &msg_id) {
            return Err(ApiError::BadRequest("invalid_envelope"));
        }
        items.push((it.device, it.epoch, body));
    }
    let now = st.clock.now();
    let (me, my_device, to, msg_id_hex) = (s.account_id.clone(), s.device_id.clone(), req.to, req.msg_id);
    let (created, pushes, notification) = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            if !social::visible_friend(&tx, &me, &to)? {
                return Err(ApiError::NotFound);
            }
            let dup = tx
                .query_row("SELECT 1 FROM mailbox WHERE from_account = ?1 AND msg_id = ?2 LIMIT 1", [&me, &msg_id_hex], |_| Ok(()))
                .optional()?
                .is_some();
            if dup {
                return Ok((false, vec![], None));
            }
            let mut pushes = Vec::new();
            for (device, epoch, body) in items {
                let owner: Option<String> = tx
                    .query_row(
                        "SELECT account_id FROM devices WHERE id = ?1 AND kind = 'desktop' AND revoked_at IS NULL",
                        [&device],
                        |r| r.get(0),
                    )
                    .optional()?;
                let to_account = match owner {
                    Some(a) if a == to => a,
                    Some(a) if a == me && device != my_device => a,
                    _ => return Err(ApiError::BadRequest("invalid_device")),
                };
                let current: Option<i64> =
                    tx.query_row("SELECT MAX(epoch) FROM msg_keys WHERE device_id = ?1", [&device], |r| r.get(0))?;
                let Some(current) = current else { return Err(ApiError::BadRequest("invalid_device")) };
                if current != epoch as i64 {
                    return Err(ApiError::StaleKey(device));
                }
                let pending: i64 = tx.query_row("SELECT COUNT(*) FROM mailbox WHERE to_device = ?1", [&device], |r| r.get(0))?;
                if pending >= MAX_PENDING {
                    return Err(ApiError::Limited("mailbox_full"));
                }
                let n = tx.execute(
                    "INSERT OR IGNORE INTO mailbox (to_device, to_account, from_account, from_device, msg_id, body, created_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                    params![device, to_account, me, my_device, msg_id_hex, body, now, now + MAILBOX_TTL],
                )?;
                if n > 0 {
                    pushes.push((to_account, device, tx.last_insert_rowid()));
                }
            }
            let notification = social::notify_message(&tx, &to, &me, now)?.map(|m| (to.clone(), m));
            tx.commit()?;
            Ok((true, pushes, notification))
        })
        .await?;
    for (account, device, seq) in pushes {
        st.presence.send_device(&account, &device, &json!({ "type": "mail", "seq": seq }).to_string());
    }
    social::push_all(&st, notification.into_iter().collect());
    let code = if created { StatusCode::CREATED } else { StatusCode::OK };
    Ok((code, Json(SendRes { msg_id: hex::encode(msg_id), created })))
}

/// `after` and `limit` from the query string; anything else is a 400.
fn page(uri: &Uri) -> ApiResult<(i64, i64)> {
    let (mut after, mut limit) = (0i64, MAX_PAGE);
    for pair in uri.query().unwrap_or("").split('&').filter(|p| !p.is_empty()) {
        let (k, v) = pair.split_once('=').ok_or(ApiError::BadRequest("invalid_query"))?;
        let n = v.parse::<i64>().map_err(|_| ApiError::BadRequest("invalid_query"))?;
        match k {
            "after" if n >= 0 => after = n,
            "limit" if (1..=MAX_PAGE).contains(&n) => limit = n,
            _ => return Err(ApiError::BadRequest("invalid_query")),
        }
    }
    Ok((after, limit))
}

/// `GET /v1/mailbox?after=&limit=`: the mailbox of the session's device only, oldest
/// first, without the items of an account blocked either way.
pub async fn mailbox(State(st): State<AppState>, Full(s): Full, uri: Uri) -> ApiResult<Json<MailboxRes>> {
    let (after, limit) = page(&uri)?;
    let res = st
        .db
        .call(move |c| {
            let mut q = c.prepare(
                "SELECT m.seq, m.from_account, m.from_device, m.msg_id, m.body, m.created_at FROM mailbox m
                 WHERE m.to_device = ?1 AND m.to_account = ?2 AND m.seq > ?3
                   AND NOT EXISTS (SELECT 1 FROM blocks k WHERE (k.blocker = ?2 AND k.blocked = m.from_account)
                                                         OR (k.blocker = m.from_account AND k.blocked = ?2))
                 ORDER BY m.seq LIMIT ?4",
            )?;
            let mut items = q
                .query_map(params![s.device_id, s.account_id, after, limit + 1], |r| {
                    Ok(MailItemRes {
                        seq: r.get(0)?,
                        from: r.get(1)?,
                        from_device: r.get(2)?,
                        msg_id: r.get(3)?,
                        body: crypto::b64(&r.get::<_, Vec<u8>>(4)?),
                        created_at: r.get(5)?,
                    })
                })?
                .collect::<Result<Vec<_>, _>>()?;
            let more = items.len() as i64 > limit;
            items.truncate(limit as usize);
            Ok(MailboxRes { items, more })
        })
        .await?;
    Ok(Json(res))
}

/// `POST /v1/mailbox/ack {upto}`: drops the session device's items up to `upto`, and
/// nothing of any other device.
pub async fn ack(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<AckReq>) -> ApiResult<StatusCode> {
    if req.upto < 0 {
        return Err(ApiError::BadRequest("invalid_body"));
    }
    st.db
        .call(move |c| {
            c.execute(
                "DELETE FROM mailbox WHERE to_device = ?1 AND to_account = ?2 AND seq <= ?3",
                params![s.device_id, s.account_id, req.upto],
            )?;
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn envelope(from: [u8; 16], to: [u8; 16], epoch: u64, id: [u8; 16]) -> Vec<u8> {
        let mut b = TKM1_MAGIC.to_vec();
        b.extend_from_slice(&1u16.to_be_bytes());
        b.extend_from_slice(&from);
        b.extend_from_slice(&7u64.to_be_bytes());
        b.extend_from_slice(&to);
        b.extend_from_slice(&epoch.to_be_bytes());
        b.extend_from_slice(&id);
        b.extend_from_slice(&[4u8; 65]);
        b.extend_from_slice(&[9u8; 256 + 16]);
        b
    }

    #[test]
    fn the_envelope_must_match_the_request() {
        let (f, t, id) = ([1; 16], [2; 16], [3; 16]);
        let e = envelope(f, t, 5, id);
        assert!(envelope_matches(&e, &f, &t, 5, &id));
        assert!(!envelope_matches(&e, &t, &t, 5, &id), "another sender device");
        assert!(!envelope_matches(&e, &f, &f, 5, &id), "another recipient");
        assert!(!envelope_matches(&e, &f, &t, 4, &id), "another epoch");
        assert!(!envelope_matches(&e, &f, &t, 5, &[0; 16]), "another msg_id");
        assert!(!envelope_matches(&e[..TKM1_MIN - 1], &f, &t, 5, &id), "truncated");
        let mut suite = e.clone();
        suite[5] = 2;
        assert!(!envelope_matches(&suite, &f, &t, 5, &id));
    }

    #[test]
    fn page_parameters() {
        let p = |q: &str| page(&format!("/v1/mailbox{q}").parse::<Uri>().unwrap());
        assert_eq!(p("").unwrap(), (0, MAX_PAGE));
        assert_eq!(p("?after=12&limit=5").unwrap(), (12, 5));
        assert!(p("?limit=101").is_err());
        assert!(p("?after=-1").is_err());
        assert!(p("?other=1").is_err());
    }
}
