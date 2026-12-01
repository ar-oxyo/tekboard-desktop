//! Keyed token buckets, in memory and bounded. Deliberately small and driven by the
//! injected clock so the limits are tested deterministically.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::{header, HeaderMap};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use crate::clock::Clock;
use crate::config::Rate;
use crate::error::ApiError;
use crate::AppState;

/// Beyond this many tracked keys, idle buckets are dropped; if all are busy, new keys
/// are refused (fail closed) until some refill.
const MAX_KEYS: usize = 100_000;

struct Bucket {
    tokens: f64,
    last_ms: i64,
}

pub struct RateLimiter {
    buckets: Mutex<HashMap<String, Bucket>>,
    burst: f64,
    per_ms: f64,
    clock: Arc<dyn Clock>,
}

impl RateLimiter {
    pub fn new(rate: &Rate, clock: Arc<dyn Clock>) -> Self {
        Self {
            buckets: Mutex::new(HashMap::new()),
            burst: f64::from(rate.burst.max(1)),
            per_ms: f64::from(rate.per_minute.max(1)) / 60_000.0,
            clock,
        }
    }

    /// Takes one token for `key`; false when the bucket is empty.
    pub fn check(&self, key: &str) -> bool {
        let now = self.clock.now_ms();
        let mut map = self.buckets.lock().unwrap_or_else(|p| p.into_inner());
        if !map.contains_key(key) && map.len() >= MAX_KEYS {
            let (burst, per_ms) = (self.burst, self.per_ms);
            map.retain(|_, b| b.tokens + (now - b.last_ms) as f64 * per_ms < burst);
            if map.len() >= MAX_KEYS {
                return false;
            }
        }
        let b = map.entry(key.to_string()).or_insert(Bucket { tokens: self.burst, last_ms: now });
        let elapsed = (now - b.last_ms).max(0) as f64;
        b.tokens = (b.tokens + elapsed * self.per_ms).min(self.burst);
        b.last_ms = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

pub struct Limiters {
    /// Requests without a bearer token, per client address.
    pub global: RateLimiter,
    /// Requests with a well-formed bearer token, per client address: a loose ceiling (a
    /// school NAT puts hundreds of students behind one address).
    pub ip_authed: RateLimiter,
    /// Every authenticated request, per account (`extract::authenticate`).
    pub account: RateLimiter,
    pub public: RateLimiter,
    pub write: RateLimiter,
    /// `msg`: sealed messages per account (burst 30, then 60 a minute).
    pub msg: RateLimiter,
    /// `chunk`: shared-file chunks per account (burst 20, then 120 a minute).
    pub chunk: RateLimiter,
}

/// The client address used as a key. Behind our own proxy (`trust_proxy`), the
/// rightmost `X-Forwarded-For` entry is the address the proxy saw; otherwise the
/// socket peer. The address is never logged or stored.
pub fn client_key(headers: &HeaderMap, peer: Option<SocketAddr>, trust_proxy: bool) -> String {
    if trust_proxy {
        if let Some(ip) = headers
            .get("x-forwarded-for")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.rsplit(',').next())
            .and_then(|v| v.trim().parse::<IpAddr>().ok())
        {
            return address_key(ip);
        }
    }
    peer.map(|p| address_key(p.ip())).unwrap_or_else(|| "unknown".into())
}

/// One key per IPv4 address, and per /64 for IPv6: a single host usually holds a whole
/// /64 and could otherwise pick a fresh address, hence a fresh bucket, for each request.
fn address_key(ip: IpAddr) -> String {
    match ip {
        IpAddr::V4(v4) => v4.to_string(),
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => v4.to_string(),
            None => {
                let s = v6.segments();
                format!("{:x}:{:x}:{:x}:{:x}::/64", s[0], s[1], s[2], s[3])
            }
        },
    }
}

/// True when the request carries a well-formed bearer token (not yet checked).
fn has_bearer(headers: &HeaderMap) -> bool {
    headers
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .is_some_and(crate::crypto::is_token)
}

fn key_of(st: &AppState, req: &Request) -> String {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    client_key(req.headers(), peer, st.cfg.trust_proxy)
}

/// Every request, per client address. A request with a bearer token only meets a loose
/// ceiling here: its real budget is per account, once the token is checked.
pub async fn global(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let limiter = if has_bearer(req.headers()) { &st.limits.ip_authed } else { &st.limits.global };
    if !limiter.check(&key_of(&st, &req)) {
        return ApiError::TooManyRequests.into_response();
    }
    next.run(req).await
}

/// Unauthenticated sensitive routes (login, pairing, invitation page), per client address.
pub async fn public(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if !st.limits.public.check(&key_of(&st, &req)) {
        return ApiError::TooManyRequests.into_response();
    }
    next.run(req).await
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clock::TestClock;

    #[test]
    fn bucket_empties_then_refills() {
        let clock = Arc::new(TestClock::new(1_000));
        let rl = RateLimiter::new(&Rate { burst: 3, per_minute: 60 }, clock.clone());
        assert!(rl.check("a") && rl.check("a") && rl.check("a"));
        assert!(!rl.check("a"));
        assert!(rl.check("b"), "keys are independent");
        clock.advance(1);
        assert!(rl.check("a"));
        assert!(!rl.check("a"));
    }

    #[test]
    fn forwarded_for_only_when_trusted() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "203.0.113.9, 198.51.100.7".parse().unwrap());
        let peer: SocketAddr = "10.0.0.2:5000".parse().unwrap();
        assert_eq!(client_key(&h, Some(peer), false), "10.0.0.2");
        assert_eq!(client_key(&h, Some(peer), true), "198.51.100.7");
        h.insert("x-forwarded-for", "not-an-ip".parse().unwrap());
        assert_eq!(client_key(&h, Some(peer), true), "10.0.0.2");
    }

    #[test]
    fn an_ipv6_host_is_one_key_per_64() {
        let h = HeaderMap::new();
        let a: SocketAddr = "[2001:db8:1:2:aaaa::1]:5000".parse().unwrap();
        let b: SocketAddr = "[2001:db8:1:2:bbbb::9]:5000".parse().unwrap();
        let other: SocketAddr = "[2001:db8:1:3::1]:5000".parse().unwrap();
        assert_eq!(client_key(&h, Some(a), false), client_key(&h, Some(b), false));
        assert_ne!(client_key(&h, Some(a), false), client_key(&h, Some(other), false));
        let mapped: SocketAddr = "[::ffff:192.0.2.7]:5000".parse().unwrap();
        assert_eq!(client_key(&h, Some(mapped), false), "192.0.2.7");
    }
}
