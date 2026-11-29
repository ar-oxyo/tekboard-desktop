//! End-to-end test against a real `server/` binary on 127.0.0.1 (never a remote host).
//! Ignored by default; run with:
//!   TEKCONNECT_E2E=http://127.0.0.1:<port> TEKCONNECT_E2E_DB=<server db file> \
//!   cargo test --features cloud --lib cloud::e2e -- --ignored --nocapture
//! The server must have `TEKCONNECT_PUBLIC_URL` set to the same origin.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use serde_json::{json, Value};

use super::crypto::{self, Ephemeral};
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

    // 4. A phone pairs (simulated as the PWA will do it) and decrypts the copy.
    let start = a.pair_start("mobile").unwrap();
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
        Some(json!({ "phone_pubkey": URL_SAFE_NO_PAD.encode(phone.public()), "mac": URL_SAFE_NO_PAD.encode(mac) })),
    );
    assert_eq!(st, 200);
    let claim = serde_json::from_slice::<Value>(&offer).unwrap()["claim"].as_str().unwrap().to_string();
    let poll = a.pair_poll(&start.pair_id).unwrap();
    assert_eq!(poll.code.as_deref(), Some(crypto::pairing_code(&desktop_pub, &phone.public()).as_str()), "same code on both screens");
    let dev = a.pair_confirm(&start.pair_id, "Téléphone").unwrap();
    let (st, claimed) = http("POST", &format!("{server}/v1/pair/{}/claim", start.pair_id), None, Some(json!({ "claim": claim })));
    assert_eq!(st, 200);
    let claimed: Value = serde_json::from_slice(&claimed).unwrap();
    let phone_token = claimed["token"].as_str().unwrap().to_string();
    let w = phone.wrap_key_as_peer(&start.pair_id, &desktop_pub).unwrap();
    let (epoch, k) = crypto::unwrap(&w, &URL_SAFE_NO_PAD.decode(claimed["wrapped_key"].as_str().unwrap()).unwrap()).unwrap();
    let (_, blob) = http("GET", &format!("{server}/v1/sync/tasks"), Some(&phone_token), None);
    let version = a.store.load().versions["tasks"];
    let phone_plain = crypto::open(&k, "tasks", version, &blob).unwrap();
    assert!(String::from_utf8(phone_plain).unwrap().contains(TITLE));
    assert_eq!(http("GET", &format!("{server}/v1/presence"), Some(&phone_token), None).0, 403, "no presence without the category");
    a.set_category("presence", true, false).unwrap();
    assert_eq!(http("GET", &format!("{server}/v1/presence"), Some(&phone_token), None).0, 200);
    println!("4. téléphone associé (code {}), clé époque {epoch}, copie déchiffrée ; présence 403 puis 200", poll.code.unwrap());

    // 5. A second desktop joins through the same pairing.
    let b = Cloud::new(Store::new(&tmp.path().join("b")), guard());
    let start = a.pair_start("desktop").unwrap();
    let joining = b.join_start(&start.link).unwrap();
    assert_eq!(a.pair_poll(&start.pair_id).unwrap().code.as_deref(), Some(joining.code.as_str()));
    a.pair_confirm(&start.pair_id, "Portable").unwrap();
    let bs = b.join_poll().unwrap().expect("joined");
    assert!(bs.signed_in);
    assert!(String::from_utf8(b.read_back("tasks").unwrap()).unwrap().contains(TITLE), "same K");
    println!("5. deuxième desktop lié (code {}), il lit la même copie", joining.code);

    // 6. Revoking the phone rotates K; the second desktop follows, the phone is out.
    let rep = a.revoke(&dev.id, &tasks_json).unwrap();
    assert_eq!(rep.rewrapped, 1, "the second desktop got the new K");
    assert_eq!(http("GET", &format!("{server}/v1/sync/tasks"), Some(&phone_token), None).0, 401);
    b.refresh_key().unwrap();
    assert!(String::from_utf8(b.read_back("tasks").unwrap()).unwrap().contains(TITLE));
    let (_, blob) = http("GET", &format!("{server}/v1/sync/tasks"), Some(&token), None);
    let v = a.store.load().versions["tasks"];
    assert!(crypto::open(&k, "tasks", v, &blob).is_err(), "the revoked phone's K no longer opens the copy");
    println!("6. téléphone révoqué : 401, K tournée (époque {}), copie renvoyée", a.store.load().key_epoch);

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

    // 9. The account goes, with everything.
    let account = a.store.load().account_id.unwrap();
    a.delete_account().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(200));
    assert!(!contains(&server_db(&db), &account), "no row names the deleted account");
    assert!(!a.store.load().signed_in());
    println!("9. compte supprimé : plus aucune ligne avec son id dans la base");
}
