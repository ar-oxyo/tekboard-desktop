//! End-to-end test against a real `server/` binary on 127.0.0.1 (never a remote host).
//! Ignored by default; run with:
//!   TEKCONNECT_E2E=http://127.0.0.1:<port> TEKCONNECT_E2E_DB=<server db file> \
//!   cargo test --features cloud --lib cloud::e2e -- --ignored --nocapture
//! The server must have `TEKCONNECT_PUBLIC_URL` set to the same origin.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

use super::crypto::{self, Ephemeral};
use super::devlog;
use super::dto::{self, Masker};
use super::guard::Guard;
use super::service::Cloud;
use super::store::Store;
use crate::planner::Task;

const MY: &str = "eyJhbGciOiJIUzI1NiJ9.eyJsb2dpbiI6ImZha2UudGVzdEBleGFtcGxlLnRlc3QifQ.FAKEsignatureFORe2eONLY0123456";
const TITLE: &str = "Finir le parser du Corewar";

fn guard() -> Guard {
    Guard::new(&[MY.to_string()], &[crate::calfeed::tests::LINK.to_string()], Some("/home/alice"))
}

/// The desktop's tasks, with secrets planted where the DTO must not look.
fn tasks_json(_cat: &'static str, m: &mut Masker) -> crate::error::Result<Vec<u8>> {
    let list = vec![
        Task { id: 1, title: TITLE.into(), notes: format!("token={MY} {}", crate::calfeed::tests::LINK), project: Some("/home/alice/delivery/corewar".into()), kind: "task".into(), priority: 2, created_at: 1, ..Default::default() },
        Task { id: 2, title: "voir /home/alice/notes.txt".into(), kind: "task".into(), created_at: 1, ..Default::default() },
    ];
    Ok(serde_json::to_vec(&dto::tasks(&list, chrono::Utc::now().timestamp(), m))?)
}

fn http(method: &str, url: &str, token: Option<&str>, body: Option<Value>) -> (u16, Vec<u8>) {
    let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).max_redirects(0).build().into();
    let mut b = ureq::http::Request::builder().method(method).uri(url);
    if let Some(t) = token {
        b = b.header("Authorization", format!("Bearer {t}"));
    }
    let bytes = match body {
        Some(v) => {
            b = b.header("Content-Type", "application/json");
            v.to_string().into_bytes()
        }
        None => Vec::new(),
    };
    let mut r = agent.run(b.body(bytes).unwrap()).unwrap();
    (r.status().as_u16(), r.body_mut().read_to_vec().unwrap())
}

fn server_db(path: &str) -> Vec<u8> {
    // Every byte of the database and its WAL: what the host could read.
    let mut all = std::fs::read(path).unwrap_or_default();
    all.extend(std::fs::read(format!("{path}-wal")).unwrap_or_default());
    all
}

fn contains(hay: &[u8], needle: &str) -> bool {
    hay.windows(needle.len()).any(|w| w == needle.as_bytes())
}

/// Pairs a phone the way the PWA does it; returns its receiving key, token, device and K.
fn pair_phone(server: &str, desk: &Cloud, name: &str, account_fp: &[u8; 32]) -> (Ephemeral, String, crate::cloud::store::KnownDevice, crypto::DataKey) {
    let (phone, claimed, dev, k) = pair_phone_with(server, desk, name, account_fp, None);
    (phone, claimed["token"].as_str().unwrap().to_string(), dev, k)
}

/// The same, with a proof key offered (a persistent session); returns the claim answer.
fn pair_phone_with(
    server: &str,
    desk: &Cloud,
    name: &str,
    account_fp: &[u8; 32],
    proof: Option<&p256::ecdsa::SigningKey>,
) -> (Ephemeral, Value, crate::cloud::store::KnownDevice, crypto::DataKey) {
    let start = desk.pair_start("mobile").unwrap();
    let frag = start.link.split_once('#').unwrap().1.to_string();
    let parts: Vec<&str> = frag.split('.').collect();
    let desktop_pub = URL_SAFE_NO_PAD.decode(parts[1]).unwrap();
    let secret = URL_SAFE_NO_PAD.decode(parts[2]).unwrap();
    let phone = Ephemeral::generate().unwrap();
    let mac = crypto::offer_mac(&secret, &crypto::offer_message(&start.pair_id, &phone.public(), None));
    let (st, offer) = http(
        "POST",
        &format!("{server}/v1/pair/{}/offer", start.pair_id),
        None,
        Some({
            let mut b = json!({ "phone_pubkey": URL_SAFE_NO_PAD.encode(phone.public()), "mac": URL_SAFE_NO_PAD.encode(mac) });
            if let Some(p) = proof {
                let raw = p.verifying_key().to_encoded_point(false);
                b["proof_pubkey"] = json!(URL_SAFE_NO_PAD.encode(raw.as_bytes()));
            }
            b
        }),
    );
    assert_eq!(st, 200);
    let claim = serde_json::from_slice::<Value>(&offer).unwrap()["claim"].as_str().unwrap().to_string();
    let poll = desk.pair_poll(&start.pair_id).unwrap();
    assert_eq!(poll.code.as_deref(), Some(crypto::pairing_code(&desktop_pub, &phone.public()).as_str()), "same code on both screens");
    let dev = desk.pair_confirm(&start.pair_id, name).unwrap();
    let (st, claimed) = http("POST", &format!("{server}/v1/pair/{}/claim", start.pair_id), None, Some(json!({ "claim": claim })));
    assert_eq!(st, 200);
    let claimed: Value = serde_json::from_slice(&claimed).unwrap();
    let w = phone.wrap_key_as_peer(&start.pair_id, &desktop_pub).unwrap();
    let (_, k, meta) = crypto::open_pair_envelope(&w, &URL_SAFE_NO_PAD.decode(claimed["wrapped_key"].as_str().unwrap()).unwrap()).unwrap();
    assert_eq!(&meta.account_fp, account_fp, "the account fingerprint travels in the envelope");
    (phone, claimed, dev, k)
}

/// A refresh signed by `key` for `token`, as the PWA sends it; (status, answer).
fn refresh(server: &str, origin: &str, key: &p256::ecdsa::SigningKey, token: &str) -> (u16, Value) {
    let ts = chrono::Utc::now().timestamp() as u64;
    let nonce = crypto::random::<16>().unwrap();
    let msg = crypto::refresh_message(origin, token, ts, &nonce);
    let sig: p256::ecdsa::Signature = p256::ecdsa::signature::Signer::sign(key, &msg);
    let body = json!({ "refresh_token": token, "ts": ts, "nonce": URL_SAFE_NO_PAD.encode(nonce), "signature": URL_SAFE_NO_PAD.encode(sig.to_bytes()) });
    let (st, bytes) = http("POST", &format!("{server}/v1/session/refresh"), None, Some(body));
    (st, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

fn proof_key() -> p256::ecdsa::SigningKey {
    p256::ecdsa::SigningKey::from_slice(&crypto::random::<32>().unwrap()).unwrap()
}

/// Lot 3b: a phone keeps its session without pairing again (refresh bound to its key,
/// rotation), a reused refresh token ends it, a revocation stops it at once; and the
/// connection test sees the server.
#[test]
#[ignore]
fn persistent_phone_session_and_server_check_against_a_local_server() {
    let Ok(server) = std::env::var("TEKCONNECT_E2E") else { return };
    assert!(server.starts_with("http://127.0.0.1:"), "local server only");
    let db = std::env::var("TEKCONNECT_E2E_DB").expect("TEKCONNECT_E2E_DB");

    // 0. The connection test, without an account.
    let check = super::client::check_server(&server, guard()).unwrap();
    assert_eq!(check.kind, "ok");
    assert!(check.version.is_some() && check.latency_ms.is_some());
    println!("0. test de connexion : {:?}", check);

    let tmp = tempfile::tempdir().unwrap();
    let a = Cloud::new(Store::new(&tmp.path().join("a")), guard());
    a.create_account(&server, "Alice", "Poste A").unwrap();
    a.set_category("tasks", true, false).unwrap();
    a.sync(None, &tasks_json).unwrap();
    let account_fp: [u8; 32] = crypto::sha256(&a.store.device_key().unwrap().verifying_key().to_bytes());
    assert_eq!(a.phone_idle(None).unwrap(), 90, "90 days by default");

    // 1. Pairing with a proof key: a short access token and a refresh token.
    let key = proof_key();
    let (_phone, claimed, dev, _k) = pair_phone_with(&server, &a, "Téléphone", &account_fp, Some(&key));
    let origin = claimed["origin"].as_str().unwrap().to_string();
    assert_eq!(origin, server);
    let access = claimed["token"].as_str().unwrap().to_string();
    let r1 = claimed["refresh_token"].as_str().expect("a refresh token").to_string();
    let ttl = claimed["expires_at"].as_i64().unwrap() - chrono::Utc::now().timestamp();
    assert!((800..=900).contains(&ttl), "a 15-minute access token ({ttl} s)");
    assert_eq!(http("GET", &format!("{server}/v1/sync"), Some(&access), None).0, 200);
    let devices = a.devices().unwrap();
    let d = devices.iter().find(|d| d.id == dev.id).unwrap();
    assert!(d.persistent && d.session_until.is_some());
    println!("1. téléphone associé avec sa clé de preuve : accès de {ttl} s, session persistante");

    // 2. Refresh and rotation; a stranger's key or no proof gets nothing.
    let (st, _) = refresh(&server, &origin, &proof_key(), &r1);
    assert_eq!(st, 401, "the key of another phone");
    let (st, v2) = refresh(&server, &origin, &key, &r1);
    assert_eq!(st, 200, "{v2}");
    let r2 = v2["refresh_token"].as_str().unwrap().to_string();
    assert_ne!(r2, r1);
    assert_eq!(http("GET", &format!("{server}/v1/sync"), Some(v2["access_token"].as_str().unwrap()), None).0, 200);
    let (st, v3) = refresh(&server, &origin, &key, &r2);
    assert_eq!(st, 200);
    let r3 = v3["refresh_token"].as_str().unwrap().to_string();
    let disk = server_db(&db);
    for t in [&r1, &r2, &r3, &access] {
        assert!(!contains(&disk, t), "a token in clear in the server's database");
    }
    println!("2. deux renouvellements, jeton tourné à chaque fois, clé étrangère refusée, aucun jeton en clair en base");

    // 3. Reuse of R1 (spent two rotations ago): the whole family ends, the account is told.
    let (st, e) = refresh(&server, &origin, &key, &r1);
    assert_eq!((st, e["error"].as_str()), (401, Some("reauth_required")));
    let (st, _) = refresh(&server, &origin, &key, &r3);
    assert_eq!(st, 401, "the live token went with the family");
    assert_eq!(http("GET", &format!("{server}/v1/sync"), Some(v3["access_token"].as_str().unwrap()), None).0, 401);
    let token = a.store.token().unwrap();
    let (_, n) = http("GET", &format!("{server}/v1/notifications"), Some(&token), None);
    assert!(contains(&n, "device_reuse"), "the account is told");
    println!("3. réutilisation de R1 : famille révoquée, accès coupé, notification device_reuse");

    // 4. Another phone; the account chooses 30 days; revoking it stops it at once.
    let key2 = proof_key();
    let (_p2, c2, dev2, _) = pair_phone_with(&server, &a, "Téléphone 2", &account_fp, Some(&key2));
    assert_eq!(a.phone_idle(Some(30)).unwrap(), 30);
    assert_eq!(a.phone_idle(Some(45)).unwrap_err().code(), "invalid_idle_days");
    let (st, v) = refresh(&server, &origin, &key2, c2["refresh_token"].as_str().unwrap());
    assert_eq!(st, 200);
    assert_eq!(v["idle_days"], 30);
    a.revoke(&dev2.id, &tasks_json).unwrap();
    assert_eq!(http("GET", &format!("{server}/v1/sync"), Some(v["access_token"].as_str().unwrap()), None).0, 401);
    let (st, e) = refresh(&server, &origin, &key2, v["refresh_token"].as_str().unwrap());
    assert_eq!((st, e["error"].as_str()), (403, Some("device_revoked")));
    println!("4. inactivité réglée à 30 jours ; téléphone révoqué : accès coupé, renouvellement 403 device_revoked");

    a.delete_account().unwrap();
}

fn phone_log(server: &str, token: &str) -> Vec<devlog::LogEntry> {
    let (st, body) = http("GET", &format!("{server}/v1/devices/log"), Some(token), None);
    assert_eq!(st, 200);
    serde_json::from_value(serde_json::from_slice::<Value>(&body).unwrap()["entries"].clone()).unwrap()
}

/// What the phone does after a rotation: the log, verified from the fingerprint it got at
/// pairing, says which desktops may hand it K.
fn phone_new_key(server: &str, token: &str, phone: &Ephemeral, device_id: &str, account_fp: &[u8; 32]) -> crypto::DataKey {
    let view = devlog::verify(&phone_log(server, token), account_fp, None).unwrap();
    let (st, body) = http("GET", &format!("{server}/v1/sync/key"), Some(token), None);
    assert_eq!(st, 200);
    let wrapped = URL_SAFE_NO_PAD.decode(serde_json::from_slice::<Value>(&body).unwrap()["wrapped_key"].as_str().unwrap()).unwrap();
    crypto::unwrap_for_device(phone, &devlog::unhex16(device_id).unwrap(), &wrapped, |s| view.signers.contains(s)).unwrap().1
}

#[test]
#[ignore]
fn account_sync_pairing_invite_and_deletion_against_a_local_server() {
    let Ok(server) = std::env::var("TEKCONNECT_E2E") else { return };
    assert!(server.starts_with("http://127.0.0.1:"), "local server only");
    let db = std::env::var("TEKCONNECT_E2E_DB").expect("TEKCONNECT_E2E_DB");
    let tmp = tempfile::tempdir().unwrap();
    let a = Cloud::new(Store::new(&tmp.path().join("a")), guard());

    // 1. Account, with the recovery kit.
    let created = a.create_account(&server, "Alice", "Poste A").unwrap();
    assert!(created.recovery_code.starts_with("TKR1-"));
    assert!(created.status.signed_in && created.status.categories.iter().all(|c| !c.enabled), "everything off by default");
    println!("1. compte créé, kit {}…", &created.recovery_code[..9]);

    // 2. One category on, sent encrypted.
    a.set_category("tasks", true, false).unwrap();
    let r = a.sync(None, &tasks_json).unwrap();
    assert_eq!(r.sent, vec!["tasks"]);
    assert_eq!(r.masked, 1, "the title with a path was masked");
    println!("2. synchro de « tasks » : {:?}, {} champ masqué", r.sent, r.masked);

    // 3. What the server holds: ciphertext only.
    let token = a.store.token().unwrap();
    let (st, blob) = http("GET", &format!("{server}/v1/sync/tasks"), Some(&token), None);
    assert_eq!(st, 200);
    assert_eq!(&blob[..4], b"TKS1");
    let disk = server_db(&db);
    for clear in [TITLE, "Corewar", "/home/alice", "FAKEsignature", "FAKE0token", "delivery", "token="] {
        assert!(!contains(&blob, clear), "`{clear}` in the served blob");
        assert!(!contains(&disk, clear), "`{clear}` in the server's database");
    }
    println!("3. côté serveur : {} octets chiffrés, aucun clair dans le blob ni dans la base ({} octets lus)", blob.len(), disk.len());
    let plain = String::from_utf8(a.read_back("tasks").unwrap()).unwrap();
    assert!(plain.contains(TITLE) && !plain.contains("/home/alice") && !plain.contains("FAKE"));

    // Rollback: a client that already saw a newer version refuses this one.
    let mut s = a.store.load();
    let seen = s.versions["tasks"];
    s.versions.insert("tasks".into(), seen + 5);
    a.store.save(&s).unwrap();
    assert_eq!(a.read_back("tasks").unwrap_err().code(), "rollback");
    s.versions.insert("tasks".into(), seen);
    a.store.save(&s).unwrap();
    println!("   retour en arrière refusé (version {seen} < {})", seen + 5);

    // 4. A phone pairs (simulated as the PWA does it) and decrypts the copy.
    let account_fp: [u8; 32] = crypto::sha256(&a.store.device_key().unwrap().verifying_key().to_bytes());
    let (_phone, phone_token, dev, k) = pair_phone(&server, &a, "Téléphone", &account_fp);
    let (_, blob) = http("GET", &format!("{server}/v1/sync/tasks"), Some(&phone_token), None);
    let version = a.store.load().versions["tasks"];
    let phone_plain = crypto::open(&k, "tasks", version, &blob).unwrap();
    assert!(String::from_utf8(phone_plain).unwrap().contains(TITLE));
    assert_eq!(http("GET", &format!("{server}/v1/presence"), Some(&phone_token), None).0, 403, "no presence without the category");
    a.set_category("presence", true, false).unwrap();
    assert_eq!(http("GET", &format!("{server}/v1/presence"), Some(&phone_token), None).0, 200);
    let view = devlog::verify(&phone_log(&server, &phone_token), &account_fp, None).unwrap();
    assert!(view.trusted(&dev.id).is_some(), "the phone is in the log, signed by the desktop");
    println!("4. téléphone associé, empreinte du compte reçue dans l'enveloppe, inscrit au journal ; présence 403 puis 200");

    // 5. A second desktop joins through the same pairing; the fingerprint travels in the
    // encrypted envelope and matches the server's.
    let b = Cloud::new(Store::new(&tmp.path().join("b")), guard());
    let start = a.pair_start("desktop").unwrap();
    let joining = b.join_start(&start.link).unwrap();
    assert_eq!(a.pair_poll(&start.pair_id).unwrap().code.as_deref(), Some(joining.code.as_str()));
    a.pair_confirm(&start.pair_id, "Portable").unwrap();
    let bs = b.join_poll().unwrap().expect("joined");
    assert!(bs.signed_in);
    assert_eq!(b.store.load().fingerprint, a.store.load().fingerprint, "same account fingerprint, from the envelope");
    assert!(String::from_utf8(b.read_back("tasks").unwrap()).unwrap().contains(TITLE), "same K");
    let bv = b.ensure_log().unwrap();
    assert!(bv.signers.contains(&b.store.device_key().unwrap().verifying_key().to_bytes()), "B countersigned A: it signs from now on");
    println!("5. deuxième desktop lié (code {}), contre-signature au journal, il lit la même copie", joining.code);

    // 5b. B pairs its own phone: A will hand it the next K.
    let (phone2, phone2_token, dev2, _) = pair_phone(&server, &b, "Téléphone de B", &account_fp);

    // 5c. A compromised server injects a device: a row of its own and a log entry signed by
    // a key of its own. Nothing in the chain vouches for it.
    let fake_id = &devlog::hex(&crypto::random::<16>().unwrap());
    let fake_enc = Ephemeral::generate().unwrap();
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        conn.busy_timeout(std::time::Duration::from_secs(5)).unwrap();
        let account = a.store.load().account_id.unwrap();
        conn.execute(
            "INSERT INTO devices (id, account_id, kind, name, pubkey, created_at) VALUES (?1, ?2, 'mobile', 'Injecté', ?3, 1)",
            rusqlite::params![fake_id, account, fake_enc.public()],
        )
        .unwrap();
        let entries = phone_log(&server, &phone_token);
        let head = devlog::verify(&entries, &account_fp, None).unwrap().next();
        let rogue = ed25519_dalek::SigningKey::from_bytes(&crypto::random::<32>().unwrap());
        let st = devlog::Statement { op: devlog::OP_ADD, device_id: devlog::unhex16(fake_id).unwrap(), kind: devlog::KIND_MOBILE, enc_pub: Some(fake_enc.public().try_into().unwrap()), sign_pub: None };
        let e = devlog::sign(&rogue, head.0, &head.1, &st);
        let msg = devlog::message(head.0, &head.1, &st, &rogue.verifying_key().to_bytes());
        let sig: [u8; 64] = URL_SAFE_NO_PAD.decode(&e.sig).unwrap().try_into().unwrap();
        conn.execute(
            "INSERT INTO device_log (account_id, seq, body, hash, created_at) VALUES (?1, ?2, ?3, ?4, 1)",
            rusqlite::params![account, head.0 as i64, serde_json::to_string(&e).unwrap(), devlog::entry_hash(&msg, &sig).to_vec()],
        )
        .unwrap();
    }

    // 6. Revoking the first phone rotates K for every device with a valid chain (B, and the
    // phone B paired), never for the injected one.
    let rep = a.revoke(&dev.id, &tasks_json).unwrap();
    assert_eq!(rep.rewrapped, 2, "B and B's phone got the new K");
    assert_eq!(rep.ignored, vec!["Injecté".to_string()], "the injected device is ignored and reported");
    assert!(a.status().untrusted.iter().any(|u| u.contains("Injecté")), "shown to the user");
    assert!(devlog::verify(&phone_log(&server, &phone2_token), &account_fp, None).unwrap().rejected.len() == 1, "the forged entry is rejected by the phone too");
    {
        let conn = rusqlite::Connection::open(&db).unwrap();
        let w: Option<Vec<u8>> = conn.query_row("SELECT wrapped_key FROM devices WHERE id = ?1", [fake_id], |r| r.get(0)).unwrap();
        assert!(w.is_none(), "the injected device never received K");
    }
    assert_eq!(http("GET", &format!("{server}/v1/sync/tasks"), Some(&phone_token), None).0, 401);
    assert!(b.refresh_key().unwrap(), "B takes the new K, signed by A");
    assert!(String::from_utf8(b.read_back("tasks").unwrap()).unwrap().contains(TITLE));
    let k2 = phone_new_key(&server, &phone2_token, &phone2, &dev2.id, &account_fp);
    let v = a.store.load().versions["tasks"];
    let (_, blob) = http("GET", &format!("{server}/v1/sync/tasks"), Some(&phone2_token), None);
    assert!(String::from_utf8(crypto::open(&k2, "tasks", v, &blob).unwrap()).unwrap().contains(TITLE), "B's phone reads the new copy");
    assert!(crypto::open(&k, "tasks", v, &blob).is_err(), "the revoked phone's K no longer opens the copy");
    println!("6. téléphone révoqué : 401, K tournée (époque {}) pour B et le téléphone de B, appareil injecté ignoré", a.store.load().key_epoch);

    // 7. Invitation between two accounts, checked by the fingerprint in the link.
    let c = Cloud::new(Store::new(&tmp.path().join("c")), guard());
    c.create_account(&server, "Carol", "Poste C").unwrap();
    let card = a.invite_create(&serde_json::from_value(json!({ "kind": "friend", "showName": true, "title": "Viens !" })).unwrap()).unwrap();
    let view = c.invite_open(&card.url).unwrap();
    assert!(view.verified);
    assert_eq!(view.safety_code, card.safety_code, "same safety code on both sides");
    let forged = format!("{}#{}", card.url.split_once('#').unwrap().0, crypto::fingerprint_prefix(&[1u8; 32]));
    assert_eq!(c.invite_open(&forged).unwrap_err().code(), "invite_mismatch");
    c.invite_accept(&card.deep_link).unwrap();
    println!("7. invitation vérifiée (code {}), lien falsifié refusé, acceptée", card.safety_code);

    // 8. Deleting a category's copy is checked.
    a.set_category("tasks", false, true).unwrap();
    assert_eq!(http("GET", &format!("{server}/v1/sync/tasks"), Some(&a.store.token().unwrap()), None).0, 404);
    println!("8. copie « tasks » supprimée et vérifiée (404)");

    // 8b. The phone's page the server serves is the one of this build (when it serves one).
    let sc = a.shell_check().unwrap();
    if sc.published {
        assert!(sc.matches, "served page differs: {:?}", sc.differing);
        println!("8b. page du téléphone servie conforme (sha256 {}…)", &sc.served_sha256.unwrap()[..12]);
    }

    // 9. The account goes, with everything.
    let account = a.store.load().account_id.unwrap();
    a.delete_account().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!contains(&server_db(&db), &account), "no row names the deleted account");
    assert!(!a.store.load().signed_in());
    println!("9. compte supprimé : plus aucune ligne avec son id dans la base");
}
