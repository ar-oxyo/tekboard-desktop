//! TekSpace invitations to contacts who are not connected: kept in TekBoard's database
//! (`space_invites`) and handed over when that contact's device comes back, while the
//! inviter is still in the space.
//!
//! - Only to a paired contact (trusted, not blocked); delivery goes through `Service::send`,
//!   which only reaches a paired device over pinned mutual TLS. Nothing reaches anyone else.
//! - An invitation carries names and the host's public fingerprint, never a secret: no key,
//!   no address, no code. Names are cleaned and moderated here.
//! - It ends when the inviter leaves the space (`clear`), after `TTL`, and at start: a space
//!   lives in the window of the TekBoard that hosts it, it never survives a restart.

use super::{lock, store, Service};
use crate::error::{AppError, Result};
use rusqlite::{params, Connection};
use serde::Deserialize;
use serde_json::{json, Value};

/// An invitation waits at most this long (seconds).
pub const TTL: i64 = 12 * 3600;
/// At most this many waiting invitations per space, and in all.
const PER_SPACE: i64 = 40;
const TOTAL: i64 = 200;

#[derive(Debug, Clone, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct SpaceInvite {
    pub to: String,
    pub space: String,
    pub name: String,
    pub host_nick: String,
    pub host: String,
    #[serde(default)]
    pub v: u32,
}

fn clean(s: &str, max: usize) -> String {
    s.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().chars().take(max).collect()
}

impl SpaceInvite {
    /// Checked and cleaned before it is sent or kept.
    pub fn cleaned(&self) -> Result<SpaceInvite> {
        let space = self.space.trim();
        if space.is_empty() || space.len() > 64 || !space.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_') {
            return Err(AppError::new("invalid", "Espace TekSpace invalide"));
        }
        if !super::identity::is_fingerprint(&self.to) || !super::identity::is_fingerprint(&self.host) {
            return Err(AppError::new("invalid", "Appareil inconnu"));
        }
        let name = clean(&self.name, 60);
        let host_nick = clean(&self.host_nick, 24);
        if let Some(cat) = crate::moderation::refused(&name).or_else(|| crate::moderation::refused(&host_nick)) {
            return Err(AppError::new("refused_text", format!("Le nom de l'espace est refusé ({cat}).")));
        }
        Ok(SpaceInvite { to: self.to.clone(), space: space.to_string(), name, host_nick, host: self.host.clone(), v: self.v.min(1000) })
    }

    /// The message the contact receives (the same now or later; `at` in ms says when it was written).
    pub fn message(&self, at_ms: i64) -> Value {
        json!({"t": "space.invite", "space": self.space, "name": self.name, "hostNick": self.host_nick, "host": self.host, "v": self.v, "at": at_ms})
    }
}

/// Keeps an invitation for later (replaces the one already waiting for that contact and space).
pub fn queue(conn: &Connection, inv: &SpaceInvite, now: i64) -> Result<()> {
    purge(conn, now)?;
    let here: i64 = conn.query_row("SELECT COUNT(*) FROM space_invites WHERE space = ?1 AND to_fp != ?2", params![inv.space, inv.to], |r| r.get(0))?;
    // The one this replaces is not counted.
    let all: i64 = conn.query_row("SELECT COUNT(*) FROM space_invites WHERE NOT (to_fp = ?1 AND space = ?2)", params![inv.to, inv.space], |r| r.get(0))?;
    if here >= PER_SPACE || all >= TOTAL {
        return Err(AppError::new("too_many", "Trop d'invitations en attente"));
    }
    conn.execute(
        "INSERT INTO space_invites (to_fp, space, name, host_nick, host_fp, v, created_at, expires_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(to_fp, space) DO UPDATE SET name = ?3, host_nick = ?4, host_fp = ?5, v = ?6, created_at = ?7, expires_at = ?8",
        params![inv.to, inv.space, inv.name, inv.host_nick, inv.host, inv.v, now, now + TTL],
    )?;
    Ok(())
}

/// Invitations waiting for `fp`, oldest first, with when they were written (seconds).
pub fn due(conn: &Connection, fp: &str, now: i64) -> Result<Vec<(SpaceInvite, i64)>> {
    let mut st = conn.prepare("SELECT to_fp, space, name, host_nick, host_fp, v, created_at FROM space_invites WHERE to_fp = ?1 AND expires_at > ?2 ORDER BY created_at")?;
    let rows = st.query_map(params![fp, now], |r| Ok((SpaceInvite { to: r.get(0)?, space: r.get(1)?, name: r.get(2)?, host_nick: r.get(3)?, host: r.get(4)?, v: r.get(5)? }, r.get::<_, i64>(6)?)))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn pending(conn: &Connection, space: &str, now: i64) -> Result<Vec<String>> {
    let mut st = conn.prepare("SELECT to_fp FROM space_invites WHERE space = ?1 AND expires_at > ?2 ORDER BY created_at")?;
    let rows = st.query_map(params![space, now], |r| r.get(0))?;
    Ok(rows.collect::<std::result::Result<_, _>>()?)
}

pub fn cancel(conn: &Connection, to: &str, space: &str) -> Result<()> {
    conn.execute("DELETE FROM space_invites WHERE to_fp = ?1 AND space = ?2", params![to, space])?;
    Ok(())
}

/// Everything waiting for one contact (blocked or forgotten).
pub fn drop_for(conn: &Connection, to: &str) -> Result<()> {
    conn.execute("DELETE FROM space_invites WHERE to_fp = ?1", [to])?;
    Ok(())
}

pub fn clear(conn: &Connection, space: &str) -> Result<()> {
    conn.execute("DELETE FROM space_invites WHERE space = ?1", [space])?;
    Ok(())
}

/// Drops the expired ones.
pub fn purge(conn: &Connection, now: i64) -> Result<()> {
    conn.execute("DELETE FROM space_invites WHERE expires_at <= ?1", [now])?;
    Ok(())
}

/// At start: no space is open any more, so nothing can still wait.
pub fn reset(conn: &Connection) -> Result<()> {
    conn.execute("DELETE FROM space_invites", [])?;
    Ok(())
}

impl Service {
    /// TekBoard's database, for the invitation commands.
    pub fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        lock(&self.db)
    }

    /// Invites a paired contact: sent now when connected (`"sent"`), otherwise kept until their
    /// device comes back (`"queued"`). Refused for anyone who is not a paired, unblocked contact.
    pub fn invite_space(&self, inv: &SpaceInvite) -> Result<&'static str> {
        let inv = inv.cleaned()?;
        let contact = store::get(&lock(&self.db), &inv.to)?;
        if !contact.is_some_and(|c| c.trusted && !c.blocked) {
            return Err(AppError::new("not_paired", "Tu n'es pas appairé(e) avec cette personne"));
        }
        let now = super::now();
        if self.online(&inv.to) && self.send(&inv.to, inv.message(now * 1000)).is_ok() {
            cancel(&lock(&self.db), &inv.to, &inv.space)?;
            return Ok("sent");
        }
        queue(&lock(&self.db), &inv, now)?;
        Ok("queued")
    }

    /// A paired device just connected: hands it the invitations kept for it. One that cannot be
    /// sent stays for the next time.
    pub(super) fn deliver_invites(&self, fp: &str) {
        let now = super::now();
        let list = match due(&lock(&self.db), fp, now) {
            Ok(l) => l,
            Err(_) => return,
        };
        for (inv, at) in list {
            if self.send(fp, inv.message(at * 1000)).is_ok() {
                let _ = cancel(&lock(&self.db), fp, &inv.space);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inv(to: &str, space: &str) -> SpaceInvite {
        SpaceInvite { to: to.into(), space: space.into(), name: "Campus\u{7} de Léa".into(), host_nick: "Léa".into(), host: "b".repeat(64), v: 2 }
    }

    #[test]
    fn an_invitation_is_cleaned_and_never_carries_more_than_names() {
        let a = "a".repeat(64);
        let c = inv(&a, "abcd1234-lz9").cleaned().unwrap();
        assert_eq!(c.name, "Campus  de Léa");
        let m = c.message(5000);
        let keys: Vec<&str> = m.as_object().unwrap().keys().map(|k| k.as_str()).collect();
        assert_eq!(keys.len(), 7, "{keys:?}");
        for k in ["t", "space", "name", "hostNick", "host", "v", "at"] {
            assert!(keys.contains(&k), "{k}");
        }
        assert!(inv(&a, "../etc").cleaned().is_err());
        assert!(inv("not-a-fingerprint", "s1").cleaned().is_err());
        assert!(SpaceInvite { name: "je vais te tuer".into(), ..inv(&a, "s1") }.cleaned().is_err());
    }

    #[test]
    fn invitations_wait_expire_and_end_with_the_space() {
        let conn = crate::db::open_in_memory().unwrap();
        let (a, b) = ("a".repeat(64), "c".repeat(64));
        queue(&conn, &inv(&a, "s1"), 100).unwrap();
        queue(&conn, &inv(&a, "s1"), 120).unwrap();
        queue(&conn, &inv(&b, "s1"), 130).unwrap();
        queue(&conn, &inv(&a, "s2"), 140).unwrap();
        let mine = due(&conn, &a, 150).unwrap();
        assert_eq!(mine.iter().map(|(i, at)| (i.space.as_str(), *at)).collect::<Vec<_>>(), vec![("s1", 120), ("s2", 140)], "one per space, the latest");
        assert_eq!(pending(&conn, "s1", 150).unwrap(), vec![a.clone(), b.clone()]);
        cancel(&conn, &b, "s1").unwrap();
        assert_eq!(pending(&conn, "s1", 150).unwrap(), vec![a.clone()]);
        clear(&conn, "s1").unwrap();
        assert!(pending(&conn, "s1", 150).unwrap().is_empty());
        assert!(due(&conn, &a, 140 + TTL).unwrap().is_empty(), "expired");
        queue(&conn, &inv(&b, "s2"), 150).unwrap();
        drop_for(&conn, &a).unwrap();
        assert!(due(&conn, &a, 150).unwrap().is_empty(), "a blocked or forgotten contact keeps nothing waiting");
        assert_eq!(due(&conn, &b, 150).unwrap().len(), 1);
        reset(&conn).unwrap();
        assert!(due(&conn, &a, 150).unwrap().is_empty());
    }

    #[test]
    fn the_number_waiting_is_bounded() {
        let conn = crate::db::open_in_memory().unwrap();
        for i in 0..PER_SPACE {
            queue(&conn, &inv(&format!("{:064x}", i + 1), "s1"), 10).unwrap();
        }
        assert!(queue(&conn, &inv(&format!("{:064x}", 999), "s1"), 10).is_err());
        // Replacing one already there is fine.
        queue(&conn, &inv(&format!("{:064x}", 1), "s1"), 11).unwrap();
    }
}
