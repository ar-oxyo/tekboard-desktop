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

pub mod client;
pub mod crypto;
pub mod devlog;
pub mod dto;
pub mod guard;
pub mod invite;
pub mod peers;
pub mod presence;
pub mod qr;
pub mod seal;
pub mod service;
pub mod store;
#[cfg(test)]
mod e2e;
#[cfg(test)]
mod vectors;
