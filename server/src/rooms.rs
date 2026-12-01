//! Relayed TekSpace rooms (Dev channel, `TEKCONNECT_ROOMS=1`): the live connections of
//! each room, in memory. The server relays opaque TKR1 frames between the host (the room's
//! owner) and its members; it fills in `from` itself, never trusts the client's, and a
//! member only ever reaches the host. Membership lives in the database (`rooms`,
//! `room_members`); a member removed there is kicked here at once.

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use tokio::sync::{mpsc, Notify};

use crate::clock::Clock;

/// Members of a room besides its owner.
pub const MAX_MEMBERS: i64 = 15;
/// Rooms an account may own.
pub const MAX_ROOMS_PER_ACCOUNT: i64 = 2;
/// Largest frame payload (`d`, decoded).
pub const MAX_FRAME: usize = 64 * 1024;
/// Frames waiting for a slow reader; one more closes its connection.
pub const QUEUE: usize = 64;
/// A member: 20 frames a second, bursts of 40.
pub const MEMBER_RATE: (f64, f64) = (40.0, 20.0);
/// The host: 200 frames a second.
pub const HOST_RATE: (f64, f64) = (200.0, 200.0);
/// Bytes relayed per room and per second.
pub const ROOM_BYTES_PER_S: f64 = 1024.0 * 1024.0;
/// A room nobody used for this long is purged.
pub const IDLE_ROOM_SECS: i64 = 12 * 3600;
/// `active_at` is written at most this often while a room is in use.
pub const TOUCH_EVERY_SECS: i64 = 600;

/// A token bucket on the injected clock (frames, or bytes).
pub struct Bucket {
    tokens: f64,
    last_ms: i64,
    burst: f64,
    per_ms: f64,
}

impl Bucket {
    pub fn new(burst: f64, per_second: f64, now_ms: i64) -> Self {
        Self { tokens: burst, last_ms: now_ms, burst, per_ms: per_second / 1000.0 }
    }

    /// Takes `n` tokens; false (and nothing taken) when there are not enough.
    pub fn take(&mut self, n: f64, now_ms: i64) -> bool {
        let elapsed = (now_ms - self.last_ms).max(0) as f64;
        self.tokens = (self.tokens + elapsed * self.per_ms).min(self.burst);
        self.last_ms = now_ms;
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            false
        }
    }
}

struct Conn {
    id: u64,
    device_id: String,
    tx: mpsc::Sender<String>,
    stop: Arc<Notify>,
}

impl Conn {
    /// Ends the connection: its reader is woken, its writer ends with the sender.
    fn close(self) {
        self.stop.notify_one();
    }
}

struct Room {
    conns: HashMap<String, Conn>,
    bytes: Bucket,
}

/// What a joined connection holds.
pub struct Joined {
    pub id: u64,
    pub rx: mpsc::Receiver<String>,
    pub stop: Arc<Notify>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Relay {
    Sent,
    /// The recipient has no live connection: the frame is dropped.
    Absent,
    /// The room's byte budget is spent: the frame is dropped.
    Limited,
    /// The recipient's queue was full: its connection is closed.
    Overflow,
}

pub struct Hub {
    rooms: Mutex<HashMap<String, Room>>,
    next: AtomicU64,
    clock: Arc<dyn Clock>,
}

impl Hub {
    pub fn new(clock: Arc<dyn Clock>) -> Self {
        Self { rooms: Mutex::new(HashMap::new()), next: AtomicU64::new(1), clock }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<String, Room>> {
        self.rooms.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Registers the account's connection to a room. An earlier one of the same account
    /// (a reconnection) is closed: one connection per account and room.
    pub fn join(&self, room: &str, account: &str, device_id: &str) -> Joined {
        let (tx, rx) = mpsc::channel(QUEUE);
        let stop = Arc::new(Notify::new());
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        let now = self.clock.now_ms();
        let mut map = self.lock();
        let r = map
            .entry(room.to_string())
            .or_insert_with(|| Room { conns: HashMap::new(), bytes: Bucket::new(ROOM_BYTES_PER_S, ROOM_BYTES_PER_S, now) });
        let conn = Conn { id, device_id: device_id.to_string(), tx, stop: stop.clone() };
        if let Some(old) = r.conns.insert(account.to_string(), conn) {
            old.close();
        }
        Joined { id, rx, stop }
    }

    /// Removes this connection (only if it is still the account's current one).
    pub fn leave(&self, room: &str, account: &str, id: u64) {
        let mut map = self.lock();
        if let Some(r) = map.get_mut(room) {
            if r.conns.get(account).is_some_and(|c| c.id == id) {
                r.conns.remove(account);
            }
            if r.conns.is_empty() {
                map.remove(room);
            }
        }
    }

    pub fn is_live(&self, room: &str, account: &str, id: u64) -> bool {
        self.lock().get(room).and_then(|r| r.conns.get(account)).is_some_and(|c| c.id == id)
    }

    /// Hands a frame (already built by the server, `from` included) to `to`'s connection.
    pub fn relay(&self, room: &str, to: &str, msg: String, bytes: usize) -> Relay {
        let now = self.clock.now_ms();
        let mut map = self.lock();
        let Some(r) = map.get_mut(room) else { return Relay::Absent };
        if !r.conns.contains_key(to) {
            return Relay::Absent;
        }
        if !r.bytes.take(bytes as f64, now) {
            return Relay::Limited;
        }
        let full = match r.conns.get(to) {
            Some(c) => matches!(c.tx.try_send(msg), Err(mpsc::error::TrySendError::Full(_))),
            None => false,
        };
        if full {
            if let Some(c) = r.conns.remove(to) {
                c.close();
            }
            return Relay::Overflow;
        }
        Relay::Sent
    }

    /// Closes the connection of one account in one room (a member removed).
    pub fn kick_member(&self, room: &str, account: &str) {
        let mut map = self.lock();
        if let Some(r) = map.get_mut(room) {
            if let Some(c) = r.conns.remove(account) {
                c.close();
            }
        }
    }

    /// Closes every connection of a room (the room is deleted).
    pub fn kick_room(&self, room: &str) {
        if let Some(r) = self.lock().remove(room) {
            for (_, c) in r.conns {
                c.close();
            }
        }
    }

    /// Closes every room connection of an account, or of one of its devices.
    pub fn kick_account(&self, account: &str, device_id: Option<&str>) {
        let mut map = self.lock();
        for r in map.values_mut() {
            if r.conns.get(account).is_some_and(|c| device_id.is_none_or(|d| d == c.device_id)) {
                if let Some(c) = r.conns.remove(account) {
                    c.close();
                }
            }
        }
        map.retain(|_, r| !r.conns.is_empty());
    }

    /// Accounts connected to a room right now.
    pub fn connected(&self, room: &str) -> Vec<String> {
        self.lock().get(room).map(|r| r.conns.keys().cloned().collect()).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::TestClock;

    #[test]
    fn buckets_refill_with_the_clock() {
        let mut b = Bucket::new(2.0, 1.0, 0);
        assert!(b.take(1.0, 0) && b.take(1.0, 0));
        assert!(!b.take(1.0, 0));
        assert!(b.take(1.0, 1000));
    }

    #[test]
    fn one_connection_per_account_and_overflow_closes() {
        let hub = Hub::new(Arc::new(TestClock::new(1)));
        let first = hub.join("r", "a", "d");
        let second = hub.join("r", "a", "d");
        assert!(!hub.is_live("r", "a", first.id), "a reconnection replaces the old one");
        assert!(hub.is_live("r", "a", second.id));
        for _ in 0..QUEUE {
            assert_eq!(hub.relay("r", "a", "x".into(), 1), Relay::Sent);
        }
        assert_eq!(hub.relay("r", "a", "x".into(), 1), Relay::Overflow);
        assert!(!hub.is_live("r", "a", second.id));
        assert_eq!(hub.relay("r", "a", "x".into(), 1), Relay::Absent);
    }

    #[test]
    fn the_room_byte_budget_drops_frames() {
        let clock = Arc::new(TestClock::new(1));
        let hub = Hub::new(clock.clone());
        let _host = hub.join("r", "h", "d");
        let mut rx = hub.join("r", "m", "e").rx;
        assert_eq!(hub.relay("r", "m", "x".into(), ROOM_BYTES_PER_S as usize), Relay::Sent);
        assert_eq!(hub.relay("r", "m", "x".into(), 1), Relay::Limited);
        clock.advance(1);
        assert_eq!(hub.relay("r", "m", "x".into(), 1000), Relay::Sent);
        assert!(rx.try_recv().is_ok());
    }
}
