//! Helpers shared by the unit tests of the social modules: a signed-in service over a folder, and a
//! small HTTP server on 127.0.0.1 whose answers a test writes.

use std::io::{Read, Write};
use std::sync::{Arc, Mutex};

use super::devlog::hex;
use super::guard::Guard;
use super::service::Cloud;
use super::store::{CloudState, Store};

pub const MY: &str = "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImZha2UifQ.FAKEsignatureFORtestsONLY0123";

/// A service that has an account (as far as the files go) on `server`, with no network involved.
pub fn signed_in_cloud(tmp: &std::path::Path, server: &str) -> Cloud {
    let store = Store::new(tmp);
    let key = ed25519_dalek::SigningKey::from_bytes(&[5; 32]);
    store.set_device_key(&key).unwrap();
    store.set_token(Some("tkc_fake_token_for_tests")).unwrap();
    store
        .save(&CloudState {
            server: Some(server.into()),
            account_id: Some("a".repeat(32)),
            device_id: Some("0a".repeat(16)),
            display_name: "Lou".into(),
            fingerprint: Some(hex(&super::crypto::sha256(&key.verifying_key().to_bytes()))),
            ..Default::default()
        })
        .unwrap();
    Cloud::new(store, Guard::new(&[MY.to_string()], &[], None))
}

/// One answer of the fake server: a status and a body; status 0 drops the connection.
pub type Reply = (u16, String);
pub type Handler = dyn Fn(&str, &str, &[u8]) -> Reply + Send + Sync;

/// Serves `handler(method, path, body)` on a free port of this computer; returns the origin and
/// the list of `METHOD path` seen.
pub fn fake_server(handler: Arc<Handler>) -> (String, Arc<Mutex<Vec<String>>>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", l.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let log = seen.clone();
    std::thread::spawn(move || {
        for conn in l.incoming() {
            let Ok(mut s) = conn else { return };
            let (h, log) = (handler.clone(), log.clone());
            std::thread::spawn(move || {
                let mut buf = Vec::new();
                let mut tmp = [0u8; 8192];
                let (head_end, len) = loop {
                    let n = s.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(p) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buf[..p]).to_lowercase();
                        let len = head.lines().find_map(|l| l.strip_prefix("content-length:")).and_then(|v| v.trim().parse::<usize>().ok()).unwrap_or(0);
                        break (p + 4, len);
                    }
                };
                while buf.len() < head_end + len {
                    let n = s.read(&mut tmp).unwrap_or(0);
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }
                let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
                let mut first = head.lines().next().unwrap_or_default().split(' ');
                let (method, path) = (first.next().unwrap_or("").to_string(), first.next().unwrap_or("").to_string());
                log.lock().unwrap().push(format!("{method} {path}"));
                let (status, body) = h(&method, &path, &buf[head_end..head_end + len]);
                if status == 0 {
                    return;
                }
                let _ = s.write_all(format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).as_bytes());
            });
        }
    });
    (origin, seen)
}
