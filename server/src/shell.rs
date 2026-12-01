//! The phone's web page under `/m/` (optional: `TEKCONNECT_SHELL_DIR`, the PWA's `dist/`).
//!
//! Only the files listed in its `shell.json` are served, each checked against its SHA-256
//! when the server starts (a file that does not match stops the shell from loading). They
//! are kept in memory; nothing else on the disk is reachable from here. Strict CSP, no
//! inline script, no eval. The desktop fetches `shell.json` and the files to compare them
//! with the version it was built with (`Status.shell`).

use std::collections::HashMap;
use std::path::Path;

use axum::extract::{Path as UrlPath, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use serde::Deserialize;

use crate::crypto;
use crate::AppState;

/// The page's own policy (the same is in its `<meta>`), plus no framing.
pub const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; font-src 'self'; connect-src 'self'; manifest-src 'self'; worker-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[derive(Deserialize)]
struct Manifest {
    version: String,
    sha256: String,
    files: HashMap<String, String>,
}

pub struct Shell {
    pub version: String,
    pub sha256: String,
    files: HashMap<String, (Vec<u8>, &'static str)>,
    manifest: Vec<u8>,
}

fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("webmanifest") => "application/manifest+json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("woff2") => "font/woff2",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// A relative path made of plain segments: no `..`, no absolute path, no odd character.
fn safe(path: &str) -> bool {
    !path.is_empty()
        && path.len() <= 200
        && !path.starts_with('/')
        && path.split('/').all(|s| !s.is_empty() && s != "." && s != "..")
        && path.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
}

impl Shell {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let raw = std::fs::read(dir.join("shell.json")).map_err(|_| "shell.json introuvable".to_string())?;
        let m: Manifest = serde_json::from_slice(&raw).map_err(|_| "shell.json illisible".to_string())?;
        let mut lines: Vec<(&String, &String)> = m.files.iter().collect();
        lines.sort();
        let total = hex::encode(crypto::sha256(lines.iter().map(|(p, h)| format!("{h}  {p}")).collect::<Vec<_>>().join("\n").as_bytes()));
        if total != m.sha256 {
            return Err("shell.json : empreinte globale incohérente".into());
        }
        let mut files = HashMap::new();
        for (path, sum) in &m.files {
            if !safe(path) || path == "shell.json" {
                return Err(format!("chemin refusé dans shell.json : {path}"));
            }
            let bytes = std::fs::read(dir.join(path)).map_err(|_| format!("fichier manquant : {path}"))?;
            if hex::encode(crypto::sha256(&bytes)) != *sum {
                return Err(format!("empreinte différente : {path}"));
            }
            files.insert(path.clone(), (bytes, content_type(path)));
        }
        if !files.contains_key("index.html") {
            return Err("index.html absent de shell.json".into());
        }
        Ok(Self { version: m.version, sha256: m.sha256, files, manifest: raw })
    }

    fn respond(&self, path: &str) -> Response {
        let (bytes, ctype) = if path == "shell.json" {
            (&self.manifest, "application/json")
        } else {
            match self.files.get(path) {
                Some((b, t)) => (b, *t),
                None => return crate::error::ApiError::NotFound.into_response(),
            }
        };
        // Hashed assets never change; the rest is checked again at each visit.
        let cache = if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "no-cache" };
        let mut res = (StatusCode::OK, bytes.clone()).into_response();
        let h = res.headers_mut();
        h.insert(header::CONTENT_TYPE, HeaderValue::from_static(ctype));
        h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
        h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(CSP));
        h.insert("cross-origin-opener-policy", HeaderValue::from_static("same-origin"));
        h.insert("cross-origin-resource-policy", HeaderValue::from_static("same-origin"));
        h.insert("permissions-policy", HeaderValue::from_static("camera=(self), microphone=(), geolocation=(), payment=(), usb=()"));
        res
    }
}

pub async fn root() -> Redirect {
    Redirect::permanent("/m/")
}

/// `/m/` and `/m/pair` are the page itself; the QR's fragment stays in the browser.
pub async fn index(State(st): State<AppState>) -> Response {
    match st.shell.as_ref() {
        Some(s) => s.respond("index.html"),
        None => crate::error::ApiError::NotFound.into_response(),
    }
}

pub async fn file(State(st): State<AppState>, UrlPath(path): UrlPath<String>) -> Response {
    match st.shell.as_ref() {
        Some(s) if path == "pair" => s.respond("index.html"),
        Some(s) if safe(&path) => s.respond(&path),
        _ => crate::error::ApiError::NotFound.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_shell(dir: &Path, tamper: bool) {
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        let files = [("index.html", "<!doctype html><title>t</title>"), ("assets/a.js", "console.log(1)"), ("sw.js", "//sw")];
        let mut map = serde_json::Map::new();
        for (p, c) in files {
            std::fs::write(dir.join(p), c).unwrap();
            map.insert(p.into(), hex::encode(crypto::sha256(c.as_bytes())).into());
        }
        let mut lines: Vec<String> = map.iter().map(|(p, h)| format!("{}  {p}", h.as_str().unwrap())).collect();
        lines.sort_by(|a, b| a.split("  ").nth(1).cmp(&b.split("  ").nth(1)));
        let total = hex::encode(crypto::sha256(lines.join("\n").as_bytes()));
        std::fs::write(dir.join("shell.json"), serde_json::json!({ "version": "0.1", "sha256": total, "files": map }).to_string()).unwrap();
        std::fs::write(dir.join("secret.txt"), "not listed").unwrap();
        if tamper {
            std::fs::write(dir.join("assets/a.js"), "fetch('https://evil.example')").unwrap();
        }
    }

    #[test]
    fn only_listed_files_with_their_hash_are_served() {
        let tmp = tempfile::tempdir().unwrap();
        write_shell(tmp.path(), false);
        let s = Shell::load(tmp.path()).unwrap();
        assert_eq!(s.respond("assets/a.js").status(), StatusCode::OK);
        let r = s.respond("index.html");
        assert_eq!(r.headers()[header::CONTENT_SECURITY_POLICY], CSP);
        assert_eq!(r.headers()[header::CACHE_CONTROL], "no-cache");
        assert_eq!(s.respond("assets/a.js").headers()[header::CACHE_CONTROL], "public, max-age=31536000, immutable");
        assert_eq!(s.respond("secret.txt").status(), StatusCode::NOT_FOUND, "not in shell.json");
        assert_eq!(s.respond("shell.json").status(), StatusCode::OK);
        for p in ["../etc/passwd", "/etc/passwd", "assets/../secret.txt", "a//b", "a b", "%2e%2e/x"] {
            assert!(!safe(p), "{p}");
        }
        let tmp2 = tempfile::tempdir().unwrap();
        write_shell(tmp2.path(), true);
        assert!(Shell::load(tmp2.path()).err().unwrap().contains("assets/a.js"), "a modified file stops the shell");
    }
}
