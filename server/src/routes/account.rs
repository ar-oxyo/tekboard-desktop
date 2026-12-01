//! Account, devices and complete deletion.

use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::Json;
use rusqlite::params;

use crate::api::{DeviceRes, MeRes, PatchDeviceReq, PatchMeReq, ProfileReq, WrappedKeyReq};
use crate::crypto;
use crate::error::{ApiError, ApiResult};
use crate::extract::{check_id, AnySession, ApiJson, Full};
use crate::{guard, social, AppState};

/// Largest wrapped data key accepted (an ephemeral P-256 key, a nonce, K and a tag fit easily).
pub const MAX_WRAPPED_KEY: usize = 512;

pub fn decode_wrapped_key(s: &str) -> ApiResult<Vec<u8>> {
    crypto::unb64(s)
        .filter(|k| (32..=MAX_WRAPPED_KEY).contains(&k.len()))
        .ok_or(ApiError::BadRequest("invalid_wrapped_key"))
}

pub async fn me(State(st): State<AppState>, AnySession(s): AnySession) -> ApiResult<Json<MeRes>> {
    let acc = s.account_id.clone();
    let ((display_name, fingerprint), has_recovery, phone_idle_days) = st
        .db
        .call(move |c| {
            let card = social::card(c, &acc)?;
            let (rec, idle): (Option<Vec<u8>>, i64) =
                c.query_row("SELECT recovery_pubkey, phone_idle_days FROM accounts WHERE id = ?1", [&acc], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok((card, rec.is_some(), idle))
        })
        .await?;
    let scopes = s.scopes();
    Ok(Json(MeRes {
        account_id: s.account_id,
        display_name,
        fingerprint,
        device_id: s.device_id,
        scope: s.scope.as_str().into(),
        scopes,
        has_recovery,
        phone_idle_days,
    }))
}

/// Phone inactivity limits the account may choose, in days.
pub const PHONE_IDLE_CHOICES: [i64; 3] = [30, 90, 180];

/// Display name and/or the phones' inactivity limit (applies at once to every phone).
/// A new name reaches the friends as a `profile` message.
pub async fn patch_me(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<PatchMeReq>) -> ApiResult<StatusCode> {
    let name = req.display_name.as_deref().map(guard::clean_name).transpose()?;
    let idle = req.phone_idle_days;
    if idle.is_some_and(|d| !PHONE_IDLE_CHOICES.contains(&d)) {
        return Err(ApiError::BadRequest("invalid_idle_days"));
    }
    if name.is_none() && idle.is_none() {
        return Err(ApiError::BadRequest("invalid_body"));
    }
    let renamed = name.is_some();
    let now = st.clock.now();
    let acc = s.account_id.clone();
    let msg = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            if let Some(name) = name {
                tx.execute("UPDATE accounts SET display_name = ?1 WHERE id = ?2", params![name, acc])?;
            }
            if let Some(days) = idle {
                tx.execute("UPDATE accounts SET phone_idle_days = ?1 WHERE id = ?2", params![days, acc])?;
            }
            tx.commit()?;
            if renamed {
                Ok(Some(social::profile_msg(c, &acc, now)?))
            } else {
                Ok(None)
            }
        })
        .await?;
    if let Some(msg) = msg {
        social::broadcast_to_circle(&st, &s.account_id, msg).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Status text: 60 characters at most, and an end date at most 7 days ahead.
pub const MAX_STATUS_TEXT: usize = 60;
pub const MAX_STATUS_SECS: i64 = 7 * 24 * 3600;
pub const MAX_AVATAR: usize = 24;

/// An avatar descriptor: `^([a-z][0-9]{1,2}){1,8}$`, 24 characters at most (`s1h2c3o0p4a1`).
pub fn valid_avatar(s: &str) -> bool {
    let b = s.as_bytes();
    if b.is_empty() || b.len() > MAX_AVATAR {
        return false;
    }
    let (mut i, mut groups) = (0, 0);
    while i < b.len() {
        if !b[i].is_ascii_lowercase() {
            return false;
        }
        i += 1;
        let digits = b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
        if !(1..=2).contains(&digits) {
            return false;
        }
        i += digits;
        groups += 1;
    }
    groups <= 8
}

/// `PUT /v1/me/profile {avatar, status_text, status_until?}`: 204. Null (or an empty
/// status text) clears a field. Friends that are not blocked get `profile` at once; nobody
/// else ever sees it (not in invitations, notifications or `/i/`).
pub async fn put_profile(State(st): State<AppState>, Full(s): Full, ApiJson(req): ApiJson<ProfileReq>) -> ApiResult<StatusCode> {
    let now = st.clock.now();
    let avatar = match req.avatar {
        Some(a) if !valid_avatar(&a) => return Err(ApiError::BadRequest("invalid_avatar")),
        a => a,
    };
    let text = match req.status_text.as_deref() {
        Some(t) => Some(guard::clean_text(t, MAX_STATUS_TEXT, false)?).filter(|t| !t.is_empty()),
        None => None,
    };
    let until = match (&text, req.status_until) {
        (_, None) => None,
        (None, Some(_)) => return Err(ApiError::BadRequest("invalid_until")),
        (Some(_), Some(u)) if u <= now || u > now + MAX_STATUS_SECS => return Err(ApiError::BadRequest("invalid_until")),
        (Some(_), Some(u)) => Some(u),
    };
    let acc = s.account_id.clone();
    let msg = st
        .db
        .call(move |c| {
            c.execute(
                "UPDATE accounts SET avatar = ?1, status_text = ?2, status_until = ?3 WHERE id = ?4",
                params![avatar, text, until, acc],
            )?;
            social::profile_msg(c, &acc, now)
        })
        .await?;
    social::broadcast_to_circle(&st, &s.account_id, msg).await;
    Ok(StatusCode::NO_CONTENT)
}

pub async fn devices(State(st): State<AppState>, Full(s): Full) -> ApiResult<Json<Vec<DeviceRes>>> {
    let list = st
        .db
        .call(move |c| {
            let mut q = c.prepare(
                "SELECT d.id, d.kind, d.name, d.created_at, d.last_seen_at, d.presence_read,
                        f.last_used_at + a.phone_idle_days * 86400
                 FROM devices d JOIN accounts a ON a.id = d.account_id
                 LEFT JOIN refresh_families f ON f.device_id = d.id AND f.revoked_at IS NULL
                 WHERE d.account_id = ?1 AND d.revoked_at IS NULL ORDER BY d.created_at",
            )?;
            let rows = q.query_map([&s.account_id], |r| {
                let id: String = r.get(0)?;
                let until: Option<i64> = r.get(6)?;
                Ok(DeviceRes {
                    persistent: until.is_some(),
                    session_until: until,
                    current: id == s.device_id,
                    id,
                    kind: r.get(1)?,
                    name: r.get(2)?,
                    created_at: r.get(3)?,
                    last_seen_at: r.get(4)?,
                    presence_read: r.get(5)?,
                })
            })?;
            Ok(rows.collect::<Result<Vec<_>, _>>()?)
        })
        .await?;
    Ok(Json(list))
}

/// Revokes another device of the account: its sessions end at once and its wrapped
/// key is erased. The desktop then rotates K (phase B).
pub async fn revoke_device(State(st): State<AppState>, Full(s): Full, Path(id): Path<String>) -> ApiResult<StatusCode> {
    check_id(&id)?;
    if id == s.device_id {
        return Err(ApiError::Conflict("current_device"));
    }
    let now = st.clock.now();
    let (acc, dev) = (s.account_id.clone(), id.clone());
    let keys_gone = st
        .db
        .call(move |c| {
            let tx = c.transaction()?;
            let n = tx.execute(
                "UPDATE devices SET revoked_at = ?1, wrapped_key = NULL WHERE id = ?2 AND account_id = ?3 AND revoked_at IS NULL",
                params![now, dev, acc],
            )?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            tx.execute("DELETE FROM sessions WHERE device_id = ?1", [&dev])?;
            // A revoked desktop receives nothing more: its message keys and its mailbox go now.
            let keys = tx.execute("DELETE FROM msg_keys WHERE device_id = ?1", [&dev])?;
            tx.execute("DELETE FROM mailbox WHERE to_device = ?1", [&dev])?;
            // A phone's refresh family ends with it: its next refresh says `device_revoked`.
            tx.execute(
                "UPDATE refresh_families SET revoked_at = ?1, revoked_reason = 'device' WHERE device_id = ?2 AND revoked_at IS NULL",
                params![now, dev],
            )?;
            tx.commit()?;
            Ok(keys > 0)
        })
        .await?;
    st.rooms.kick_account(&s.account_id, Some(&id));
    if st.presence.kick(&s.account_id, Some(&id), None) {
        social::broadcast_presence(&st, &s.account_id).await;
    }
    if keys_gone {
        social::broadcast_to_circle(&st, &s.account_id, social::keys_msg(&s.account_id)).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Turns friends' presence on or off for a phone (`presence_read`). Off by default; the
/// change applies to its live session at once.
pub async fn patch_device(
    State(st): State<AppState>,
    Full(s): Full,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<PatchDeviceReq>,
) -> ApiResult<StatusCode> {
    check_id(&id)?;
    st.db
        .call(move |c| {
            let n = c.execute(
                "UPDATE devices SET presence_read = ?1 WHERE id = ?2 AND account_id = ?3 AND kind = 'mobile' AND revoked_at IS NULL",
                params![req.presence_read, id, s.account_id],
            )?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Replaces another device's wrapped data key (after a rotation of K): a phone, or a
/// linked desktop.
pub async fn put_wrapped_key(
    State(st): State<AppState>,
    Full(s): Full,
    Path(id): Path<String>,
    ApiJson(req): ApiJson<WrappedKeyReq>,
) -> ApiResult<StatusCode> {
    check_id(&id)?;
    let key = decode_wrapped_key(&req.wrapped_key)?;
    st.db
        .call(move |c| {
            let n = c.execute(
                "UPDATE devices SET wrapped_key = ?1
                 WHERE id = ?2 AND account_id = ?3 AND id <> ?4 AND revoked_at IS NULL",
                params![key, id, s.account_id, s.device_id],
            )?;
            if n == 0 {
                return Err(ApiError::NotFound);
            }
            Ok(())
        })
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Deletes the account and everything attached to it (cascade), then checkpoints the
/// WAL so the rows do not linger in it. Backups follow their own rotation (DEPLOY.md).
pub async fn delete_account(State(st): State<AppState>, Full(s): Full) -> ApiResult<StatusCode> {
    let acc = s.account_id.clone();
    let (friends, rooms) = st
        .db
        .call(move |c| {
            let friends = social::friends_of(c, &acc)?;
            let rooms: Vec<String> = c
                .prepare("SELECT id FROM rooms WHERE owner = ?1")?
                .query_map([&acc], |r| r.get(0))?
                .collect::<Result<_, _>>()?;
            let tx = c.transaction()?;
            // Pending challenges of every key of the account: device keys and recovery key.
            tx.execute(
                "DELETE FROM challenges WHERE pubkey IN
                   (SELECT pubkey FROM devices WHERE account_id = ?1 AND pubkey IS NOT NULL
                    UNION SELECT recovery_pubkey FROM accounts WHERE id = ?1 AND recovery_pubkey IS NOT NULL)",
                [&acc],
            )?;
            tx.execute("DELETE FROM accounts WHERE id = ?1", [&acc])?;
            // Everything of Lot 4 goes by cascade with the account: profile, message keys,
            // mailbox (both ways), shares and their chunks, rooms and memberships.
            // Notifications of other people that name this account (ids are random
            // 32-hex strings, so the match cannot hit anything else).
            tx.execute("DELETE FROM notifications WHERE instr(payload, ?1) > 0", [&acc])?;
            tx.commit()?;
            let _ = c.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()));
            Ok((friends, rooms))
        })
        .await?;
    st.presence.kick(&s.account_id, None, None);
    st.rooms.kick_account(&s.account_id, None);
    for room in rooms {
        st.rooms.kick_room(&room);
    }
    let msg = social::presence_msg(&s.account_id, crate::presence::Status::Offline);
    for f in friends {
        st.presence.send(&f, &msg);
    }
    Ok(StatusCode::NO_CONTENT)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn avatar_descriptors() {
        for ok in ["s1", "s1h2c3o0p4a1", "a12b34c56d78e90f12g34h56", "z9"] {
            assert!(valid_avatar(ok), "{ok}");
        }
        for bad in ["", "s", "1s", "s123", "S1", "s1h", "a1b2c3d4e5f6g7h8i9", "s1 ", "s1-h2", "é1", "a12b34c56d78e90f12g34h56i7"] {
            assert!(!valid_avatar(bad), "{bad}");
        }
    }
}
