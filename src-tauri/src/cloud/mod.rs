//! TekConnect Cloud client (private alpha, `--features cloud`, absent from normal builds).
//! See `docs/alpha/TEKCONNECT.md` and `docs/alpha/THREAT-MODEL.md`. TekBoard works fully
//! without it: nothing here runs until the user creates or joins an account.
//!
//! - `guard`: the egress guard every request and every mobile copy goes through.
//! - `client`: the one HTTP client (guard first, no redirect, https).
//! - `crypto`: AES-256-GCM copies, ECDH P-256 + HKDF pairing, codes, recovery kit.
//! - `devlog`: the shared keyring (signed, append-only device log) and its verification.
//! - `dto`: whitelisted mobile copies.
//! - `store`: state and secrets on disk (0600 in a 0700 folder).
//! - `invite`: invitation and pairing links.
//! - `service`: the flows, without Tauri.
//! - `seal`: end-to-end sealing of TekConnect remote (message keys TKK1, messages TKM1 over
//!   HPKE, shared files over STREAM, relayed room frames TKR1).
//! - `peers`: the trusted desktops and message keys of an account, and who a message goes to.
//! - `servers`: one profile folder per server, the Dev server, the on/off switch.
//! - `social`: profile, friends, requests, notifications and `social.db` (contacts pinned at the
//!   start of the friendship, history, seen ids, outbox, own message keys).
//! - `mailbox`: sending (outbox, sealing per device), receiving (transaction, then ack), receipts.
//! - `room`: relayed TekSpace rooms (Dev channel only: the WebSocket client, the per-member keys).
//! - `shares`: TekShare through the server (sealed chunks, resume, quarantine on arrival).

pub mod client;
pub mod crypto;
pub mod devlog;
pub mod dto;
pub mod guard;
pub mod invite;
pub mod mailbox;
pub mod peers;
pub mod presence;
pub mod qr;
pub mod room;
pub mod seal;
pub mod servers;
pub mod service;
pub mod shares;
pub mod social;
pub mod store;
#[cfg(test)]
mod e2e;
#[cfg(test)]
pub mod testkit;
#[cfg(test)]
mod vectors;
