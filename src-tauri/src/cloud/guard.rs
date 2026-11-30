//! The egress guard: the last check before anything leaves for the cloud.
//!
//! Every request of `cloud::client` goes through `Guard::check` (path and body), and every
//! Mobile Sync plaintext goes through it before it is sealed. It refuses:
//! - the MY Epitech tokens held in memory (student and AER), and their payload part;
//! - the calendar subscription links (every secret piece of them, as `calfeed` scrubs them);
//! - a cookie, an authorization header, a JWT;
//! - a local path (home folder, `file://`, `/home/`, `C:\Users\`…).
//!
//! It covers at least the markers of the server's `guard.rs`, minus the ones that only make
//! sense for free text (`tkc_` and long random runs: protocol fields carry keys and
//! signatures). Free text that goes to the mobile copy is masked field by field first
//! (`mask`), so one odd task title does not stop a whole category.

use std::fmt;

/// Why a request was refused. The message never repeats what was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Blocked {
    MyToken,
    CalendarLink,
    Cookie,
    Jwt,
    LocalPath,
}

impl Blocked {
    pub fn code(self) -> &'static str {
        match self {
            Blocked::MyToken => "my_token",
            Blocked::CalendarLink => "calendar_link",
            Blocked::Cookie => "cookie",
            Blocked::Jwt => "jwt",
            Blocked::LocalPath => "local_path",
        }
    }
}

impl fmt::Display for Blocked {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let what = match self {
            Blocked::MyToken => "le jeton MY Epitech",
            Blocked::CalendarLink => "ton lien d'agenda",
            Blocked::Cookie => "un cookie ou un en-tête d'autorisation",
            Blocked::Jwt => "un jeton de connexion",
            Blocked::LocalPath => "un chemin de ton ordinateur",
        };
        write!(f, "Envoi bloqué : il contenait {what}. Rien n'est parti.")
    }
}

/// Markers of a cookie or an authorization header (lowercase).
const COOKIE_MARKERS: [&str; 7] = ["cookie:", "set-cookie", "authorization:", "bearer ", "user=", "token=", "autologin"];
/// Markers of a calendar link (lowercase).
const ICS_MARKERS: [&str; 2] = ["webcal:", ".ics"];
/// Markers of a local path (lowercase).
const PATH_MARKERS: [&str; 8] = ["file://", "/home/", "/users/", "/root/", "/tmp/", "c:\\users\\", "c:/users/", "~/"];

#[derive(Clone, Default)]
pub struct Guard {
    /// Exact secret values, longest first.
    my_tokens: Vec<String>,
    links: Vec<String>,
    home: Option<String>,
}

impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Never the secrets themselves.
        f.debug_struct("Guard").field("my_tokens", &self.my_tokens.len()).field("links", &self.links.len()).finish()
    }
}

impl Guard {
    /// A guard over these secrets: the MY tokens in memory, the calendar links, the home folder.
    pub fn new(my_tokens: &[String], links: &[String], home: Option<&str>) -> Self {
        let mut toks = Vec::new();
        for t in my_tokens.iter().filter(|t| t.len() >= 16) {
            toks.push(t.clone());
            // A JWT's signature or payload alone is still the token.
            for part in t.split('.').filter(|p| p.len() >= 16) {
                toks.push(part.to_string());
            }
        }
        toks.sort_by_key(|p| std::cmp::Reverse(p.len()));
        toks.dedup();
        let mut pieces: Vec<String> = links.iter().flat_map(|l| crate::calfeed::secret_pieces(l)).collect();
        pieces.sort_by_key(|p| std::cmp::Reverse(p.len()));
        pieces.dedup();
        let home = home.map(|h| h.trim_end_matches(['/', '\\']).to_string()).filter(|h| h.len() >= 4);
        Guard { my_tokens: toks, links: pieces, home }
    }

    /// The guard of this desktop: tokens held in memory now, saved links, home folder.
    pub fn of(state: &crate::commands::AppState) -> Self {
        let mut toks = Vec::new();
        for s in [&state.my, &state.my_aer] {
            if let Some(t) = s.lock().unwrap_or_else(|e| e.into_inner()).token.clone() {
                toks.push(t);
            }
        }
        let links: Vec<String> =
            crate::calfeed::ACCOUNTS.iter().filter_map(|a| crate::ai::secrets::get(&crate::calfeed::secret_key(a))).collect();
        let home = crate::platform::home_dir().map(|h| h.to_string_lossy().into_owned());
        Guard::new(&toks, &links, home.as_deref())
    }

    /// Checks text about to leave (a request path, a JSON body, a sync plaintext).
    pub fn check(&self, text: &str) -> Result<(), Blocked> {
        if self.my_tokens.iter().any(|t| text.contains(t.as_str())) {
            return Err(Blocked::MyToken);
        }
        if self.links.iter().any(|p| text.contains(p.as_str())) {
            return Err(Blocked::CalendarLink);
        }
        if self.home.as_deref().is_some_and(|h| text.contains(h)) {
            return Err(Blocked::LocalPath);
        }
        let lower = text.to_lowercase();
        if ICS_MARKERS.iter().any(|m| lower.contains(m)) {
            return Err(Blocked::CalendarLink);
        }
        if COOKIE_MARKERS.iter().any(|m| lower.contains(m)) {
            return Err(Blocked::Cookie);
        }
        if PATH_MARKERS.iter().any(|m| lower.contains(m)) {
            return Err(Blocked::LocalPath);
        }
        if has_jwt(text) {
            return Err(Blocked::Jwt);
        }
        Ok(())
    }

    /// Checks a JSON document: its text, and every string and key unescaped (a `\\` or a
    /// `\u…` escape must not hide a path or a token).
    pub fn check_json(&self, v: &serde_json::Value) -> Result<(), Blocked> {
        self.check(&v.to_string())?;
        fn walk(g: &Guard, v: &serde_json::Value) -> Result<(), Blocked> {
            match v {
                serde_json::Value::String(s) => g.check(s),
                serde_json::Value::Array(a) => a.iter().try_for_each(|x| walk(g, x)),
                serde_json::Value::Object(o) => o.iter().try_for_each(|(k, x)| g.check(k).and_then(|_| walk(g, x))),
                _ => Ok(()),
            }
        }
        walk(self, v)
    }

    /// Checks raw bytes (a sealed blob): only the exact secrets, since ciphertext is random.
    pub fn check_bytes(&self, data: &[u8]) -> Result<(), Blocked> {
        let has = |needle: &str| needle.len() >= 16 && data.windows(needle.len()).any(|w| w == needle.as_bytes());
        if self.my_tokens.iter().any(|t| has(t)) {
            return Err(Blocked::MyToken);
        }
        if self.links.iter().any(|p| has(p)) {
            return Err(Blocked::CalendarLink);
        }
        Ok(())
    }

    /// A free-text field for the mobile copy: kept when it passes, masked otherwise
    /// (also when it carries a long random-looking run: a key, a token, a hash).
    pub fn mask(&self, text: &str) -> (String, bool) {
        if self.check(text).is_err() || has_random_run(text) {
            (MASKED.to_string(), true)
        } else {
            (text.to_string(), false)
        }
    }
}

/// What replaces a field that could not leave.
pub const MASKED: &str = "•••";

/// A JWT: the base64url JSON header `eyJ…` followed by a dot.
fn has_jwt(s: &str) -> bool {
    s.match_indices("eyJ").any(|(i, _)| {
        let run: String = s[i..].chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')).collect();
        run.len() >= 16 && run.contains('.')
    })
}

fn has_random_run(s: &str) -> bool {
    s.split(|c: char| !(c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '+' | '/' | '=')))
        .any(|w| w.len() >= 32 && w.chars().any(|c| c.is_ascii_digit()) && w.chars().any(|c| c.is_ascii_alphabetic()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MY: &str = "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImZha2UudGVzdEBleGFtcGxlLnRlc3QifQ.FAKEsignatureFORtestsONLY0123";

    fn guard() -> Guard {
        Guard::new(&[MY.to_string()], &[crate::calfeed::tests::LINK.to_string()], Some("/home/alice"))
    }

    #[test]
    fn refuses_the_my_token_in_memory_whole_or_in_part() {
        let g = guard();
        assert_eq!(g.check(&format!(r#"{{"title":"{MY}"}}"#)), Err(Blocked::MyToken));
        assert_eq!(g.check("sig FAKEsignatureFORtestsONLY0123 here"), Err(Blocked::MyToken));
        assert_eq!(g.check_bytes(format!("xx{MY}yy").as_bytes()), Err(Blocked::MyToken));
    }

    #[test]
    fn refuses_the_calendar_link_and_its_pieces() {
        let g = guard();
        assert_eq!(g.check(crate::calfeed::tests::LINK), Err(Blocked::CalendarLink));
        assert_eq!(g.check("calendar.example.test/api/events/calendar/FAKE0token0for0tests0only42"), Err(Blocked::CalendarLink));
        assert_eq!(g.check("only FAKE0token0for0tests0only42"), Err(Blocked::CalendarLink));
        assert_eq!(g.check("webcal://other.example/x"), Err(Blocked::CalendarLink));
        assert_eq!(g.check("https://other.example/planning.ics"), Err(Blocked::CalendarLink));
        assert_eq!(g.check_bytes(crate::calfeed::tests::LINK.as_bytes()), Err(Blocked::CalendarLink));
    }

    #[test]
    fn refuses_cookie_patterns() {
        let g = Guard::default();
        for s in ["Cookie: user=abc", "set-cookie: a=b", "Authorization: Bearer x", "user=abc", "token=abc", "autologin/123"] {
            assert_eq!(g.check(s), Err(Blocked::Cookie), "{s}");
        }
    }

    #[test]
    fn refuses_any_jwt_even_one_not_in_memory() {
        let g = Guard::default();
        assert_eq!(g.check(r#"{"x":"eyJhbGciOiJub25lIn0.eyJhIjoxfQ."}"#), Err(Blocked::Jwt));
        assert_eq!(g.check("eyJhbGciOiJIUzI1NiJ9.e30.sig"), Err(Blocked::Jwt));
    }

    #[test]
    fn refuses_local_paths() {
        let g = guard();
        for s in ["/home/alice", "voir /home/bob/projet", "file:///etc/passwd", r"C:\Users\alice\x", "C:/Users/alice", "~/Documents", "/tmp/x", "/Users/alice"] {
            assert_eq!(g.check(s), Err(Blocked::LocalPath), "{s}");
        }
    }

    #[test]
    fn lets_protocol_fields_and_ordinary_text_through() {
        let g = guard();
        // Keys, signatures and ids are base64url or hex: no marker can appear in them.
        let body = r#"{"challenge_id":"0123456789abcdef0123456789abcdef","pubkey":"q83vASNFZ4mrze8BI0VniavN7wEjRWeJq83vASNFZ4k","signature":"AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8gISIjJCUmJygpKissLS4vMDEyMzQ1Njc4OTo7PD0-Pw","device_name":"Poste de Alice"}"#;
        assert_eq!(g.check(body), Ok(()));
        for s in ["Kick-off Corewar", "Rendu my_printf vendredi", "Cookie Monster", "/v1/sync/agenda", "Réunion 14h-16h"] {
            assert_eq!(g.check(s), Ok(()), "{s}");
        }
        assert_eq!(g.check_bytes(&[0u8, 255, 17, 3]), Ok(()));
    }

    #[test]
    fn json_escapes_do_not_hide_anything() {
        let g = guard();
        assert_eq!(g.check_json(&serde_json::json!({ "t": "C:\\Users\\alice" })), Err(Blocked::LocalPath));
        let escaped: serde_json::Value = serde_json::from_str(r#"{"t":"\u002fhome\u002fbob"}"#).unwrap();
        assert_eq!(g.check_json(&escaped), Err(Blocked::LocalPath));
        assert_eq!(g.check_json(&serde_json::json!({ "/home/x": 1 })), Err(Blocked::LocalPath), "keys too");
        assert_eq!(g.check_json(&serde_json::json!({ "title": "ok", "n": [1, "deux"] })), Ok(()));
    }

    #[test]
    fn masks_one_field_instead_of_blocking_everything() {
        let g = guard();
        assert_eq!(g.mask("Rendu my_printf"), ("Rendu my_printf".to_string(), false));
        assert_eq!(g.mask("voir /home/alice/notes"), (MASKED.to_string(), true));
        assert_eq!(g.mask("clé sk0123456789abcdef0123456789abcdef"), (MASKED.to_string(), true));
    }

    #[test]
    fn debug_output_never_shows_a_secret() {
        let s = format!("{:?}", guard());
        assert!(!s.contains("FAKE") && !s.contains("alice"), "{s}");
    }
}
