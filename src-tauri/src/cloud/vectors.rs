//! Cross-check vectors for the phone (`mobile/src/vectors.json`): fixed keys and nonces,
//! everything else computed here by the desktop's code. The PWA's tests (vitest) must open,
//! verify and recompute the same bytes with WebCrypto. This test fails when the file no
//! longer matches what the desktop computes; regenerate it with
//!   TEKBOARD_WRITE_VECTORS=1 cargo test --features cloud --lib cloud::vectors

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use ed25519_dalek::SigningKey;
use serde_json::{json, Value};

use super::crypto::{self, DataKey, Ephemeral, PairMeta};
use super::devlog::{self, Statement};

fn b64(b: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(b)
}

fn scalar(n: u8) -> Ephemeral {
    let mut s = [n; 32];
    s[0] = 0x2a; // well below the group order
    Ephemeral::from_secret(&s).unwrap()
}

/// `x` and `y` of a raw P-256 point and its scalar, for a WebCrypto JWK import.
fn jwk(e: &Ephemeral) -> Value {
    let p = e.public();
    json!({ "kty": "EC", "crv": "P-256", "x": b64(&p[1..33]), "y": b64(&p[33..]), "d": b64(e.secret_bytes().as_slice()) })
}

pub fn vectors() -> Value {
    // Pairing: the desktop's QR key, the phone's key, the QR secret.
    let desk = scalar(1);
    let phone = scalar(2);
    let pair_id = "00112233445566778899aabbccddeeff";
    let secret = [0x5au8; 32];
    let offer = crypto::offer_message(pair_id, &phone.public(), None);
    let mac = crypto::offer_mac(&secret, &offer);
    let w = desk.wrap_key(pair_id, &phone.public()).unwrap();
    let k = DataKey::from_bytes(&[0x11; 32]).unwrap();
    let account = SigningKey::from_bytes(&[0x21; 32]);
    let account_pub = account.verifying_key().to_bytes();
    let desk_dev = [0xa1u8; 16];
    let meta = PairMeta { account_fp: crypto::sha256(&account_pub), signer: account_pub, signer_device: desk_dev };
    let envelope = crypto::seal_pair_envelope_with(&w, 3, &k, &meta, [1; 12], [2; 12]).unwrap();

    // A sync blob under K.
    let plain = br#"{"v":1,"generatedAt":1790000000,"tasks":[{"title":"Finir le Corewar","priority":2}]}"#;
    let blob = crypto::seal_with(&k, "tasks", 7, plain, [3; 12]).unwrap();

    // The device log: A (root) adds the phone and desktop B; B countersigns A and adds a
    // second phone; A revokes the first phone. Then a rotation by B for the second phone.
    let b = SigningKey::from_bytes(&[0x22; 32]);
    let phone_dev = [0xb1u8; 16];
    let b_dev = [0xa2u8; 16];
    let phone2 = scalar(3);
    let phone2_dev = [0xb2u8; 16];
    let stmts: Vec<(&SigningKey, Statement)> = vec![
        (&account, Statement { op: devlog::OP_ADD, device_id: desk_dev, kind: devlog::KIND_DESKTOP, enc_pub: Some(scalar(4).public().try_into().unwrap()), sign_pub: Some(account_pub) }),
        (&account, Statement { op: devlog::OP_ADD, device_id: phone_dev, kind: devlog::KIND_MOBILE, enc_pub: Some(phone.public().try_into().unwrap()), sign_pub: None }),
        (&account, Statement { op: devlog::OP_ADD, device_id: b_dev, kind: devlog::KIND_DESKTOP, enc_pub: Some(scalar(5).public().try_into().unwrap()), sign_pub: Some(b.verifying_key().to_bytes()) }),
        (&b, Statement { op: devlog::OP_VOUCH, device_id: desk_dev, kind: devlog::KIND_DESKTOP, enc_pub: None, sign_pub: Some(account_pub) }),
        (&b, Statement { op: devlog::OP_ADD, device_id: phone2_dev, kind: devlog::KIND_MOBILE, enc_pub: Some(phone2.public().try_into().unwrap()), sign_pub: None }),
        (&account, Statement { op: devlog::OP_REVOKE, device_id: phone_dev, kind: devlog::KIND_MOBILE, enc_pub: None, sign_pub: None }),
    ];
    let mut log = Vec::new();
    let (mut seq, mut prev) = (0u64, [0u8; 32]);
    for (key, s) in &stmts {
        let e = devlog::sign(key, seq, &prev, s);
        let sig: [u8; 64] = URL_SAFE_NO_PAD.decode(&e.sig).unwrap().try_into().unwrap();
        prev = devlog::entry_hash(&devlog::message(seq, &prev, s, &key.verifying_key().to_bytes()), &sig);
        seq += 1;
        log.push(e);
    }
    let view = devlog::verify(&log, &meta.account_fp, None).unwrap();
    assert!(view.rejected.is_empty());
    // A forged entry, signed by a key nobody vouched for: the phone must ignore it.
    let rogue = SigningKey::from_bytes(&[0x66; 32]);
    let forged = devlog::sign(&rogue, seq, &prev, &Statement { op: devlog::OP_ADD, device_id: [0xeeu8; 16], kind: devlog::KIND_MOBILE, enc_pub: Some(scalar(6).public().try_into().unwrap()), sign_pub: None });

    let k2 = DataKey::from_bytes(&[0x12; 32]).unwrap();
    let wrap2 = crypto::wrap_for_device_with(&phone2.public().try_into().unwrap(), &phone2_dev, 4, &k2, &b, &scalar(7), [4; 12]).unwrap();
    let wrap2_rogue = crypto::wrap_for_device_with(&phone2.public().try_into().unwrap(), &phone2_dev, 5, &k2, &rogue, &scalar(8), [5; 12]).unwrap();

    // A refresh of a persistent session: what the phone signs with its proof key
    // (ECDSA P-256, deterministic here, random in WebCrypto: both verify the same way).
    let proof = p256::ecdsa::SigningKey::from_slice(&[0x2b; 32]).unwrap();
    let proof_pub = proof.verifying_key().to_encoded_point(false);
    let refresh_token = format!("tkr_{}", "A".repeat(43));
    let refresh_msg = crypto::refresh_message("https://tekconnect.example", &refresh_token, 1_790_000_000, &[0x33; 16]);
    let refresh_sig: p256::ecdsa::Signature = p256::ecdsa::signature::Signer::sign(&proof, &refresh_msg);

    let mut signers: Vec<String> = view.signers.iter().map(|k| b64(k)).collect();
    signers.sort();
    let trusted: Vec<String> = view.devices.iter().filter(|(_, d)| d.active).map(|(id, _)| id.clone()).collect();
    json!({
        "note": "Generated by src-tauri/src/cloud/vectors.rs; do not edit by hand.",
        "pairing": {
            "pairId": pair_id,
            "desktopPub": b64(&desk.public()),
            "secret": b64(&secret),
            "phoneJwk": jwk(&phone),
            "phonePub": b64(&phone.public()),
            "offerMac": b64(&mac),
            "code": crypto::pairing_code(&desk.public(), &phone.public()),
            "link": super::invite::pair_link("https://tekconnect.example", pair_id, &desk.public(), &secret),
            "envelope": b64(&envelope),
            "epoch": 3,
            "k": b64(k.bytes()),
            "accountFp": devlog::hex(&meta.account_fp),
            "signer": b64(&meta.signer),
            "signerDevice": devlog::hex(&meta.signer_device),
        },
        "sync": { "category": "tasks", "version": 7, "blob": b64(&blob), "plaintext": String::from_utf8(plain.to_vec()).unwrap() },
        "devlog": {
            "accountFp": devlog::hex(&meta.account_fp),
            "entries": log,
            "forged": forged,
            "trusted": trusted,
            "signers": signers,
            "head": devlog::hex(&view.head.unwrap().1),
        },
        "rotation": {
            "deviceId": devlog::hex(&phone2_dev),
            "phoneJwk": jwk(&phone2),
            "wrapped": b64(&wrap2),
            "epoch": 4,
            "k": b64(k2.bytes()),
            "rogue": b64(&wrap2_rogue),
        },
        "refresh": {
            "origin": "https://tekconnect.example",
            "token": refresh_token,
            "ts": 1_790_000_000u64,
            "nonce": b64(&[0x33; 16]),
            "message": b64(&refresh_msg),
            "proofPub": b64(proof_pub.as_bytes()),
            "signature": b64(&refresh_sig.to_bytes()),
        },
    })
}

#[test]
fn the_phone_vectors_match_the_desktop_code() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../mobile/src/vectors.json");
    let v = vectors();
    let text = serde_json::to_string_pretty(&v).unwrap() + "\n";
    if std::env::var("TEKBOARD_WRITE_VECTORS").is_ok() {
        std::fs::write(&path, &text).unwrap();
    }
    let on_disk = std::fs::read_to_string(&path).expect("mobile/src/vectors.json (TEKBOARD_WRITE_VECTORS=1 to create it)");
    assert_eq!(on_disk, text, "regenerate with TEKBOARD_WRITE_VECTORS=1 and run the PWA tests");
}
