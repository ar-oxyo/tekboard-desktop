//! Server configuration, read from the environment. No secret is needed: tokens are
//! random and stored as SHA-256, so there is no server key to protect.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Debug)]
pub struct Rate {
    /// Bucket size (burst).
    pub burst: u32,
    /// Tokens added per minute.
    pub per_minute: u32,
}

#[derive(Clone, Debug)]
pub struct Config {
    pub bind: SocketAddr,
    pub db_path: PathBuf,
    /// Public origin (`https://example.org`), used in invitation links and bound
    /// into the signed login message.
    pub public_url: String,
    /// Read the client address from `X-Forwarded-For` (only behind our own Caddy).
    pub trust_proxy: bool,
    pub ws_hello_timeout: Duration,
    /// No client message for this long closes the socket (heartbeat every 25 s).
    pub ws_idle_timeout: Duration,
    /// Every request without a bearer token, per client address.
    pub rate_global: Rate,
    /// Requests carrying a bearer token, per client address: only a loose ceiling, since a
    /// whole campus may share one address. The real budget is `rate_account`.
    pub rate_ip_authed: Rate,
    /// Every authenticated request (reads included), per account, all its devices together.
    pub rate_account: Rate,
    /// Login, pairing offers and claims, invitation pages, per client address.
    pub rate_public: Rate,
    /// Writes, per account.
    pub rate_write: Rate,
    /// The phone's page (the PWA's `dist/`), served under `/m/`. None: no page.
    pub shell_dir: Option<PathBuf>,
    /// Sealed messages, per account (`POST /v1/messages`).
    pub rate_msg: Rate,
    /// Chunks of shared files uploaded or downloaded, per account.
    pub rate_chunk: Rate,
    /// Bytes of shared files the whole server keeps at most (`TEKCONNECT_SHARE_TOTAL_MAX`);
    /// beyond, a new share gets 507.
    pub share_total_max: u64,
    /// Relayed TekSpace rooms (Dev channel, `TEKCONNECT_ROOMS=1`). Off: `/v1/rooms*` is 404.
    pub rooms: bool,
    /// Largest size of the database file (`TEKCONNECT_DB_MAX_BYTES`, SQLite `max_page_count`):
    /// beyond, a write that needs room gets 507 `storage_full`, so many accounts together
    /// cannot fill the disk. Deletions and the purge keep working.
    pub db_max_bytes: u64,
}

/// 2 GiB of shared files by default.
pub const SHARE_TOTAL_MAX_DEFAULT: u64 = 2 << 30;
/// 8 GiB of database by default.
pub const DB_MAX_BYTES_DEFAULT: u64 = 8 << 30;

pub const HEARTBEAT_SECS: u64 = 25;
pub const IDLE_CUTOFF_SECS: u64 = 60;

impl Config {
    pub fn from_env() -> Result<Self, String> {
        let var = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let bind = var("TEKCONNECT_BIND")
            .unwrap_or_else(|| "127.0.0.1:8787".into())
            .parse::<SocketAddr>()
            .map_err(|_| "TEKCONNECT_BIND: adresse invalide".to_string())?;
        let db_path = PathBuf::from(var("TEKCONNECT_DB").unwrap_or_else(|| "data/tekconnect.db".into()));
        let public_url = var("TEKCONNECT_PUBLIC_URL").unwrap_or_else(|| format!("http://localhost:{}", bind.port()));
        let public_url = check_public_url(&public_url)?;
        let trust_proxy = matches!(var("TEKCONNECT_TRUST_PROXY").as_deref(), Some("1") | Some("true"));
        let shell_dir = var("TEKCONNECT_SHELL_DIR").map(PathBuf::from);
        let share_total_max = match var("TEKCONNECT_SHARE_TOTAL_MAX") {
            None => SHARE_TOTAL_MAX_DEFAULT,
            Some(v) => v
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n > 0)
                .ok_or_else(|| "TEKCONNECT_SHARE_TOTAL_MAX : un nombre d'octets est attendu".to_string())?,
        };
        let rooms = matches!(var("TEKCONNECT_ROOMS").as_deref(), Some("1") | Some("true"));
        let db_max_bytes = match var("TEKCONNECT_DB_MAX_BYTES") {
            None => DB_MAX_BYTES_DEFAULT,
            Some(v) => v
                .trim()
                .parse::<u64>()
                .ok()
                .filter(|n| *n >= 16 << 20)
                .ok_or_else(|| "TEKCONNECT_DB_MAX_BYTES : un nombre d'octets (16 Mio au moins) est attendu".to_string())?,
        };
        Ok(Self { bind, db_path, public_url, trust_proxy, shell_dir, share_total_max, rooms, db_max_bytes, ..Self::defaults() })
    }

    /// Values for tests: generous general limits, short WebSocket timeouts. The message and
    /// chunk buckets keep their real values, so the tests exercise them.
    pub fn for_tests() -> Self {
        Self {
            ws_hello_timeout: Duration::from_millis(500),
            ws_idle_timeout: Duration::from_millis(800),
            rate_global: Rate { burst: 10_000, per_minute: 10_000 },
            rate_public: Rate { burst: 10_000, per_minute: 10_000 },
            rate_write: Rate { burst: 10_000, per_minute: 10_000 },
            rate_ip_authed: Rate { burst: 10_000, per_minute: 10_000 },
            rate_account: Rate { burst: 10_000, per_minute: 10_000 },
            ..Self::defaults()
        }
    }

    fn defaults() -> Self {
        Self {
            bind: "127.0.0.1:8787".parse().expect("static address"),
            db_path: PathBuf::from("data/tekconnect.db"),
            public_url: "http://localhost:8787".into(),
            trust_proxy: false,
            ws_hello_timeout: Duration::from_secs(5),
            ws_idle_timeout: Duration::from_secs(IDLE_CUTOFF_SECS),
            rate_global: Rate { burst: 120, per_minute: 300 },
            // About ten times one account's budget: a lecture hall behind one school NAT.
            rate_ip_authed: Rate { burst: 1_200, per_minute: 3_000 },
            rate_account: Rate { burst: 120, per_minute: 300 },
            rate_public: Rate { burst: 10, per_minute: 20 },
            rate_write: Rate { burst: 60, per_minute: 120 },
            shell_dir: None,
            rate_msg: Rate { burst: 30, per_minute: 60 },
            rate_chunk: Rate { burst: 20, per_minute: 120 },
            share_total_max: SHARE_TOTAL_MAX_DEFAULT,
            rooms: false,
            db_max_bytes: DB_MAX_BYTES_DEFAULT,
        }
    }
}

/// An origin only: `https://host[:port]`, or `http://` for localhost. No path, no trailing slash.
pub fn check_public_url(raw: &str) -> Result<String, String> {
    let url = raw.trim().trim_end_matches('/');
    let rest = if let Some(r) = url.strip_prefix("https://") {
        r
    } else if let Some(r) = url.strip_prefix("http://") {
        let host = r.split(':').next().unwrap_or("");
        if !matches!(host, "localhost" | "127.0.0.1") {
            return Err("TEKCONNECT_PUBLIC_URL : https obligatoire hors localhost".into());
        }
        r
    } else {
        return Err("TEKCONNECT_PUBLIC_URL : doit commencer par https://".into());
    };
    let ok = !rest.is_empty()
        && rest.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'));
    if !ok {
        return Err("TEKCONNECT_PUBLIC_URL : une origine seule (sans chemin) est attendue".into());
    }
    Ok(url.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_url_is_an_origin() {
        assert_eq!(check_public_url("https://tek.example.org/").unwrap(), "https://tek.example.org");
        assert!(check_public_url("http://localhost:8787").is_ok());
        assert!(check_public_url("http://tek.example.org").is_err());
        assert!(check_public_url("https://tek.example.org/path").is_err());
        assert!(check_public_url("ftp://x").is_err());
    }
}
