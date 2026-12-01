//! Request and response types of the v1 API. Every request type refuses unknown
//! fields; sizes are checked in the handlers. The desktop client (phase B) mirrors these.

use serde::{Deserialize, Serialize};

// ---- auth ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChallengeReq {
    /// Ed25519 public key, base64url (32 bytes).
    pub pubkey: String,
}

#[derive(Serialize, Deserialize)]
pub struct ChallengeRes {
    pub challenge_id: String,
    pub nonce: String,
    pub origin: String,
    pub expires_at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LoginReq {
    pub challenge_id: String,
    pub pubkey: String,
    /// Signature of `crypto::auth_message`, base64url (64 bytes).
    pub signature: String,
    pub device_name: String,
    #[serde(default)]
    pub display_name: Option<String>,
    /// Public key of the recovery kit (Ed25519, base64url). Recorded only when the
    /// account is created; ignored afterwards.
    #[serde(default)]
    pub recovery_pubkey: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoverReq {
    /// A challenge obtained for `recovery_pubkey`.
    pub challenge_id: String,
    pub recovery_pubkey: String,
    /// The new desktop key (Ed25519, base64url).
    pub new_pubkey: String,
    /// Both keys sign `crypto::recover_message`.
    pub recovery_signature: String,
    pub device_signature: String,
    pub device_name: String,
}

#[derive(Serialize, Deserialize)]
pub struct LoginRes {
    pub token: String,
    pub account_id: String,
    pub device_id: String,
    pub expires_at: i64,
    pub created: bool,
}

// ---- account ----

#[derive(Serialize, Deserialize)]
pub struct MeRes {
    pub account_id: String,
    pub display_name: String,
    pub fingerprint: String,
    pub device_id: String,
    pub scope: String,
    /// What this session may do: `full`, or `sync_read` plus `presence_read` when the
    /// user turned on presence for this phone.
    pub scopes: Vec<String>,
    pub has_recovery: bool,
    /// Days without use after which a phone bound to its key must be paired again
    /// (30, 90 or 180; 90 by default).
    pub phone_idle_days: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchMeReq {
    #[serde(default)]
    pub display_name: Option<String>,
    /// 30, 90 or 180.
    #[serde(default)]
    pub phone_idle_days: Option<i64>,
}

#[derive(Serialize, Deserialize)]
pub struct DeviceRes {
    pub id: String,
    pub kind: String,
    pub name: String,
    pub created_at: i64,
    pub last_seen_at: Option<i64>,
    pub current: bool,
    /// Phones only: may read friends' presence.
    pub presence_read: bool,
    /// Phones only: bound to a non-extractable key, with a live refresh family.
    #[serde(default)]
    pub persistent: bool,
    /// Phones only: when the persistent session ends if the phone is not used before.
    #[serde(default)]
    pub session_until: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PatchDeviceReq {
    pub presence_read: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WrappedKeyReq {
    /// Data key K wrapped for this device, base64url (opaque to the server).
    pub wrapped_key: String,
}

// ---- relations ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FriendRequestReq {
    pub to: String,
}

#[derive(Serialize, Deserialize)]
pub struct FriendRequestRes {
    /// `pending` or `friends`. A request to someone who blocked you also says
    /// `pending`: blocking is never revealed.
    pub status: String,
}

#[derive(Serialize, Deserialize)]
pub struct RequestRes {
    pub id: String,
    pub account_id: String,
    pub display_name: String,
    pub fingerprint: String,
    pub created_at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlockReq {
    pub account_id: String,
}

#[derive(Serialize, Deserialize)]
pub struct BlockRes {
    pub account_id: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct NotificationRes {
    pub id: String,
    pub kind: String,
    pub payload: serde_json::Value,
    pub created_at: i64,
    pub read: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadReq {
    #[serde(default)]
    pub ids: Option<Vec<String>>,
    #[serde(default)]
    pub all: Option<bool>,
}

#[derive(Serialize, Deserialize)]
pub struct PresenceRes {
    pub account_id: String,
    pub status: crate::presence::Status,
    #[serde(default)]
    pub activity: Option<crate::presence::Activity>,
}

// ---- invitations ----

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum InviteKind {
    Friend,
    Space,
    Hub,
}

impl InviteKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Friend => "friend",
            Self::Space => "space",
            Self::Hub => "hub",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "friend" => Some(Self::Friend),
            "space" => Some(Self::Space),
            "hub" => Some(Self::Hub),
            _ => None,
        }
    }
    /// Permissions an invitation of this kind may grant.
    pub fn allowed_permissions(self) -> &'static [&'static str] {
        match self {
            Self::Friend => &[],
            Self::Space => &["join", "chat"],
            Self::Hub => &["view", "comment", "edit"],
        }
    }
}

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct InvitePreview {
    #[serde(default)]
    pub show_name: bool,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateInviteReq {
    pub kind: InviteKind,
    #[serde(default)]
    pub permissions: Vec<String>,
    #[serde(default)]
    pub ttl_days: Option<u32>,
    #[serde(default)]
    pub max_uses: Option<u32>,
    /// Client-side id of the space or HUB project (opaque to the server).
    #[serde(default)]
    pub target: Option<String>,
    #[serde(default)]
    pub preview: Option<InvitePreview>,
}

/// The owner's view of an invitation.
#[derive(Serialize, Deserialize)]
pub struct InviteRes {
    pub id: String,
    pub kind: InviteKind,
    pub permissions: Vec<String>,
    pub target: Option<String>,
    pub preview: InvitePreview,
    pub max_uses: u32,
    pub uses: u32,
    pub created_at: i64,
    pub expires_at: i64,
    pub revoked: bool,
    pub url: String,
    pub deep_link: String,
}

#[derive(Serialize, Deserialize)]
pub struct InviterRes {
    pub account_id: String,
    /// Only when the inviter chose to show it.
    pub display_name: Option<String>,
    /// Ed25519 public key (base64url) and its fingerprint, for the safety code.
    pub pubkey: String,
    pub fingerprint: String,
}

/// What an invited (signed-in) person sees.
#[derive(Serialize, Deserialize)]
pub struct InviteDetailsRes {
    pub id: String,
    pub kind: InviteKind,
    pub permissions: Vec<String>,
    pub target: Option<String>,
    pub inviter: InviterRes,
    pub title: Option<String>,
    pub message: Option<String>,
    pub expires_at: i64,
    pub uses_left: u32,
}

#[derive(Serialize, Deserialize)]
pub struct AcceptRes {
    pub kind: InviteKind,
    pub permissions: Vec<String>,
    pub target: Option<String>,
    pub inviter_account_id: String,
}

// ---- pairing ----

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PairKind {
    /// A phone: read-only token (`sync_read`).
    #[default]
    Mobile,
    /// A second desktop of the same account: `full` token, logs in with its own key.
    Desktop,
}

impl PairKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Mobile => "mobile",
            Self::Desktop => "desktop",
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct PairCreateReq {
    #[serde(default)]
    pub kind: PairKind,
}

#[derive(Serialize, Deserialize)]
pub struct PairCreateRes {
    pub pair_id: String,
    pub kind: PairKind,
    pub expires_at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairOfferReq {
    /// The phone's P-256 public key, raw uncompressed (65 bytes), base64url.
    pub phone_pubkey: String,
    /// HMAC-SHA256 with the QR secret (32 bytes), base64url. Checked by the desktop.
    pub mac: String,
    /// A second desktop only: its Ed25519 device key (base64url), covered by the HMAC.
    #[serde(default)]
    pub device_pubkey: Option<String>,
    /// A phone only: the public half of its non-extractable ECDSA P-256 key (raw,
    /// uncompressed, 65 bytes, base64url). Every refresh must be signed by it.
    #[serde(default)]
    pub proof_pubkey: Option<String>,
}

#[derive(Serialize, Deserialize)]
pub struct PairOfferRes {
    /// Shown once; the server keeps only its hash.
    pub claim: String,
}

#[derive(Serialize, Deserialize)]
pub struct PairStateRes {
    /// `open`, `offered`, `confirmed` or `consumed`.
    pub state: String,
    pub kind: PairKind,
    pub phone_pubkey: Option<String>,
    pub device_pubkey: Option<String>,
    pub mac: Option<String>,
    pub device_id: Option<String>,
    pub expires_at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairConfirmReq {
    pub wrapped_key: String,
    pub device_name: String,
}

#[derive(Serialize, Deserialize)]
pub struct PairConfirmRes {
    pub device_id: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PairClaimReq {
    pub claim: String,
}

#[derive(Serialize, Deserialize)]
pub struct PairClaimRes {
    pub token: String,
    pub scope: String,
    pub account_id: String,
    pub device_id: String,
    pub wrapped_key: String,
    pub expires_at: i64,
    /// A phone that offered a proof key: its first refresh token (shown once). The
    /// token above is then a short access token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh_token: Option<String>,
    /// The origin the phone signs in its refresh proofs.
    #[serde(default)]
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub idle_days: Option<i64>,
}

// ---- phone sessions ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefreshReq {
    pub refresh_token: String,
    /// Seconds since the epoch, on the phone's clock (± 2 minutes accepted).
    pub ts: i64,
    /// 16 random bytes, base64url, never accepted twice.
    pub nonce: String,
    /// ECDSA P-256 / SHA-256 signature (`r ‖ s`, 64 bytes, base64url) of
    /// `crypto::refresh_message`.
    pub signature: String,
}

#[derive(Serialize, Deserialize)]
pub struct RefreshRes {
    /// Short access token (Authorization: Bearer), kept in memory by the phone.
    pub access_token: String,
    pub expires_at: i64,
    /// The next refresh token; the one sent is now spent.
    pub refresh_token: String,
    pub idle_days: i64,
    /// The session ends here if the phone is not used before.
    pub idle_expires_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct VersionRes {
    /// Always `tekconnect`: tells a TekConnect server from any other web server.
    pub service: String,
    pub version: String,
    pub api: u32,
}

// ---- sync ----

#[derive(Serialize, Deserialize)]
pub struct SyncItemRes {
    pub category: String,
    pub size: i64,
    pub version: i64,
    pub updated_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct SyncKeyRes {
    pub device_id: String,
    pub wrapped_key: String,
}

// ---- Lot 4: profile, message keys, mailbox, shares, rooms ----

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProfileReq {
    /// Avatar descriptor (`^([a-z][0-9]{1,2}){1,8}$`, 24 characters at most); null clears it.
    pub avatar: Option<String>,
    /// 60 characters at most, checked like any clear-text field; null or empty clears it.
    pub status_text: Option<String>,
    /// Unix seconds, at most 7 days ahead; absent or null: no end date.
    #[serde(default)]
    pub status_until: Option<i64>,
}

/// `GET /v1/friends`: a friend, with the profile and activity only friends see.
#[derive(Serialize, Deserialize)]
pub struct PersonRes {
    pub account_id: String,
    pub display_name: String,
    pub fingerprint: String,
    pub since: i64,
    pub avatar: Option<String>,
    pub status_text: Option<String>,
    pub status_until: Option<i64>,
    pub status: crate::presence::Status,
    pub activity: Option<crate::presence::Activity>,
}

#[derive(Serialize, Deserialize)]
pub struct FriendsRes {
    pub friends: Vec<PersonRes>,
    pub incoming: Vec<RequestRes>,
    pub outgoing: Vec<RequestRes>,
}

/// `PUT /v1/keys/msg`: a TKK1 of the session's desktop (the device comes from the session).
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MsgKeyReq {
    pub epoch: u64,
    #[serde(rename = "pub")]
    pub public: String,
    pub not_after: i64,
    pub sig: String,
}

#[derive(Serialize, Deserialize)]
pub struct AccountKeysRes {
    /// The account key (Ed25519, base64url) and its fingerprint (hex SHA-256).
    pub pubkey: String,
    pub fingerprint: String,
    pub log: Vec<crate::devlog::LogEntry>,
    pub msg_keys: Vec<crate::msgkey::MsgKey>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendItem {
    /// A recipient desktop (hex id).
    pub device: String,
    /// The recipient key epoch the item is sealed to.
    pub epoch: u64,
    /// The TKM1 envelope, base64url (12 KiB at most once decoded).
    pub body: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SendReq {
    pub to: String,
    pub msg_id: String,
    pub items: Vec<SendItem>,
}

#[derive(Serialize, Deserialize)]
pub struct SendRes {
    pub msg_id: String,
    /// False when this `msg_id` was already stored (the answer is then 200).
    pub created: bool,
}

#[derive(Serialize, Deserialize)]
pub struct MailItemRes {
    pub seq: i64,
    pub from: String,
    pub from_device: String,
    pub msg_id: String,
    pub body: String,
    pub created_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct MailboxRes {
    pub items: Vec<MailItemRes>,
    /// More items wait after the last one returned.
    pub more: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AckReq {
    pub upto: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShareCreateReq {
    pub to: String,
    /// Size of the file in clear (the zip), 25 MiB at most.
    pub size: u64,
    /// `ceil(size / 1 MiB)`, 1 for an empty file.
    pub chunks: u32,
}

#[derive(Serialize, Deserialize)]
pub struct ShareCreateRes {
    pub share_id: String,
    pub expires_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct ShareRes {
    pub share_id: String,
    /// The other account: the recipient in `out`, the sender in `in`.
    pub account_id: String,
    pub size: u64,
    pub chunks: u32,
    /// `uploading` or `ready`.
    pub state: String,
    /// Chunk numbers already stored.
    pub present: Vec<u32>,
    pub created_at: i64,
    pub expires_at: i64,
}

#[derive(Serialize, Deserialize)]
pub struct SharesRes {
    pub out: Vec<ShareRes>,
    #[serde(rename = "in")]
    pub incoming: Vec<ShareRes>,
}

#[derive(Serialize, Deserialize)]
pub struct RoomRes {
    pub room_id: String,
    pub owner: String,
    /// True when the caller owns (hosts) the room.
    pub host: bool,
    /// The owner sees every member; a member sees only the owner and itself.
    pub members: Vec<String>,
    pub created_at: i64,
    pub active_at: i64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomMemberReq {
    pub account_id: String,
}
