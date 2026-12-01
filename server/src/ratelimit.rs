//! Keyed token buckets, in memory and bounded. Deliberately small and driven by the
//! injected clock so the limits are tested deterministically.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use axum::extract::{ConnectInfo, Request, State};
use axum::http::HeaderMap;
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
    pub global: RateLimiter,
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
            .map(str::trim)
            .filter(|v| v.parse::<std::net::IpAddr>().is_ok())
        {
            return ip.to_string();
        }
    }
    peer.map(|p| p.ip().to_string()).unwrap_or_else(|| "unknown".into())
}

fn key_of(st: &AppState, req: &Request) -> String {
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    client_key(req.headers(), peer, st.cfg.trust_proxy)
}

/// Every request, per client address.
pub async fn global(State(st): State<AppState>, req: Request, next: Next) -> Response {
    if !st.limits.global.check(&key_of(&st, &req)) {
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
}
