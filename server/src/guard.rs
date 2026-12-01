//! Server-side belt for clear-text fields (names, invitation previews, device names)
//! and for sync blobs. The real protection is the desktop's egress guard (phase B);
//! this refuses anything that looks like a TekBoard secret leaking anyway: MY Epitech
//! cookie or token, ICS link, authorization header, local path, session token.
//! The desktop guard must cover at least the patterns listed here.

use crate::error::ApiError;

/// Lowercase markers that never belong in a clear-text field.
pub const FORBIDDEN_MARKERS: [&str; 14] = [
    "cookie:",
    "set-cookie",
    "authorization:",
    "bearer ",
    "user=",
    "token=",
    "webcal:",
    ".ics",
    "autologin",
    "file://",
    "/home/",
    "c:\\users\\",
    "tkc_",
    "tkr_",
];

/// True when the text looks like it carries a secret.
pub fn contains_secret(s: &str) -> bool {
    let lower = s.to_lowercase();
    if FORBIDDEN_MARKERS.iter().any(|m| lower.contains(m)) {
        return true;
    }
    // JWT (MY Epitech token): base64url JSON header `eyJ…` followed by a dot.
    if let Some(i) = s.find("eyJ") {
        let tail = &s[i..];
        let run: String = tail.chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
        if run.len() >= 16 && run.contains('.') {
            return true;
        }
    }
    // Long random-looking runs (keys, tokens, autologin hashes).
    s.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-' || c == '_' || c == '+' || c == '/' || c == '='))
        .any(|w| w.len() >= 32 && w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()))
}

/// A clear-text field: trimmed, at most `max_chars` characters, no control characters
/// (except line breaks when `multiline`), no secret.
pub fn clean_text(s: &str, max_chars: usize, multiline: bool) -> Result<String, ApiError> {
    let t = s.trim();
    if t.chars().count() > max_chars {
        return Err(ApiError::BadRequest("text_too_long"));
    }
    if t.chars().any(|c| c.is_control() && !(multiline && c == '\n')) {
        return Err(ApiError::BadRequest("invalid_text"));
    }
    // Bidirectional overrides can disguise a name.
    if t.chars().any(|c| matches!(c, '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')) {
        return Err(ApiError::BadRequest("invalid_text"));
    }
    if contains_secret(t) {
        return Err(ApiError::BadRequest("secret_refused"));
    }
    Ok(t.to_string())
}

/// A required name (display name, device name): 1 to 40 characters.
pub fn clean_name(s: &str) -> Result<String, ApiError> {
    let t = clean_text(s, 40, false)?;
    if t.is_empty() {
        return Err(ApiError::BadRequest("name_required"));
    }
    Ok(t)
}

/// Sync envelope: `TKS1` ‖ nonce (12) ‖ AES-GCM ciphertext with its 16-byte tag.
pub const SYNC_MAGIC: &[u8; 4] = b"TKS1";
pub const SYNC_MIN_LEN: usize = 4 + 12 + 16;

/// True when the blob has the envelope header and does not look like clear text.
/// Ciphertext is uniformly random (about 38% printable bytes); a JSON or text upload
/// is nearly all printable. This catches a client bug, it is not a guarantee.
pub fn looks_encrypted(blob: &[u8]) -> bool {
    if blob.len() < SYNC_MIN_LEN || &blob[..4] != SYNC_MAGIC {
        return false;
    }
    let body = &blob[16..];
    if body.len() < 64 {
        return true;
    }
    let sample = &body[..body.len().min(4096)];
    let printable = sample.iter().filter(|&&b| (0x20..0x7f).contains(&b) || matches!(b, b'\n' | b'\r' | b'\t')).count();
    printable * 100 < sample.len() * 80
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_secret_patterns() {
        for s in [
            "Cookie: user=abc",
            "user=eyJhbGciOiJIUzI1NiJ9.e30.sig",
            "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImEifQ",
            "Authorization: Bearer x",
            "webcal://intra.example/planning.ics",
            "https://intra.example/abcdef0123456789abcdef0123456789abcdef01/planning.ics",
            "see /home/alice/project",
            "tkc_abc",
            "a1b2c3d4e5f6a7b8c9d0e1f2a3b4c5d6e7f8",
        ] {
            assert!(contains_secret(s), "{s}");
        }
        for s in ["Alice", "Cookie Monster", "Projet 42 : Corewar", "Rejoins ma table !", "Bonjour,\nviens"] {
            assert!(!contains_secret(s), "{s}");
        }
    }

    #[test]
    fn clean_text_rules() {
        assert_eq!(clean_text("  Alice  ", 40, false).unwrap(), "Alice");
        assert!(clean_text("a\u{0007}b", 40, false).is_err());
        assert!(clean_text("a\nb", 40, false).is_err());
        assert!(clean_text("a\nb", 40, true).is_ok());
        assert!(clean_text("abc\u{202E}def", 40, false).is_err());
        assert!(clean_text(&"x".repeat(41), 40, false).is_err());
        assert!(clean_name("   ").is_err());
    }

    #[test]
    fn sync_blob_must_look_encrypted() {
        let mut blob = SYNC_MAGIC.to_vec();
        blob.extend(crate::crypto::random_bytes::<12>());
        for _ in 0..64 {
            blob.extend(crate::crypto::random_bytes::<32>());
        }
        assert!(looks_encrypted(&blob));
        let mut plain = SYNC_MAGIC.to_vec();
        plain.extend_from_slice(&[0u8; 12]);
        plain.extend(br#"{"events":[{"title":"Kick-off","start":"2026-11-30T09:00"}]}"#.repeat(20));
        assert!(!looks_encrypted(&plain));
        assert!(!looks_encrypted(b"{\"a\":1}"));
        assert!(!looks_encrypted(&[0u8; 8]));
    }
}
