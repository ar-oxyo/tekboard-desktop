//! TekShare through the server (Lot 4, section 4).
//!
//! **Sending**: the same checks as on the LAN (`share::build`, `blockers`, the school warning),
//! the egress guard on the manifest, a zip of 25 Mio at most, a share on the server
//! (`POST /v1/shares`), then the zip is sealed chunk by chunk (STREAM-BE32, key FK) and uploaded
//! (`PUT .../chunks/n`), asking the server which chunks it has so that an interrupted upload
//! resumes where it stopped (`ShareUpload::resume` refuses other bytes than the first ones: a
//! nonce is never used for two plaintexts). Then `ready`, then the E2E message `share` carries
//! the file key.
//!
//! **Receiving**: the message makes a card with Accept and Decline. Accepting downloads the chunks
//! in order (`ShareDownload`: each chunk opens only at its place), checks the SHA-256
//! (`finish`), and hands the zip to `share::receive_external`, which puts it in the quarantine
//! with `open_bundle`. Nothing is executed; the LAN screen takes it from there. Then the E2E
//! message `share_ack`, then `DELETE` of the share.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::json;

use super::client::{status_error, Body};
use super::devlog::hex;
use super::mailbox::{chat_message, emit_message, set_share_status, share_rec, ShareRec};
use super::seal::{self, Envelope, Kind, Manifest, ShareDownload, ShareKey, ShareUpload};
use super::service::{now, Cloud};
use super::social::{contact_get, ident_ok, now_ms, Social};
use crate::commands::AppState;
use crate::connect::share::{self, Resource, Transfer};
use crate::error::{AppError, Result};

/// What the background work needs from the app: the database and the cache folder.
#[derive(Clone)]
pub struct ShareEnv {
    pub db: Arc<Mutex<Connection>>,
    pub dir: std::path::PathBuf,
}

impl ShareEnv {
    pub fn of(state: &AppState) -> Self {
        ShareEnv { db: state.db.clone(), dir: share::external_dir(state) }
    }
    fn conn(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.db.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub fn conn_for_test(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.conn()
    }
}

static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

struct Running(String);

impl Running {
    fn start(id: &str) -> Option<Running> {
        let mut g = RUNNING.lock().unwrap_or_else(|e| e.into_inner());
        g.get_or_insert_with(HashSet::new).insert(id.to_string()).then(|| Running(id.to_string()))
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        if let Some(s) = RUNNING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
            s.remove(&self.0);
        }
    }
}

fn clean(s: &str, max: usize) -> String {
    s.chars().filter(|c| !c.is_control() || *c == '\n' || *c == '\t').take(max).collect()
}

fn manifest_of(b: &share::Built) -> Manifest {
    Manifest {
        kind: b.manifest.kind.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_').take(32).collect::<String>(),
        title: clean(&b.manifest.title, 120).replace(['\n', '\t'], " "),
        preview: clean(&share::preview_of(b), 280),
        files: b.manifest.files.iter().map(|f| clean(f, 200).replace(['\n', '\t'], " ")).filter(|f| !f.is_empty()).take(seal::MANIFEST_FILES_MAX).collect(),
    }
}

fn transfer_row(id: &str, direction: &str, account: &str, nick: &str, m: &Manifest, size: u64, sha: &str, status: &str) -> Transfer {
    Transfer {
        id: id.to_string(),
        direction: direction.into(),
        peer: format!("cloud:{account}"),
        peer_nick: nick.to_string(),
        kind: m.kind.clone(),
        title: m.title.clone(),
        size,
        sha256: sha.to_string(),
        status: status.into(),
        detail: None,
        progress: 0,
        preview: m.preview.clone(),
        files: m.files.clone(),
        school: None,
        created_at: now(),
        updated_at: now(),
    }
}

impl Cloud {
    pub(super) fn upload_path(&self, id: &str) -> std::path::PathBuf {
        self.store.dir().join("uploads").join(format!("{id}.zip"))
    }

    /// Offers a resource to a friend through the server. The checks run here, in the order of
    /// the LAN; the upload then goes on in the background (and resumes after a restart).
    pub fn share_send(&self, state: &AppState, account: &str, resource: &Resource, confirmed_school: bool) -> Result<Transfer> {
        self.ensure_enabled()?;
        ident_ok(account)?;
        let social = self.social()?;
        let c = contact_get(&social.conn, account)?.ok_or_else(|| AppError::new("cloud_not_found", "Cet ami est inconnu."))?;
        if c.key_changed {
            return Err(super::social::key_changed_error());
        }
        let b = share::build(state, resource)?;
        let blocked = share::blockers(&b);
        if !blocked.is_empty() {
            return Err(AppError::new("blocked", blocked.join("\n")));
        }
        if b.school.is_some() && !confirmed_school {
            return Err(AppError::new("school_confirm", "Ce contenu vient d'un projet de l'école : confirme que ce partage respecte les règles pédagogiques."));
        }
        let manifest = manifest_of(&b);
        self.guard.check_json(&json!({ "title": manifest.title, "preview": manifest.preview, "files": manifest.files })).map_err(|e| AppError::new("cloud_blocked", e.to_string()))?;
        let zip = share::pack(&b)?;
        let env = ShareEnv::of(state);
        let t = self.share_send_bytes(&env, &social, account, &c.name, manifest, zip)?;
        self.upload_soon(&env, &t.id);
        Ok(t)
    }

    /// Registers the upload of a zip already built (the server's share, the key, the files, the
    /// card); `upload_soon` or `share_upload` then moves the chunks.
    pub fn share_send_bytes(&self, env: &ShareEnv, social: &Social, account: &str, nick: &str, manifest: Manifest, zip: Vec<u8>) -> Result<Transfer> {
        if zip.len() as u64 > seal::SHARE_MAX {
            return Err(AppError::new("too_big", "Trop gros pour un partage à distance (25 Mio au plus)."));
        }
        let a = self.call("POST", "/v1/shares", Some(json!({ "to": account, "size": zip.len(), "chunks": seal::share_chunks(zip.len() as u64) })))?;
        match a.status {
            200..=299 => {}
            413 => return Err(AppError::new("too_big", "Le serveur refuse ce partage : trop gros, ou trop de partages en cours.")),
            507 => return Err(AppError::new("server_full", "Le serveur n'a plus de place pour les partages : réessaie plus tard.")),
            _ => return Err(status_error(&a)),
        }
        #[derive(serde::Deserialize)]
        struct Created {
            share_id: String,
        }
        let share_id = a.json::<Created>()?.share_id;
        let msg_id = super::crypto::random::<16>()?;
        let id = hex(&msg_id);
        // The zip stays on disk (0600) so that the upload can resume with the same key.
        let path = self.upload_path(&id);
        std::fs::create_dir_all(path.parent().unwrap_or(std::path::Path::new(".")))?;
        {
            use std::io::Write;
            let mut f = crate::platform::private(std::fs::OpenOptions::new().write(true).create(true).truncate(true)).open(&path)?;
            f.write_all(&zip)?;
            f.sync_all()?;
        }
        let up = ShareUpload::new(&share_id, zip)?;
        let sha = hex(up.sha256());
        social.conn.execute(
            "INSERT INTO uploads(transfer_id, account, share_id, size, sha, fk, nonce, manifest, created_at, state) VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 'uploading')",
            params![id, account, share_id, up.size() as i64, sha, &up.key().fk()[..], &up.key().nonce_prefix()[..], serde_json::to_string(&manifest)?, now()],
        )?;
        let card = ShareRec { transfer_id: id.clone(), share_id, title: manifest.title.clone(), size: up.size(), status: "sending".into(), offer: None };
        let sent_at = now_ms();
        social.conn.execute(
            "INSERT INTO messages(id, account, mine, kind, sent_at, seq, state, unread, share, created_at) VALUES(?1, ?2, 1, 'share', ?3, ?4, 'queued', 0, ?5, ?6)",
            params![id, account, sent_at, social.next_seq() as i64, serde_json::to_string(&card)?, now()],
        )?;
        let t = transfer_row(&id, "out", account, nick, &manifest, up.size(), &sha, "sending");
        share::external_insert(&env.conn(), &t)?;
        emit_message(&social.conn, account, &id);
        Ok(t)
    }

    pub fn upload_soon(&self, env: &ShareEnv, id: &str) {
        let (me, env, id) = (self.clone(), env.clone(), id.to_string());
        std::thread::spawn(move || {
            let _ = me.share_upload(&env, &id);
        });
    }

    /// Resumes the uploads that were interrupted (after a restart or a lost connection).
    pub fn resume_uploads(&self, env: &ShareEnv) {
        let Ok(social) = self.social() else { return };
        let ids: Vec<String> = social
            .conn
            .prepare("SELECT transfer_id FROM uploads WHERE state = 'uploading' ORDER BY created_at")
            .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect::<std::result::Result<_, _>>())
            .unwrap_or_default();
        for id in ids {
            self.upload_soon(env, &id);
        }
    }

    /// Uploads what the server does not have yet, tells it the share is ready, then sends the
    /// `share` message. Blocking; one run per share at a time.
    pub fn share_upload(&self, env: &ShareEnv, id: &str) -> Result<()> {
        let Some(_run) = Running::start(id) else { return Ok(()) };
        let social = self.social()?;
        let row: Option<(String, String, i64, String, Vec<u8>, Vec<u8>, String, String)> = social
            .conn
            .query_row("SELECT account, share_id, size, sha, fk, nonce, manifest, state FROM uploads WHERE transfer_id = ?1", [id], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?, r.get(7)?))
            })
            .optional()?;
        let Some((account, share_id, _size, sha, fk, nonce, manifest, state)) = row else { return Ok(()) };
        if state != "uploading" {
            return Ok(());
        }
        let fail = |e: AppError| {
            let (status, keep) = if e.code() == "cloud_network" { ("sending", true) } else { ("failed", false) };
            if !keep {
                let _ = social.conn.execute("UPDATE uploads SET state = 'failed' WHERE transfer_id = ?1", [id]);
                let _ = social.conn.execute("UPDATE messages SET state = 'failed' WHERE id = ?1", [id]);
                let _ = set_share_status(&social.conn, id, "failed", false);
                share::external_status(&env.conn(), id, status, Some(e.to_string()));
            }
            e
        };
        let go = || -> Result<()> {
            let data = std::fs::read(self.upload_path(id))?;
            let fk: [u8; 32] = fk.as_slice().try_into().map_err(|_| AppError::new("share_invalid", "Clé de partage illisible."))?;
            let nonce: [u8; 7] = nonce.as_slice().try_into().map_err(|_| AppError::new("share_invalid", "Clé de partage illisible."))?;
            let sha_bytes: [u8; 32] = super::service::hex_decode(&sha).and_then(|v| v.try_into().ok()).ok_or_else(|| AppError::new("share_invalid", "Partage illisible."))?;
            let up = ShareUpload::resume(&share_id, data, ShareKey::from_parts(&fk, &nonce), &sha_bytes)?;
            // What the server already has (a restart, a connection that dropped).
            #[derive(serde::Deserialize)]
            struct S {
                share_id: String,
                #[serde(default)]
                present: Vec<u32>,
            }
            #[derive(serde::Deserialize)]
            struct L {
                #[serde(default)]
                out: Vec<S>,
            }
            let list: L = {
                let a = self.call("GET", "/v1/shares", None)?;
                if !(200..300).contains(&a.status) {
                    return Err(status_error(&a));
                }
                a.json()?
            };
            let present: HashSet<u32> = list.out.iter().find(|s| s.share_id == share_id).map(|s| s.present.iter().copied().collect()).ok_or_else(|| AppError::new("cloud_gone", "Le serveur a supprimé ce partage."))?;
            for n in 0..up.chunks() {
                if !present.contains(&n) {
                    let sealed = up.chunk(n)?;
                    self.put_chunk(&share_id, n, &sealed)?;
                }
                let done = ((n as u64 + 1) * seal::SHARE_CHUNK as u64).min(up.size());
                share::external_progress(&env.conn(), id, done);
            }
            self.call_ok("POST", &format!("/v1/shares/{share_id}/ready"), Some(json!({})))?;
            // Now the friend can be told: the message carries the key.
            let m: Manifest = serde_json::from_str(&manifest)?;
            let msg_id = super::devlog::unhex16(id).ok_or_else(|| AppError::new("share_invalid", "Partage illisible."))?;
            let env_msg = Envelope::new(Kind::Share(up.offer(m)), &account, now_ms(), social.next_seq());
            env_msg.validate()?;
            self.guard.check_json(&serde_json::to_value(&env_msg)?).map_err(|b| AppError::new("cloud_blocked", b.to_string()))?;
            social.conn.execute("INSERT OR IGNORE INTO outbox(msg_id, account, env, created_at) VALUES(?1, ?2, ?3, ?4)", params![id, account, serde_json::to_string(&env_msg)?, now()])?;
            let _ = msg_id;
            social.conn.execute("UPDATE uploads SET state = 'ready' WHERE transfer_id = ?1", [id])?;
            share::external_status(&env.conn(), id, "sent", None);
            set_share_status(&social.conn, id, "sent", false)?;
            Ok(())
        };
        go().map_err(fail)?;
        let _ = self.flush_outbox();
        Ok(())
    }

    /// One chunk, tried again while the server's rate limit says wait.
    fn put_chunk(&self, share_id: &str, n: u32, sealed: &[u8]) -> Result<()> {
        for _ in 0..30 {
            let a = self.with_session(|c| {
                let a = c.send("PUT", &format!("/v1/shares/{share_id}/chunks/{n}"), Body::Octets(sealed))?;
                if a.status == 401 {
                    return Err(status_error(&a));
                }
                Ok(a)
            })?;
            match a.status {
                200..=299 => return Ok(()),
                429 => std::thread::sleep(std::time::Duration::from_secs(2)),
                _ => return Err(status_error(&a)),
            }
        }
        Err(AppError::new("cloud_rate_limited", "Le serveur ralentit l'envoi : réessaie dans une minute."))
    }

    /// Accept or decline a received share. Accepting returns at once (`receiving`); the download
    /// goes on in the background and the card turns `received` (in quarantine) or `failed`.
    pub fn share_answer(&self, env: &ShareEnv, transfer_id: &str, accept: bool) -> Result<Transfer> {
        self.ensure_enabled()?;
        let social = self.social()?;
        let (account, rec) = share_rec(&social.conn, transfer_id)?.ok_or_else(|| AppError::new("not_found", "Transfert inconnu"))?;
        let offer = rec.offer.clone().ok_or_else(|| AppError::new("invalid", "Ce transfert n'attend pas de réponse"))?;
        let nick = contact_get(&social.conn, &account)?.map(|c| c.name).unwrap_or_default();
        let m = offer.manifest.clone();
        // The transfer row is made when the card is first answered (a LAN screen never shows an offer it cannot answer).
        let t = transfer_row(transfer_id, "in", &account, &nick, &m, offer.size, &offer.zip_sha256, "offered");
        share::external_insert(&env.conn(), &t)?;
        let current = share::get(&env.conn(), transfer_id)?.ok_or_else(|| AppError::new("not_found", "Transfert inconnu"))?;
        if current.status != "offered" {
            return Err(AppError::new("invalid", "Ce transfert n'attend pas de réponse"));
        }
        if !accept {
            share::external_status(&env.conn(), transfer_id, "declined", None);
            set_share_status(&social.conn, transfer_id, "declined", true)?;
            let _ = self.call("DELETE", &format!("/v1/shares/{}", offer.share_id), None);
        } else {
            share::external_status(&env.conn(), transfer_id, "receiving", None);
            set_share_status(&social.conn, transfer_id, "receiving", false)?;
            let (me, env2, id) = (self.clone(), env.clone(), transfer_id.to_string());
            std::thread::spawn(move || {
                let _ = me.share_download(&env2, &id);
            });
        }
        share::get(&env.conn(), transfer_id)?.ok_or_else(|| AppError::new("not_found", "Transfert inconnu"))
    }

    /// Downloads, opens, checks and quarantines an accepted share. Blocking.
    pub fn share_download(&self, env: &ShareEnv, id: &str) -> Result<()> {
        let Some(_run) = Running::start(id) else { return Ok(()) };
        let social = self.social()?;
        let (account, rec) = share_rec(&social.conn, id)?.ok_or_else(|| AppError::new("not_found", "Transfert inconnu"))?;
        let offer = rec.offer.ok_or_else(|| AppError::new("invalid", "Partage déjà reçu."))?;
        let result = (|| -> Result<Transfer> {
            let mut dl = ShareDownload::new(&offer)?;
            let mut bundle = Vec::with_capacity(offer.size as usize);
            for n in 0..offer.chunks {
                let a = self.call("GET", &format!("/v1/shares/{}/chunks/{n}", offer.share_id), None)?;
                if a.status != 200 {
                    return Err(status_error(&a));
                }
                bundle.extend_from_slice(&dl.open_next(&a.bytes)?);
                share::external_progress(&env.conn(), id, bundle.len() as u64);
            }
            dl.finish()?;
            share::receive_external_in(&env.conn(), &env.dir, id, &bundle)
        })();
        match result {
            Ok(t) => {
                set_share_status(&social.conn, id, "received", true)?;
                // The sender is told, then the server forgets the share.
                let msg_id = super::crypto::random::<16>()?;
                let ack = Envelope::new(Kind::ShareAck { share_id: offer.share_id.clone() }, &account, now_ms(), social.next_seq());
                if ack.validate().is_ok() {
                    social.conn.execute("INSERT OR IGNORE INTO outbox(msg_id, account, env, created_at) VALUES(?1, ?2, ?3, ?4)", params![hex(&msg_id), account, serde_json::to_string(&ack)?, now()])?;
                }
                let _ = self.flush_outbox();
                let _ = self.call("DELETE", &format!("/v1/shares/{}", offer.share_id), None);
                let _ = t;
                Ok(())
            }
            Err(e) => {
                if e.code() == "cloud_network" {
                    // Nothing was wrong with the file: the card goes back to « Te propose ce fichier ».
                    share::external_status(&env.conn(), id, "offered", Some("Connexion perdue : réessaie.".into()));
                    let _ = set_share_status(&social.conn, id, "offered", false);
                } else if share::get(&env.conn(), id)?.is_some_and(|t| t.status != "failed") {
                    share::external_status(&env.conn(), id, "failed", Some(e.to_string()));
                    let _ = set_share_status(&social.conn, id, "failed", true);
                } else {
                    let _ = set_share_status(&social.conn, id, "failed", true);
                }
                let _ = chat_message(&social.conn, id);
                Err(e)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cloud::testkit::{fake_server, signed_in_cloud};
    use std::sync::atomic::{AtomicBool, Ordering};

    fn env(tmp: &std::path::Path) -> ShareEnv {
        ShareEnv { db: Arc::new(Mutex::new(crate::db::open_in_memory().unwrap())), dir: tmp.join("tekshare") }
    }

    fn manifest() -> Manifest {
        Manifest { kind: "file".into(), title: "plan.txt".into(), preview: "plan".into(), files: vec!["plan.txt".into()] }
    }

    /// 1 Mio + 10 bytes: two chunks. The connection drops in the middle of chunk 1; the next run
    /// asks the server what it has and sends chunk 1 only, then says `ready`; the key never changes.
    #[test]
    fn an_interrupted_upload_resumes_with_the_chunks_the_server_lacks() {
        let tmp = tempfile::tempdir().unwrap();
        let drop_chunk_1 = Arc::new(AtomicBool::new(true));
        let stored = Arc::new(Mutex::new(Vec::<(u32, Vec<u8>)>::new()));
        let ready = Arc::new(AtomicBool::new(false));
        let (d, st, rd) = (drop_chunk_1.clone(), stored.clone(), ready.clone());
        let (origin, seen) = fake_server(Arc::new(move |m, p, body| match (m, p) {
            ("POST", "/v1/shares") => (201, r#"{"share_id":"sh1","expires_at":9999999999}"#.into()),
            ("GET", "/v1/shares") => {
                let present: Vec<u32> = st.lock().unwrap().iter().map(|c| c.0).collect();
                (200, format!(r#"{{"out":[{{"share_id":"sh1","account_id":"bob","size":1048586,"chunks":2,"state":"uploading","present":{present:?},"created_at":1,"expires_at":9999999999}}],"in":[]}}"#))
            }
            ("PUT", p) if p.starts_with("/v1/shares/sh1/chunks/") => {
                let n: u32 = p.rsplit('/').next().unwrap().parse().unwrap();
                if n == 1 && d.swap(false, Ordering::SeqCst) {
                    return (0, String::new());
                }
                st.lock().unwrap().push((n, body.to_vec()));
                (204, String::new())
            }
            ("POST", "/v1/shares/sh1/ready") => {
                rd.store(true, Ordering::SeqCst);
                (204, String::new())
            }
            _ => (404, r#"{"error":"not_found"}"#.into()),
        }));
        let cloud = signed_in_cloud(tmp.path(), &origin);
        let social = cloud.social().unwrap();
        social.conn.execute("INSERT INTO contacts(account, fp, name, created_at) VALUES('bob', ?1, 'Bob', 1)", [hex(&[3u8; 32])]).unwrap();
        let env = env(tmp.path());
        let zip: Vec<u8> = (0..(1 << 20) + 10).map(|i| (i % 251) as u8).collect();
        let t = cloud.share_send_bytes(&env, &social, "bob", "Bob", manifest(), zip).unwrap();
        assert_eq!((t.status.as_str(), t.peer.as_str(), t.direction.as_str()), ("sending", "cloud:bob", "out"));
        // First run: chunk 0 goes, chunk 1 is cut.
        let e = cloud.share_upload(&env, &t.id).unwrap_err();
        assert_eq!(e.code(), "cloud_network");
        assert_eq!(stored.lock().unwrap().iter().map(|c| c.0).collect::<Vec<_>>(), vec![0]);
        assert!(!ready.load(Ordering::SeqCst), "not ready with a chunk missing");
        let state: String = social.conn.query_row("SELECT state FROM uploads", [], |r| r.get(0)).unwrap();
        assert_eq!(state, "uploading", "a lost connection keeps the upload alive");
        // Second run, as after a restart (another service over the same folder).
        let again = signed_in_cloud(tmp.path(), &origin);
        again.share_upload(&env, &t.id).unwrap();
        assert_eq!(stored.lock().unwrap().iter().map(|c| c.0).collect::<Vec<_>>(), vec![0, 1], "chunk 0 was not sent again");
        assert!(ready.load(Ordering::SeqCst));
        let puts = seen.lock().unwrap().iter().filter(|l| l.starts_with("PUT /v1/shares")).count();
        assert_eq!(puts, 3, "chunk 0, chunk 1 (cut), chunk 1 again");
        // The `share` message waits in the outbox under the transfer's own id, once.
        let (id, n): (String, i64) = social.conn.query_row("SELECT msg_id, COUNT(*) FROM outbox", [], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((id.as_str(), n), (t.id.as_str(), 1));
        assert_eq!(share::get(&env.conn(), &t.id).unwrap().unwrap().status, "sent");
        let state: String = social.conn.query_row("SELECT state FROM uploads", [], |r| r.get(0)).unwrap();
        assert_eq!(state, "ready");
    }

    #[test]
    fn a_share_over_25_mio_or_to_a_friend_whose_key_changed_does_not_start() {
        let tmp = tempfile::tempdir().unwrap();
        let cloud = signed_in_cloud(tmp.path(), "http://127.0.0.1:9");
        let social = cloud.social().unwrap();
        social.conn.execute("INSERT INTO contacts(account, fp, served_fp, key_changed, name, created_at) VALUES('bob', ?1, ?2, 1, 'Bob', 1)", params![hex(&[3u8; 32]), hex(&[4u8; 32])]).unwrap();
        let env = env(tmp.path());
        let big = vec![0u8; seal::SHARE_MAX as usize + 1];
        assert_eq!(cloud.share_send_bytes(&env, &social, "bob", "Bob", manifest(), big).unwrap_err().code(), "too_big");
        social.conn.execute("DELETE FROM contacts", []).unwrap();
        assert_eq!(cloud.share_answer(&env, &"ab".repeat(16), true).unwrap_err().code(), "not_found");
    }
}
