//! API keys of AI providers (OpenRouter), and the calendar subscription links (`calfeed`):
//! a link is a credential too (whoever holds it reads the agenda).
//!
//! They live in their own file, `secrets.json` in the data folder, readable by the user only
//! (0600, in a 0700 folder), and never in the settings: those are sent to the window as they
//! are. A key never goes back to the window (only whether there is one and its last
//! characters), never on a command line and never in a log.
//!
//! When no key is saved, `OPENROUTER_API_KEY` from the environment is used.

use crate::error::Result;
use serde_json::{Map, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

static DIR: OnceLock<PathBuf> = OnceLock::new();
static LOCK: Mutex<()> = Mutex::new(());

pub const OPENROUTER: &str = "openrouter";

pub fn init(data_dir: &Path) {
    let _ = DIR.set(data_dir.to_path_buf());
}

pub fn file() -> Option<PathBuf> {
    DIR.get().map(|d| d.join("secrets.json"))
}

fn read_all(path: &Path) -> Map<String, Value> {
    std::fs::read_to_string(path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()).and_then(|v| v.as_object().cloned()).unwrap_or_default()
}

fn env_name(name: &str) -> Option<&'static str> {
    (name == OPENROUTER).then_some("OPENROUTER_API_KEY")
}

/// Where a key comes from.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Saved,
    Env,
}

pub fn get_with_source(name: &str) -> Option<(String, Source)> {
    let saved = file().map(|p| read_all(&p)).and_then(|m| m.get(name).and_then(Value::as_str).map(str::to_string)).filter(|k| !k.is_empty());
    saved.map(|k| (k, Source::Saved)).or_else(|| env_name(name).and_then(|e| std::env::var(e).ok()).map(|k| k.trim().to_string()).filter(|k| !k.is_empty()).map(|k| (k, Source::Env)))
}

pub fn get(name: &str) -> Option<String> {
    get_with_source(name).map(|(k, _)| k)
}

/// A value of another secrets file with the same rules (the cloud client's own file).
pub fn get_in(path: &Path, name: &str) -> Option<String> {
    read_all(path).get(name).and_then(Value::as_str).map(str::to_string).filter(|v| !v.is_empty())
}

/// Saves (`Some`) or removes (`None`) a key. The file is replaced in one step.
pub fn set(name: &str, value: Option<&str>) -> Result<()> {
    let path = file().ok_or_else(|| crate::error::AppError::new("not_ready", "TekBoard démarre encore"))?;
    set_in(&path, name, value)
}

pub fn set_in(path: &Path, name: &str, value: Option<&str>) -> Result<()> {
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut all = read_all(path);
    match value.map(str::trim).filter(|v| !v.is_empty()) {
        Some(v) => all.insert(name.to_string(), Value::String(v.to_string())),
        None => all.remove(name),
    };
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = crate::platform::private(std::fs::OpenOptions::new().write(true).create(true).truncate(true)).open(&tmp)?;
        f.write_all(Value::Object(all).to_string().as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)?;
    crate::platform::restrict_file(path)?;
    Ok(())
}

/// `sk-or-…a1b2`: enough to recognise a key, not to use it.
pub fn hint(key: &str) -> String {
    let tail: String = key.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
    if key.chars().count() <= 8 {
        "••••".into()
    } else {
        format!("••••{tail}")
    }
}

/// Removes every saved key and calendar link from `text` (error messages, logs, reports).
pub fn scrub(text: &str) -> String {
    let links: Vec<String> = crate::calfeed::ACCOUNTS.iter().filter_map(|a| get(&crate::calfeed::secret_key(a))).collect();
    scrub_with(text, get(OPENROUTER).as_deref(), &links)
}

/// `scrub` with the secrets given (testable without the data folder).
pub fn scrub_with(text: &str, key: Option<&str>, links: &[String]) -> String {
    let mut out = text.to_string();
    if let Some(k) = key.filter(|k| k.len() >= 8) {
        out = out.replace(k, "<clé masquée>");
    }
    for link in links {
        out = crate::calfeed::scrub_link(&out, link);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_saved_private_and_removable() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("secrets.json");
        set_in(&p, OPENROUTER, Some("  sk-or-v1-abcdef123456  ")).unwrap();
        if cfg!(unix) {
            assert_eq!(crate::platform::mode_of(&std::fs::metadata(&p).unwrap()), Some(0o600));
        }
        assert_eq!(read_all(&p)[OPENROUTER], "sk-or-v1-abcdef123456");
        set_in(&p, "other", Some("x")).unwrap();
        set_in(&p, OPENROUTER, None).unwrap();
        let all = read_all(&p);
        assert!(!all.contains_key(OPENROUTER) && all.contains_key("other"));
    }

    #[test]
    fn scrubbing_hides_keys_and_calendar_links() {
        let link = crate::calfeed::tests::LINK.to_string();
        let text = format!("key sk-or-v1-abcdef123456 failed; GET {link}: refused; token FAKE0token0for0tests0only42");
        let clean = scrub_with(&text, Some("sk-or-v1-abcdef123456"), &[link]);
        assert!(!clean.contains("abcdef123456") && !clean.contains("FAKE0token"), "{clean}");
        assert!(clean.contains("<clé masquée>") && clean.contains("<lien masqué>"));
        // Saved in `secrets.json`, a link is found and scrubbed like a key.
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("secrets.json");
        set_in(&p, &crate::calfeed::secret_key("student"), Some(crate::calfeed::tests::LINK)).unwrap();
        assert_eq!(read_all(&p)[&crate::calfeed::secret_key("student")], crate::calfeed::tests::LINK);
    }

    #[test]
    fn hints_show_only_the_end() {
        assert_eq!(hint("sk-or-v1-abcdef123456"), "••••3456");
        assert_eq!(hint("short"), "••••");
    }
}
