//! What the cloud client keeps on this computer, in `<data>/cloud/` (folder 0700):
//! - `state.json` (0600): server, account, preferences (every category off by default),
//!   versions, dates, devices paired from here. No secret.
//! - `secrets.json` (0600, written like `ai::secrets`): the TekConnect device key, distinct
//!   from Connect's LAN identity; the session token; the data key K; this desktop's P-256
//!   receiving key (K after a rotation by another desktop). Never in the settings, never
//!   sent to the window.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use super::crypto::DataKey;
use crate::error::{AppError, Result};

/// Mobile Sync categories, in display order. `presence` is the friends' directory and the
/// phone's permission to read their presence.
pub const CATEGORIES: [&str; 5] = ["agenda", "projects", "tasks", "stats", "presence"];

pub fn category(name: &str) -> Result<&'static str> {
    CATEGORIES.iter().copied().find(|c| *c == name).ok_or_else(|| AppError::new("invalid_category", "Catégorie inconnue."))
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct KnownDevice {
    pub id: String,
    pub name: String,
    /// `mobile` or `desktop`.
    pub kind: String,
    pub paired_at: i64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CloudState {
    /// Origin of the server (`https://…`, or `http://127.0.0.1:…` for a local test).
    pub server: Option<String>,
    pub account_id: Option<String>,
    pub device_id: Option<String>,
    pub display_name: String,
    /// Hex SHA-256 of the account key: computed here from this desktop's key, or read
    /// from the server once by a linked desktop.
    pub fingerprint: Option<String>,
    /// Categories turned on. Absent = off.
    pub categories: BTreeMap<String, bool>,
    /// Last version written or seen per category; never goes down, even after a deletion.
    pub versions: BTreeMap<String, u64>,
    pub last_sync: BTreeMap<String, i64>,
    /// Fields masked by the guard at the last upload, per category.
    pub masked: BTreeMap<String, u32>,
    /// Generation of K; grows at each rotation.
    pub key_epoch: u64,
    pub devices: Vec<KnownDevice>,
    pub has_recovery: bool,
    /// Last head of the device log seen here (`seq`, hex hash): a shorter or rewritten
    /// log is refused.
    pub log_head: Option<(u64, String)>,
    /// The desktop that linked this one (its device id), countersigned in the log.
    pub linked_by: Option<String>,
    /// Entries of devices paired here that the server has not taken yet (sent again).
    pub pending_log: Vec<PendingAdd>,
    /// Devices of the server's list (or entries of the log) without a valid chain, by name
    /// or position, at the last check. Shown to the user; they never receive K.
    pub untrusted: Vec<String>,
    /// Devices revoked from this computer: never given K again, whatever the server or the
    /// log say, and never written back into the log (security review of B2).
    pub revoked: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PendingAdd {
    pub device_id: String,
    pub kind: String,
    /// base64url P-256 key the device receives K under.
    pub enc_pub: String,
    /// base64url Ed25519 key (a desktop).
    pub sign_pub: Option<String>,
}

impl CloudState {
    /// Remembers a revocation before anything else happens: the device leaves the pending
    /// log entries and the local list, and stays out of every later rotation.
    pub fn mark_revoked(&mut self, id: &str) {
        if !self.revoked.iter().any(|r| r == id) {
            self.revoked.push(id.to_string());
        }
        self.pending_log.retain(|p| p.device_id != id);
        self.devices.retain(|d| d.id != id);
    }

    /// The log entries still to send, never one of a revoked device.
    pub fn pending_to_send(&self) -> Vec<PendingAdd> {
        self.pending_log.iter().filter(|p| !self.revoked.contains(&p.device_id)).cloned().collect()
    }

    pub fn enabled(&self, cat: &str) -> bool {
        self.categories.get(cat).copied().unwrap_or(false)
    }
    pub fn signed_in(&self) -> bool {
        self.account_id.is_some()
    }
}

#[derive(Clone, Debug)]
pub struct Store {
    dir: PathBuf,
}

const DEVICE_KEY: &str = "device_key";
const TOKEN: &str = "token";
const DATA_KEY: &str = "data_key";
const ENC_KEY: &str = "enc_key";

impl Store {
    /// The legacy single-server folder `<data>/cloud/` (kept for the migration and the tests).
    pub fn new(data_dir: &Path) -> Self {
        Store { dir: data_dir.join("cloud") }
    }

    /// The folder of one server profile (`<data>/cloud/p/<id>/`).
    pub fn at(dir: PathBuf) -> Self {
        Store { dir }
    }

    fn ensure_dir(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        crate::platform::restrict_dir(&self.dir)?;
        Ok(())
    }

    fn secrets(&self) -> PathBuf {
        self.dir.join("secrets.json")
    }

    pub fn load(&self) -> CloudState {
        std::fs::read_to_string(self.dir.join("state.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, s: &CloudState) -> Result<()> {
        self.ensure_dir()?;
        let path = self.dir.join("state.json");
        let tmp = path.with_extension("json.tmp");
        {
            use std::io::Write;
            let mut f = crate::platform::private(std::fs::OpenOptions::new().write(true).create(true).truncate(true)).open(&tmp)?;
            f.write_all(serde_json::to_string_pretty(s)?.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, &path)?;
        crate::platform::restrict_file(&path)?;
        Ok(())
    }

    fn get(&self, name: &str) -> Option<String> {
        crate::ai::secrets::get_in(&self.secrets(), name)
    }

    fn set(&self, name: &str, value: Option<&str>) -> Result<()> {
        self.ensure_dir()?;
        crate::ai::secrets::set_in(&self.secrets(), name, value)
    }

    fn get_bytes(&self, name: &str) -> Option<Zeroizing<Vec<u8>>> {
        self.get(name).and_then(|v| URL_SAFE_NO_PAD.decode(v.as_bytes()).ok()).map(Zeroizing::new)
    }

    fn set_bytes(&self, name: &str, value: Option<&[u8]>) -> Result<()> {
        let enc = value.map(|v| Zeroizing::new(URL_SAFE_NO_PAD.encode(v)));
        self.set(name, enc.as_deref().map(|s| s.as_str()))
    }

    /// The TekConnect device key (Ed25519 seed), created on first use.
    pub fn device_key(&self) -> Result<ed25519_dalek::SigningKey> {
        if let Some(seed) = self.get_bytes(DEVICE_KEY) {
            let arr: [u8; 32] = seed.as_slice().try_into().map_err(|_| AppError::new("invalid_key", "Clé d'appareil TekConnect illisible."))?;
            return Ok(ed25519_dalek::SigningKey::from_bytes(&arr));
        }
        let seed = Zeroizing::new(super::crypto::random::<32>()?);
        self.set_bytes(DEVICE_KEY, Some(seed.as_slice()))?;
        Ok(ed25519_dalek::SigningKey::from_bytes(&seed))
    }

    /// Replaces the device key (recovery, joining an account from a second desktop).
    pub fn set_device_key(&self, key: &ed25519_dalek::SigningKey) -> Result<()> {
        self.set_bytes(DEVICE_KEY, Some(key.to_bytes().as_slice()))
    }

    pub fn token(&self) -> Option<Zeroizing<String>> {
        self.get(TOKEN).map(Zeroizing::new)
    }

    pub fn set_token(&self, token: Option<&str>) -> Result<()> {
        self.set(TOKEN, token)
    }

    pub fn data_key(&self) -> Option<DataKey> {
        self.get_bytes(DATA_KEY).and_then(|b| DataKey::from_bytes(&b).ok())
    }

    pub fn set_data_key(&self, k: Option<&DataKey>) -> Result<()> {
        self.set_bytes(DATA_KEY, k.map(|k| k.bytes().as_slice()))
    }

    /// This desktop's P-256 receiving key (K comes to it under this key after another
    /// desktop rotates it), created on first use.
    pub fn enc_key(&self) -> Result<super::crypto::Ephemeral> {
        if let Some(b) = self.get_bytes(ENC_KEY) {
            return super::crypto::Ephemeral::from_secret(&b);
        }
        let k = super::crypto::Ephemeral::generate()?;
        self.set_enc_key(&k)?;
        Ok(k)
    }

    pub fn set_enc_key(&self, k: &super::crypto::Ephemeral) -> Result<()> {
        self.set_bytes(ENC_KEY, Some(k.secret_bytes().as_slice()))
    }

    /// Forgets everything (account deleted on the server, or the user leaves TekConnect).
    pub fn wipe(&self) -> Result<()> {
        for f in ["secrets.json", "state.json", "social.db", "social.db-wal", "social.db-shm"] {
            let p = self.dir.join(f);
            if p.exists() {
                std::fs::remove_file(p)?;
            }
        }
        let _ = std::fs::remove_dir_all(self.dir.join("uploads"));
        Ok(())
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Creates the folder (0700) and returns it.
    pub fn ensure(&self) -> Result<&Path> {
        self.ensure_dir()?;
        Ok(&self.dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_is_off_by_default() {
        let s = CloudState::default();
        assert!(CATEGORIES.iter().all(|c| !s.enabled(c)));
        assert!(!s.signed_in());
    }

    #[test]
    fn a_revoked_device_leaves_the_pending_log_and_never_comes_back() {
        let add = |id: &str| PendingAdd { device_id: id.into(), kind: "mobile".into(), enc_pub: "k".into(), sign_pub: None };
        let mut s = CloudState { pending_log: vec![add("lost"), add("kept")], devices: vec![KnownDevice { id: "lost".into(), ..Default::default() }], ..Default::default() };
        s.mark_revoked("lost");
        s.mark_revoked("lost");
        assert_eq!(s.revoked, vec!["lost".to_string()]);
        assert_eq!(s.pending_to_send().iter().map(|p| p.device_id.as_str()).collect::<Vec<_>>(), vec!["kept"]);
        assert!(s.devices.is_empty());
        // Even if an old entry comes back (state written by an older version), it is not sent.
        s.pending_log.push(add("lost"));
        assert_eq!(s.pending_to_send().len(), 1);
    }

    #[test]
    fn secrets_are_private_and_separate_from_the_state() {
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path());
        let key = store.device_key().unwrap();
        assert_eq!(store.device_key().unwrap().to_bytes(), key.to_bytes(), "created once, then read back");
        store.set_token(Some("tkc_FAKEtokenFORtestsONLY")).unwrap();
        let k = DataKey::generate().unwrap();
        store.set_data_key(Some(&k)).unwrap();
        let enc = store.enc_key().unwrap();
        let mut st = CloudState { account_id: Some("acc".into()), ..Default::default() };
        st.categories.insert("agenda".into(), true);
        store.save(&st).unwrap();

        assert_eq!(store.load(), st);
        assert_eq!(store.data_key().unwrap().bytes(), k.bytes());
        assert_eq!(store.enc_key().unwrap().public(), enc.public(), "the receiving key is kept");
        let state_text = std::fs::read_to_string(store.dir().join("state.json")).unwrap();
        assert!(!state_text.contains("tkc_") && !state_text.contains("device_key") && !state_text.contains("enc_key"), "no secret in the state file");
        if cfg!(unix) {
            for f in ["secrets.json", "state.json"] {
                assert_eq!(crate::platform::mode_of(&std::fs::metadata(store.dir().join(f)).unwrap()), Some(0o600), "{f}");
            }
            assert_eq!(crate::platform::mode_of(&std::fs::metadata(store.dir()).unwrap()), Some(0o700));
        }
        store.wipe().unwrap();
        assert!(store.token().is_none() && !store.load().signed_in());
    }

    #[test]
    fn the_cloud_key_is_not_the_connect_identity() {
        // Connect keeps its LAN identity elsewhere (`connect::identity`); the cloud store
        // lives in its own folder and file.
        let tmp = tempfile::tempdir().unwrap();
        let store = Store::new(tmp.path());
        store.device_key().unwrap();
        assert!(store.dir().ends_with("cloud"));
        assert!(!tmp.path().join("secrets.json").exists(), "not mixed with the app's secrets file");
    }
}
