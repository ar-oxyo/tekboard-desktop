//! Invitation and pairing links.
//! - Invitation: `https://<domain>/i/<id>#<fingerprint prefix>` or `tekboard://invite/<id>[#<prefix>]`.
//!   The prefix (16 bytes of the inviter's fingerprint, base32) stays in the fragment, which
//!   no browser sends to the server; the client compares it to the key the server returns.
//! - Pairing: `https://<domain>/m/pair#<pair id>.<P-256 key>.<secret>` (fragment only).

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;

use super::crypto;
use crate::error::{AppError, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InviteLink {
    pub id: String,
    /// Fingerprint prefix from the fragment, when the link has one.
    pub fp: Option<String>,
    /// Origin of an `https` link (none for the deep link).
    pub origin: Option<String>,
}

fn is_id(s: &str) -> bool {
    s.len() == 32 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn bad_invite() -> AppError {
    AppError::new("invalid_invite", "Ce lien n'est pas une invitation TekConnect.")
}

fn fragment(f: Option<&str>) -> Result<Option<String>> {
    match f.map(str::trim).filter(|f| !f.is_empty()) {
        None => Ok(None),
        Some(f) if f.len() == 26 && crypto::unbase32(f).is_some_and(|b| b.len() == 16) => Ok(Some(f.to_ascii_lowercase())),
        Some(_) => Err(bad_invite()),
    }
}

/// Reads a pasted invitation link, the deep link, or a bare id.
pub fn parse_invite(raw: &str) -> Result<InviteLink> {
    let t = raw.trim();
    if t.len() > 300 || t.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(bad_invite());
    }
    let (body, frag) = match t.split_once('#') {
        Some((b, f)) => (b, Some(f)),
        None => (t, None),
    };
    let fp = fragment(frag)?;
    // Both schemes are read (a link made by the release opened in Dev, or the reverse); each copy
    // registers and writes only its own (`channel::LINK_SCHEME`).
    if let Some(rest) = body.strip_prefix("tekboard://invite/").or_else(|| body.strip_prefix("tekboard-dev://invite/")) {
        let id = rest.trim_end_matches('/');
        return if is_id(id) { Ok(InviteLink { id: id.into(), fp, origin: None }) } else { Err(bad_invite()) };
    }
    // `https`, or `http` for a server on this computer (`normalize_origin` decides).
    let scheme = ["https://", "http://"].into_iter().find(|s| body.starts_with(s));
    if let Some((origin, path)) = scheme.and_then(|s| body[s.len()..].split_once('/').map(|(o, p)| (format!("{s}{o}"), p))) {
        let id = path.strip_prefix("i/").map(|p| p.trim_end_matches('/')).ok_or_else(bad_invite)?;
        let origin = super::client::normalize_origin(&origin)?;
        return if is_id(id) { Ok(InviteLink { id: id.into(), fp, origin: Some(origin) }) } else { Err(bad_invite()) };
    }
    if is_id(body) {
        return Ok(InviteLink { id: body.into(), fp, origin: None });
    }
    Err(bad_invite())
}

/// What the client concludes about the inviter's key the server sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Check {
    /// The link's prefix matches the key: the server did not substitute the inviter.
    Verified,
    /// No prefix in the link (a bare id, or a deep link typed by hand): compare the code.
    Unverified,
}

/// Recomputes the fingerprint from the key (never trusting the server's own field) and
/// compares it to the link. A mismatch is a refusal.
pub fn check_inviter(link: &InviteLink, pubkey_b64: &str, server_fp: &str) -> Result<(Check, Vec<u8>)> {
    let refuse = || AppError::new("invite_mismatch", "L'invitant renvoyé par le serveur ne correspond pas au lien. Invitation refusée : demande un nouveau lien à la personne.");
    let pubkey = URL_SAFE_NO_PAD.decode(pubkey_b64.as_bytes()).ok().filter(|k| k.len() == 32).ok_or_else(refuse)?;
    if crypto::fingerprint(&pubkey) != server_fp.to_ascii_lowercase() {
        return Err(refuse());
    }
    match &link.fp {
        Some(fp) if *fp == crypto::fingerprint_prefix(&pubkey) => Ok((Check::Verified, pubkey)),
        Some(_) => Err(refuse()),
        None => Ok((Check::Unverified, pubkey)),
    }
}

/// The link to share, with the inviter's prefix in the fragment.
pub fn share_links(server_url: &str, id: &str, own_fp: &[u8]) -> (String, String) {
    let prefix = crypto::base32(&own_fp[..16]);
    (format!("{server_url}#{prefix}"), format!("{}://invite/{id}#{prefix}", crate::channel::LINK_SCHEME))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PairLink {
    pub origin: String,
    pub pair_id: String,
    pub desktop_pub: Vec<u8>,
    pub secret: Vec<u8>,
}

pub fn pair_link(origin: &str, pair_id: &str, desktop_pub: &[u8], secret: &[u8]) -> String {
    format!("{origin}/m/pair#{pair_id}.{}.{}", URL_SAFE_NO_PAD.encode(desktop_pub), URL_SAFE_NO_PAD.encode(secret))
}

pub fn parse_pair_link(raw: &str) -> Result<PairLink> {
    let bad = || AppError::new("invalid_pair_link", "Ce lien n'est pas un lien d'association TekBoard.");
    let t = raw.trim();
    let (body, frag) = t.split_once('#').ok_or_else(bad)?;
    let origin = body.strip_suffix("/m/pair").ok_or_else(bad)?;
    let origin = super::client::normalize_origin(origin)?;
    let mut parts = frag.split('.');
    let (Some(id), Some(pk), Some(secret), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else { return Err(bad()) };
    let desktop_pub = URL_SAFE_NO_PAD.decode(pk.as_bytes()).ok().filter(|k| k.len() == 65 && k[0] == 4).ok_or_else(bad)?;
    let secret = URL_SAFE_NO_PAD.decode(secret.as_bytes()).ok().filter(|s| s.len() == 32).ok_or_else(bad)?;
    if !is_id(id) {
        return Err(bad());
    }
    Ok(PairLink { origin, pair_id: id.into(), desktop_pub, secret })
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0123456789abcdef0123456789abcdef";

    #[test]
    fn invitation_links_in_every_form() {
        let pk = [7u8; 32];
        let prefix = crypto::fingerprint_prefix(&pk);
        let l = parse_invite(&format!("https://cloud.example.org/i/{ID}#{prefix}")).unwrap();
        assert_eq!(l, InviteLink { id: ID.into(), fp: Some(prefix.clone()), origin: Some("https://cloud.example.org".into()) });
        assert_eq!(parse_invite(&format!("tekboard://invite/{ID}")).unwrap().fp, None);
        assert_eq!(parse_invite(&format!("tekboard://invite/{ID}#{prefix}")).unwrap().fp, Some(prefix));
        assert_eq!(parse_invite(ID).unwrap().id, ID);
        assert_eq!(parse_invite(&format!("http://127.0.0.1:8787/i/{ID}")).unwrap().origin.as_deref(), Some("http://127.0.0.1:8787"));
        for bad in [
            "https://cloud.example.org/x/0123",
            &format!("http://cloud.example.org/i/{ID}"),
            &format!("tekboard://invite/{ID}#short"),
            &format!("tekboard://invite/{}", ID.to_uppercase()),
            "javascript:alert(1)",
        ] {
            assert!(parse_invite(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn the_inviter_key_must_match_the_link() {
        let pk = [7u8; 32];
        let b64 = URL_SAFE_NO_PAD.encode(pk);
        let fp = crypto::fingerprint(&pk);
        let good = parse_invite(&format!("tekboard://invite/{ID}#{}", crypto::fingerprint_prefix(&pk))).unwrap();
        assert_eq!(check_inviter(&good, &b64, &fp).unwrap().0, Check::Verified);
        // A server that swaps the inviter's key is caught by the fragment.
        let other = [8u8; 32];
        let e = check_inviter(&good, &URL_SAFE_NO_PAD.encode(other), &crypto::fingerprint(&other)).unwrap_err();
        assert_eq!(e.code(), "invite_mismatch");
        // A server whose fingerprint field does not match its own key is refused too.
        assert!(check_inviter(&good, &b64, &crypto::fingerprint(&other)).is_err());
        // Without a fragment: accepted, but only as "compare the code".
        let bare = parse_invite(ID).unwrap();
        assert_eq!(check_inviter(&bare, &b64, &fp).unwrap().0, Check::Unverified);
    }

    #[test]
    fn share_links_carry_the_prefix_in_the_fragment() {
        let fp = crypto::sha256(&[7u8; 32]);
        let (url, deep) = share_links(&format!("https://cloud.example.org/i/{ID}"), ID, &fp);
        assert_eq!(url, format!("https://cloud.example.org/i/{ID}#{}", crypto::fingerprint_prefix(&[7u8; 32])));
        assert!(deep.starts_with(&format!("{}://invite/", crate::channel::LINK_SCHEME)));
        assert_eq!(parse_invite(&url).unwrap().fp, parse_invite(&deep).unwrap().fp);
    }

    #[test]
    fn pairing_link_round_trip() {
        let pk = [[4u8].as_slice(), &[1u8; 64]].concat();
        let link = pair_link("https://cloud.example.org", ID, &pk, &[2u8; 32]);
        assert!(link.starts_with("https://cloud.example.org/m/pair#"));
        let p = parse_pair_link(&link).unwrap();
        assert_eq!((p.pair_id.as_str(), p.desktop_pub, p.secret), (ID, pk, vec![2u8; 32]));
        assert!(parse_pair_link("https://cloud.example.org/m/pair").is_err());
        assert!(parse_pair_link(&format!("https://cloud.example.org/m/pair#{ID}.AAAA.BBBB")).is_err());
    }
}
