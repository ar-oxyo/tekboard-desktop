//! Periodic clean-up: nothing outlives its purpose.

use rusqlite::{params, Connection};

pub const NOTIFICATION_RETENTION: i64 = 30 * 24 * 3600;
pub const DEAD_INVITE_RETENTION: i64 = 30 * 24 * 3600;
pub const REVOKED_PHONE_RETENTION: i64 = 30 * 24 * 3600;
/// An ended refresh family is kept this long, so its phone is told why (`device_revoked`).
pub const ENDED_FAMILY_RETENTION: i64 = 30 * 24 * 3600;
/// A spent refresh token is kept this long for reuse detection (older, it is refused anyway).
pub const SPENT_REFRESH_RETENTION: i64 = 30 * 24 * 3600;
/// A phone's expired access token is kept a day, to answer `session_expired`.
pub const EXPIRED_ACCESS_RETENTION: i64 = 24 * 3600;

/// A message key stays this long past its `not_after` (late messages still open).
pub const EXPIRED_MSG_KEY_RETENTION: i64 = 15 * 24 * 3600;
/// A share still uploading after this long is abandoned.
pub const ABANDONED_UPLOAD: i64 = 24 * 3600;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub challenges: usize,
    pub pairings: usize,
    pub sessions: usize,
    pub notifications: usize,
    pub invites: usize,
    pub devices: usize,
    pub refresh: usize,
    pub nonces: usize,
    pub mailbox: usize,
    pub msg_keys: usize,
    pub shares: usize,
    pub rooms: usize,
}

pub fn purge(c: &mut Connection, now: i64) -> rusqlite::Result<Purged> {
    let tx = c.transaction()?;
    let mut p = Purged { challenges: tx.execute("DELETE FROM challenges WHERE expires_at <= ?1", [now])?, ..Default::default() };
    // A phone confirmed but never claimed in time: its device goes with the pairing.
    p.devices += tx.execute(
        "DELETE FROM devices WHERE id IN
           (SELECT device_id FROM pairings WHERE consumed_at IS NULL AND expires_at <= ?1 AND device_id IS NOT NULL)",
        [now],
    )?;
    p.pairings = tx.execute("DELETE FROM pairings WHERE expires_at <= ?1", [now])?;
    p.sessions = tx.execute(
        "DELETE FROM sessions WHERE (family_id IS NULL AND (expires_at <= ?1 OR absolute_expires_at <= ?1))
                                 OR (family_id IS NOT NULL AND expires_at <= ?2)",
        params![now, now - EXPIRED_ACCESS_RETENTION],
    )?;
    p.nonces = tx.execute("DELETE FROM proof_nonces WHERE expires_at <= ?1", [now])?;
    // Refresh families: ended long enough ago, or idle past the account's limit (their
    // phone would be told `reauth_required` either way). Tokens and access go by cascade.
    p.refresh = tx.execute(
        "DELETE FROM refresh_families WHERE revoked_at <= ?1
            OR (revoked_at IS NULL AND last_used_at + 86400 *
                (SELECT phone_idle_days FROM accounts WHERE accounts.id = refresh_families.account_id) < ?2)",
        params![now - ENDED_FAMILY_RETENTION, now],
    )?;
    p.refresh += tx.execute(
        "DELETE FROM refresh_tokens WHERE used_at IS NOT NULL AND used_at <= ?1",
        [now - SPENT_REFRESH_RETENTION],
    )?;
    p.notifications = tx.execute("DELETE FROM notifications WHERE created_at <= ?1", [now - NOTIFICATION_RETENTION])?;
    p.invites = tx.execute(
        "DELETE FROM invites WHERE expires_at <= ?1 OR (revoked_at IS NOT NULL AND revoked_at <= ?1)",
        [now - DEAD_INVITE_RETENTION],
    )?;
    // Revoked desktop keys are kept: they must not log in again.
    p.devices += tx.execute(
        "DELETE FROM devices WHERE kind = 'mobile' AND revoked_at IS NOT NULL AND revoked_at <= ?1",
        params![now - REVOKED_PHONE_RETENTION],
    )?;
    // Lot 4. The mailbox: items older than 14 days (`expires_at`), and anything addressed to
    // a revoked desktop (its keys too).
    p.mailbox = tx.execute(
        "DELETE FROM mailbox WHERE expires_at <= ?1 OR to_device IN (SELECT id FROM devices WHERE revoked_at IS NOT NULL)",
        [now],
    )?;
    p.msg_keys = tx.execute(
        "DELETE FROM msg_keys WHERE not_after <= ?1 OR device_id IN (SELECT id FROM devices WHERE revoked_at IS NOT NULL)",
        [now - EXPIRED_MSG_KEY_RETENTION],
    )?;
    // Shares: past their 7 days, or still uploading after 24 hours (chunks by cascade).
    p.shares = tx.execute(
        "DELETE FROM shares WHERE expires_at <= ?1 OR (state = 'uploading' AND created_at <= ?2)",
        params![now, now - ABANDONED_UPLOAD],
    )?;
    p.rooms = tx.execute("DELETE FROM rooms WHERE active_at <= ?1", [now - crate::rooms::IDLE_ROOM_SECS])?;
    tx.commit()?;
    Ok(p)
}
