//! Redacted logs. One line per request: method, route template, status, duration.
//! Never the raw URL (it carries ids), the query, the headers, the body or the IP.
//! Every line goes through `redact` as a last safety net.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use axum::extract::{MatchedPath, Request, State};
use axum::middleware::Next;
use axum::response::Response;

use crate::error::ErrorDetail;
use crate::AppState;

pub trait LogSink: Send + Sync {
    fn write(&self, line: &str);
}

pub struct StderrSink;

impl LogSink for StderrSink {
    fn write(&self, line: &str) {
        eprintln!("{line}");
    }
}

/// Keeps lines in memory (tests).
#[derive(Default)]
pub struct MemorySink(Mutex<Vec<String>>);

impl MemorySink {
    pub fn lines(&self) -> Vec<String> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }
}

impl LogSink for MemorySink {
    fn write(&self, line: &str) {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).push(line.to_string());
    }
}

#[derive(Clone)]
pub struct Logger(Arc<dyn LogSink>);

impl Logger {
    pub fn new(sink: Arc<dyn LogSink>) -> Self {
        Self(sink)
    }
    pub fn info(&self, msg: &str) {
        self.0.write(&format!("info {}", redact(msg)));
    }
    pub fn warn(&self, msg: &str) {
        self.0.write(&format!("warn {}", redact(msg)));
    }
    pub fn error(&self, msg: &str) {
        self.0.write(&format!("error {}", redact(msg)));
    }
}

const SENSITIVE_WORDS: [&str; 6] = ["authorization", "cookie", "bearer", "token", "secret", "password"];

/// Masks anything that looks like a credential:
/// - everything after a sensitive word (`cookie`, `authorization`, `bearer`, `token`…) on the line;
/// - long runs of token characters that mix letters and digits (tokens, JWTs, ids, keys);
/// - home directories.
pub fn redact(input: &str) -> String {
    let mut line = input.replace(['\n', '\r'], " ");
    let lower = line.to_ascii_lowercase();
    if let Some(pos) = SENSITIVE_WORDS.iter().filter_map(|w| lower.find(w).map(|p| p + w.len())).min() {
        line.truncate(pos);
        line.push_str(" [redacted]");
    }
    let mut out = String::with_capacity(line.len());
    let mut run = String::new();
    let flush = |run: &mut String, out: &mut String| {
        let letters = run.chars().any(|c| c.is_ascii_alphabetic());
        let digits = run.chars().any(|c| c.is_ascii_digit());
        if run.len() >= 20 && letters && digits {
            out.push_str("[redacted]");
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in line.chars() {
        if c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '=' | '.' | '%' | '~') {
            run.push(c);
        } else {
            flush(&mut run, &mut out);
            out.push(c);
        }
    }
    flush(&mut run, &mut out);
    mask_homes(&out)
}

fn mask_homes(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find("/home/") {
        out.push_str(&rest[..i + 6]);
        rest = &rest[i + 6..];
        let end = rest.find(|c: char| c == '/' || c.is_whitespace()).unwrap_or(rest.len());
        out.push_str("[redacted]");
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Access log middleware (added with `Router::layer`, so the matched route is known).
pub async fn access_log(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let method = req.method().clone();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(|m| m.as_str().to_owned())
        .unwrap_or_else(|| "<unmatched>".into());
    let start = Instant::now();
    let res = next.run(req).await;
    let ms = start.elapsed().as_millis();
    let status = res.status().as_u16();
    match res.extensions().get::<ErrorDetail>() {
        Some(ErrorDetail(detail)) => st.log.error(&format!("{method} {route} {status} {ms}ms {detail}")),
        None => st.log.info(&format!("{method} {route} {status} {ms}ms")),
    }
    res
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_credentials() {
        let tok = crate::crypto::new_token().0;
        assert!(!redact(&format!("x {tok} y")).contains(&tok[4..]));
        let jwt = "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImpvaG4ifQ.c2lnbmF0dXJlMTIz";
        assert!(!redact(&format!("value {jwt}")).contains("eyJsb2dpbiI6ImpvaG4ifQ"));
        assert_eq!(redact("Cookie: user=abc"), "Cookie [redacted]");
        assert!(!redact("Authorization: Bearer abcdef").contains("abcdef"));
        assert_eq!(redact("open /home/alice/notes"), "open /home/[redacted]/notes");
        assert_eq!(redact("GET /v1/invites/{id} 404 3ms"), "GET /v1/invites/{id} 404 3ms");
        assert!(!redact("GET /i/0123456789abcdef0123456789abcdef").contains("0123456789abcdef"));
    }
}
