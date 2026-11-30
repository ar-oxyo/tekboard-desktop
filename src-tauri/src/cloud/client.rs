//! The one HTTP client of TekConnect Cloud. Every request goes through `send`, which runs
//! the egress guard on the path and the body first: nothing reaches the network before it.
//! No redirect is followed (the token would follow it), `https` is required except for a
//! server on this computer (local tests), and the token travels only in `Authorization`.

use serde::de::DeserializeOwned;
use serde_json::Value;

use super::guard::Guard;
use crate::error::{AppError, Result};

const TIMEOUT_SECS: u64 = 20;
/// Largest answer read (a sync blob is 512 KiB at most).
const MAX_ANSWER: u64 = 1024 * 1024;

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
        let origin = normalize_origin(origin)?;
        let agent: ureq::Agent = ureq::Agent::config_builder()
            .http_status_as_error(false)
            .https_only(origin.starts_with("https://"))
            .max_redirects(0)
            .timeout_global(Some(std::time::Duration::from_secs(TIMEOUT_SECS)))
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
        })
    }

    pub fn send(&self, method: &str, path: &str, body: Body) -> Result<Answer> {
        let bytes = self.outgoing(path, &body)?;
        let mut req = ureq::http::Request::builder().method(method).uri(format!("{}{}", self.origin, path));
        match &body {
            Body::None => {}
            Body::Json(_) => req = req.header("Content-Type", "application/json"),
            Body::Sealed(s) => {
                req = req.header("Content-Type", "application/octet-stream").header("X-Sync-Version", s.version.to_string());
            }
        }
        if let Some(t) = &self.token {
            req = req.header("Authorization", format!("Bearer {}", t.as_str()));
        }
        let req = req.body(bytes).map_err(|_| AppError::new("cloud_bad_path", "Requête invalide."))?;
        let mut resp = self.agent.run(req).map_err(network_error)?;
        let status = resp.status().as_u16();
        let version = resp.headers().get("x-sync-version").and_then(|v| v.to_str().ok()).and_then(|v| v.parse().ok());
        let bytes = resp.body_mut().with_config().limit(MAX_ANSWER).read_to_vec().map_err(network_error)?;
        Ok(Answer { status, version, bytes })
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
        (409, _) => AppError::new("cloud_conflict", "Action impossible dans l'état actuel."),
        (410, _) => AppError::new("cloud_gone", "Ce lien a expiré, est épuisé ou a été révoqué."),
        (413, _) => AppError::new("cloud_too_large", "Copie trop grande pour le serveur."),
        (429, _) => AppError::new("cloud_rate_limited", "Trop de requêtes : réessaie dans une minute."),
        (400, "secret_refused") => AppError::new("cloud_blocked", "Le serveur a refusé un texte qui ressemble à un secret."),
        (400, _) => AppError::new("cloud_bad_request", "Requête refusée par le serveur."),
        _ => AppError::new("cloud_server", format!("Erreur du serveur TekConnect ({}).", a.status)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn a_clean_request_reaches_the_network() {
        let c = client();
        // Nothing listens on port 9: the guard let it through, the network refused it.
        let e = c.send("PATCH", "/v1/me", Body::Json(serde_json::json!({ "display_name": "Alice" }))).unwrap_err();
        assert_eq!(e.code(), "cloud_network");
        assert!(c.outgoing("/../etc", &Body::None).is_err());
    }
}
