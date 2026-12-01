//! The flows of the cloud client: account, recovery, Mobile Sync, pairing, devices and
//! invitations. Pure of Tauri: `commands_cloud` gives it the store, the guard and the
//! sources of the mobile copies; the end-to-end test drives it against a local server.

use std::collections::HashMap;
use std::sync::Mutex;

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use ed25519_dalek::{Signer, SigningKey};
use serde::{Deserialize, Serialize};
use serde_json::json;
use zeroize::Zeroizing;

use super::client::{status_error, Body, Client, Sealed};
use super::crypto::{self, DataKey, Ephemeral, PairMeta};
use super::devlog::{self, Statement, View};
use super::dto::Masker;
use super::guard::Guard;
use super::invite::{self, Check};
use super::store::{self, CloudState, KnownDevice, PendingAdd, Store, CATEGORIES};
use crate::error::{AppError, Result};

fn b64(d: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(d)
}

fn unb64(s: &str) -> Option<Vec<u8>> {
    URL_SAFE_NO_PAD.decode(s.as_bytes()).ok()
}

pub(super) fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

// ───────────────────────────── server types (mirrors of server/src/api.rs) ─────────────────────────────

#[derive(Deserialize)]
struct ChallengeRes {
    challenge_id: String,
    nonce: String,
    origin: String,
}

#[derive(Deserialize)]
struct LoginRes {
    token: String,
    account_id: String,
    device_id: String,
    #[serde(default)]
    created: bool,
}

#[derive(Deserialize)]
struct MeRes {
    display_name: String,
    fingerprint: String,
}

#[derive(Deserialize)]
struct IdleRes {
    #[serde(default = "default_idle")]
    phone_idle_days: u32,
}

fn default_idle() -> u32 {
    90
}

/// Inactivity limits a phone's session may have, in days.
pub const PHONE_IDLE_CHOICES: [u32; 3] = [30, 90, 180];

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct DeviceRes {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub current: bool,
    #[serde(default)]
    pub presence_read: bool,
    /// A phone with a persistent session (bound to its key, refresh family alive).
    #[serde(default)]
    pub persistent: bool,
    /// When that session ends if the phone is not opened before.
    #[serde(default)]
    pub session_until: Option<i64>,
}

#[derive(Deserialize)]
struct PairCreateRes {
    pair_id: String,
    expires_at: i64,
}

#[derive(Deserialize)]
struct PairStateRes {
    state: String,
    phone_pubkey: Option<String>,
    device_pubkey: Option<String>,
    mac: Option<String>,
}

#[derive(Deserialize)]
struct PairClaimRes {
    token: String,
    account_id: String,
    device_id: String,
    wrapped_key: String,
}

#[derive(Deserialize)]
struct SyncItemRes {
    category: String,
    version: u64,
}

#[derive(Deserialize)]
struct PersonRes {
    account_id: String,
    display_name: String,
}

#[derive(Deserialize)]
struct FriendsRes {
    friends: Vec<PersonRes>,
}

#[derive(Deserialize, Serialize, Clone, Debug, Default)]
#[serde(default)]
pub struct InvitePreview {
    pub show_name: bool,
    pub title: Option<String>,
    pub message: Option<String>,
}

#[derive(Deserialize)]
struct InviteRes {
    id: String,
    kind: String,
    permissions: Vec<String>,
    preview: InvitePreview,
    max_uses: u32,
    uses: u32,
    expires_at: i64,
    revoked: bool,
    url: String,
}

#[derive(Deserialize)]
struct InviterRes {
    display_name: Option<String>,
    pubkey: String,
    fingerprint: String,
}

#[derive(Deserialize)]
struct InviteDetailsRes {
    id: String,
    kind: String,
    permissions: Vec<String>,
    inviter: InviterRes,
    title: Option<String>,
    message: Option<String>,
    expires_at: i64,
    uses_left: u32,
}

#[derive(Deserialize, Serialize, Debug)]
#[serde(rename_all(serialize = "camelCase"))]
pub struct AcceptRes {
    pub kind: String,
    pub permissions: Vec<String>,
    pub target: Option<String>,
    pub inviter_account_id: String,
}

// ───────────────────────────── what the window sees ─────────────────────────────

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct CategoryStatus {
    pub id: &'static str,
    pub enabled: bool,
    pub version: u64,
    pub last_sync: Option<i64>,
    pub masked: u32,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    pub signed_in: bool,
    pub server: Option<String>,
    pub display_name: String,
    pub device_id: Option<String>,
    /// Your own safety code (what friends compare), when known.
    pub safety_code: Option<String>,
    pub has_recovery: bool,
    pub categories: Vec<CategoryStatus>,
    pub devices: Vec<KnownDevice>,
    pub key_epoch: u64,
    /// The phone's web shell, with its version and SHA-256 to compare (not published yet).
    pub shell: Option<ShellInfo>,
    /// Devices or log entries without a valid chain at the last check: ignored.
    pub untrusted: Vec<String>,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct ShellInfo {
    pub version: String,
    pub sha256: String,
}

#[derive(Serialize, Debug)]
#[serde(rename_all = "camelCase")]
pub struct Created {
    pub status: Status,
    /// Shown once; TekBoard never writes it to disk.
    pub recovery_code: String,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct PairStart {
    pub pair_id: String,
    pub kind: String,
    pub link: String,
    pub qr: super::qr::Qr,
    pub expires_at: i64,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PairPoll {
    /// `open`, `offered` (the code is ready), `confirmed`, `consumed`.
    pub state: String,
    pub code: Option<String>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Joining {
    pub code: String,
    pub server: String,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub sent: Vec<String>,
    pub masked: u32,
    pub failed: Vec<String>,
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct RevokeReport {
    pub rewrapped: u32,
    /// Devices of the server's list without a valid chain of signatures in the device log:
    /// ignored (they never receive K), and shown to the user.
    pub ignored: Vec<String>,
    pub resent: Vec<String>,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InviteCard {
    pub id: String,
    pub kind: String,
    pub permissions: Vec<String>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub show_name: bool,
    pub max_uses: u32,
    pub uses: u32,
    pub expires_at: i64,
    pub revoked: bool,
    /// `https://…/i/<id>#<prefix>`, to paste anywhere.
    pub url: String,
    /// `tekboard://invite/<id>#<prefix>`, opens TekBoard directly.
    pub deep_link: String,
    pub safety_code: String,
}

#[derive(Serialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct InviteView {
    pub id: String,
    pub kind: String,
    pub permissions: Vec<String>,
    pub inviter_name: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub expires_at: i64,
    pub uses_left: u32,
    pub safety_code: String,
    /// The link's fingerprint prefix matched the key the server sent.
    pub verified: bool,
}

#[derive(Deserialize, Debug, Default)]
#[serde(rename_all = "camelCase", default)]
pub struct NewInvite {
    /// `friend`, `space` or `hub`.
    pub kind: String,
    pub permissions: Vec<String>,
    pub ttl_days: Option<u32>,
    pub max_uses: Option<u32>,
    pub target: Option<String>,
    pub title: Option<String>,
    pub message: Option<String>,
    pub show_name: bool,
}

// ───────────────────────────── pairing in progress (memory only) ─────────────────────────────

struct Pending {
    eph: Ephemeral,
    secret: Zeroizing<[u8; 32]>,
    kind: String,
    started: i64,
    /// Set once the offer's HMAC checked out.
    peer: Option<Vec<u8>>,
    /// The Ed25519 key of a desktop joining (checked by the same HMAC).
    device: Option<[u8; 32]>,
}

struct Join {
    origin: String,
    pair_id: String,
    desktop_pub: Vec<u8>,
    eph: Ephemeral,
    key: SigningKey,
    claim: String,
}

static PENDING: Mutex<Option<HashMap<String, Pending>>> = Mutex::new(None);
static JOIN: Mutex<Option<Join>> = Mutex::new(None);
/// One flow at a time touches the store.
static BUSY: Mutex<()> = Mutex::new(());

fn pending<R>(f: impl FnOnce(&mut HashMap<String, Pending>) -> R) -> R {
    let mut g = PENDING.lock().unwrap_or_else(|e| e.into_inner());
    let map = g.get_or_insert_with(HashMap::new);
    let t = now();
    map.retain(|_, p| t - p.started < 6 * 60);
    f(map)
}

// ───────────────────────────── the service ─────────────────────────────

#[derive(Clone)]
pub struct Cloud {
    pub store: Store,
    pub guard: Guard,
    /// False when TekConnect is turned off in Privacy: nothing reads, writes or connects.
    pub enabled: bool,
}

fn disabled() -> AppError {
    AppError::new("cloud_disabled", "TekConnect est désactivé : rien ne part tant que tu ne le réactives pas.")
}

pub(super) fn not_signed_in() -> AppError {
    AppError::new("cloud_signed_out", "TekConnect n'est pas activé sur cet ordinateur.")
}

impl Cloud {
    pub fn new(store: Store, guard: Guard) -> Self {
        Cloud { store, guard, enabled: true }
    }

    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// `cloud_disabled` when TekConnect is off: checked first by everything that could talk.
    pub fn ensure_enabled_pub(&self) -> Result<()> {
        self.ensure_enabled()
    }

    pub(super) fn ensure_enabled(&self) -> Result<()> {
        if self.enabled {
            Ok(())
        } else {
            Err(disabled())
        }
    }

    pub fn state(&self) -> CloudState {
        self.store.load()
    }

    pub fn status(&self) -> Status {
        let st = self.state();
        let categories = CATEGORIES
            .iter()
            .map(|c| CategoryStatus {
                id: c,
                enabled: st.enabled(c),
                version: st.versions.get(*c).copied().unwrap_or(0),
                last_sync: st.last_sync.get(*c).copied(),
                masked: st.masked.get(*c).copied().unwrap_or(0),
            })
            .collect();
        let safety_code = st.fingerprint.as_deref().and_then(|f| hex_decode(f)).map(|fp| crypto::safety_code_of(&fp));
        Status {
            signed_in: st.signed_in() && self.store.token().is_some(),
            server: st.server.clone(),
            display_name: st.display_name.clone(),
            device_id: st.device_id.clone(),
            safety_code,
            has_recovery: st.has_recovery,
            categories,
            devices: st.devices.clone(),
            key_epoch: st.key_epoch,
            shell: shell_lock().map(|l| ShellInfo { version: l.version, sha256: l.sha256 }),
            untrusted: st.untrusted.clone(),
        }
    }

    pub(super) fn client(&self, st: &CloudState) -> Result<Client> {
        self.ensure_enabled()?;
        let server = st.server.as_deref().ok_or_else(not_signed_in)?;
        Ok(Client::new(server, self.guard.clone())?.with_token(self.store.token()))
    }

    /// Challenge-response with this desktop's key. The signed origin is the one this client
    /// connects to, never the one the server claims.
    fn challenge(&self, c: &Client, pubkey: &[u8; 32]) -> Result<([u8; 16], [u8; 32], String)> {
        let ch: ChallengeRes = c.post_json("/v1/auth/challenge", json!({ "pubkey": b64(pubkey) }))?;
        if ch.origin != c.origin() {
            return Err(AppError::new("cloud_origin", "Ce serveur annonce une autre adresse que celle saisie : connexion refusée."));
        }
        let cid: [u8; 16] = hex_decode(&ch.challenge_id).and_then(|v| v.try_into().ok()).ok_or_else(|| AppError::new("cloud_bad_answer", "Défi illisible."))?;
        let nonce: [u8; 32] = unb64(&ch.nonce).and_then(|v| v.try_into().ok()).ok_or_else(|| AppError::new("cloud_bad_answer", "Défi illisible."))?;
        Ok((cid, nonce, ch.challenge_id))
    }

    fn login(&self, c: &Client, key: &SigningKey, device_name: &str, display_name: Option<&str>, recovery: Option<&[u8; 32]>) -> Result<LoginRes> {
        let pk = key.verifying_key().to_bytes();
        let (cid, nonce, cid_hex) = self.challenge(c, &pk)?;
        let msg = auth_message(c.origin(), &cid, &nonce, &pk);
        let mut body = json!({
            "challenge_id": cid_hex,
            "pubkey": b64(&pk),
            "signature": b64(&key.sign(&msg).to_bytes()),
            "device_name": device_name,
        });
        if let Some(n) = display_name {
            body["display_name"] = json!(n);
        }
        if let Some(r) = recovery {
            body["recovery_pubkey"] = json!(b64(r));
        }
        c.post_json("/v1/auth/login", body)
    }

    /// Runs `f` with a signed-in client; a session that ended (90 days, server restart) is
    /// renewed once by challenge-response with the desktop key.
    pub(super) fn with_session<T>(&self, f: impl Fn(&Client) -> Result<T>) -> Result<T> {
        self.ensure_enabled()?;
        let st = self.state();
        if !st.signed_in() {
            return Err(not_signed_in());
        }
        let mut c = self.client(&st)?;
        match f(&c) {
            Err(e) if e.code() == "cloud_unauthorized" => {
                let key = self.store.device_key()?;
                let res = self.login(&c, &key, &device_name(), None, None)?;
                if Some(&res.account_id) != st.account_id.as_ref() {
                    return Err(AppError::new("cloud_conflict", "Le serveur a renvoyé un autre compte."));
                }
                self.store.set_token(Some(&res.token))?;
                c.set_token(Some(Zeroizing::new(res.token)));
                f(&c)
            }
            other => other,
        }
    }

    /// Creates the account: a fresh device key, and the recovery kit (its public half only
    /// goes to the server). Every Mobile Sync category stays off.
    pub fn create_account(&self, server: &str, display_name: &str, device: &str) -> Result<Created> {
        self.ensure_enabled()?;
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        if self.state().signed_in() {
            return Err(AppError::new("cloud_conflict", "Un compte TekConnect est déjà actif sur cet ordinateur."));
        }
        let c = Client::new(server, self.guard.clone())?;
        let key = SigningKey::from_bytes(&Zeroizing::new(crypto::random::<32>()?));
        let seed = Zeroizing::new(crypto::random::<32>()?);
        let recovery = SigningKey::from_bytes(&seed).verifying_key().to_bytes();
        let res = self.login(&c, &key, device, Some(display_name), Some(&recovery))?;
        if !res.created {
            return Err(AppError::new("cloud_conflict", "Cette clé avait déjà un compte."));
        }
        self.store.set_device_key(&key)?;
        self.store.set_token(Some(&res.token))?;
        self.store.set_data_key(Some(&DataKey::generate()?))?;
        let previous = self.state();
        let st = CloudState {
            server: Some(c.origin().to_string()),
            account_id: Some(res.account_id),
            device_id: Some(res.device_id),
            display_name: display_name.trim().to_string(),
            fingerprint: Some(crypto::fingerprint(&key.verifying_key().to_bytes())),
            has_recovery: true,
            key_epoch: 1,
            // Versions never go down, even for a new account on this computer.
            versions: previous.versions,
            ..Default::default()
        };
        self.store.save(&st)?;
        // The root of the device log; tried again before any pairing if this fails.
        let _ = self.ensure_log();
        Ok(Created { status: self.status(), recovery_code: crypto::recovery_code(&seed) })
    }

    /// Replaces a lost desktop key with the recovery kit: new device key, every old device
    /// revoked by the server, a new K. Phones must be paired again.
    pub fn recover(&self, server: &str, code: &str, device: &str) -> Result<Status> {
        self.ensure_enabled()?;
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let seed = crypto::parse_recovery_code(code)?;
        let rec = SigningKey::from_bytes(&seed);
        let c = Client::new(server, self.guard.clone())?;
        let new_key = SigningKey::from_bytes(&Zeroizing::new(crypto::random::<32>()?));
        let rpk = rec.verifying_key().to_bytes();
        let npk = new_key.verifying_key().to_bytes();
        let (cid, nonce, cid_hex) = self.challenge(&c, &rpk)?;
        let msg = recover_message(c.origin(), &cid, &nonce, &rpk, &npk);
        let res: LoginRes = c
            .post_json(
                "/v1/auth/recover",
                json!({
                    "challenge_id": cid_hex,
                    "recovery_pubkey": b64(&rpk),
                    "new_pubkey": b64(&npk),
                    "recovery_signature": b64(&rec.sign(&msg).to_bytes()),
                    "device_signature": b64(&new_key.sign(&msg).to_bytes()),
                    "device_name": device,
                }),
            )
            .map_err(|e| if e.code() == "cloud_unauthorized" { AppError::new("invalid_recovery", "Ce kit de récupération n'ouvre aucun compte sur ce serveur.") } else { e })?;
        self.store.set_device_key(&new_key)?;
        self.store.set_token(Some(&res.token))?;
        self.store.set_data_key(Some(&DataKey::generate()?))?;
        let previous = self.state();
        let c = Client::new(server, self.guard.clone())?.with_token(self.store.token());
        let me: MeRes = c.get_json("/v1/me")?;
        let st = CloudState {
            server: Some(c.origin().to_string()),
            account_id: Some(res.account_id),
            device_id: Some(res.device_id),
            display_name: me.display_name,
            fingerprint: Some(crypto::fingerprint(&npk)),
            has_recovery: true,
            key_epoch: previous.key_epoch + 1,
            versions: previous.versions,
            ..Default::default()
        };
        self.store.save(&st)?;
        // The server reset the log with the old key: this desktop roots the new one.
        self.store.set_enc_key(&Ephemeral::generate()?)?;
        let _ = self.ensure_log();
        Ok(self.status())
    }

    // ───────── Mobile Sync ─────────

    /// Seals one category after the guard read its plaintext.
    fn seal(&self, k: &DataKey, cat: &'static str, version: u64, plaintext: &[u8]) -> Result<Sealed> {
        let doc: serde_json::Value = serde_json::from_slice(plaintext).map_err(|_| AppError::new("cloud_blocked", "Copie illisible."))?;
        self.guard.check_json(&doc).map_err(|b| AppError::new("cloud_blocked", b.to_string()))?;
        Ok(Sealed { category: cat, version, bytes: crypto::seal(k, cat, version, plaintext)? })
    }

    fn put(&self, c: &Client, k: &DataKey, cat: &'static str, version: u64, plaintext: &[u8]) -> Result<u64> {
        let sealed = self.seal(k, cat, version, plaintext)?;
        c.ok("PUT", &format!("/v1/sync/{}", sealed.category), Body::Sealed(&sealed))?;
        Ok(version)
    }

    /// Sends the enabled categories. `build` gives a category's JSON (the DTOs); the
    /// presence directory is built here from the friends list.
    pub fn sync(&self, only: Option<&str>, build: &dyn Fn(&'static str, &mut Masker) -> Result<Vec<u8>>) -> Result<SyncReport> {
        // Another desktop may have rotated K: pick it up before sealing anything.
        let _ = self.refresh_key();
        let _ = self.ensure_log();
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let mut st = self.state();
        let k = self.store.data_key().ok_or_else(not_signed_in)?;
        let mut report = SyncReport::default();
        let cats: Vec<&'static str> = CATEGORIES.iter().copied().filter(|c| st.enabled(c) && only.is_none_or(|o| o == *c)).collect();
        if cats.is_empty() {
            return Ok(report);
        }
        let remote: HashMap<String, u64> = self
            .with_session(|c| c.get_json::<Vec<SyncItemRes>>("/v1/sync"))?
            .into_iter()
            .map(|i| (i.category, i.version))
            .collect();
        for cat in cats {
            let mut m = Masker::new(&self.guard);
            let plain = if cat == "presence" { self.presence_json(&mut m) } else { build(cat, &mut m) };
            let plain = match plain {
                Ok(p) => p,
                Err(_) => {
                    report.failed.push(cat.to_string());
                    continue;
                }
            };
            let next = st.versions.get(cat).copied().unwrap_or(0).max(remote.get(cat).copied().unwrap_or(0)) + 1;
            let sent = self.with_session(|c| match self.put(c, &k, cat, next, &plain) {
                // Another desktop wrote meanwhile: one more try above its version.
                Err(e) if e.code() == "cloud_stale" => {
                    let v = c.get_json::<Vec<SyncItemRes>>("/v1/sync")?.into_iter().find(|i| i.category == cat).map(|i| i.version).unwrap_or(0);
                    self.put(c, &k, cat, v.max(next) + 1, &plain)
                }
                other => other,
            });
            match sent {
                Ok(v) => {
                    st.versions.insert(cat.into(), v);
                    st.last_sync.insert(cat.into(), now());
                    st.masked.insert(cat.into(), m.masked);
                    report.masked += m.masked;
                    report.sent.push(cat.to_string());
                }
                Err(e) if e.code() == "cloud_blocked" => return Err(e),
                Err(_) => report.failed.push(cat.to_string()),
            }
        }
        self.store.save(&st)?;
        Ok(report)
    }

    fn presence_json(&self, m: &mut Masker) -> Result<Vec<u8>> {
        let friends: FriendsRes = self.with_session(|c| c.get_json("/v1/friends"))?;
        let list: Vec<(String, String)> = friends.friends.into_iter().map(|p| (p.account_id, p.display_name)).collect();
        Ok(serde_json::to_vec(&super::dto::presence(&list, now(), m))?)
    }

    /// Reads a copy back as a phone would: version checked against the last one seen
    /// (a lower one is refused), then decrypted with K.
    pub fn read_back(&self, cat: &str) -> Result<Vec<u8>> {
        let cat = store::category(cat)?;
        let mut st = self.state();
        let k = self.store.data_key().ok_or_else(not_signed_in)?;
        let a = self.with_session(|c| c.ok("GET", &format!("/v1/sync/{cat}"), Body::None))?;
        let version = a.version.ok_or_else(|| AppError::new("cloud_bad_answer", "Version absente."))?;
        crypto::check_not_rolled_back(cat, version, st.versions.get(cat).copied().unwrap_or(0))?;
        let plain = crypto::open(&k, cat, version, &a.bytes)?;
        st.versions.insert(cat.into(), version);
        self.store.save(&st)?;
        Ok(plain)
    }

    /// Turns a category on or off. Off stops its sync; with `delete_remote`, its copy is
    /// deleted and the deletion checked (a read afterwards must answer 404).
    pub fn set_category(&self, cat: &str, on: bool, delete_remote: bool) -> Result<Status> {
        let cat = store::category(cat)?;
        {
            let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
            let mut st = self.state();
            if !st.signed_in() {
                return Err(not_signed_in());
            }
            st.categories.insert(cat.into(), on);
            self.store.save(&st)?;
        }
        if cat == "presence" {
            // The phones' permission follows the switch, on the server.
            let devices: Vec<DeviceRes> = self.with_session(|c| c.get_json("/v1/devices"))?;
            for d in devices.iter().filter(|d| d.kind == "mobile") {
                self.with_session(|c| c.ok("PATCH", &format!("/v1/devices/{}", d.id), Body::Json(json!({ "presence_read": on }))))?;
            }
        }
        if !on && delete_remote {
            self.delete_remote(cat)?;
        }
        Ok(self.status())
    }

    pub fn delete_remote(&self, cat: &str) -> Result<()> {
        let cat = store::category(cat)?;
        self.with_session(|c| {
            c.ok("DELETE", &format!("/v1/sync/{cat}"), Body::None)?;
            let check = c.send("GET", &format!("/v1/sync/{cat}"), Body::None)?;
            if check.status != 404 {
                return Err(AppError::new("cloud_delete_unconfirmed", "Le serveur n'a pas confirmé la suppression : réessaie."));
            }
            Ok(())
        })?;
        let mut st = self.state();
        st.last_sync.remove(cat);
        st.masked.remove(cat);
        self.store.save(&st)
    }

    /// Deletes every remote copy and checks that the list is empty afterwards.
    pub fn delete_all_remote(&self) -> Result<()> {
        self.with_session(|c| {
            c.ok("DELETE", "/v1/sync", Body::None)?;
            if !c.get_json::<Vec<SyncItemRes>>("/v1/sync")?.is_empty() {
                return Err(AppError::new("cloud_delete_unconfirmed", "Le serveur n'a pas confirmé la suppression : réessaie."));
            }
            Ok(())
        })?;
        let mut st = self.state();
        st.last_sync.clear();
        st.masked.clear();
        self.store.save(&st)
    }

    // ───────── pairing a phone or a second desktop (this computer shows the QR) ─────────

    pub fn pair_start(&self, kind: &str) -> Result<PairStart> {
        let kind = match kind {
            "mobile" | "desktop" => kind.to_string(),
            _ => return Err(AppError::new("invalid_kind", "Type d'appareil inconnu.")),
        };
        let st = self.state();
        let res: PairCreateRes = self.with_session(|c| c.post_json("/v1/pair", json!({ "kind": kind })))?;
        let eph = Ephemeral::generate()?;
        let secret = Zeroizing::new(crypto::random::<32>()?);
        let origin = st.server.clone().ok_or_else(not_signed_in)?;
        let link = invite::pair_link(&origin, &res.pair_id, &eph.public(), secret.as_slice());
        let qr = super::qr::encode(&link)?;
        pending(|m| m.insert(res.pair_id.clone(), Pending { eph, secret, kind: kind.clone(), started: now(), peer: None, device: None }));
        Ok(PairStart { pair_id: res.pair_id, kind, link, qr, expires_at: res.expires_at })
    }

    /// Looks for the offer; checks its HMAC (a wrong one cancels the pairing) and gives the
    /// 6-digit code to compare with the other screen.
    pub fn pair_poll(&self, pair_id: &str) -> Result<PairPoll> {
        let s: PairStateRes = self.with_session(|c| c.get_json(&format!("/v1/pair/{pair_id}")))?;
        if s.state != "offered" {
            return Ok(PairPoll { state: s.state, code: None });
        }
        let peer = s.phone_pubkey.as_deref().and_then(unb64).filter(|k| k.len() == 65);
        let device = s.device_pubkey.as_deref().map(|d| unb64(d).filter(|k| k.len() == 32));
        let mac = s.mac.as_deref().and_then(unb64);
        let verdict = pending(|m| -> Result<Option<String>> {
            let p = m.get_mut(pair_id).ok_or_else(|| AppError::new("cloud_gone", "Cette association a expiré : recommence."))?;
            let (Some(peer), Some(mac)) = (peer, mac) else { return Ok(None) };
            let device = match (p.kind.as_str(), device) {
                ("desktop", Some(Some(d))) => Some(d),
                ("mobile", None) => None,
                _ => return Ok(None),
            };
            let msg = crypto::offer_message(pair_id, &peer, device.as_deref());
            if !crypto::verify_offer_mac(p.secret.as_slice(), &msg, &mac) {
                return Ok(None);
            }
            let code = crypto::pairing_code(&p.eph.public(), &peer);
            p.peer = Some(peer);
            p.device = device.and_then(|d| d.try_into().ok());
            Ok(Some(code))
        })?;
        match verdict {
            Some(code) => Ok(PairPoll { state: s.state, code: Some(code) }),
            None => {
                let _ = self.pair_cancel(pair_id);
                Err(AppError::new("pair_refused", "Réponse refusée : elle ne vient pas de l'appareil qui a lu ton code. L'association est annulée, recommence."))
            }
        }
    }

    /// After the user compared the codes: K, the account fingerprint and this desktop's
    /// identity go in the pairing envelope (TKP1, under W); the server creates the device;
    /// then this desktop signs the device into the log, so that every desktop of the
    /// account can hand it the next K.
    pub fn pair_confirm(&self, pair_id: &str, device_name: &str) -> Result<KnownDevice> {
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let mut view = self.ensure_log()?;
        let st = self.state();
        let k = self.store.data_key().ok_or_else(not_signed_in)?;
        let (w, kind, peer, device) = pending(|m| {
            let p = m.get(pair_id).ok_or_else(|| AppError::new("cloud_gone", "Cette association a expiré : recommence."))?;
            let peer = p.peer.clone().ok_or_else(|| AppError::new("cloud_conflict", "Compare d'abord le code à 6 chiffres."))?;
            Ok::<_, AppError>((p.eph.wrap_key(pair_id, &peer)?, p.kind.clone(), peer, p.device))
        })?;
        let key = self.store.device_key()?;
        let own_dev = st.device_id.as_deref().and_then(devlog::unhex16).ok_or_else(not_signed_in)?;
        let meta = PairMeta { account_fp: self.account_fp(&st)?, signer: key.verifying_key().to_bytes(), signer_device: own_dev };
        let envelope = crypto::seal_pair_envelope(&w, st.key_epoch.max(1), &k, &meta)?;
        #[derive(Deserialize)]
        struct Confirmed {
            device_id: String,
        }
        let r: Confirmed = self.with_session(|c| c.post_json(&format!("/v1/pair/{pair_id}/confirm"), json!({ "wrapped_key": b64(&envelope), "device_name": device_name })))?;
        pending(|m| m.remove(pair_id));
        let add = PendingAdd { device_id: r.device_id.clone(), kind: kind.clone(), enc_pub: b64(&peer), sign_pub: device.map(|d| b64(&d)) };
        let logged = self.append_add(&mut view, &add).is_ok();
        let mut st = self.state();
        if !logged {
            // Sent again at the next sync: until then, other desktops ignore this device.
            st.pending_log.push(add);
        }
        let dev = KnownDevice { id: r.device_id.clone(), name: device_name.trim().to_string(), kind: kind.clone(), paired_at: now() };
        st.devices.push(dev.clone());
        st.key_epoch = st.key_epoch.max(1);
        let presence = st.enabled("presence");
        self.store.save(&st)?;
        if kind == "mobile" && presence {
            self.with_session(|c| c.ok("PATCH", &format!("/v1/devices/{}", r.device_id), Body::Json(json!({ "presence_read": true }))))?;
        }
        Ok(dev)
    }

    pub fn pair_cancel(&self, pair_id: &str) -> Result<()> {
        pending(|m| m.remove(pair_id));
        match self.with_session(|c| c.ok("DELETE", &format!("/v1/pair/{pair_id}"), Body::None)) {
            Ok(_) => Ok(()),
            Err(e) if matches!(e.code(), "cloud_not_found" | "cloud_conflict") => Ok(()),
            Err(e) => Err(e),
        }
    }

    // ───────── joining an account from a second desktop (this computer read the link) ─────────

    pub fn join_start(&self, link: &str) -> Result<Joining> {
        self.ensure_enabled()?;
        if self.state().signed_in() {
            return Err(AppError::new("cloud_conflict", "Un compte TekConnect est déjà actif sur cet ordinateur."));
        }
        let l = invite::parse_pair_link(link)?;
        let c = Client::new(&l.origin, self.guard.clone())?;
        let eph = Ephemeral::generate()?;
        let key = SigningKey::from_bytes(&Zeroizing::new(crypto::random::<32>()?));
        let dpk = key.verifying_key().to_bytes();
        let mac = crypto::offer_mac(&l.secret, &crypto::offer_message(&l.pair_id, &eph.public(), Some(&dpk)));
        #[derive(Deserialize)]
        struct Offer {
            claim: String,
        }
        let o: Offer = c.post_json(&format!("/v1/pair/{}/offer", l.pair_id), json!({ "phone_pubkey": b64(&eph.public()), "mac": b64(&mac), "device_pubkey": b64(&dpk) }))?;
        let code = crypto::pairing_code(&l.desktop_pub, &eph.public());
        let server = c.origin().to_string();
        *JOIN.lock().unwrap_or_else(|e| e.into_inner()) =
            Some(Join { origin: server.clone(), pair_id: l.pair_id, desktop_pub: l.desktop_pub, eph, key, claim: o.claim });
        Ok(Joining { code, server })
    }

    /// `Ok(None)` while the other desktop has not confirmed; then this computer is signed in
    /// on the same account, with K.
    pub fn join_poll(&self) -> Result<Option<Status>> {
        self.ensure_enabled()?;
        let mut g = JOIN.lock().unwrap_or_else(|e| e.into_inner());
        let j = g.as_ref().ok_or_else(|| AppError::new("cloud_gone", "Aucune liaison en cours."))?;
        let c = Client::new(&j.origin, self.guard.clone())?;
        let a = c.send("POST", &format!("/v1/pair/{}/claim", j.pair_id), Body::Json(json!({ "claim": j.claim })))?;
        if a.status == 202 {
            return Ok(None);
        }
        if !(200..300).contains(&a.status) {
            *g = None;
            return Err(status_error(&a));
        }
        let j = g.take().ok_or_else(|| AppError::new("cloud_gone", "Aucune liaison en cours."))?;
        let r: PairClaimRes = a.json()?;
        let w = j.eph.wrap_key_as_peer(&j.pair_id, &j.desktop_pub)?;
        let wrapped = unb64(&r.wrapped_key).ok_or_else(|| AppError::new("invalid_wrapped_key", "Clé enveloppée illisible."))?;
        let (epoch, k, meta) = crypto::open_pair_envelope(&w, &wrapped)?;
        // The fingerprint comes from the envelope (authenticated by ECDH and the 6-digit
        // code), never from the server: a server that announces another one is refused.
        let me: MeRes = Client::new(&j.origin, self.guard.clone())?.with_token(Some(Zeroizing::new(r.token.clone()))).get_json("/v1/me")?;
        check_account_fp(&meta.account_fp, &me.fingerprint)?;
        self.store.set_device_key(&j.key)?;
        self.store.set_token(Some(&r.token))?;
        self.store.set_data_key(Some(&k))?;
        self.store.set_enc_key(&j.eph)?;
        let previous = self.state();
        let st = CloudState {
            server: Some(j.origin.clone()),
            account_id: Some(r.account_id),
            device_id: Some(r.device_id),
            display_name: me.display_name,
            fingerprint: Some(devlog::hex(&meta.account_fp)),
            key_epoch: epoch,
            versions: previous.versions,
            linked_by: Some(devlog::hex(&meta.signer_device)),
            ..Default::default()
        };
        self.store.save(&st)?;
        // Countersigns the desktop that linked this one (the first desktop may not have
        // written this one's entry yet: done again at the next sync).
        let _ = self.ensure_log();
        Ok(Some(self.status()))
    }

    /// Picks up K after another desktop rotated it: a `TKW2` signed by a desktop that the
    /// device log trusts, for this device, with a higher epoch. Anything else changes
    /// nothing (an older epoch, the pairing envelope already read).
    pub fn refresh_key(&self) -> Result<bool> {
        let mut st = self.state();
        let dev = st.device_id.clone().ok_or_else(not_signed_in)?;
        #[derive(Deserialize)]
        struct Key {
            wrapped_key: String,
        }
        let r: Key = match self.with_session(|c| c.get_json("/v1/sync/key")) {
            Ok(r) => r,
            // The first desktop has no wrapped key until another desktop rotates K.
            Err(e) if e.code() == "cloud_not_found" => return Ok(false),
            Err(e) => return Err(e),
        };
        let blob = unb64(&r.wrapped_key).unwrap_or_default();
        if crypto::wrapped_kind(&blob) != Some("rotation") || crypto::wrapped_epoch(&blob).unwrap_or(0) <= st.key_epoch {
            return Ok(false);
        }
        let view = self.log_view()?;
        let id = devlog::unhex16(&dev).ok_or_else(not_signed_in)?;
        let (epoch, k, _) = crypto::unwrap_for_device(&self.store.enc_key()?, &id, &blob, |s| view.signers.contains(s))?;
        self.store.set_data_key(Some(&k))?;
        st = self.state();
        st.key_epoch = epoch;
        self.store.save(&st)?;
        Ok(true)
    }

    // ───────── the device log (shared keyring) ─────────

    pub(super) fn account_fp(&self, st: &CloudState) -> Result<[u8; 32]> {
        st.fingerprint.as_deref().and_then(hex_decode).and_then(|v| v.try_into().ok()).ok_or_else(not_signed_in)
    }

    fn fetch_log(&self) -> Result<Vec<devlog::LogEntry>> {
        #[derive(Deserialize)]
        struct Log {
            entries: Vec<devlog::LogEntry>,
        }
        Ok(self.with_session(|c| c.get_json::<Log>("/v1/devices/log"))?.entries)
    }

    /// The log, verified from the account fingerprint and the last head seen here (which
    /// moves forward). Entries that do not trace back to the root are listed.
    pub fn log_view(&self) -> Result<View> {
        let entries = self.fetch_log()?;
        let mut st = self.state();
        let fp = self.account_fp(&st)?;
        let last = st.log_head.as_ref().and_then(|(seq, h)| hex_decode(h).and_then(|v| v.try_into().ok()).map(|h: [u8; 32]| (*seq, h)));
        let view = devlog::verify(&entries, &fp, last)?;
        st.log_head = view.head.map(|(seq, h)| (seq, devlog::hex(&h)));
        self.store.save(&st)?;
        Ok(view)
    }

    /// Appends one statement signed with this desktop's key; once more on a conflict
    /// (another desktop appended meanwhile).
    fn append(&self, view: &mut View, s: &Statement) -> Result<()> {
        let key = self.store.device_key()?;
        for attempt in 0..2 {
            let (seq, prev) = view.next();
            let e = devlog::sign(&key, seq, &prev, s);
            let sent = self.with_session(|c| c.ok("POST", "/v1/devices/log", Body::Json(serde_json::to_value(&e)?)));
            match sent {
                Ok(_) => {
                    *view = self.log_view()?;
                    return Ok(());
                }
                Err(err) if err.code() == "cloud_conflict" && attempt == 0 => *view = self.log_view()?,
                Err(err) => return Err(err),
            }
        }
        Err(AppError::new("cloud_conflict", "Journal des appareils occupé : réessaie."))
    }

    fn append_add(&self, view: &mut View, a: &PendingAdd) -> Result<()> {
        let bad = || AppError::new("invalid_key", "Clé d'appareil illisible.");
        let s = Statement {
            op: devlog::OP_ADD,
            device_id: devlog::unhex16(&a.device_id).ok_or_else(bad)?,
            kind: if a.kind == "desktop" { devlog::KIND_DESKTOP } else { devlog::KIND_MOBILE },
            enc_pub: Some(unb64(&a.enc_pub).and_then(|v| v.try_into().ok()).ok_or_else(bad)?),
            sign_pub: match a.sign_pub.as_deref() {
                Some(k) => Some(unb64(k).and_then(|v| v.try_into().ok()).ok_or_else(bad)?),
                None => None,
            },
        };
        if view.devices.contains_key(&a.device_id) {
            return Ok(());
        }
        self.append(view, &s)
    }

    /// Makes sure this desktop has its place in the log: the root entry for the first
    /// desktop (its own key is the account key), the countersignature of the desktop that
    /// linked it otherwise; then sends the entries the server did not take yet.
    pub fn ensure_log(&self) -> Result<View> {
        let mut view = self.log_view()?;
        let st = self.state();
        let key = self.store.device_key()?;
        let me = key.verifying_key().to_bytes();
        let own = st.device_id.clone().ok_or_else(not_signed_in)?;
        let own_id = devlog::unhex16(&own).ok_or_else(not_signed_in)?;
        if view.head.is_none() {
            if crypto::sha256(&me) != self.account_fp(&st)? {
                return Err(AppError::new("devlog_root", "Le journal des appareils est vide : seul le premier ordinateur du compte peut le commencer."));
            }
            let enc: [u8; 65] = self.store.enc_key()?.public().try_into().map_err(|_| AppError::new("invalid_key", "Clé de réception illisible."))?;
            self.append(&mut view, &Statement { op: devlog::OP_ADD, device_id: own_id, kind: devlog::KIND_DESKTOP, enc_pub: Some(enc), sign_pub: Some(me) })?;
        }
        if let Some(by) = st.linked_by.clone() {
            let mine = view.devices.get(&own).filter(|d| d.active);
            if mine.is_some_and(|d| !d.vouched) {
                if let Some(target) = view.trusted(&by).and_then(|d| d.sign_pub) {
                    let by_id = devlog::unhex16(&by).ok_or_else(not_signed_in)?;
                    self.append(&mut view, &Statement { op: devlog::OP_VOUCH, device_id: by_id, kind: devlog::KIND_DESKTOP, enc_pub: None, sign_pub: Some(target) })?;
                }
            }
        }
        let pending = st.pending_to_send();
        if !pending.is_empty() && view.signers.contains(&me) {
            let mut left = Vec::new();
            for a in pending {
                if self.append_add(&mut view, &a).is_err() {
                    left.push(a);
                }
            }
            let mut now_st = self.state();
            now_st.pending_log = left;
            self.store.save(&now_st)?;
        }
        // What the user sees: log entries and devices of the server without a valid chain.
        let server: Vec<(String, String)> = self.devices()?.into_iter().map(|d| (d.id, d.name)).collect();
        let (_, ignored) = devlog::plan_rotation(&view, &server, &own, &self.state().revoked);
        let mut st = self.state();
        st.untrusted = view.rejected.iter().map(|r| format!("entrée {r}")).chain(ignored).collect();
        self.store.save(&st)?;
        Ok(view)
    }

    /// Fetches the phone's page as the server serves it (`/m/shell.json` and every file it
    /// lists) and compares it with the page this build of TekBoard was made with.
    pub fn shell_check(&self) -> Result<ShellCheck> {
        let lock = shell_lock().ok_or_else(|| AppError::new("shell_unknown", "Cette version de TekBoard ne connaît pas la page du téléphone."))?;
        let st = self.state();
        let c = Client::new(st.server.as_deref().ok_or_else(not_signed_in)?, self.guard.clone())?;
        let a = c.send("GET", "/m/shell.json", Body::None)?;
        if a.status == 404 {
            return Ok(ShellCheck { published: false, ..Default::default() });
        }
        let served: ShellLock = a.json()?;
        let mut differing = Vec::new();
        for (path, sum) in &lock.files {
            let f = c.send("GET", &format!("/m/{path}"), Body::None)?;
            if f.status != 200 || devlog::hex(&crypto::sha256(&f.bytes)) != *sum {
                differing.push(path.clone());
            }
        }
        for path in served.files.keys().filter(|p| !lock.files.contains_key(*p)) {
            differing.push(path.clone());
        }
        Ok(ShellCheck { published: true, matches: differing.is_empty() && served.sha256 == lock.sha256, served_version: Some(served.version), served_sha256: Some(served.sha256), differing })
    }

    /// Renews the session if it ended (challenge-response with the desktop key); used by
    /// the presence loop when the server refuses its token.
    pub fn renew_session(&self) -> Result<()> {
        self.with_session(|c| c.get_json::<serde_json::Value>("/v1/me")).map(|_| ())
    }

    // ───────── devices ─────────

    /// The phones' inactivity limit on the server; with `days`, sets it first. It applies at
    /// once to every phone of the account.
    pub fn phone_idle(&self, days: Option<u32>) -> Result<u32> {
        if let Some(d) = days {
            if !PHONE_IDLE_CHOICES.contains(&d) {
                return Err(AppError::new("invalid_idle_days", "Durée possible : 30, 90 ou 180 jours."));
            }
            self.with_session(|c| c.ok("PATCH", "/v1/me", Body::Json(json!({ "phone_idle_days": d }))).map(|_| ()))?;
        }
        Ok(self.with_session(|c| c.get_json::<IdleRes>("/v1/me"))?.phone_idle_days)
    }

    pub fn devices(&self) -> Result<Vec<DeviceRes>> {
        self.with_session(|c| c.get_json("/v1/devices"))
    }

    /// Revokes a device at once and writes it in the log, then rotates K: the new key goes
    /// to every remaining device whose entry traces back to the account key, whichever
    /// desktop paired it (TKW2, signed here). A device of the server's list without such a
    /// chain is ignored and reported. The enabled copies are then sent again under the new K.
    pub fn revoke(&self, device_id: &str, build: &dyn Fn(&'static str, &mut Masker) -> Result<Vec<u8>>) -> Result<RevokeReport> {
        let mut report = RevokeReport::default();
        {
            let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
            let mut st = self.state();
            let own = st.device_id.clone().ok_or_else(not_signed_in)?;
            if own == device_id {
                return Err(AppError::new("cloud_conflict", "C'est cet ordinateur : utilise « Quitter TekConnect ».".to_string()));
            }
            // Remembered first: whatever happens next (a server that refuses the log entry,
            // a network cut), this device never gets K from this computer again.
            st.mark_revoked(device_id);
            self.store.save(&st)?;
            let mut view = self.ensure_log()?;
            self.with_session(|c| c.ok("DELETE", &format!("/v1/devices/{device_id}"), Body::None))?;
            if let Some(dev) = view.trusted(device_id).cloned() {
                let id = devlog::unhex16(device_id).ok_or_else(not_signed_in)?;
                self.append(&mut view, &Statement { op: devlog::OP_REVOKE, device_id: id, kind: dev.kind, enc_pub: None, sign_pub: None })?;
            }
            let key = self.store.device_key()?;
            let k = DataKey::generate()?;
            let epoch = st.key_epoch + 1;
            let server: Vec<(String, String)> = self.devices()?.into_iter().map(|d| (d.id, d.name)).collect();
            let (wrap, ignored) = devlog::plan_rotation(&view, &server, &own, &st.revoked);
            for (id, enc) in wrap {
                let raw = devlog::unhex16(id).ok_or_else(not_signed_in)?;
                let wrapped = crypto::wrap_for_device(&enc, &raw, epoch, &k, &key)?;
                self.with_session(|c| c.ok("PUT", &format!("/v1/devices/{id}/wrapped-key"), Body::Json(json!({ "wrapped_key": b64(&wrapped) }))))?;
                report.rewrapped += 1;
            }
            report.ignored = ignored;
            self.store.set_data_key(Some(&k))?;
            let mut st = self.state();
            st.devices.retain(|d| d.id != device_id);
            st.key_epoch = epoch;
            self.store.save(&st)?;
        }
        report.resent = self.sync(None, build)?.sent;
        Ok(report)
    }

    // ───────── leaving ─────────

    /// Deletes the account on the server (everything, cascade), then forgets it here.
    pub fn delete_account(&self) -> Result<()> {
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        self.with_session(|c| c.ok("DELETE", "/v1/account", Body::None))?;
        self.store.wipe()
    }

    /// Ends this computer's session and forgets the account here (the account stays on the
    /// server; coming back needs the recovery kit or another linked desktop).
    pub fn leave(&self) -> Result<()> {
        let _busy = BUSY.lock().unwrap_or_else(|e| e.into_inner());
        let _ = self.with_session(|c| c.ok("POST", "/v1/auth/logout", Body::Json(json!({}))));
        self.store.wipe()
    }

    // ───────── invitations ─────────

    fn own_fp(&self) -> Result<Vec<u8>> {
        self.state().fingerprint.as_deref().and_then(hex_decode).filter(|f| f.len() == 32).ok_or_else(not_signed_in)
    }

    fn card(&self, r: InviteRes) -> Result<InviteCard> {
        let fp = self.own_fp()?;
        let (url, deep_link) = invite::share_links(&r.url, &r.id, &fp);
        Ok(InviteCard {
            id: r.id,
            kind: r.kind,
            permissions: r.permissions,
            title: r.preview.title,
            message: r.preview.message,
            show_name: r.preview.show_name,
            max_uses: r.max_uses,
            uses: r.uses,
            expires_at: r.expires_at,
            revoked: r.revoked,
            url,
            deep_link,
            safety_code: crypto::safety_code_of(&fp),
        })
    }

    pub fn invite_create(&self, n: &NewInvite) -> Result<InviteCard> {
        let mut body = json!({
            "kind": n.kind,
            "permissions": n.permissions,
            "preview": { "show_name": n.show_name, "title": n.title, "message": n.message },
        });
        if let Some(t) = n.ttl_days {
            body["ttl_days"] = json!(t);
        }
        if let Some(m) = n.max_uses {
            body["max_uses"] = json!(m);
        }
        if let Some(t) = &n.target {
            body["target"] = json!(t);
        }
        let r: InviteRes = self.with_session(|c| c.post_json("/v1/invites", body.clone()))?;
        self.card(r)
    }

    pub fn invites(&self) -> Result<Vec<InviteCard>> {
        let list: Vec<InviteRes> = self.with_session(|c| c.get_json("/v1/invites"))?;
        list.into_iter().map(|r| self.card(r)).collect()
    }

    pub fn invite_revoke(&self, id: &str) -> Result<()> {
        let l = invite::parse_invite(id)?;
        self.with_session(|c| c.ok("DELETE", &format!("/v1/invites/{}", l.id), Body::None)).map(|_| ())
    }

    /// Opens a received link: the inviter's key from the server is checked against the
    /// link's fingerprint prefix (a mismatch is refused) and its safety code is computed here.
    pub fn invite_open(&self, link: &str) -> Result<InviteView> {
        let l = invite::parse_invite(link)?;
        if let (Some(o), Some(mine)) = (&l.origin, self.state().server.as_deref()) {
            if o != mine {
                return Err(AppError::new("invite_other_server", "Cette invitation vient d'un autre serveur TekConnect que le tien."));
            }
        }
        let d: InviteDetailsRes = self.with_session(|c| c.get_json(&format!("/v1/invites/{}", l.id)))?;
        let (check, pubkey) = invite::check_inviter(&l, &d.inviter.pubkey, &d.inviter.fingerprint)?;
        Ok(InviteView {
            id: d.id,
            kind: d.kind,
            permissions: d.permissions,
            inviter_name: d.inviter.display_name,
            title: d.title,
            message: d.message,
            expires_at: d.expires_at,
            uses_left: d.uses_left,
            safety_code: crypto::safety_code(&pubkey),
            verified: check == Check::Verified,
        })
    }

    pub fn invite_accept(&self, link: &str) -> Result<AcceptRes> {
        let view = self.invite_open(link)?;
        self.with_session(|c| c.post_json(&format!("/v1/invites/{}/accept", view.id), json!({})))
    }
}

/// The device name sent at login: the computer's name when known, never a path.
pub fn device_name() -> String {
    let n = std::env::var("HOSTNAME").ok().filter(|h| !h.is_empty() && h.len() <= 40 && h.chars().all(|c| c.is_ascii_alphanumeric() || c == '-'));
    n.map(|h| format!("TekBoard · {h}")).unwrap_or_else(|| "TekBoard".into())
}

/// The phone's page this build was made with (`mobile/shell.lock.json`, written by its build).
const SHELL_LOCK: &str = include_str!("../../../mobile/shell.lock.json");

#[derive(Deserialize)]
struct ShellLock {
    version: String,
    sha256: String,
    files: std::collections::BTreeMap<String, String>,
}

fn shell_lock() -> Option<ShellLock> {
    serde_json::from_str(SHELL_LOCK).ok()
}

#[derive(Serialize, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct ShellCheck {
    /// The server serves a phone page at all.
    pub published: bool,
    /// Every file is the one of this build, and nothing else is listed.
    pub matches: bool,
    pub served_version: Option<String>,
    pub served_sha256: Option<String>,
    /// Files that differ, are missing or were added.
    pub differing: Vec<String>,
}

/// A linked desktop compares the account fingerprint of the pairing envelope with the one
/// the server announces; they must be equal.
pub fn check_account_fp(from_envelope: &[u8; 32], from_server: &str) -> Result<()> {
    if devlog::hex(from_envelope) != from_server.to_ascii_lowercase() {
        return Err(AppError::new(
            "cloud_fingerprint",
            "Le serveur annonce un autre compte que celui de l'ordinateur qui t'a associé : liaison refusée.",
        ));
    }
    Ok(())
}

pub(super) fn hex_decode(s: &str) -> Option<Vec<u8>> {
    if s.len() % 2 != 0 {
        return None;
    }
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(s.get(i..i + 2)?, 16).ok()).collect()
}

/// Same bytes as the server's `crypto::auth_message`.
pub fn auth_message(origin: &str, cid: &[u8; 16], nonce: &[u8; 32], pubkey: &[u8; 32]) -> Vec<u8> {
    [b"TekConnect auth v1\0".as_slice(), origin.as_bytes(), &[0], cid, nonce, pubkey].concat()
}

/// Same bytes as the server's `crypto::recover_message`.
pub fn recover_message(origin: &str, cid: &[u8; 16], nonce: &[u8; 32], recovery: &[u8; 32], new_key: &[u8; 32]) -> Vec<u8> {
    [b"TekConnect recover v1\0".as_slice(), origin.as_bytes(), &[0], cid, nonce, recovery, new_key].concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_messages_match_the_server_layout() {
        let m = auth_message("https://a.example", &[1; 16], &[2; 32], &[3; 32]);
        assert!(m.starts_with(b"TekConnect auth v1\0https://a.example\0"));
        assert_eq!(m.len(), 19 + 17 + 1 + 16 + 32 + 32);
        let r = recover_message("https://a.example", &[1; 16], &[2; 32], &[3; 32], &[4; 32]);
        assert!(r.starts_with(b"TekConnect recover v1\0"));
        assert!(r.ends_with(&[4; 32]));
    }

    #[test]
    fn a_linked_desktop_refuses_a_fingerprint_the_envelope_did_not_give() {
        let fp = [0xabu8; 32];
        assert!(check_account_fp(&fp, &"ab".repeat(32)).is_ok());
        assert!(check_account_fp(&fp, &"AB".repeat(32)).is_ok(), "hex case does not matter");
        let e = check_account_fp(&fp, &"cd".repeat(32)).unwrap_err();
        assert_eq!(e.code(), "cloud_fingerprint");
        assert!(check_account_fp(&fp, "").is_err());
    }

    #[test]
    fn the_phone_page_of_this_build_is_known() {
        let l = shell_lock().expect("mobile/shell.lock.json");
        assert_eq!(l.sha256.len(), 64);
        assert!(l.files.contains_key("index.html") && l.files.contains_key("sw.js"));
    }

    #[test]
    fn status_without_account_shows_everything_off() {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = Cloud::new(Store::new(tmp.path()), Guard::default());
        let s = cloud.status();
        assert!(!s.signed_in);
        assert!(s.categories.iter().all(|c| !c.enabled));
        assert_eq!(s.categories.len(), CATEGORIES.len());
        assert_eq!(s.shell.as_ref().map(|x| x.sha256.len()), Some(64), "the phone page of this build, to compare with what the server serves");
        // Nothing can be sent without an account, and nothing touches the network.
        assert_eq!(cloud.sync(None, &|_, _| Ok(b"{}".to_vec())).unwrap_err().code(), "cloud_signed_out");
        assert_eq!(cloud.set_category("agenda", true, false).unwrap_err().code(), "cloud_signed_out");
    }

    #[test]
    fn the_seal_step_runs_the_guard_on_the_plaintext() {
        let tmp = tempfile::tempdir().unwrap();
        let g = Guard::new(&[], &[], Some("/home/alice"));
        let cloud = Cloud::new(Store::new(tmp.path()), g);
        let k = DataKey::generate().unwrap();
        assert_eq!(cloud.seal(&k, "tasks", 1, br#"{"title":"/home/alice/x"}"#).unwrap_err().code(), "cloud_blocked");
        let s = cloud.seal(&k, "tasks", 1, br#"{"title":"ok"}"#).unwrap();
        assert_eq!(crypto::open(&k, "tasks", 1, &s.bytes).unwrap(), br#"{"title":"ok"}"#);
    }
}
