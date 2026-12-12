use std::fs;

use crate::{
    PrimaryVault, PrimaryVaultStatus, ProtectedVaultDirectory, SessionError, SystemEvent,
    VaultError,
};

const SAMPLE: &[u8] = b"public synthetic onboarding fixture";

#[test]
fn creates_once_restarts_locked_and_requires_the_right_passphrase() {
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("fixture");
    let open = || PrimaryVault::open(ProtectedVaultDirectory::open_or_create(&path).unwrap());
    {
        let owner = open().unwrap();
        assert_eq!(owner.status(), PrimaryVaultStatus::Missing);
        assert!(matches!(open(), Err(VaultError::Busy)));
        let lease = path.join(format!(".selection-{}.lock", crate::Uuid::nil()));
        assert!(fs::rename(lease, path.join("renamed-lease")).is_err());
        owner.create(SAMPLE).unwrap();
        assert!(owner.create(SAMPLE).is_err());
        assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
        owner.unlock(SAMPLE, owner.admission()).unwrap();
        assert_eq!(owner.status(), PrimaryVaultStatus::Unlocked);
    }
    let owner = open().unwrap();
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    assert!(matches!(
        owner.unlock(b"wrong synthetic sample", owner.admission()),
        Err(SessionError::Vault(VaultError::Authentication))
    ));
    assert!(matches!(
        owner.unlock(SAMPLE, owner.admission()),
        Err(SessionError::RetryAfter(_))
    ));
}

#[test]
fn revokes_pending_admission_and_requires_resumed_unlocked_windows_session() {
    let temp = tempfile::tempdir().unwrap();
    let owner = PrimaryVault::open(
        ProtectedVaultDirectory::open_or_create(&temp.path().join("fixture")).unwrap(),
    )
    .unwrap();
    owner.create(SAMPLE).unwrap();
    let before_lock = owner.admission();
    owner.lock();
    assert!(matches!(
        owner.unlock(SAMPLE, before_lock),
        Err(SessionError::Locked)
    ));
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    owner.system_event(SystemEvent::SessionLocked);
    owner.system_event(SystemEvent::Suspend);
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    owner.system_event(SystemEvent::Resume);
    assert!(matches!(
        owner.unlock(SAMPLE, owner.admission()),
        Err(SessionError::Locked)
    ));
    owner.system_event(SystemEvent::SessionUnlocked);
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    owner.lock();
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
}

#[test]
fn refuses_an_incomplete_selection_without_recreating_it() {
    let temp = tempfile::tempdir().unwrap();
    let root = ProtectedVaultDirectory::open_or_create(&temp.path().join("fixture")).unwrap();
    let primary = root.path().join("primary");
    fs::create_dir(&primary).unwrap();
    let marker = primary.join("vault-id");
    fs::write(&marker, b"truncated").unwrap();
    assert!(matches!(
        PrimaryVault::open(root),
        Err(VaultError::Integrity)
    ));
    assert_eq!(fs::read(marker).unwrap(), b"truncated");
}

#[test]
fn rejects_a_valid_marker_with_no_repository() {
    let temp = tempfile::tempdir().unwrap();
    let root = ProtectedVaultDirectory::open_or_create(&temp.path().join("fixture")).unwrap();
    let primary = root.path().join("primary");
    fs::create_dir(&primary).unwrap();
    let id = crate::new_vault_id().unwrap();
    let marker = primary.join("vault-id");
    fs::write(&marker, id.as_bytes()).unwrap();
    assert!(matches!(
        PrimaryVault::open(root),
        Err(VaultError::Integrity)
    ));
    assert_eq!(fs::read(marker).unwrap(), id.as_bytes());
}
