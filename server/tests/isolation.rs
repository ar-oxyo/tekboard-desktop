//! A public instance: many accounts, several devices each, at the same time. Each account
//! sees only its own data; revoking a device ends that device only; limits are per account
//! (a whole school behind one NAT address does not share one budget); nothing one account
//! does can pile up rows or fill the disk for everyone.

mod common;

use axum::body::Body;
use axum::http::{header, Method, Request, StatusCode};
use futures_util::future::join_all;
use serde_json::json;

use common::{blob, key, phone_key, User, H};
use tekconnect_server::config::{Config, Rate};
use tekconnect_server::crypto;

/// One device of an account: its token and id.
#[derive(Clone)]
struct Dev {
    token: String,
    id: String,
}

/// An account with two desktops (the first, and one linked through pairing) and two phones.
struct Account {
    user: User,
    desktops: [Dev; 2],
    phones: [Dev; 2],
}

impl Account {
    fn all(&self) -> Vec<Dev> {
        self.desktops.iter().chain(self.phones.iter()).cloned().collect()
    }
}

/// A second desktop of `owner`, linked through pairing (full scope, its own key).
async fn link_desktop(h: &H, owner: &User) -> Dev {
    let second = key();
    let p = h.post("/v1/pair", Some(&owner.token), json!({ "kind": "desktop" })).await.json();
    let id = p["pair_id"].as_str().unwrap().to_string();
    let offer = h
        .post(
            &format!("/v1/pair/{id}/offer"),
            None,
            json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]), "device_pubkey": crypto::b64(second.verifying_key().as_bytes()) }),
        )
        .await;
    assert_eq!(offer.status, StatusCode::OK, "{}", offer.text());
    let claim = offer.json()["claim"].as_str().unwrap().to_string();
    let c = h
        .post(&format!("/v1/pair/{id}/confirm"), Some(&owner.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Portable" }))
        .await;
    assert_eq!(c.status, StatusCode::OK, "{}", c.text());
    let r = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await.json();
    Dev { token: r["token"].as_str().unwrap().into(), id: r["device_id"].as_str().unwrap().into() }
}

async fn account(h: &H, name: &str) -> Account {
    let user = h.signup(name).await;
    let first = Dev { token: user.token.clone(), id: user.device_id.clone() };
    let second = link_desktop(h, &user).await;
    let (t1, d1) = h.pair_phone(&user).await;
    let (t2, d2) = h.pair_phone(&user).await;
    Account { user, desktops: [first, second], phones: [Dev { token: t1, id: d1 }, Dev { token: t2, id: d2 }] }
}

/// A request from behind `ip` (the server trusts the proxy's `X-Forwarded-For`).
async fn get_from(h: &H, path: &str, token: Option<&str>, ip: &str) -> StatusCode {
    let mut b = Request::builder().method(Method::GET).uri(path).header("x-forwarded-for", ip);
    if let Some(t) = token {
        b = b.header(header::AUTHORIZATION, format!("Bearer {t}"));
    }
    h.send(b.body(Body::empty()).unwrap()).await.status
}

#[tokio::test]
async fn many_accounts_with_four_devices_each_work_at_once_and_stay_apart() {
    let h = H::new();
    let mut accounts = Vec::new();
    for i in 0..6 {
        accounts.push(account(&h, &format!("Compte {i}")).await);
    }
    let blobs: Vec<Vec<u8>> = (0..accounts.len()).map(|_| blob(4096)).collect();

    // Every account's first desktop writes at the same time.
    let puts = join_all(accounts.iter().zip(&blobs).map(|(a, b)| h.put_blob_v("agenda", &a.desktops[0].token, b.clone(), Some(1)))).await;
    assert!(puts.iter().all(|r| r.status == StatusCode::OK));

    // Then every device of every account reads at the same time: its own account's copy,
    // its own identity, and (desktops) its own account's devices only.
    let checks = accounts.iter().zip(&blobs).flat_map(|(a, b)| {
        let h = &h;
        let ids: Vec<String> = a.all().iter().map(|d| d.id.clone()).collect();
        a.all().into_iter().enumerate().map(move |(n, d)| {
            let (b, ids, acc) = (b.clone(), ids.clone(), a.user.account_id.clone());
            async move {
                let r = h.get("/v1/sync/agenda", Some(&d.token)).await;
                assert_eq!(r.status, StatusCode::OK);
                assert_eq!(r.bytes, b, "a device reads its own account's copy");
                let me = h.get("/v1/me", Some(&d.token)).await.json();
                assert_eq!(me["account_id"], acc.as_str());
                assert_eq!(me["device_id"], d.id.as_str());
                if n < 2 {
                    let list = h.get("/v1/devices", Some(&d.token)).await.json();
                    let mut seen: Vec<String> = list.as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap().to_string()).collect();
                    let mut want = ids.clone();
                    seen.sort();
                    want.sort();
                    assert_eq!(seen, want, "the account's four devices, nobody else's");
                } else {
                    assert_eq!(h.get("/v1/devices", Some(&d.token)).await.status, StatusCode::FORBIDDEN, "a phone does not list devices");
                    let k = h.get("/v1/sync/key", Some(&d.token)).await.json();
                    assert_eq!(k["device_id"], d.id.as_str(), "a phone gets its own wrapped key");
                }
            }
        })
    });
    join_all(checks).await;

    // A desktop of one account never reaches another account's devices, by any route.
    let (a, b) = (&accounts[0], &accounts[1]);
    for target in b.all() {
        assert_eq!(h.delete(&format!("/v1/devices/{}", target.id), Some(&a.desktops[1].token)).await.status, StatusCode::NOT_FOUND);
        let wk = json!({ "wrapped_key": crypto::b64(&[3u8; 64]) });
        let r = h.call(Method::PUT, &format!("/v1/devices/{}/wrapped-key", target.id), Some(&a.desktops[1].token), Some(wk)).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND);
        let r = h.call(Method::PATCH, &format!("/v1/devices/{}", target.id), Some(&a.desktops[1].token), Some(json!({ "presence_read": true }))).await;
        assert_eq!(r.status, StatusCode::NOT_FOUND);
    }
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM devices WHERE account_id = '{}' AND revoked_at IS NULL", b.user.account_id)), 4);
    assert_eq!(h.count(&format!("SELECT COUNT(*) FROM devices WHERE account_id = '{}' AND presence_read = 1", b.user.account_id)), 0);
}

#[tokio::test]
async fn revoking_one_device_ends_that_device_only() {
    let h = H::new();
    let a = account(&h, "Alice").await;
    let b = account(&h, "Bob").await;
    let ok = |d: &Dev| {
        let h = &h;
        let t = d.token.clone();
        async move { h.get("/v1/sync", Some(&t)).await.status }
    };

    // A phone of A, revoked by A's second desktop: only that phone stops.
    assert_eq!(h.delete(&format!("/v1/devices/{}", a.phones[0].id), Some(&a.desktops[1].token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(ok(&a.phones[0]).await, StatusCode::UNAUTHORIZED);
    for d in [&a.phones[1], &a.desktops[0], &a.desktops[1]] {
        assert_eq!(ok(d).await, StatusCode::OK);
    }
    for d in b.all() {
        assert_eq!(ok(&d).await, StatusCode::OK, "another account is untouched");
    }

    // A desktop revoked by the other: the first goes on, so does the remaining phone.
    assert_eq!(h.delete(&format!("/v1/devices/{}", a.desktops[1].id), Some(&a.desktops[0].token)).await.status, StatusCode::NO_CONTENT);
    assert_eq!(ok(&a.desktops[1]).await, StatusCode::UNAUTHORIZED);
    assert_eq!(ok(&a.desktops[0]).await, StatusCode::OK);
    assert_eq!(ok(&a.phones[1]).await, StatusCode::OK);
    // Not oneself, and never from a phone.
    assert_eq!(h.delete(&format!("/v1/devices/{}", a.desktops[0].id), Some(&a.desktops[0].token)).await.status, StatusCode::CONFLICT);
    assert_eq!(h.delete(&format!("/v1/devices/{}", a.desktops[0].id), Some(&a.phones[1].token)).await.status, StatusCode::FORBIDDEN);

    // Signing out of one phone ends that phone's session only.
    assert_eq!(h.post("/v1/auth/logout", Some(&b.phones[0].token), json!({})).await.status, StatusCode::NO_CONTENT);
    assert_eq!(ok(&b.phones[0]).await, StatusCode::UNAUTHORIZED);
    for d in [&b.phones[1], &b.desktops[0], &b.desktops[1]] {
        assert_eq!(ok(d).await, StatusCode::OK);
    }
}

/// Limits as in production (`Config::defaults`), except the login routes, so the test can
/// sign up many people quickly.
fn production_limits() -> Config {
    let mut cfg = Config::for_tests();
    cfg.rate_global = Rate { burst: 120, per_minute: 300 };
    cfg.rate_ip_authed = Rate { burst: 1_200, per_minute: 3_000 };
    cfg.rate_account = Rate { burst: 120, per_minute: 300 };
    cfg.trust_proxy = true;
    cfg
}

#[tokio::test]
async fn a_school_nat_does_not_share_one_budget() {
    let h = H::with(production_limits());
    let nat = "203.0.113.50";
    let mut users = Vec::new();
    for i in 0..20 {
        users.push(h.signup(&format!("Étudiant {i}")).await);
    }
    // Twenty students behind the same address, fifty requests each: a thousand requests,
    // far beyond what one address could send before (120 at once).
    for u in &users {
        for _ in 0..50 {
            assert_eq!(get_from(&h, "/v1/me", Some(&u.token), nat).await, StatusCode::OK);
        }
    }
    // One of them goes on alone and meets its own account's limit; the others do not.
    let mut limited = false;
    for _ in 0..71 {
        limited |= get_from(&h, "/v1/me", Some(&users[0].token), nat).await == StatusCode::TOO_MANY_REQUESTS;
    }
    assert!(limited, "an account has its own budget");
    assert_eq!(get_from(&h, "/v1/me", Some(&users[1].token), nat).await, StatusCode::OK, "the neighbour is not affected");
    // Requests without a token keep the per-address limit.
    let mut anonymous_limited = false;
    for _ in 0..121 {
        anonymous_limited |= get_from(&h, "/v1/version", None, nat).await == StatusCode::TOO_MANY_REQUESTS;
    }
    assert!(anonymous_limited);
    assert_eq!(get_from(&h, "/v1/me", Some(&users[2].token), nat).await, StatusCode::OK, "students stay served");
}

#[tokio::test]
async fn forged_tokens_meet_the_address_ceiling() {
    let mut cfg = production_limits();
    cfg.rate_ip_authed = Rate { burst: 5, per_minute: 5 };
    let h = H::with(cfg);
    for _ in 0..5 {
        let forged = crypto::new_token().0;
        assert_eq!(get_from(&h, "/v1/me", Some(&forged), "198.51.100.9").await, StatusCode::UNAUTHORIZED);
    }
    let forged = crypto::new_token().0;
    assert_eq!(get_from(&h, "/v1/me", Some(&forged), "198.51.100.9").await, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(get_from(&h, "/v1/me", Some(&forged), "198.51.100.10").await, StatusCode::UNAUTHORIZED, "another address");
}

#[tokio::test]
async fn a_phone_polls_its_claim_beyond_the_public_limit() {
    let mut cfg = Config::for_tests();
    cfg.rate_public = Rate { burst: 3, per_minute: 6 };
    let h = H::with(cfg);
    let a = h.signup("Alice").await; // two public requests
    let p = h.post("/v1/pair", Some(&a.token), json!({})).await.json();
    let id = p["pair_id"].as_str().unwrap().to_string();
    let offer = h.post(&format!("/v1/pair/{id}/offer"), None, json!({ "phone_pubkey": phone_key(), "mac": crypto::b64(&[7u8; 32]) })).await;
    assert_eq!(offer.status, StatusCode::OK); // the third: the public bucket is empty now
    let claim = offer.json()["claim"].as_str().unwrap().to_string();
    // The phone polls every 2 seconds while the user compares the code (a minute here).
    for _ in 0..30 {
        let r = h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await;
        assert_eq!(r.status, StatusCode::ACCEPTED, "{}", r.text());
        h.clock.advance(2);
    }
    let c = h.post(&format!("/v1/pair/{id}/confirm"), Some(&a.token), json!({ "wrapped_key": crypto::b64(&[9u8; 92]), "device_name": "Téléphone" })).await;
    assert_eq!(c.status, StatusCode::OK);
    assert_eq!(h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": claim })).await.status, StatusCode::OK);
    // A wrong claim stays refused (256 bits: nothing to guess).
    let wrong = crypto::b64(&[1u8; 32]);
    assert_eq!(h.post(&format!("/v1/pair/{id}/claim"), None, json!({ "claim": wrong })).await.status, StatusCode::FORBIDDEN);
}

