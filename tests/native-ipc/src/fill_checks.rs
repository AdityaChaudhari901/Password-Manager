use std::{
    io,
    time::{Duration, Instant},
};

use password_manager_protocol::ErrorCode;
use serde::Deserialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::fill::{BrowserRequest, PortFill, Request};

use super::{CredentialFields, FILL_ORIGIN, SharedVault};

fn context() -> Value {
    json!({
        "popupWindowId": 12, "popupContextId": "toolbar-popup", "tabId": 8,
        "frameId": 0, "documentId": "fixture-document",
        "url": "http://127.0.0.1:4174/login", "origin": "http://127.0.0.1:4174"
    })
}

fn request(op: &str, payload: Value) -> Request {
    let bytes =
        serde_json::to_vec(&json!({ "version": 1, "id": "test-1", "op": op, "payload": payload }))
            .unwrap();
    Request::parse(&bytes).unwrap()
}

pub(crate) fn run() -> io::Result<()> {
    rejects_malformed_application_messages();
    grants_are_single_use_and_port_bound()?;
    println!("Synthetic native fill checks passed.");
    Ok(())
}

fn rejects_malformed_application_messages() {
    for raw in [
        r#"[1,"test-1","status",{}]"#,
        r#"{"version":1,"id":"test-1","op":"status","payload":[]}"#,
        r#"{"version":1,"id":"test-1","op":"status","payload":{"extra":0}}"#,
        r#"{"version":1,"version":1,"id":"test-1","op":"status","payload":{}}"#,
        r#"{"version":1,"id":"test-1","op":"fixture_candidates","payload":{"context":[]}}"#,
        r#"{"version":1,"id":"test-1","op":"fixture_authorize","payload":{"choice":"opaque"}}"#,
        r#"{"version":2,"id":"test-1","op":"status","payload":{}}"#,
        r#"{"version":1,"id":"test.1","op":"status","payload":{}}"#,
    ] {
        assert!(Request::parse(raw.as_bytes()).is_err());
    }
    assert!(BrowserRequest::parse(br#"{"op":"request","request":{},"extra":0}"#).is_err());
    let mut oversized = Vec::from(br#"{"version":1,"id":"test-1","op":"status","payload":{}}"#);
    oversized.resize(1025, b' ');
    assert!(Request::parse(&oversized).is_err());
    let status = request("status", json!({}));
    for raw in [
        r#"{"version":1,"id":"different","op":"status","ok":true,"result":{"state":"unlocked"}}"#,
        r#"{"version":1,"id":"test-1","op":"fixture_candidates","ok":true,"result":{"state":"unlocked"}}"#,
        r#"{"version":1,"id":"test-1","op":"status","ok":true,"result":{"state":"unlocked"},"error":null}"#,
        r#"{"version":1,"id":"test-1","op":"status","ok":true,"result":["unlocked"]}"#,
        r#"{"version":1,"id":"test-1","op":"status","ok":false,"error":{"code":"VAULT_LOCKED","message":"different"}}"#,
    ] {
        assert!(status.validate_reply(raw.as_bytes()).is_err());
    }
    let envelope = BrowserRequest::parse(
        br#"{"op":"request","request":{"version":1,"id":"test-1","op":"status","payload":{}}}"#,
    )
    .unwrap();
    assert!(Request::parse(envelope.request.get().as_bytes()).is_ok());
}

fn grants_are_single_use_and_port_bound() -> io::Result<()> {
    let scratch = tempfile::Builder::new()
        .prefix("password-manager-shared-owner-")
        .tempdir()?;
    let vault = SharedVault::open(scratch.path())?;
    let mut edge = PortFill::default();
    let mut chrome = PortFill::default();
    let now = Instant::now();
    let status = request("status", json!({}));
    let candidates = request("fixture_candidates", json!({"context": context()}));
    assert_eq!(
        edge.prepare(&vault, &status, vault.admission(), now).err(),
        Some(ErrorCode::VaultLocked)
    );
    assert!(vault.seed_fill().is_err());
    vault.unlock()?;
    let envelope = |port: &mut PortFill, request: &Request| {
        let admission = vault.admission();
        let prepared = port.prepare(&vault, request, admission, now).unwrap();
        let bytes = prepared.encode(&vault, request, now).unwrap();
        assert!(request.validate_reply(&bytes).is_ok());
        serde_json::from_slice::<Value>(&bytes).unwrap()
    };
    assert!(
        envelope(&mut edge, &candidates)["result"]["choices"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let seeded = vault.seed_fill()?;
    assert_eq!(seeded.len(), 64);
    assert_eq!(seeded, vault.seed_fill()?);
    let admission = vault.admission();
    for (field, value, error) in [
        (
            "url",
            json!("http://127.0.0.1:4174/login?unexpected=1"),
            ErrorCode::OriginMismatch,
        ),
        (
            "origin",
            json!("https://fixture-login.example.test"),
            ErrorCode::OriginMismatch,
        ),
        ("frameId", json!(1), ErrorCode::StaleContext),
        ("documentId", json!(""), ErrorCode::StaleContext),
    ] {
        let mut wrong = context();
        wrong[field] = value;
        let wrong = request("fixture_candidates", json!({"context": wrong}));
        assert_eq!(
            edge.prepare(&vault, &wrong, admission, now).err(),
            Some(error)
        );
    }
    let pick = |port: &mut PortFill| {
        let response = envelope(port, &candidates);
        let response = &response["result"];
        assert_eq!(response["choices"].as_array().unwrap().len(), 1);
        assert_eq!(response["choices"][0]["label"], "Synthetic login");
        response["choices"][0]["id"].as_str().unwrap().to_owned()
    };
    let choose = |choice| {
        request(
            "fixture_authorize",
            json!({"context": context(), "choice": choice}),
        )
    };
    let edge_choice = pick(&mut edge);
    let chrome_choice = pick(&mut chrome);
    assert_ne!(edge_choice, chrome_choice);
    assert_eq!(
        chrome
            .prepare(&vault, &choose(&edge_choice), admission, now)
            .err(),
        Some(ErrorCode::StaleContext)
    );
    let authorize = |port: &mut PortFill, choice| {
        let response = envelope(port, &choose(choice));
        response["result"]["grant"].as_str().unwrap().to_owned()
    };
    let grant = authorize(&mut edge, &edge_choice);
    let release = request(
        "fixture_release",
        json!({"context": context(), "grant": grant}),
    );
    assert_eq!(
        chrome.prepare(&vault, &release, admission, now).err(),
        Some(ErrorCode::StaleContext)
    );
    let prepared = edge.prepare(&vault, &release, admission, now).unwrap();
    let bytes = prepared.encode(&vault, &release, now)?;
    assert!(release.validate_reply(&bytes).is_ok());
    verify_sample_digest(&bytes, &seeded);
    assert_eq!(
        edge.prepare(&vault, &release, admission, now).err(),
        Some(ErrorCode::StaleContext)
    );
    let choice = pick(&mut edge);
    let grant = authorize(&mut edge, &choice);
    let expired = request(
        "fixture_release",
        json!({"context": context(), "grant": grant}),
    );
    assert_eq!(
        edge.prepare(&vault, &expired, admission, now + Duration::from_secs(30))
            .err(),
        Some(ErrorCode::StaleContext)
    );

    let choice = pick(&mut edge);
    let grant = authorize(&mut edge, &choice);
    let mut different = context();
    different["documentId"] = json!("new-document");
    let stale = request(
        "fixture_release",
        json!({"context": different, "grant": grant}),
    );
    assert_eq!(
        edge.prepare(&vault, &stale, admission, now).err(),
        Some(ErrorCode::StaleContext)
    );
    let same = request(
        "fixture_release",
        json!({"context": context(), "grant": grant}),
    );
    assert_eq!(
        edge.prepare(&vault, &same, admission, now).err(),
        Some(ErrorCode::StaleContext)
    );

    let choice = pick(&mut edge);
    let grant = authorize(&mut edge, &choice);
    let pending = request(
        "fixture_release",
        json!({"context": context(), "grant": grant}),
    );
    let prepared = edge.prepare(&vault, &pending, admission, now).unwrap();
    assert!(prepared.release_is_live(now + Duration::from_millis(29_999)));
    assert!(!prepared.release_is_live(now + Duration::from_secs(30)));
    let reply = prepared.encode(&vault, &pending, now + Duration::from_secs(30))?;
    let reply: Value = serde_json::from_slice(&reply)?;
    assert!(reply.get("result").is_none());
    assert_eq!(reply["error"]["code"], "STALE_CONTEXT");

    let record = vault.fill_record(admission)?.unwrap().metadata;
    vault
        .owner
        .edit_record(
            admission,
            record.id,
            record.revision,
            CredentialFields {
                title: &record.title,
                username: &record.username,
                favorite: record.favorite,
                origins: &[FILL_ORIGIN],
            },
        )
        .map_err(io::Error::other)?;
    let reply = prepared.encode(&vault, &pending, now)?;
    let reply: Value = serde_json::from_slice(&reply)?;
    assert!(reply.get("result").is_none());
    assert_eq!(reply["error"]["code"], "CONFLICT");

    vault.lock();
    vault.unlock()?;
    let reply = prepared.encode(&vault, &pending, now)?;
    let reply: Value = serde_json::from_slice(&reply)?;
    assert!(reply.get("result").is_none());
    assert_eq!(reply["error"]["code"], "STALE_CONTEXT");

    drop(vault);
    let vault = SharedVault::open(scratch.path())?;
    vault.unlock()?;
    assert!(vault.fill_record(vault.admission())?.is_none());
    assert_eq!(
        vault.seed_fill().unwrap_err().kind(),
        io::ErrorKind::AlreadyExists
    );
    Ok(())
}

fn verify_sample_digest(bytes: &[u8], expected: &str) {
    #[derive(Deserialize)]
    struct Response<'a> {
        #[serde(borrow)]
        result: Pair<'a>,
    }

    #[derive(Deserialize)]
    struct Pair<'a> {
        username: &'a str,
        password: &'a str,
    }

    let Response { result: pair } = serde_json::from_slice(bytes).unwrap();
    let mut digest = Sha256::new();
    digest.update(pair.username.as_bytes());
    digest.update(b":");
    digest.update(pair.password.as_bytes());
    assert!(
        expected
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    );
    assert!(
        digest
            .finalize()
            .iter()
            .enumerate()
            .all(|(i, byte)| { u8::from_str_radix(&expected[2 * i..2 * i + 2], 16) == Ok(*byte) })
    );
}
