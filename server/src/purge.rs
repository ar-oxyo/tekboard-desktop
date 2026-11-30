//! Periodic clean-up: nothing outlives its purpose.

use rusqlite::{params, Connection};

pub const NOTIFICATION_RETENTION: i64 = 30 * 24 * 3600;
pub const DEAD_INVITE_RETENTION: i64 = 30 * 24 * 3600;
pub const REVOKED_PHONE_RETENTION: i64 = 30 * 24 * 3600;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Purged {
    pub challenges: usize,
    pub pairings: usize,
    pub sessions: usize,
    pub notifications: usize,
    pub invites: usize,
    pub devices: usize,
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
    p.sessions = tx.execute("DELETE FROM sessions WHERE expires_at <= ?1 OR absolute_expires_at <= ?1", [now])?;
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
    tx.commit()?;
    Ok(p)
}
