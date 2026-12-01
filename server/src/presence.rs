//! In-memory presence: open WebSocket connections per account and the status and
//! activity each one announced. Nothing about presence is written to disk.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

/// Live sockets of one account (its desktops together), and of one device: a device that
/// reconnects before its dead socket timed out replaces its oldest one instead of taking
/// the slots of the account's other desktops.
pub const MAX_CONNECTIONS_PER_ACCOUNT: usize = 8;
pub const MAX_CONNECTIONS_PER_DEVICE: usize = 2;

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

/// What a friend is doing, from a fixed list (anything else is ignored). Kept in memory only.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activity {
    Available,
    Coding,
    Session,
    Dnd,
    Helping,
    Break,
}

impl Activity {
    /// The whitelist: an unknown value is `None`, never an error that echoes it.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "available" => Some(Self::Available),
            "coding" => Some(Self::Coding),
            "session" => Some(Self::Session),
            "dnd" => Some(Self::Dnd),
            "helping" => Some(Self::Helping),
            "break" => Some(Self::Break),
            _ => None,
        }
    }
}

/// The status friends see for an announced status and activity: `dnd` reads as busy and
/// `break` as away, for an online connection.
pub fn apply_activity(status: Status, activity: Option<Activity>) -> Status {
    match (status, activity) {
        (Status::Online, Some(Activity::Dnd)) => Status::Busy,
        (Status::Online, Some(Activity::Break)) => Status::Away,
        (s, _) => s,
    }
}

struct Conn {
    tx: mpsc::Sender<String>,
    /// The status announced by the client.
    base: Status,
    activity: Option<Activity>,
    device_id: String,
    token_hash: [u8; 32],
}

impl Conn {
    fn status(&self) -> Status {
        apply_activity(self.base, self.activity)
    }
}

#[derive(Default)]
pub struct Presence {
    accounts: Mutex<HashMap<String, HashMap<u64, Conn>>>,
    next: AtomicU64,
}

/// The visible status and activity of an account: those of its best connection. An
/// invisible or offline account shows no activity.
fn effective_state(conns: Option<&HashMap<u64, Conn>>) -> (Status, Option<Activity>) {
    conns
        .and_then(|m| m.values().map(|c| (c.status().visible(), c.activity)).max_by_key(|(s, _)| s.rank()))
        .filter(|(s, _)| s.rank() > 0)
        .unwrap_or((Status::Offline, None))
}

fn effective(conns: Option<&HashMap<u64, Conn>>) -> Status {
    effective_state(conns).0
}

impl Presence {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, HashMap<u64, Conn>>> {
        self.accounts.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Registers a connection. A device at its maximum, or of an account at its maximum,
    /// loses its oldest connection (a reconnection whose dead socket has not timed out
    /// yet); `None` for a device without a connection when the account has the maximum.
    /// Returns the connection id and whether the visible status changed.
    pub fn register(
        &self,
        account: &str,
        device_id: &str,
        token_hash: [u8; 32],
        tx: mpsc::Sender<String>,
        status: Status,
    ) -> Option<(u64, bool)> {
        self.register_with(account, device_id, token_hash, tx, status, None)
    }

    /// `register` with the activity announced in the `hello`.
    pub fn register_with(
        &self,
        account: &str,
        device_id: &str,
        token_hash: [u8; 32],
        tx: mpsc::Sender<String>,
        status: Status,
        activity: Option<Activity>,
    ) -> Option<(u64, bool)> {
        let mut map = self.lock();
        let before = effective_state(map.get(account));
        let conns = map.entry(account.to_string()).or_default();
        let mine: Vec<u64> = conns.iter().filter(|(_, c)| c.device_id == device_id).map(|(id, _)| *id).collect();
        let full = conns.len() >= MAX_CONNECTIONS_PER_ACCOUNT;
        if mine.len() >= MAX_CONNECTIONS_PER_DEVICE || (full && !mine.is_empty()) {
            // Dropping its sender ends its writer, which closes the socket.
            if let Some(oldest) = mine.iter().min() {
                conns.remove(oldest);
            }
        } else if full {
            return None;
        }
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        conns.insert(id, Conn { tx, base: status, activity, device_id: device_id.to_string(), token_hash });
        let after = effective_state(map.get(account));
        Some((id, before != after))
    }

    /// Updates a connection's status; true when the visible status changed.
    pub fn set_status(&self, account: &str, conn: u64, status: Status) -> bool {
        self.set_ping(account, conn, Some(status), None)
    }

    /// A `ping`: the status and/or the activity it carries (absent: unchanged). True when
    /// what friends see (status or activity) changed.
    pub fn set_ping(&self, account: &str, conn: u64, status: Option<Status>, activity: Option<Activity>) -> bool {
        let mut map = self.lock();
        let before = effective_state(map.get(account));
        if let Some(c) = map.get_mut(account).and_then(|m| m.get_mut(&conn)) {
            if let Some(s) = status {
                c.base = s;
            }
            if activity.is_some() {
                c.activity = activity;
            }
        }
        before != effective_state(map.get(account))
    }

    /// True when the connection is still registered (not kicked).
    pub fn is_registered(&self, account: &str, conn: u64) -> bool {
        self.lock().get(account).is_some_and(|m| m.contains_key(&conn))
    }

    /// Removes a connection; true when the visible status changed.
    pub fn unregister(&self, account: &str, conn: u64) -> bool {
        let mut map = self.lock();
        let before = effective_state(map.get(account));
        if let Some(m) = map.get_mut(account) {
            m.remove(&conn);
            if m.is_empty() {
                map.remove(account);
            }
        }
        before != effective_state(map.get(account))
    }

    /// Drops connections of an account (all, one device, or one session). Their
    /// writer ends when its sender is dropped, which closes the socket.
    /// True when the visible status changed.
    pub fn kick(&self, account: &str, device_id: Option<&str>, token_hash: Option<&[u8; 32]>) -> bool {
        let mut map = self.lock();
        let before = effective_state(map.get(account));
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
        before != effective_state(map.get(account))
    }

    pub fn status_of(&self, account: &str) -> Status {
        effective(self.lock().get(account))
    }

    /// Visible status and activity (no activity when offline or invisible).
    pub fn state_of(&self, account: &str) -> (Status, Option<Activity>) {
        effective_state(self.lock().get(account))
    }

    /// Best-effort delivery to the connections of one device of an account.
    pub fn send_device(&self, account: &str, device_id: &str, msg: &str) {
        if let Some(m) = self.lock().get(account) {
            for c in m.values().filter(|c| c.device_id == device_id) {
                let _ = c.tx.try_send(msg.to_string());
            }
        }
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
            assert!(p.register("b", &format!("d{i}"), [i as u8; 32], tx(), Status::Online).is_some());
        }
        assert!(p.register("b", "new", [9; 32], tx(), Status::Online).is_none(), "the account is full");
        // A device that reconnects replaces its oldest socket, even when the account is full.
        let (r1, _) = p.register("c", "d", [1; 32], tx(), Status::Online).unwrap();
        let (r2, _) = p.register("c", "d", [2; 32], tx(), Status::Online).unwrap();
        let (r3, _) = p.register("c", "d", [3; 32], tx(), Status::Online).unwrap();
        assert!(!p.is_registered("c", r1) && p.is_registered("c", r2) && p.is_registered("c", r3));
        let (b0, _) = p.register("b", "d0", [7; 32], tx(), Status::Online).expect("d0 reconnects into a full account");
        assert!(p.is_registered("b", b0));
        assert_eq!(p.lock().get("b").map(|m| m.len()), Some(MAX_CONNECTIONS_PER_ACCOUNT), "its old socket went");
    }

    #[test]
    fn activity_is_whitelisted_and_hidden_when_invisible() {
        let p = Presence::default();
        assert_eq!(Activity::parse("coding"), Some(Activity::Coding));
        assert_eq!(Activity::parse("<script>"), None);
        let (c, _) = p.register("a", "d", [1; 32], tx(), Status::Online).unwrap();
        assert!(p.set_ping("a", c, None, Some(Activity::Coding)));
        assert_eq!(p.state_of("a"), (Status::Online, Some(Activity::Coding)));
        assert!(!p.set_ping("a", c, None, None), "nothing new");
        assert!(p.set_ping("a", c, None, Some(Activity::Dnd)));
        assert_eq!(p.state_of("a"), (Status::Busy, Some(Activity::Dnd)));
        assert!(p.set_ping("a", c, None, Some(Activity::Break)));
        assert_eq!(p.status_of("a"), Status::Away);
        assert!(p.set_ping("a", c, Some(Status::Invisible), None));
        assert_eq!(p.state_of("a"), (Status::Offline, None), "an invisible account shows no activity");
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
