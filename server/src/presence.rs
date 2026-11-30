//! In-memory presence: open WebSocket connections per account and the status each
//! one announced. Nothing about presence is written to disk.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

pub const MAX_CONNECTIONS_PER_ACCOUNT: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Online,
    Away,
    Busy,
    /// Announced by the client: seen as offline by everyone.
    Invisible,
    Offline,
}

impl Status {
    fn rank(self) -> u8 {
        match self {
            Status::Online => 4,
            Status::Busy => 3,
            Status::Away => 2,
            Status::Invisible | Status::Offline => 0,
        }
    }
    /// What friends see.
    pub fn visible(self) -> Status {
        match self {
            Status::Invisible => Status::Offline,
            s => s,
        }
    }
}

struct Conn {
    tx: mpsc::Sender<String>,
    status: Status,
    device_id: String,
    token_hash: [u8; 32],
}

#[derive(Default)]
pub struct Presence {
    accounts: Mutex<HashMap<String, HashMap<u64, Conn>>>,
    next: AtomicU64,
}

fn effective(conns: Option<&HashMap<u64, Conn>>) -> Status {
    conns
        .and_then(|m| m.values().map(|c| c.status.visible()).max_by_key(|s| s.rank()))
        .filter(|s| s.rank() > 0)
        .unwrap_or(Status::Offline)
}

impl Presence {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, HashMap<u64, Conn>>> {
        self.accounts.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Registers a connection. `None` when the account already has the maximum.
    /// Returns the connection id and whether the visible status changed.
    pub fn register(
        &self,
        account: &str,
        device_id: &str,
        token_hash: [u8; 32],
        tx: mpsc::Sender<String>,
        status: Status,
    ) -> Option<(u64, bool)> {
        let mut map = self.lock();
        let before = effective(map.get(account));
        let conns = map.entry(account.to_string()).or_default();
        if conns.len() >= MAX_CONNECTIONS_PER_ACCOUNT {
            return None;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        conns.insert(id, Conn { tx, status, device_id: device_id.to_string(), token_hash });
        let after = effective(map.get(account));
        Some((id, before != after))
    }

    /// Updates a connection's status; true when the visible status changed.
    pub fn set_status(&self, account: &str, conn: u64, status: Status) -> bool {
        let mut map = self.lock();
        let before = effective(map.get(account));
        if let Some(c) = map.get_mut(account).and_then(|m| m.get_mut(&conn)) {
            c.status = status;
        }
        before != effective(map.get(account))
    }

    /// True when the connection is still registered (not kicked).
    pub fn is_registered(&self, account: &str, conn: u64) -> bool {
        self.lock().get(account).is_some_and(|m| m.contains_key(&conn))
    }

    /// Removes a connection; true when the visible status changed.
    pub fn unregister(&self, account: &str, conn: u64) -> bool {
        let mut map = self.lock();
        let before = effective(map.get(account));
        if let Some(m) = map.get_mut(account) {
            m.remove(&conn);
            if m.is_empty() {
                map.remove(account);
            }
        }
        before != effective(map.get(account))
    }

    /// Drops connections of an account (all, one device, or one session). Their
    /// writer ends when its sender is dropped, which closes the socket.
    /// True when the visible status changed.
    pub fn kick(&self, account: &str, device_id: Option<&str>, token_hash: Option<&[u8; 32]>) -> bool {
        let mut map = self.lock();
        let before = effective(map.get(account));
        if let Some(m) = map.get_mut(account) {
            m.retain(|_, c| {
                let dev = device_id.is_some_and(|d| d == c.device_id);
                let tok = token_hash.is_some_and(|t| t == &c.token_hash);
                let all = device_id.is_none() && token_hash.is_none();
                !(all || dev || tok)
            });
            if m.is_empty() {
                map.remove(account);
            }
        }
        before != effective(map.get(account))
    }

    pub fn status_of(&self, account: &str) -> Status {
        effective(self.lock().get(account))
    }

    /// Best-effort delivery to every open connection of an account.
    pub fn send(&self, account: &str, msg: &str) {
        if let Some(m) = self.lock().get(account) {
            for c in m.values() {
                let _ = c.tx.try_send(msg.to_string());
            }
        }
    }

    /// Delivery to one connection.
    pub fn send_to(&self, account: &str, conn: u64, msg: &str) {
        if let Some(c) = self.lock().get(account).and_then(|m| m.get(&conn)) {
            let _ = c.tx.try_send(msg.to_string());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tx() -> mpsc::Sender<String> {
        mpsc::channel(4).0
    }

    #[test]
    fn effective_status_and_limits() {
        let p = Presence::default();
        assert_eq!(p.status_of("a"), Status::Offline);
        let (c1, changed) = p.register("a", "d1", [1; 32], tx(), Status::Away).unwrap();
        assert!(changed);
        assert_eq!(p.status_of("a"), Status::Away);
        let (c2, changed) = p.register("a", "d1", [2; 32], tx(), Status::Online).unwrap();
        assert!(changed);
        assert_eq!(p.status_of("a"), Status::Online);
        assert!(p.set_status("a", c2, Status::Invisible));
        assert_eq!(p.status_of("a"), Status::Away);
        assert!(p.unregister("a", c1));
        assert_eq!(p.status_of("a"), Status::Offline, "invisible looks offline");
        assert!(!p.unregister("a", c2));
        for i in 0..MAX_CONNECTIONS_PER_ACCOUNT {
            assert!(p.register("b", "d", [i as u8; 32], tx(), Status::Online).is_some());
        }
        assert!(p.register("b", "d", [9; 32], tx(), Status::Online).is_none());
    }

    #[test]
    fn kick_by_device_or_session() {
        let p = Presence::default();
        let (c1, _) = p.register("a", "d1", [1; 32], tx(), Status::Online).unwrap();
        let (c2, _) = p.register("a", "d2", [2; 32], tx(), Status::Online).unwrap();
        assert!(!p.kick("a", Some("d1"), None));
        assert!(!p.is_registered("a", c1));
        assert!(p.is_registered("a", c2));
        assert!(p.kick("a", None, Some(&[2; 32])));
        assert_eq!(p.status_of("a"), Status::Offline);
    }
}
