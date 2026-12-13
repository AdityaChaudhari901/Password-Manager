use super::*;
use crate::Vault;
use std::{
    fs::{self, OpenOptions},
    os::windows::fs::OpenOptionsExt,
    sync::atomic::{AtomicU64, Ordering},
};

const ID: Uuid = Uuid::from_u128(0x00112233445546778899aabbccddeeff);
const OLD: &[u8] = b"original synthetic passphrase";
const NEW: &[u8] = b"replacement synthetic passphrase";

fn fixture() -> (tempfile::TempDir, VaultSession) {
    let directory = tempfile::tempdir().unwrap();
    Vault::create(directory.path(), ID, OLD).unwrap();
    let session = VaultSession::new(directory.path().to_owned(), ID, None).unwrap();
    (directory, session)
}

#[test]
fn explicit_lock_releases_the_database_and_rejects_operations() {
    let (directory, session) = fixture();
    assert_eq!(session.status(), SessionStatus::Locked);
    assert!(matches!(
        session.list_credentials("", 1, 0),
        Err(SessionError::Locked)
    ));
    session.unlock(OLD).unwrap();
    assert_eq!(session.status(), SessionStatus::Unlocked);
    assert!(session.list_credentials("", 1, 0).unwrap().is_empty());
    assert!(matches!(
        Vault::open(directory.path(), ID, OLD),
        Err(VaultError::Busy)
    ));
    session.lock();
    assert_eq!(session.status(), SessionStatus::Locked);
    assert!(Vault::open(directory.path(), ID, OLD).is_ok());
}

#[test]
fn wrong_passphrase_starts_an_interactive_delay() {
    let (_directory, session) = fixture();
    assert_eq!(
        session.unlock(NEW),
        Err(SessionError::Vault(VaultError::Authentication))
    );
    assert!(
        matches!(session.unlock(OLD), Err(SessionError::RetryAfter(remaining)) if !remaining.is_zero())
    );
    assert_eq!(session.status(), SessionStatus::Locked);
}

#[test]
fn valid_passphrase_change_keeps_the_database_and_locks_the_session() {
    let (directory, session) = fixture();
    session.unlock(OLD).unwrap();
    let vault = directory.path().join(ID.to_string());
    let database = fs::read(vault.join("vault.db")).unwrap();
    let wrapper = fs::read(vault.join("key.wrap")).unwrap();
    session.change_passphrase(OLD, NEW).unwrap();
    assert_eq!(session.status(), SessionStatus::Locked);
    assert_eq!(fs::read(vault.join("vault.db")).unwrap(), database);
    let changed = fs::read(vault.join("key.wrap")).unwrap();
    assert_ne!(changed[33..49], wrapper[33..49]);
    assert_ne!(changed[49..61], wrapper[49..61]);
    assert!(matches!(
        Vault::open(directory.path(), ID, OLD),
        Err(VaultError::Authentication)
    ));
    assert!(Vault::open(directory.path(), ID, NEW).is_ok());
}

fn clocked(directory: &tempfile::TempDir, idle: Duration) -> (VaultSession, Arc<AtomicU64>) {
    let base = Instant::now();
    let offset = Arc::new(AtomicU64::new(0));
    let clock = Arc::clone(&offset);
    let session = VaultSession::with_clock(directory.path().to_owned(), ID, idle, move || {
        base + Duration::from_secs(clock.load(Ordering::Relaxed))
    })
    .unwrap();
    (session, offset)
}

fn advance(session: &VaultSession, clock: &AtomicU64, seconds: u64) {
    let _state = session.shared.state();
    clock.fetch_add(seconds, Ordering::Relaxed);
    session.shared.changed.notify_one();
}

#[test]
fn preview_timer_drops_the_stage_and_releases_selection() {
    let (directory, session) = fixture();
    drop(session);
    let target = directory.path().join("expiry.pmbk");
    crate::create_backup(directory.path(), ID, OLD, &target).unwrap();
    let (session, clock) = clocked(&directory, DEFAULT_IDLE);
    let preview = session
        .preview_restore(|_| true, crate::RestoreArchive::open(&target).unwrap(), OLD)
        .unwrap();
    assert!(matches!(
        crate::backup::selection_lock(directory.path(), ID),
        Err(VaultError::Busy)
    ));
    let expires = session
        .shared
        .state()
        .restore
        .as_ref()
        .unwrap()
        .1
        .expires_at();
    let seconds = expires.duration_since((session.shared.now)()).as_secs() + 1;
    advance(&session, &clock, seconds);

    let start = Instant::now();
    loop {
        match crate::backup::selection_lock(directory.path(), ID) {
            Ok(_) => break,
            Err(VaultError::Busy) if start.elapsed() < Duration::from_secs(2) => {
                thread::sleep(Duration::from_millis(5))
            }
            _ => panic!("restore expiry did not release the selection"),
        }
    }
    assert!(matches!(
        session.take_restore(|_| true, preview.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    assert_eq!(
        session.with_restore_preview(|_| true, preview.token, |_| ()),
        None
    );

    drop(session);
    let session = VaultSession::new(directory.path().to_owned(), ID, None).unwrap();
    let preview = session
        .preview_restore(|_| true, crate::RestoreArchive::open(&target).unwrap(), OLD)
        .unwrap();
    let confirming = session.take_restore(|_| true, preview.token).unwrap();
    session.system_event(SystemEvent::Suspend);
    assert_eq!(confirming.activate(), Err(VaultError::RestoreExpired));
    assert_eq!(
        crate::backup::generation(directory.path(), ID).unwrap(),
        None
    );
}

#[test]
fn configured_unlock_timeout_applies_after_vault_activity() {
    let (directory, original) = fixture();
    drop(original);
    let (session, time) = clocked(&directory, DEFAULT_IDLE);
    session
        .unlock_if(OLD, Some(Duration::from_secs(60)), |_| true)
        .unwrap();
    advance(&session, &time, 59);
    assert!(session.list_credentials("", 1, 0).is_ok());
    advance(&session, &time, 59);
    assert_eq!(session.status(), SessionStatus::Unlocked);
    advance(&session, &time, 1);
    assert_eq!(session.status(), SessionStatus::Locked);
}

#[test]
fn idle_timer_closes_an_unused_vault_at_the_exact_deadline() {
    let (directory, session) = fixture();
    drop(session);
    let (session, time) = clocked(&directory, DEFAULT_IDLE);
    session.unlock(OLD).unwrap();
    let admission = session.generation();
    advance(&session, &time, 299);
    assert_eq!(session.status(), SessionStatus::Unlocked);
    assert_eq!(
        session.while_unlocked(|current| current == admission, || ()),
        Some(())
    );
    advance(&session, &time, 1);

    // Poll the repository's ownership directly so no session status call can trigger expiry.
    let files = VaultFiles::new(&directory.path().join(ID.to_string()));
    let start = Instant::now();
    loop {
        match files.lock() {
            Ok(_) => break,
            Err(VaultError::Busy) if start.elapsed() < Duration::from_secs(2) => {
                thread::sleep(Duration::from_millis(5))
            }
            _ => panic!("idle timer did not release the vault"),
        }
    }
    assert_eq!(session.status(), SessionStatus::Locked);
    assert_eq!(
        session.while_unlocked(|current| current == admission, || ()),
        None
    );
    assert_eq!(
        session.unlock_with(
            None,
            |current| current == admission,
            || panic!("expired admission opened a vault")
        ),
        Err(SessionError::Locked),
    );
}

#[test]
fn only_successful_activity_extends_a_configured_timeout() {
    let (directory, session) = fixture();
    drop(session);
    assert!(matches!(
        VaultSession::new(
            directory.path().to_owned(),
            ID,
            Some(Duration::from_secs(59))
        ),
        Err(SessionError::Vault(VaultError::InvalidInput))
    ));
    assert!(matches!(
        VaultSession::new(
            directory.path().to_owned(),
            ID,
            Some(Duration::from_secs(3601))
        ),
        Err(SessionError::Vault(VaultError::InvalidInput))
    ));
    let (session, time) = clocked(&directory, MINIMUM_IDLE);
    session.unlock(OLD).unwrap();
    advance(&session, &time, 59);
    session.list_credentials("", 1, 0).unwrap();
    advance(&session, &time, 59);
    assert!(matches!(
        session.list_credentials("", 0, 0),
        Err(SessionError::Vault(VaultError::InvalidInput))
    ));
    assert_eq!(session.status(), SessionStatus::Unlocked);
    advance(&session, &time, 1);
    assert!(matches!(
        session.list_credentials("", 1, 0),
        Err(SessionError::Locked)
    ));
}

#[test]
fn a_lock_during_unlock_or_a_read_discards_the_in_flight_result() {
    let (directory, session) = fixture();
    let unlocked = session.unlock_with(
        None,
        |_| true,
        || {
            let vault = Vault::open(directory.path(), ID, OLD)?;
            assert_eq!(
                session.unlock_with(None, |_| true, || panic!("second authentication admitted")),
                Err(SessionError::Busy)
            );
            session.system_event(SystemEvent::Suspend);
            Ok(vault)
        },
    );
    assert_eq!(unlocked, Err(SessionError::Locked));
    session.system_event(SystemEvent::Resume);
    assert_eq!(session.status(), SessionStatus::Locked);
    session.unlock(OLD).unwrap();
    let result = session.with_vault(false, |vault| {
        let metadata = vault.list_credentials("", 1, 0)?;
        session.system_event(SystemEvent::SessionLocked);
        Ok(metadata)
    });
    assert!(matches!(result, Err(SessionError::Locked)));
    session.system_event(SystemEvent::SessionUnlocked);
    assert_eq!(session.status(), SessionStatus::Locked);
    drop(session);
    let restarted = VaultSession::new(directory.path().to_owned(), ID, None).unwrap();
    assert_eq!(restarted.status(), SessionStatus::Locked);
    assert!(Vault::open(directory.path(), ID, OLD).is_ok());
}

#[test]
fn an_admitted_write_can_commit_during_lock_without_returning_its_payload() {
    let (_directory, session) = fixture();
    session.unlock(OLD).unwrap();
    let changed = session.with_vault(true, |vault| {
        let result = vault.create_credential(CredentialInput {
            title: "Synthetic write completed while locking",
            username: "fixture-user@example.invalid",
            password: b"synthetic committed value",
            notes: &[],
            favorite: false,
            origins: &[],
        });
        session.lock();
        result
    });
    assert_eq!(changed, Err(SessionError::CommittedWhileLocking));
    assert_eq!(session.status(), SessionStatus::Locked);
    session.unlock(OLD).unwrap();
    assert_eq!(
        session
            .list_credentials("Synthetic write", 10, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn passphrase_backoff_caps_and_measures_from_authentication_completion() {
    let (directory, session) = fixture();
    drop(session);
    let (session, time) = clocked(&directory, DEFAULT_IDLE);
    for seconds in [1, 2, 4, 8, 16, 30, 30] {
        assert_eq!(
            session.unlock_with(
                None,
                |_| true,
                || {
                    advance(&session, &time, 5);
                    Err(VaultError::Authentication)
                }
            ),
            Err(SessionError::Vault(VaultError::Authentication))
        );
        session.lock();
        assert_eq!(
            session.unlock_with(None, |_| true, || panic!("authentication before deadline")),
            Err(SessionError::RetryAfter(Duration::from_secs(seconds)))
        );
        advance(&session, &time, seconds);
    }
    session.unlock(OLD).unwrap();
    assert_eq!(
        session.change_passphrase(NEW, OLD),
        Err(SessionError::Vault(VaultError::Authentication))
    );
    assert_eq!(
        session.change_with(OLD, NEW, |_, _| panic!("change authenticated during delay")),
        Err(SessionError::RetryAfter(Duration::from_secs(1)))
    );
    session.lock();
    assert_eq!(
        session.unlock_with(None, |_| true, || panic!("delay was reset by lock")),
        Err(SessionError::RetryAfter(Duration::from_secs(1)))
    );
}

#[test]
fn wrapper_change_reconciles_reports_of_failure_and_fails_closed_when_uncertain() {
    let (directory, session) = fixture();
    session.unlock(OLD).unwrap();
    let wrapper = directory.path().join(ID.to_string()).join("key.wrap");
    let original = fs::read(&wrapper).unwrap();
    assert_eq!(
        session.change_with(OLD, NEW, |_, _| Err(VaultError::Storage)),
        Err(SessionError::Vault(VaultError::Storage))
    );
    assert_eq!(session.status(), SessionStatus::Unlocked);
    assert_eq!(fs::read(&wrapper).unwrap(), original);

    // Simulate an OS error after replacement already happened, using a synthetic fixture.
    session
        .change_with(OLD, NEW, |source, target| {
            assert!(matches!(
                Vault::open(directory.path(), ID, OLD),
                Err(VaultError::Busy)
            ));
            crate::storage::replace_file(source, target)?;
            Err(VaultError::Storage)
        })
        .unwrap();
    assert_eq!(session.status(), SessionStatus::Locked);
    session.unlock(NEW).unwrap();

    assert_eq!(
        session.change_with(NEW, OLD, |_, target| {
            fs::write(target, b"synthetic interrupted replacement")?;
            Err(VaultError::Storage)
        }),
        Err(SessionError::UncertainPassphraseChange)
    );
    assert_eq!(session.status(), SessionStatus::Locked);
    assert!(matches!(
        session.list_credentials("", 1, 0),
        Err(SessionError::Locked)
    ));
}

#[test]
fn windows_sharing_denial_preserves_the_original_pair() {
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let (directory, session) = fixture();
    session.unlock(OLD).unwrap();
    let vault = directory.path().join(ID.to_string());
    let wrapper = vault.join("key.wrap");
    let original = fs::read(&wrapper).unwrap();
    let database = fs::read(vault.join("vault.db")).unwrap();
    let deny_replacement = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&wrapper)
        .unwrap();
    assert_eq!(
        session.change_passphrase(OLD, NEW),
        Err(SessionError::Vault(VaultError::Storage))
    );
    drop(deny_replacement);
    assert_eq!(session.status(), SessionStatus::Unlocked);
    assert_eq!(fs::read(wrapper).unwrap(), original);
    assert_eq!(fs::read(vault.join("vault.db")).unwrap(), database);
    session.lock();
    assert!(Vault::open(directory.path(), ID, OLD).is_ok());
}
