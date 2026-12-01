//! Server profiles: one account per server, never merged (Lot 4, section 7).
//!
//! `<data>/cloud/profiles.json` = `{enabled, active, profiles:[{id, origin, kind}]}`, and one folder
//! per profile, `<data>/cloud/p/<id>/` (`id` = the first 16 hex characters of the SHA-256 of the
//! origin), with its `state.json`, `secrets.json` (0600) and `social.db` (0600).
//!
//! - `official`: a constant, `https://tekboard.eu` (kept equal to `OFFICIAL_SERVER` in `src/lib/phone.ts`).
//! - `own`: an address in https.
//! - `dev`: only in the Dev channel, `http://127.0.0.1:8787` or `TEKBOARD_DEV_SERVER`.
//!
//! The old single-server files (`cloud/state.json`, `cloud/secrets.json`) are moved into their
//! profile on the first load; the move can be run again at any time and loses nothing.
//! When `enabled` is false, `Cloud` answers `cloud_disabled` before any input or output.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::client::normalize_origin;
use super::guard::Guard;
use super::service::Cloud;
use super::store::Store;
use crate::error::{AppError, Result};

/// The official server (phone page under `/m/`). Kept equal to `OFFICIAL_SERVER` in `src/lib/phone.ts`.
pub const OFFICIAL: &str = "https://tekboard.eu";
/// The Dev-channel server on this computer.
pub const DEV_ORIGIN: &str = "http://127.0.0.1:8787";

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Profile {
    pub id: String,
    pub origin: String,
    /// `official`, `own` or `dev`.
    pub kind: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Profiles {
    pub enabled: bool,
    pub active: Option<String>,
    pub profiles: Vec<Profile>,
}

impl Default for Profiles {
    fn default() -> Self {
        Profiles { enabled: true, active: None, profiles: Vec::new() }
    }
}

/// What the window lists (`CloudServer`).
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ServerView {
    pub id: String,
    pub origin: String,
    pub kind: String,
    pub account_name: Option<String>,
    pub active: bool,
}

/// The address of the Dev-channel server (Dev channel only).
pub fn dev_origin() -> String {
    std::env::var("TEKBOARD_DEV_SERVER").ok().and_then(|o| normalize_origin(&o).ok()).unwrap_or_else(|| DEV_ORIGIN.to_string())
}

/// `sha256(origin)[..16 hex]`.
pub fn profile_id(origin: &str) -> String {
    super::devlog::hex(&super::crypto::sha256(origin.as_bytes()))[..16].to_string()
}

/// The kind an address has, or why it is refused.
pub fn kind_of(origin: &str) -> Result<&'static str> {
    if origin == OFFICIAL {
        return Ok("official");
    }
    if crate::channel::DEV && origin == dev_origin() {
        return Ok("dev");
    }
    if !origin.starts_with("https://") {
        return Err(AppError::new("https_required", "Mon serveur doit être en https (http n'est permis que pour le serveur de développement)."));
    }
    Ok("own")
}

pub struct Servers {
    root: PathBuf,
}

impl Servers {
    pub fn new(data_dir: &Path) -> Self {
        Servers { root: data_dir.join("cloud") }
    }

    fn file(&self) -> PathBuf {
        self.root.join("profiles.json")
    }

    pub fn dir_of(&self, id: &str) -> PathBuf {
        self.root.join("p").join(id)
    }

    /// The profiles, after the migration of the old single-server files.
    pub fn load(&self) -> Profiles {
        self.migrate();
        let mut p: Profiles = std::fs::read_to_string(self.file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // A profile made before its address became the official one is official now.
        for prof in &mut p.profiles {
            if let Ok(kind) = kind_of(&prof.origin) {
                prof.kind = kind.to_string();
            }
        }
        p
    }

    pub fn save(&self, p: &Profiles) -> Result<()> {
        std::fs::create_dir_all(&self.root)?;
        crate::platform::restrict_dir(&self.root)?;
        let tmp = self.file().with_extension("json.tmp");
        {
            use std::io::Write;
            let mut f = crate::platform::private(std::fs::OpenOptions::new().write(true).create(true).truncate(true)).open(&tmp)?;
            f.write_all(serde_json::to_string_pretty(p)?.as_bytes())?;
            f.sync_all()?;
        }
        std::fs::rename(&tmp, self.file())?;
        crate::platform::restrict_file(&self.file())?;
        Ok(())
    }

    /// Moves `cloud/state.json` and `cloud/secrets.json` into their profile. The profile list is
    /// written first, then the files are moved one by one (never over an existing target):
    /// whatever stops it, running it again finishes it.
    fn migrate(&self) {
        let (old_state, old_secrets) = (self.root.join("state.json"), self.root.join("secrets.json"));
        if !old_state.exists() && !old_secrets.exists() {
            return;
        }
        let mut p: Profiles = std::fs::read_to_string(self.file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let origin = std::fs::read_to_string(&old_state)
            .ok()
            .and_then(|t| serde_json::from_str::<super::store::CloudState>(&t).ok())
            .and_then(|s| s.server)
            .and_then(|o| normalize_origin(&o).ok());
        // Without a server in the old state there is nothing to attach the files to.
        let Some(origin) = origin else { return };
        let id = profile_id(&origin);
        if !p.profiles.iter().any(|x| x.id == id) {
            let kind = kind_of(&origin).unwrap_or("own").to_string();
            p.profiles.push(Profile { id: id.clone(), origin, kind });
        }
        if p.active.is_none() {
            p.active = Some(id.clone());
        }
        if self.save(&p).is_err() {
            return;
        }
        let dir = self.dir_of(&id);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let _ = crate::platform::restrict_dir(&dir);
        for (from, name) in [(old_state, "state.json"), (old_secrets, "secrets.json")] {
            if from.exists() {
                let to = dir.join(name);
                if to.exists() {
                    // Already there (an earlier run): the old copy is a leftover.
                    let _ = std::fs::remove_file(&from);
                } else if std::fs::rename(&from, &to).is_ok() {
                    let _ = crate::platform::restrict_file(&to);
                }
            }
        }
    }

    pub fn active(&self) -> Option<Profile> {
        let p = self.load();
        let id = p.active.as_ref()?;
        p.profiles.into_iter().find(|x| &x.id == id)
    }

    /// The store of a profile.
    pub fn store(&self, profile: &Profile) -> Store {
        Store::at(self.dir_of(&profile.id))
    }

    /// The cloud service of the active profile. With no profile yet it is a service over an
    /// empty folder (not signed in); `use_origin` makes the profile before an account exists.
    pub fn open(&self, guard: Guard) -> Cloud {
        let p = self.load();
        let store = match p.active.as_ref().and_then(|id| p.profiles.iter().find(|x| &x.id == id)) {
            Some(prof) => self.store(prof),
            None => Store::at(self.dir_of("none")),
        };
        Cloud::new(store, guard).with_enabled(p.enabled)
    }

    pub fn enabled(&self) -> bool {
        self.load().enabled
    }

    pub fn set_enabled(&self, enabled: bool) -> Result<()> {
        let mut p = self.load();
        p.enabled = enabled;
        self.save(&p)
    }

    /// Makes `origin` the active server (created if new). `None` or empty: the official one.
    pub fn use_origin(&self, origin: Option<&str>) -> Result<Profile> {
        let origin = match origin.map(str::trim).filter(|o| !o.is_empty()) {
            Some(o) => normalize_origin(o)?,
            None => OFFICIAL.to_string(),
        };
        if origin == OFFICIAL && OFFICIAL.is_empty() {
            return Err(AppError::new("no_official_server", "Le serveur officiel n'a pas encore d'adresse : choisis Mon serveur."));
        }
        let kind = kind_of(&origin)?;
        let mut p = self.load();
        let id = profile_id(&origin);
        if !p.profiles.iter().any(|x| x.id == id) {
            p.profiles.push(Profile { id: id.clone(), origin: origin.clone(), kind: kind.to_string() });
        }
        p.active = Some(id.clone());
        self.save(&p)?;
        Ok(p.profiles.into_iter().find(|x| x.id == id).expect("just added"))
    }

    /// The three kinds the window offers, with the accounts known here.
    pub fn views(&self) -> Vec<ServerView> {
        let p = self.load();
        let active = p.active.clone();
        let name_of = |prof: &Profile| {
            let st = self.store(prof).load();
            st.signed_in().then(|| st.display_name.clone())
        };
        let mut out = vec![ServerView {
            id: "official".into(),
            origin: OFFICIAL.into(),
            kind: "official".into(),
            account_name: p.profiles.iter().find(|x| x.kind == "official").and_then(name_of),
            active: p.profiles.iter().any(|x| x.kind == "official" && Some(&x.id) == active.as_ref()),
        }];
        for prof in p.profiles.iter().filter(|x| x.kind == "own") {
            out.push(ServerView { id: prof.id.clone(), origin: prof.origin.clone(), kind: "own".into(), account_name: name_of(prof), active: Some(&prof.id) == active.as_ref() });
        }
        if crate::channel::DEV {
            let origin = dev_origin();
            let id = profile_id(&origin);
            let known = p.profiles.iter().find(|x| x.id == id);
            out.push(ServerView { id: id.clone(), origin, kind: "dev".into(), account_name: known.and_then(name_of), active: Some(&id) == active.as_ref() });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::store::CloudState;

    fn old_files(root: &Path, server: &str) {
        let s = Store::new(root);
        s.save(&CloudState { server: Some(server.into()), account_id: Some("a".repeat(32)), display_name: "Lou".into(), ..Default::default() }).unwrap();
        s.set_token(Some("tkc_old_token")).unwrap();
    }

    #[test]
    fn the_old_single_server_files_move_into_their_profile_and_the_move_can_run_again() {
        let tmp = tempfile::tempdir().unwrap();
        old_files(tmp.path(), "https://tek.example.org");
        let servers = Servers::new(tmp.path());
        let p = servers.load();
        let id = profile_id("https://tek.example.org");
        assert_eq!(p.active.as_deref(), Some(id.as_str()));
        assert_eq!(p.profiles, vec![Profile { id: id.clone(), origin: "https://tek.example.org".into(), kind: "own".into() }]);
        assert!(!tmp.path().join("cloud/state.json").exists() && !tmp.path().join("cloud/secrets.json").exists());
        let moved = Store::at(servers.dir_of(&id));
        assert_eq!(moved.load().display_name, "Lou");
        assert_eq!(moved.token().as_deref().map(|s| s.as_str()), Some("tkc_old_token"));
        // Again: nothing changes, nothing is lost.
        assert_eq!(servers.load(), p);
        assert_eq!(Store::at(servers.dir_of(&id)).load().display_name, "Lou");
        // An interrupted move (the list written, a file left behind) finishes the next time.
        old_files(tmp.path(), "https://tek.example.org");
        let again = servers.load();
        assert_eq!(again.profiles.len(), 1);
        assert!(!tmp.path().join("cloud/state.json").exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(servers.dir_of(&id).join("secrets.json")).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
    }

    #[test]
    fn without_an_account_there_is_nothing_to_migrate() {
        let tmp = tempfile::tempdir().unwrap();
        let servers = Servers::new(tmp.path());
        let p = servers.load();
        assert!(p.enabled && p.active.is_none() && p.profiles.is_empty());
        assert!(!servers.open(Guard::default()).state().signed_in());
    }

    #[test]
    fn an_own_server_needs_https_and_the_official_one_is_tekboard_eu() {
        let tmp = tempfile::tempdir().unwrap();
        let servers = Servers::new(tmp.path());
        assert_eq!(servers.use_origin(Some("http://tek.example.org")).unwrap_err().code(), "https_required");
        assert_eq!(servers.use_origin(Some("http://127.0.0.1:9")).unwrap_err().code(), "https_required");
        let official = servers.use_origin(None).unwrap();
        assert_eq!((official.origin.as_str(), official.kind.as_str()), ("https://tekboard.eu", "official"));
        assert_eq!(servers.use_origin(Some("https://TekBoard.eu/")).unwrap(), official, "same profile, whatever the spelling");
        let p = servers.use_origin(Some("https://Tek.Example.org/")).unwrap();
        assert_eq!((p.origin.as_str(), p.kind.as_str()), ("https://tek.example.org", "own"));
        assert_eq!(servers.active().unwrap(), p);
        let views = servers.views();
        assert!(views.iter().any(|v| v.kind == "own" && v.active) && views.iter().any(|v| v.kind == "official" && !v.active));
        assert_eq!(views.iter().any(|v| v.kind == "dev"), crate::channel::DEV);
    }

    #[test]
    fn an_account_made_on_tekboard_eu_as_my_server_becomes_official() {
        let tmp = tempfile::tempdir().unwrap();
        let servers = Servers::new(tmp.path());
        let id = profile_id(OFFICIAL);
        let old = Profiles { enabled: true, active: Some(id.clone()), profiles: vec![Profile { id: id.clone(), origin: OFFICIAL.into(), kind: "own".into() }] };
        servers.save(&old).unwrap();
        assert_eq!(servers.active().unwrap().kind, "official");
        let views = servers.views();
        assert!(views.iter().any(|v| v.kind == "official" && v.active), "the official line is the active one");
        assert!(!views.iter().any(|v| v.kind == "own"), "and no duplicate under Mon serveur");
    }

    #[test]
    fn a_disabled_profile_answers_before_any_request() {
        let tmp = tempfile::tempdir().unwrap();
        old_files(tmp.path(), "http://127.0.0.1:9");
        let servers = Servers::new(tmp.path());
        servers.set_enabled(false).unwrap();
        let cloud = servers.open(Guard::default());
        // Every entry point stops at the same place; nothing listens on port 9 anyway, so a
        // request would say `cloud_network`, never `cloud_disabled`.
        assert_eq!(cloud.devices().unwrap_err().code(), "cloud_disabled");
        assert_eq!(cloud.renew_session().unwrap_err().code(), "cloud_disabled");
        assert_eq!(cloud.create_account("https://x.example", "Lou", "pc").unwrap_err().code(), "cloud_disabled");
        servers.set_enabled(true).unwrap();
        assert_eq!(servers.open(Guard::default()).devices().unwrap_err().code(), "cloud_network");
    }
}
