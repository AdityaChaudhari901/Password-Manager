use futures_util::future::join;
use serde_json::{Value, json};

use super::*;

fn context(id: &str) -> Value {
    json!({
        "popupWindowId": 12, "popupContextId": id, "tabId": 8,
        "frameId": 0, "documentId": "fixture-document",
        "url": "http://127.0.0.1:4174/login", "origin": "http://127.0.0.1:4174"
    })
}

fn request(op: &str, payload: Value) -> fill::Request {
    let bytes = Zeroizing::new(
        serde_json::to_vec(&json!({
            "version": 1, "id": "test-1", "op": op, "payload": payload,
        }))
        .unwrap(),
    );
    fill::Request::parse(&bytes).unwrap()
}

fn preview_request(id: &str, username: &str) -> fill::Request {
    request(
        "fixture_save_preview",
        json!({"context": context(id), "username": username}),
    )
}

fn commit_request(
    id: &str,
    token: &str,
    action: &str,
    username: &str,
    password: &str,
) -> fill::Request {
    request(
        "fixture_save_commit",
        json!({
            "context": context(id), "token": token, "action": action,
            "username": username, "password": password,
        }),
    )
}

pub(crate) fn run() -> io::Result<()> {
    envelope_shapes();
    let scratch = tempfile::Builder::new()
        .prefix("password-manager-shared-owner-")
        .tempdir()?;
    let account = FixtureSaveAccount::new(&uuid::Uuid::new_v4().simple().to_string()).unwrap();
    let vault = SharedVault::open(scratch.path())?;
    vault.unlock()?;
    race_and_replay(&vault, &account);
    drop(vault);
    let reopened = SharedVault::open(scratch.path())?;
    reopened.unlock()?;
    assert_eq!(
        reopened
            .save_state(reopened.admission(), &account)
            .unwrap()
            .unwrap()
            .revision,
        2
    );
    assert!(reopened.fill_record(reopened.admission())?.is_none());
    pause_boundaries()?;
    println!("Synthetic native save checks passed.");
    Ok(())
}

fn envelope_shapes() {
    let request = commit_request(
        "edge",
        "59c4a353-0eb7-4404-bd4b-e3878d1935c0",
        "save",
        "synthetic-00000000000000000000000000000000",
        "synthetic-00000000000000000000000000000000-0000000000000001",
    );
    assert!(request.validate_reply(br#"{"version":1,"id":"test-1","op":"fixture_save_commit","ok":true,"result":{"action":"save"}}"#).is_ok());
    for response in [
        br#"{"version":1,"id":"test-1","op":"fixture_save_commit","ok":true,"result":{"action":"update"}}"#.as_slice(),
        br#"{"version":1,"id":"test-1","op":"fixture_save_commit","ok":true,"result":{"action":"save","count":1}}"#,
        br#"{"version":1,"id":"test-1","op":"fixture_save_commit","ok":true,"result":{"action":null}}"#,
    ] {
        assert!(request.validate_reply(response).is_err());
    }
    let invalid_preview = br#"{"version":1,"id":"test-1","op":"fixture_save_preview","payload":{"context":{},"username":"synthetic","password":"unexpected"}}"#;
    assert!(fill::Request::parse(invalid_preview).is_err());
}

fn token(
    vault: &SharedVault,
    account: &FixtureSaveAccount,
    port: &mut PortSave,
    request: &fill::Request,
    now: Instant,
    action: &str,
) -> String {
    let prepared = port.prepare(
        vault,
        account,
        request.save_request().unwrap(),
        vault.admission(),
        now,
    );
    let Ok(Prepared::Preview(reply)) = prepared else {
        panic!("Fixture preview did not succeed");
    };
    let encoded = request.success(reply).unwrap();
    assert!(request.validate_reply(&encoded).is_ok());
    let response: Value = serde_json::from_slice(&encoded).unwrap();
    assert_eq!(response["result"]["action"], action);
    response["result"]["token"].as_str().unwrap().to_owned()
}

fn race_and_replay(vault: &SharedVault, account: &FixtureSaveAccount) {
    let mut edge = PortSave::default();
    let mut chrome = PortSave::default();
    let username = account.username();
    let before = Zeroizing::new(format!("{username}-0000000000000001"));
    let after = Zeroizing::new(format!("{username}-0000000000000002"));
    let edge_preview = preview_request("edge", username);
    let chrome_preview = preview_request("chrome", username);
    let now = Instant::now();
    let preview = |port: &mut PortSave, request: &fill::Request, action: &str| {
        token(vault, account, port, request, now, action)
    };
    let prepare = |port: &mut PortSave, request: &fill::Request, at: Instant| {
        port.prepare(
            vault,
            account,
            request.save_request().unwrap(),
            vault.admission(),
            at,
        )
        .map(|_| ())
    };

    let invalid = preview_request("edge", "different-account");
    assert_eq!(
        prepare(&mut edge, &invalid, now),
        Err(ErrorCode::InvalidInput)
    );
    let wrong = preview(&mut edge, &edge_preview, "save");
    let wrong_action = commit_request("edge", &wrong, "update", username, &before);
    assert_eq!(
        prepare(&mut edge, &wrong_action, now),
        Err(ErrorCode::Conflict)
    );
    let replay = commit_request("edge", &wrong, "save", username, &before);
    assert_eq!(
        prepare(&mut edge, &replay, now),
        Err(ErrorCode::StaleContext)
    );

    let cancelled = preview(&mut edge, &edge_preview, "save");
    let cancel = request(
        "fixture_save_cancel",
        json!({"context": context("edge"), "token": cancelled}),
    );
    assert!(prepare(&mut edge, &cancel, now).is_ok());
    let replay = commit_request("edge", &cancelled, "save", username, &before);
    assert_eq!(
        prepare(&mut edge, &replay, now),
        Err(ErrorCode::StaleContext)
    );

    let expired = preview(&mut edge, &edge_preview, "save");
    let expired = commit_request("edge", &expired, "save", username, &before);
    let Ok(Prepared::Commit(pending)) = edge.prepare(
        vault,
        account,
        expired.save_request().unwrap(),
        vault.admission(),
        now,
    ) else {
        panic!("Fixture write was rejected before expiry");
    };
    assert!(matches!(
        pending.commit(vault, account, || true, || now + Duration::from_secs(30)),
        Err(CommitError::Failed(ErrorCode::StaleContext))
    ));

    let stale = preview(&mut edge, &edge_preview, "save");
    let stale = commit_request("edge", &stale, "save", username, &before);
    let Ok(Prepared::Commit(pending)) = edge.prepare(
        vault,
        account,
        stale.save_request().unwrap(),
        vault.admission(),
        now,
    ) else {
        panic!("Fixture write was rejected before generation changed");
    };
    vault.lock();
    vault.unlock().unwrap();
    assert!(matches!(
        pending.commit(vault, account, || true, || now),
        Err(CommitError::Failed(ErrorCode::StaleContext))
    ));
    assert_eq!(vault.save_state(vault.admission(), account).unwrap(), None);

    let mut created_id = None;
    for (action, revision, winner, loser) in [
        ("save", 1, before.as_str(), after.as_str()),
        ("update", 2, after.as_str(), before.as_str()),
    ] {
        let edge_token = preview(&mut edge, &edge_preview, action);
        let chrome_token = preview(&mut chrome, &chrome_preview, action);
        let cross_port = commit_request("edge", &edge_token, action, username, loser);
        assert_eq!(
            prepare(&mut chrome, &cross_port, now),
            Err(ErrorCode::StaleContext)
        );
        let first = commit_request("edge", &edge_token, action, username, winner);
        let stale = commit_request("chrome", &chrome_token, action, username, loser);
        let Ok(Prepared::Commit(first_pending)) = edge.prepare(
            vault,
            account,
            first.save_request().unwrap(),
            vault.admission(),
            now,
        ) else {
            panic!("First synthetic confirmation failed");
        };
        let Ok(Prepared::Commit(stale_pending)) = chrome.prepare(
            vault,
            account,
            stale.save_request().unwrap(),
            vault.admission(),
            now,
        ) else {
            panic!("Second synthetic confirmation failed");
        };
        assert!(
            first_pending
                .commit(vault, account, || true, || now)
                .is_ok()
        );
        assert!(matches!(
            stale_pending.commit(vault, account, || true, || now),
            Err(CommitError::Failed(ErrorCode::Conflict))
        ));
        assert_eq!(
            prepare(&mut edge, &first, now),
            Err(ErrorCode::StaleContext)
        );
        let record = vault
            .save_state(vault.admission(), account)
            .unwrap()
            .unwrap();
        assert_eq!(record.revision, revision);
        assert_eq!(record.id, *created_id.get_or_insert(record.id));
        assert_eq!(
            vault.with_fill_sample(record.id, |user, pass| user == username && pass == winner),
            Some(true)
        );
    }
}

fn pause_boundaries() -> io::Result<()> {
    enrollment::runtime()?.block_on(async {
        let scratch = tempfile::Builder::new()
            .prefix("password-manager-shared-owner-")
            .tempdir()?;
        let owner = Owner {
            vault: SharedVault::open(scratch.path())?,
            unlocked: AtomicBool::new(true),
            fill: true,
            save: Some(
                FixtureSaveAccount::new(&uuid::Uuid::new_v4().simple().to_string()).unwrap(),
            ),
        };
        owner.vault.unlock()?;
        let account = owner.save.as_ref().unwrap();
        let username = account.username();
        let password = Zeroizing::new(format!("{username}-0000000000000001"));
        let expected = owner.vault.admission();
        for (at, expected_revision) in [
            (None, None),
            (Some(SavePause::Admission), None),
            (Some(SavePause::Ack), Some(1)),
        ] {
            let gate = Arc::new(Approval::new(Instant::now() + LIFETIME));
            assert!(gate.review("leaf", "issuer", Instant::now));
            assert!(gate.approve("leaf", "issuer", Instant::now));
            assert!(gate.consume("leaf", "issuer", Instant::now));
            let admission = Admission::new(gate);
            if let Some(at) = at {
                admission.save_pause(at).store(true, Ordering::Release);
            }
            let mut port = PortSave::default();
            let token = token(
                &owner.vault,
                account,
                &mut port,
                &preview_request("edge", username),
                Instant::now(),
                "save",
            );
            let request = commit_request("edge", &token, "save", username, &password);
            let (mut stream, peer) = tokio::io::duplex(32);
            let mut peer = Some(peer);
            if at.is_none() {
                drop(peer.take());
            }
            let disconnect = async {
                let Some(peer) = peer else { return };
                while !admission.waiting.load(Ordering::Acquire) {
                    tokio::task::yield_now().await;
                }
                drop(peer);
            };
            let committing = save_reply(
                Browser::Edge,
                &mut stream,
                &owner,
                &admission,
                expected,
                &mut port,
                &request,
            );
            let (outcome, ()) =
                tokio::time::timeout(Duration::from_secs(5), join(committing, disconnect)).await?;
            assert!(outcome?.is_none());
            let state = owner.vault.save_state(expected, account).unwrap();
            assert_eq!(state.map(|row| row.revision), expected_revision);
        }
        Ok(())
    })
}
