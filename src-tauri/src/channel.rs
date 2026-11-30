//! Release or Dev channel. TekBoard Dev is the same source built with the `channel-dev` feature
//! and `tauri.dev.conf.json` merged over the release configuration (another identifier, so
//! other data, config, cache and log folders, another single instance and no updater). Every
//! name that two installed copies could otherwise share on one computer comes from here: the
//! run-time folder (TekLive requests, Artix's socket), the LAN service of Connect and the
//! deep-link scheme. Dev can therefore run next to the release without seeing or touching it.

use serde::Serialize;

/// Built as TekBoard Dev.
pub const DEV: bool = cfg!(feature = "channel-dev");

/// `dev` or `release`.
pub const NAME: &str = if DEV { "dev" } else { "release" };

/// Folder under `$XDG_RUNTIME_DIR` (or the temp folder) for sockets and request files.
pub const RUNTIME_DIR: &str = if DEV { "tekboard-dev" } else { "tekboard" };

/// DNS-SD service Connect advertises and browses on the local network.
pub const LAN_SERVICE: &str = if DEV { "_tekboard-dev._tcp.local." } else { "_tekboard._tcp.local." };

/// Scheme of the deep links this copy registers (`tekboard://invite/…`).
pub const LINK_SCHEME: &str = if DEV { "tekboard-dev" } else { "tekboard" };

/// The identifier `tauri.conf.json` (release) or `tauri.dev.conf.json` (Dev) gives this copy.
pub const IDENTIFIER: &str = if DEV { "dev.tekboard.dev" } else { "dev.tekboard.app" };

/// Optional parts compiled into this binary.
pub fn features() -> Vec<&'static str> {
    let mut f = Vec::new();
    if cfg!(feature = "cloud") {
        f.push("cloud");
    }
    if cfg!(feature = "my-write") {
        f.push("my-write");
    }
    f
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Channel {
    pub channel: &'static str,
    pub features: Vec<&'static str>,
    pub identifier: String,
    pub version: String,
    pub data_dir: String,
    pub cache_dir: String,
    pub runtime_dir: String,
    pub lan_service: &'static str,
    pub link_scheme: &'static str,
    /// Whether this copy may look for and install updates (never in Dev).
    pub updates: bool,
}

pub fn runtime_dir() -> std::path::PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir).join(RUNTIME_DIR)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A Dev copy shares no folder, service, scheme or identifier with the release, and the
    /// Dev configuration really gives it another identifier and no updater.
    #[test]
    fn dev_and_release_names_never_collide() {
        let pairs = [
            ("tekboard-dev", "tekboard"),
            ("_tekboard-dev._tcp.local.", "_tekboard._tcp.local."),
            ("tekboard-dev", "tekboard"),
            ("dev.tekboard.dev", "dev.tekboard.app"),
        ];
        for (dev, release) in pairs {
            assert_ne!(dev, release);
        }
        let current = [RUNTIME_DIR, LAN_SERVICE, LINK_SCHEME, IDENTIFIER];
        if DEV {
            assert!(current.iter().all(|n| n.contains("-dev") || n.ends_with(".dev")), "{current:?}");
        } else {
            assert!(current.iter().all(|n| !n.contains("-dev") && !n.ends_with(".dev")), "{current:?}");
        }
        let release: serde_json::Value = serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let dev: serde_json::Value = serde_json::from_str(include_str!("../tauri.dev.conf.json")).unwrap();
        assert_eq!(release["identifier"], "dev.tekboard.app");
        assert_eq!(dev["identifier"], "dev.tekboard.dev");
        assert_eq!(dev["productName"], "TekBoard Dev");
        assert_eq!(dev["plugins"]["updater"]["endpoints"].as_array().map(|a| a.len()), Some(0), "Dev never looks for updates");
        assert!(dev["bundle"]["icon"].as_array().unwrap().iter().all(|i| i.as_str().unwrap().starts_with("icons/dev/")));
    }

    #[test]
    fn the_channel_feature_brings_the_experiments() {
        let manifest: toml::Value = toml::from_str(include_str!("../Cargo.toml")).unwrap();
        let dev: Vec<&str> = manifest["features"]["channel-dev"].as_array().unwrap().iter().filter_map(|v| v.as_str()).collect();
        assert_eq!(dev, ["cloud", "my-write"]);
        if DEV {
            assert_eq!(features(), ["cloud", "my-write"]);
        }
    }
}
