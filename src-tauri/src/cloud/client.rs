//! The one HTTP client of TekConnect Cloud. Every request goes through `send`, which runs
//! the egress guard on the path and the body first: nothing reaches the network before it.
//! No redirect is followed (the token would follow it), `https` is required except for a
//! server on this computer (local tests), and the token travels only in `Authorization`.

use serde::de::DeserializeOwned;
use serde::Serialize;
use serde_json::Value;

use super::guard::Guard;
use crate::error::{AppError, Result};

const TIMEOUT_SECS: u64 = 20;
/// Largest answer read (a sync blob is 512 KiB at most; a shared chunk is 1 MiB + 16 bytes and a
/// mailbox page about 800 KiB).
const MAX_ANSWER: u64 = 2 * 1024 * 1024;

/// A sealed Mobile Sync copy. Only `cloud::sync` builds one, after the guard read the
/// plaintext; the client sends nothing else as a binary body.
pub struct Sealed {
    pub(super) category: &'static str,
    pub(super) version: u64,
    pub(super) bytes: Vec<u8>,
}

impl std::fmt::Debug for Sealed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Sealed({} v{}, {} bytes)", self.category, self.version, self.bytes.len())
    }
}

pub enum Body<'a> {
    None,
    Json(Value),
    Sealed(&'a Sealed),
    /// Opaque bytes already sealed by `cloud::seal` (a chunk of a shared file).
    Octets(&'a [u8]),
}

#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub version: Option<u64>,
    pub bytes: Vec<u8>,
}

impl Answer {
    pub fn json<T: DeserializeOwned>(&self) -> Result<T> {
        serde_json::from_slice(&self.bytes).map_err(|_| AppError::new("cloud_bad_answer", "Réponse du serveur illisible."))
    }
    /// The server's error code (`{"error":"…"}`), if any.
    pub fn code(&self) -> Option<String> {
        serde_json::from_slice::<Value>(&self.bytes).ok().and_then(|v| v["error"].as_str().map(str::to_string))
    }
}

/// `https://host[:port]` (or `http://` for this computer only), without path or query.
pub fn normalize_origin(raw: &str) -> Result<String> {
    let bad = || AppError::new("invalid_server", "Adresse de serveur invalide (attendu : https://ton-domaine).");
    let t = raw.trim().trim_end_matches('/');
    let (scheme, rest) = t.split_once("://").ok_or_else(bad)?;
    let scheme = scheme.to_ascii_lowercase();
    if rest.is_empty() || rest.contains(['/', '?', '#', '@', ' ']) || rest.chars().any(|c| c.is_control()) || t.len() > 200 {
        return Err(bad());
    }
    let host = rest.rsplit_once(':').map(|(h, p)| if p.chars().all(|c| c.is_ascii_digit()) { h } else { rest }).unwrap_or(rest);
    let local = matches!(host.to_ascii_lowercase().as_str(), "localhost" | "127.0.0.1" | "[::1]");
    match scheme.as_str() {
        "https" => Ok(format!("https://{}", rest.to_ascii_lowercase())),
        "http" if local => Ok(format!("http://{}", rest.to_ascii_lowercase())),
        "http" => Err(AppError::new("https_required", "Le serveur doit être en https (http seulement sur cet ordinateur, pour les tests).")),
        _ => Err(bad()),
    }
}

pub struct Client {
    origin: String,
    agent: ureq::Agent,
    guard: Guard,
    token: Option<zeroize::Zeroizing<String>>,
}

impl Client {
    pub fn new(origin: &str, guard: Guard) -> Result<Self> {
        Self::with_timeout(origin, guard, TIMEOUT_SECS)
    }

    /// The same client with another overall delay per request.
    pub fn with_timeout(origin: &str, guard: Guard, secs: u64) -> Result<Self> {
        let origin = normalize_origin(origin)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(origin.starts_with("https://"))
            .max_redirects(0)
            .max_redirects_will_error(false)
            .timeout_global(Some(std::time::Duration::from_secs(secs)))
            .user_agent("TekBoard")
            .build()
            .into();
        Ok(Client { origin, agent, guard, token: None })
    }

    pub fn origin(&self) -> &str {
        &self.origin
    }

    pub fn guard(&self) -> &Guard {
        &self.guard
    }

    pub fn with_token(mut self, token: Option<zeroize::Zeroizing<String>>) -> Self {
        self.token = token;
        self
    }

    pub fn set_token(&mut self, token: Option<zeroize::Zeroizing<String>>) {
        self.token = token;
    }

    /// Runs the guard on what would leave. Public for the tests of the guard wiring.
    pub fn outgoing(&self, path: &str, body: &Body) -> Result<Vec<u8>> {
        let block = |b: super::guard::Blocked| AppError::new("cloud_blocked", b.to_string());
        if !path.starts_with('/') || path.contains("..") {
            return Err(AppError::new("cloud_bad_path", "Chemin de requête invalide."));
        }
        self.guard.check(path).map_err(block)?;
        Ok(match body {
            Body::None => Vec::new(),
            Body::Json(v) => {
                self.guard.check_json(v).map_err(block)?;
                v.to_string().into_bytes()
            }
            Body::Sealed(s) => {
                self.guard.check_bytes(&s.bytes).map_err(block)?;
                s.bytes.clone()
            }
            Body::Octets(b) => {
                self.guard.check_bytes(b).map_err(block)?;
                b.to_vec()
            }
        })
    }

    pub fn send(&self, method: &str, path: &str, body: Body) -> Result<Answer> {
        self.exchange(method, path, body)?.map_err(network_error)
    }

    /// `send`, keeping the network failure as is (the connection test names its kind).
    /// The guard runs first all the same.
    fn exchange(&self, method: &str, path: &str, body: Body) -> Result<std::result::Result<Answer, ureq::Error>> {
        let bytes = self.outgoing(path, &body)?;
        let mut req = ureq::http::Request::builder().method(method).uri(format!("{}{}", self.origin, path));
        match &body {
            Body::None => {}
            Body::Json(_) => req = req.header("Content-Type", "application/json"),
            Body::Sealed(s) => {
                req = req.header("Content-Type", "application/octet-stream").header("X-Sync-Version", s.version.to_string());
            }
            Body::Octets(_) => req = req.header("Content-Type", "application/octet-stream"),
        }
        if let Some(t) = &self.token {
            req = req.header("Authorization", format!("Bearer {}", t.as_str()));
        }
        let req = req.body(bytes).map_err(|_| AppError::new("cloud_bad_path", "Requête invalide."))?;
        let mut resp = match self.agent.run(req) {
            Ok(r) => r,
            Err(e) => return Ok(Err(e)),
        };
        let status = resp.status().as_u16();
        let version = resp.headers().get("x-sync-version").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
        Ok(resp.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map(|bytes| Answer { status, version, bytes }))
    }

    /// `send`, then an error for anything but 2xx.
    pub fn ok(&self, method: &str, path: &str, body: Body) -> Result<Answer> {
        let a = self.send(method, path, body)?;
        if (200..300).contains(&a.status) {
            Ok(a)
        } else {
            Err(status_error(&a))
        }
    }

    pub fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        self.ok("GET", path, Body::None)?.json()
    }

    pub fn post_json<T: DeserializeOwned>(&self, path: &str, body: Value) -> Result<T> {
        self.ok("POST", path, Body::Json(body))?.json()
    }
}

/// The result of testing a server address, before any account (`cloud_server_check`).
#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerCheck {
    /// `ok`, `dns`, `refused`, `timeout`, `tls`, `not_tekconnect` or `http`.
    pub kind: &'static str,
    pub http_status: Option<u16>,
    pub version: Option<String>,
    /// The server publishes the phone's page (`/m/shell.json`).
    pub mobile_page: bool,
    pub latency_ms: Option<u64>,
}

/// Delay of each request of the connection test.
pub const CHECK_TIMEOUT_SECS: u64 = 5;

fn failure_kind(e: &ureq::Error, https: bool) -> &'static str {
    match e {
        ureq::Error::HostNotFound => "dns",
        ureq::Error::Timeout(_) => "timeout",
        ureq::Error::Io(io) if io.kind() == std::io::ErrorKind::TimedOut => "timeout",
        // rustls reports a failed handshake or a refused certificate as invalid data.
        ureq::Error::Io(io) if https && io.kind() == std::io::ErrorKind::InvalidData => "tls",
        ureq::Error::Tls(_) | ureq::Error::TlsRequired | ureq::Error::Rustls(_) | ureq::Error::RequireHttpsOnly(_) => "tls",
        ureq::Error::ConnectionFailed | ureq::Error::Io(_) => "refused",
        // A redirect is never followed (the address must be the server itself).
        ureq::Error::TooManyRedirects | ureq::Error::RedirectFailed => "http",
        _ => "http",
    }
}

/// Tests an address without an account and without writing anything: `GET /v1/version`
/// (is it TekConnect, which version, how fast), then `GET /m/shell.json` (the phone's
/// page). Same client as the rest: guard, `https` except on this computer, no redirect,
/// 5 seconds per request.
pub fn check_server(server: &str, guard: Guard) -> Result<ServerCheck> {
    check_server_with(server, guard, CHECK_TIMEOUT_SECS)
}

pub fn check_server_with(server: &str, guard: Guard, timeout_secs: u64) -> Result<ServerCheck> {
    let c = Client::with_timeout(server, guard, timeout_secs)?;
    let fail = |kind, status| ServerCheck { kind, http_status: status, version: None, mobile_page: false, latency_ms: None };
    let start = std::time::Instant::now();
    let a = match c.exchange("GET", "/v1/version", Body::None)? {
        Ok(a) => a,
        Err(e) => return Ok(fail(failure_kind(&e, c.origin.starts_with("https://")), None)),
    };
    let latency = start.elapsed().as_millis() as u64;
    match a.status {
        200 => {}
        404 => return Ok(fail("not_tekconnect", Some(404))),
        s => return Ok(fail("http", Some(s))),
    }
    let v: Option<Value> = serde_json::from_slice(&a.bytes).ok();
    let is_tek = v.as_ref().is_some_and(|v| v["service"] == "tekconnect");
    if !is_tek {
        return Ok(fail("not_tekconnect", Some(200)));
    }
    // Shown to the user: a short printable version or nothing.
    let version = v
        .as_ref()
        .and_then(|v| v["version"].as_str())
        .filter(|s| !s.is_empty() && s.len() <= 40 && s.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+')))
        .map(str::to_string);
    let mobile_page = match c.exchange("GET", "/m/shell.json", Body::None)? {
        Ok(a) if a.status == 200 => serde_json::from_slice::<Value>(&a.bytes).ok().is_some_and(|v| v["files"].is_object() || v["files"].is_array()),
        _ => false,
    };
    Ok(ServerCheck { kind: "ok", http_status: None, version, mobile_page, latency_ms: Some(latency) })
}

/// Network failures in plain words, never with the URL (it could carry an id).
fn network_error(e: ureq::Error) -> AppError {
    let msg = match e {
        ureq::Error::Timeout(_) => "Le serveur TekConnect ne répond pas (délai dépassé).",
        ureq::Error::HostNotFound => "Serveur TekConnect introuvable : vérifie l'adresse.",
        ureq::Error::ConnectionFailed | ureq::Error::Io(_) => "Connexion au serveur TekConnect impossible.",
        ureq::Error::Tls(_) | ureq::Error::TlsRequired | ureq::Error::RequireHttpsOnly(_) => "Connexion sécurisée au serveur impossible.",
        ureq::Error::BodyExceedsLimit(_) => "Réponse du serveur trop grande.",
        _ => "Échange avec le serveur TekConnect impossible.",
    };
    AppError::new("cloud_network", msg)
}

pub fn status_error(a: &Answer) -> AppError {
    let code = a.code().unwrap_or_default();
    match (a.status, code.as_str()) {
        (401, _) => AppError::new("cloud_unauthorized", "Session TekConnect expirée ou révoquée."),
        (403, "device_revoked") => AppError::new("cloud_revoked", "Cet appareil a été révoqué de ton compte TekConnect."),
        (403, _) => AppError::new("cloud_forbidden", "Le serveur refuse cette action pour cet appareil."),
        (404, _) => AppError::new("cloud_not_found", "Introuvable sur le serveur (supprimé, ou pas à toi)."),
        (409, "stale_version") => AppError::new("cloud_stale", "Une version plus récente existe déjà sur le serveur."),
        (409, "too_many_devices") => AppError::new("cloud_too_many_devices", "Ton compte a déjà 10 appareils : révoque-en un dans Phone pour en ajouter un autre."),
        (409, _) => AppError::new("cloud_conflict", "Action impossible dans l'état actuel."),
        (410, _) => AppError::new("cloud_gone", "Ce lien a expiré, est épuisé ou a été révoqué."),
        (413, _) => AppError::new("cloud_too_large", "Copie trop grande pour le serveur."),
        (507, _) => AppError::new("cloud_storage_full", "Le serveur est plein pour l'instant : rien n'a été perdu, réessaie plus tard."),
        (429, _) => AppError::new("cloud_rate_limited", "Trop de requêtes : réessaie dans une minute."),
        (400, "secret_refused") => AppError::new("cloud_blocked", "Le serveur a refusé un texte qui ressemble à un secret."),
        (400, _) => AppError::new("cloud_bad_request", "Requête refusée par le serveur."),
        _ => AppError::new("cloud_server", format!("Erreur du serveur TekConnect ({}).", a.status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_server_quotas_have_their_own_messages() {
        let ans = |status: u16, code: &str| Answer { status, version: None, bytes: format!("{{\"error\":\"{code}\"}}").into_bytes() };
        assert_eq!(status_error(&ans(409, "too_many_devices")).code(), "cloud_too_many_devices");
        assert_eq!(status_error(&ans(409, "stale_version")).code(), "cloud_stale");
        assert_eq!(status_error(&ans(507, "storage_full")).code(), "cloud_storage_full");
    }

    const MY: &str = "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImZha2UifQ.FAKEsignatureFORtestsONLY0123";

    /// A client towards a port nobody listens on: any request that got past the guard
    /// would fail with a network error, so `cloud_blocked` proves nothing left.
    fn client() -> Client {
        let g = Guard::new(&[MY.to_string()], &[crate::calfeed::tests::LINK.to_string()], Some("/home/alice"));
        Client::new("http://127.0.0.1:9", g).unwrap()
    }

    #[test]
    fn origins_are_https_except_on_this_computer() {
        assert_eq!(normalize_origin("https://Cloud.Example.org/").unwrap(), "https://cloud.example.org");
        assert_eq!(normalize_origin("http://127.0.0.1:8787").unwrap(), "http://127.0.0.1:8787");
        assert_eq!(normalize_origin("http://localhost:8787").unwrap(), "http://localhost:8787");
        assert_eq!(normalize_origin("http://cloud.example.org").unwrap_err().code(), "https_required");
        for bad in ["cloud.example.org", "https://a.example/path", "https://u:p@a.example", "ftp://a.example", "https://a.example?x=1", "https://"] {
            assert!(normalize_origin(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_client_refuses_the_my_token_before_the_network() {
        let c = client();
        let e = c.send("POST", "/v1/me", Body::Json(serde_json::json!({ "display_name": MY }))).unwrap_err();
        assert_eq!(e.code(), "cloud_blocked");
        assert!(!e.to_string().contains("FAKE"), "the message never repeats the secret");
    }

    #[test]
    fn the_client_refuses_the_calendar_link() {
        let c = client();
        let e = c.send("POST", "/v1/invites", Body::Json(serde_json::json!({ "preview": { "message": crate::calfeed::tests::LINK } }))).unwrap_err();
        assert_eq!(e.code(), "cloud_blocked");
        let e = c.send("GET", "/v1/invites/FAKE0token0for0tests0only42", Body::None).unwrap_err();
        assert_eq!(e.code(), "cloud_blocked", "the path is checked too");
    }

    #[test]
    fn the_client_refuses_cookies_and_jwts() {
        let c = client();
        for v in ["Cookie: user=abc", "user=abc; Path=/", "eyJhbGciOiJub25lIn0.eyJhIjoxfQ.x"] {
            let e = c.send("PATCH", "/v1/me", Body::Json(serde_json::json!({ "display_name": v }))).unwrap_err();
            assert_eq!(e.code(), "cloud_blocked", "{v}");
        }
    }

    #[test]
    fn the_client_refuses_local_paths() {
        let c = client();
        for v in ["/home/alice/delivery", "/home/bob", "C:\\Users\\alice", "file:///etc/hosts"] {
            let e = c.send("PATCH", "/v1/me", Body::Json(serde_json::json!({ "display_name": v }))).unwrap_err();
            assert_eq!(e.code(), "cloud_blocked", "{v}");
        }
    }

    #[test]
    fn a_sealed_blob_with_a_secret_inside_is_refused() {
        let c = client();
        let s = Sealed { category: "agenda", version: 1, bytes: format!("TKS1{MY}").into_bytes() };
        assert_eq!(c.send("PUT", "/v1/sync/agenda", Body::Sealed(&s)).unwrap_err().code(), "cloud_blocked");
    }

    // ---- connection test, against canned answers on 127.0.0.1 ----

    fn answer(status: u16, headers: &str, body: &str) -> String {
        format!("HTTP/1.1 {status} X\r\n{headers}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len())
    }

    /// A local server that answers each connection with the next canned answer; returns its
    /// origin and the paths it was asked.
    fn serve(answers: Vec<String>) -> (String, std::sync::Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", l.local_addr().unwrap());
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let log = seen.clone();
        std::thread::spawn(move || {
            for a in answers {
                let Ok((mut s, _)) = l.accept() else { return };
                let mut buf = [0u8; 4096];
                let n = s.read(&mut buf).unwrap_or(0);
                let line = String::from_utf8_lossy(&buf[..n]).lines().next().unwrap_or_default().to_string();
                log.lock().unwrap().push(line);
                let _ = s.write_all(a.as_bytes());
            }
        });
        (origin, seen)
    }

    const VERSION: &str = r#"{"service":"tekconnect","version":"0.1.0-alpha.1","api":1}"#;
    const JSON: &str = "Content-Type: application/json\r\n";

    #[test]
    fn the_check_recognises_a_tekconnect_server_and_its_phone_page() {
        let shell = r#"{"version":"0.1","sha256":"ab","files":{"index.html":"cd"}}"#;
        let (origin, seen) = serve(vec![answer(200, JSON, VERSION), answer(200, JSON, shell)]);
        let c = check_server(&origin, client().guard().clone()).unwrap();
        assert_eq!((c.kind, c.version.as_deref(), c.mobile_page, c.http_status), ("ok", Some("0.1.0-alpha.1"), true, None));
        assert!(c.latency_ms.is_some());
        assert_eq!(*seen.lock().unwrap(), vec!["GET /v1/version HTTP/1.1", "GET /m/shell.json HTTP/1.1"], "two reads, nothing else");
        let json = serde_json::to_value(&c).unwrap();
        assert_eq!(json["mobilePage"], true, "camelCase for the window");
        assert!(json.get("httpStatus").is_some() && json.get("latencyMs").is_some());

        // Without the phone's page.
        let (origin, _) = serve(vec![answer(200, JSON, VERSION), answer(404, JSON, r#"{"error":"not_found"}"#)]);
        let c = check_server(&origin, client().guard().clone()).unwrap();
        assert_eq!((c.kind, c.mobile_page), ("ok", false));
        // A version that is not a plain version is not shown.
        let (origin, _) = serve(vec![answer(200, JSON, r#"{"service":"tekconnect","version":"<b>x</b>"}"#), answer(404, "", "")]);
        assert_eq!(check_server(&origin, client().guard().clone()).unwrap().version, None);
    }

    #[test]
    fn the_check_names_what_answers_instead() {
        let cases = [
            (answer(404, "", "Not Found"), "not_tekconnect", Some(404)),
            (answer(200, "Content-Type: text/html\r\n", "<html>nginx</html>"), "not_tekconnect", Some(200)),
            (answer(200, JSON, r#"{"service":"other"}"#), "not_tekconnect", Some(200)),
            (answer(502, "", "Bad Gateway"), "http", Some(502)),
            // A redirect is never followed: only this answer is ever asked for.
            (answer(301, "Location: https://elsewhere.example/v1/version\r\n", ""), "http", Some(301)),
        ];
        for (a, kind, status) in cases {
            let (origin, seen) = serve(vec![a]);
            let c = check_server(&origin, client().guard().clone()).unwrap();
            assert_eq!((c.kind, c.http_status, c.mobile_page), (kind, status, false), "{kind} {status:?}");
            assert_eq!(seen.lock().unwrap().len(), 1);
        }
    }

    #[test]
    fn the_check_names_network_failures() {
        // Nothing listens: refused.
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        assert_eq!(check_server(&format!("http://127.0.0.1:{port}"), client().guard().clone()).unwrap().kind, "refused");
        // Accepts and never answers: timeout.
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let origin = format!("http://{}", l.local_addr().unwrap());
        let hold = std::thread::spawn(move || {
            let s = l.accept();
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(s);
        });
        assert_eq!(check_server_with(&origin, client().guard().clone(), 1).unwrap().kind, "timeout");
        hold.join().unwrap();
        // https towards a plain HTTP server: the TLS handshake fails.
        let (origin, _) = serve(vec![answer(200, JSON, VERSION)]);
        let tls = origin.replace("http://", "https://");
        assert_eq!(check_server_with(&tls, client().guard().clone(), 2).unwrap().kind, "tls");
        // http elsewhere than on this computer is refused before any request.
        assert_eq!(check_server("http://tek.example.org", client().guard().clone()).unwrap_err().code(), "https_required");
        assert_eq!(failure_kind(&ureq::Error::HostNotFound, true), "dns");
    }

    #[test]
    fn a_clean_request_reaches_the_network() {
        let c = client();
        // Nothing listens on port 9: the guard let it through, the network refused it.
        let e = c.send("PATCH", "/v1/me", Body::Json(serde_json::json!({ "display_name": "Alice" }))).unwrap_err();
        assert_eq!(e.code(), "cloud_network");
        assert!(c.outgoing("/../etc", &Body::None).is_err());
    }
}
