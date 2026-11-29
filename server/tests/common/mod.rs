//! Test harness: the real router over an in-memory database, a test clock and a log sink.
#![allow(dead_code)]

use std::sync::Arc;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use axum::Router;
use ed25519_dalek::{Signer, SigningKey};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use tower::ServiceExt;

use tekconnect_server::clock::TestClock;
use tekconnect_server::config::Config;
use tekconnect_server::crypto;
use tekconnect_server::db::{self, Db};
use tekconnect_server::log::{Logger, MemorySink};
use tekconnect_server::{router, AppState};

pub const T0: i64 = 1_790_000_000;

pub struct H {
    pub app: Router,
    pub state: AppState,
    pub clock: Arc<TestClock>,
    pub logs: Arc<MemorySink>,
}

pub struct User {
    pub key: SigningKey,
    pub token: String,
    pub account_id: String,
    pub device_id: String,
}

pub struct Resp {
    pub status: StatusCode,
    pub headers: axum::http::HeaderMap,
    pub bytes: Vec<u8>,
}

impl Resp {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.bytes).unwrap_or(Value::Null)
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

impl H {
    pub fn new() -> Self {
        Self::with(Config::for_tests())
    }

    pub fn with(cfg: Config) -> Self {
        let clock = Arc::new(TestClock::new(T0));
        let logs = Arc::new(MemorySink::default());
        let state = AppState::new(cfg, Db::new(db::open_memory().unwrap()), clock.clone(), Logger::new(logs.clone()));
        Self { app: router(state.clone()), state, clock, logs }
    }

    pub async fn send(&self, req: Request<Body>) -> Resp {
        let res = self.app.clone().oneshot(req).await.unwrap();
        let status = res.status();
        let headers = res.headers().clone();
        let bytes = res.into_body().collect().await.unwrap().to_bytes().to_vec();
        Resp { status, headers, bytes }
    }

    /// JSON request; `token` goes in `Authorization: Bearer`.
    pub async fn call(&self, method: Method, path: &str, token: Option<&str>, body: Option<Value>) -> Resp {
        let mut b = Request::builder().method(method).uri(path);
        if let Some(t) = token {
            b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
        }
        let req = match body {
            Some(v) => b.header(header::CONTENT_TYPE, "application/json").body(Body::from(v.to_string())).unwrap(),
            None => b.body(Body::empty()).unwrap(),
        };
        self.send(req).await
    }

    pub async fn get(&self, path: &str, token: Option<&str>) -> Resp {
        self.call(Method::GET, path, token, None).await
    }
    pub async fn post(&self, path: &str, token: Option<&str>, body: Value) -> Resp {
        self.call(Method::POST, path, token, Some(body)).await
    }
    pub async fn delete(&self, path: &str, token: Option<&str>) -> Resp {
        self.call(Method::DELETE, path, token, None).await
    }

    /// Next version after the stored one (any account: tests use one writer per category).
    pub async fn put_blob(&self, cat: &str, token: &str, blob: Vec<u8>) -> Resp {
        let next = self.state.db.with(|c| {
            c.query_row("SELECT COALESCE(MAX(version), 0) + 1 FROM sync_blobs WHERE category = ?1", [cat], |r| r.get::<_, i64>(0))
                .unwrap()
        });
        self.put_blob_v(cat, token, blob, Some(next)).await
    }

    pub async fn put_blob_v(&self, cat: &str, token: &str, blob: Vec<u8>, version: Option<i64>) -> Resp {
        let mut b = Request::builder()
            .method(Method::PUT)
            .uri(format!("/v1/sync/{cat}"))
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::CONTENT_TYPE, "application/octet-stream");
        if let Some(v) = version {
            b = b.header("x-sync-version", v.to_string());
        }
        self.send(b.body(Body::from(blob)).unwrap()).await
    }

    /// Challenge + signature with `origin`; returns the login response.
    pub async fn login_with(&self, key: &SigningKey, origin: &str, name: &str) -> Resp {
        let pk = key.verifying_key();
        let ch = self.post("/v1/auth/challenge", None, json!({ "pubkey": crypto::b64(pk.as_bytes()) })).await;
        assert_eq!(ch.status, StatusCode::OK, "{}", ch.text());
        let ch = ch.json();
        let cid: [u8; 16] = hex::decode(ch["challenge_id"].as_str().unwrap()).unwrap().try_into().unwrap();
        let nonce: [u8; 32] = crypto::unb64(ch["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
        let msg = crypto::auth_message(origin, &cid, &nonce, pk.as_bytes());
        let sig = key.sign(&msg).to_bytes();
        self.post(
            "/v1/auth/login",
            None,
            json!({
                "challenge_id": ch["challenge_id"],
                "pubkey": crypto::b64(pk.as_bytes()),
                "signature": crypto::b64(&sig),
                "device_name": "Poste de test",
                "display_name": name,
                // Mandatory for a new account, ignored for a known key.
                "recovery_pubkey": crypto::b64(SigningKey::from_bytes(&crypto::random_bytes::<32>()).verifying_key().as_bytes()),
            }),
        )
        .await
    }

    pub async fn signup(&self, name: &str) -> User {
        let key = SigningKey::from_bytes(&crypto::random_bytes::<32>());
        let origin = self.state.cfg.public_url.clone();
        let r = self.login_with(&key, &origin, name).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        let v = r.json();
        User {
            key,
            token: v["token"].as_str().unwrap().into(),
            account_id: v["account_id"].as_str().unwrap().into(),
            device_id: v["device_id"].as_str().unwrap().into(),
        }
    }

    /// Two accepted friends.
    pub async fn befriend(&self, a: &User, b: &User) {
        let r = self.post("/v1/friends/requests", Some(&a.token), json!({ "to": b.account_id })).await;
        assert_eq!(r.status, StatusCode::ACCEPTED);
        let r = self.post("/v1/friends/requests", Some(&b.token), json!({ "to": a.account_id })).await;
        assert_eq!(r.json()["status"], "friends");
    }

    /// Full phone pairing; returns (phone token, phone device id).
    pub async fn pair_phone(&self, owner: &User) -> (String, String) {
        let p = self.post("/v1/pair", Some(&owner.token), json!({})).await;
        assert_eq!(p.status, StatusCode::CREATED, "{}", p.text());
        let id = p.json()["pair_id"].as_str().unwrap().to_string();
        let offer = self.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]) })).await;
        assert_eq!(offer.status, StatusCode::OK, "{}", offer.text());
        let claim = offer.json()["claim"].as_str().unwrap().to_string();
        let c = self
            .post(&format!("/v1/pair/{id}/confirm"), Some(&owner.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Téléphone" }))
            .await;
        assert_eq!(c.status, StatusCode::OK, "{}", c.text());
        let r = self.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await;
        assert_eq!(r.status, StatusCode::OK, "{}", r.text());
        let v = r.json();
        (v["token"].as_str().unwrap().into(), v["device_id"].as_str().unwrap().into())
    }

    /// Every cell of every table, as bytes, for "is this stored anywhere" checks.
    pub fn dump_db(&self) -> Vec<(String, Vec<u8>)> {
        self.state.db.with(|c| {
            let tables: Vec<String> = c
                .prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%'")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<Result<_, _>>()
                .unwrap();
            let mut out = Vec::new();
            for t in tables {
                let mut q = c.prepare(&format!("SELECT * FROM {t}")).unwrap();
                let n = q.column_count();
                let mut rows = q.query([]).unwrap();
                while let Some(row) = rows.next().unwrap() {
                    for i in 0..n {
                        let cell = match row.get_ref(i).unwrap() {
                            rusqlite::types::ValueRef::Text(b) | rusqlite::types::ValueRef::Blob(b) => b.to_vec(),
                            rusqlite::types::ValueRef::Integer(v) => v.to_string().into_bytes(),
                            _ => continue,
                        };
                        out.push((t.clone(), cell));
                    }
                }
            }
            out
        })
    }

    pub fn db_contains(&self, needle: &[u8]) -> Option<String> {
        self.dump_db()
            .into_iter()
            .find(|(_, cell)| cell.windows(needle.len()).any(|w| w == needle))
            .map(|(t, _)| t)
    }

    pub fn count(&self, sql: &str) -> i64 {
        self.state.db.with(|c| c.query_row(sql, [], |r| r.get(0)).unwrap())
    }
}

/// A plausible raw uncompressed P-256 point (format only; the server never uses it).
pub fn phone_key() -> String {
    let mut k = vec![0x04];
    k.extend_from_slice(&crypto::random_bytes::<32>());
    k.extend_from_slice(&crypto::random_bytes::<32>());
    crypto::b64(&k)
}

/// A blob shaped like the sync envelope: `TKS1` ‖ nonce ‖ random "ciphertext".
pub fn blob(len: usize) -> Vec<u8> {
    let mut b = b"TKS1".to_vec();
    while b.len() < len {
        b.extend_from_slice(&crypto::random_bytes::<32>());
    }
    b.truncate(len);
    b
}

// ---- recovery kit (phase B) ----

pub fn key() -> SigningKey {
    SigningKey::from_bytes(&crypto::random_bytes::<32>())
}

pub fn b64k(k: &SigningKey) -> String {
    crypto::b64(k.verifying_key().as_bytes())
}

/// Signs up with a recovery key; returns the user and the recovery key.
pub async fn signup_with_recovery(h: &H, name: &str) -> (User, SigningKey) {
    let dev = key();
    let rec = key();
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(&dev) })).await.json();
    let (cid, nonce) = parse_challenge(&ch);
    let msg = crypto::auth_message(&h.state.cfg.public_url, &cid, &nonce, dev.verifying_key().as_bytes());
    let r = h
        .post(
            "/v1/auth/login",
            None,
            json!({
                "challenge_id": ch["challenge_id"],
                "pubkey": b64k(&dev),
                "signature": crypto::b64(&dev.sign(&msg).to_bytes()),
                "device_name": "Poste de test",
                "display_name": name,
                "recovery_pubkey": b64k(&rec),
            }),
        )
        .await;
    assert_eq!(r.status, StatusCode::OK, "{}", r.text());
    let v = r.json();
    let user = User {
        key: dev,
        token: v["token"].as_str().unwrap().into(),
        account_id: v["account_id"].as_str().unwrap().into(),
        device_id: v["device_id"].as_str().unwrap().into(),
    };
    (user, rec)
}

pub fn parse_challenge(ch: &Value) -> ([u8; 16], [u8; 32]) {
    let cid: [u8; 16] = hex::decode(ch["challenge_id"].as_str().unwrap()).unwrap().try_into().unwrap();
    let nonce: [u8; 32] = crypto::unb64(ch["nonce"].as_str().unwrap()).unwrap().try_into().unwrap();
    (cid, nonce)
}

/// The recovery request, signed by `rec_signer` (as the recovery key) and `dev_signer`.
pub async fn recover(h: &H, rec: &SigningKey, rec_signer: &SigningKey, new_key: &SigningKey, dev_signer: &SigningKey) -> Resp {
    let ch = h.post("/v1/auth/challenge", None, json!({ "pubkey": b64k(rec) })).await.json();
    let (cid, nonce) = parse_challenge(&ch);
    let msg = crypto::recover_message(
        &h.state.cfg.public_url,
        &cid,
        &nonce,
        rec.verifying_key().as_bytes(),
        new_key.verifying_key().as_bytes(),
    );
    h.post(
        "/v1/auth/recover",
        None,
        json!({
            "challenge_id": ch["challenge_id"],
            "recovery_pubkey": b64k(rec),
            "new_pubkey": b64k(new_key),
            "recovery_signature": crypto::b64(&rec_signer.sign(&msg).to_bytes()),
            "device_signature": crypto::b64(&dev_signer.sign(&msg).to_bytes()),
            "device_name": "Nouveau poste",
        }),
    )
    .await
}
