use std::fs;

use crate::{
    PrimaryVault, PrimaryVaultStatus, ProtectedVaultDirectory, SessionError, SystemEvent,
    VaultError,
};

const SAMPLE: &[u8] = b"public synthetic onboarding fixture";

#[test]
fn primary_backup_requires_current_locked_admission_and_keeps_existing_file() {
    let temp = tempfile::tempdir().unwrap();
    let root = ProtectedVaultDirectory::open_or_create(&temp.path().join("source")).unwrap();
    let owner = PrimaryVault::open(root).unwrap();
    owner.create(SAMPLE).unwrap();
    let locked = owner.admission();
    owner.unlock(SAMPLE, locked).unwrap();
    let name = std::ffi::OsStr::new("sample.pmbk");
    assert!(matches!(
        owner.prepare_backup_destination(owner.admission(), temp.path()),
        Err(SessionError::AlreadyUnlocked)
    ));
    owner.lock();
    assert!(matches!(
        owner.prepare_backup_destination(locked, temp.path()),
        Err(SessionError::Locked)
    ));
    assert!(!temp.path().join("Password Manager Backups").exists());
    let admission = owner.admission();
    assert!(matches!(
        owner.prepare_backup_destination(admission, &temp.path().join("source")),
        Err(SessionError::Vault(VaultError::InvalidPath))
    ));
    let unsafe_folder = temp.path().join("unsafe");
    fs::create_dir(&unsafe_folder).unwrap();
    fs::create_dir(unsafe_folder.join("Password Manager Backups")).unwrap();
    assert!(matches!(
        owner.prepare_backup_destination(admission, &unsafe_folder),
        Err(SessionError::Vault(VaultError::InvalidPath))
    ));
    let chosen = temp.path().join("selected");
    fs::create_dir(&chosen).unwrap();
    let destination = owner
        .prepare_backup_destination(admission, &chosen)
        .unwrap();
    assert!(fs::rename(&chosen, temp.path().join("replacement")).is_err());
    owner
        .backup_sample(admission, SAMPLE, &destination, name)
        .unwrap();
    let target = chosen.join("Password Manager Backups").join(name);
    let original = fs::read(&target).unwrap();
    assert!(original.starts_with(b"PMBK"));
    assert!(matches!(
        owner.backup_sample(admission, SAMPLE, &destination, name),
        Err(SessionError::Vault(VaultError::AlreadyExists))
    ));
    assert!(original == fs::read(target).unwrap());
}

#[test]
fn changing_metadata_preserves_the_existing_secret_fields() {
    use crate::{CredentialFields, CredentialInput, Vault, new_vault_id};

    let temp = tempfile::tempdir().unwrap();
    let vault_id = new_vault_id().unwrap();
    Vault::create(temp.path(), vault_id, SAMPLE).unwrap();
    let mut vault = Vault::open(temp.path(), vault_id, SAMPLE).unwrap();
    let password = b"synthetic record password";
    let notes = b"synthetic record notes";
    let id = vault
        .create_credential(CredentialInput {
            title: "Old title",
            username: "sample",
            favorite: false,
            origins: &["https://old.example.test"],
            password,
            notes,
        })
        .unwrap();
    vault
        .update_metadata(
            id,
            1,
            CredentialFields {
                title: "New title",
                username: "sample",
                favorite: true,
                origins: &["https://new.example.test"],
            },
        )
        .unwrap();
    let (stored_password, stored_notes): (Vec<u8>, Vec<u8>) = vault
        .connection
        .query_row(
            "SELECT password, notes FROM credentials WHERE id = ?1",
            [id.as_bytes().as_slice()],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert!(stored_password == password && stored_notes == notes);
}

#[test]
fn active_generation_can_search_and_edit_metadata_and_lock_revokes_it() {
    use crate::CredentialFields;
    let temp = tempfile::tempdir().unwrap();
    let root = ProtectedVaultDirectory::open_or_create(&temp.path().join("fixture")).unwrap();
    let owner = PrimaryVault::open(root).unwrap();
    owner.create(SAMPLE).unwrap();
    let locked_admission = owner.admission();
    owner.unlock(SAMPLE, locked_admission).unwrap();
    let admission = owner.admission();
    assert!(matches!(
        owner.records(locked_admission, "", 25, 0),
        Err(SessionError::Locked)
    ));
    assert_eq!(owner.with_active_admission(locked_admission, || true), None);
    assert_eq!(owner.with_active_admission(admission, || true), Some(true));
    let fields = CredentialFields {
        title: "Sample mail",
        username: "fixture",
        favorite: false,
        origins: &["https://mail.example.test"],
    };
    let id = owner
        .add_record(admission, fields, b"native record fixture")
        .unwrap();
    let details = owner.record(admission, id).unwrap().unwrap();
    assert_eq!(details.origins, ["https://mail.example.test"]);
    let revision = details.metadata.revision;
    assert_eq!(owner.records(admission, "MAIL", 25, 0).unwrap().len(), 1);
    let changed = CredentialFields {
        title: "Sample archive",
        favorite: true,
        ..fields
    };
    owner.edit_record(admission, id, revision, changed).unwrap();
    assert!(matches!(
        owner.edit_record(admission, id, revision, fields),
        Err(SessionError::Vault(VaultError::Conflict))
    ));
    assert_eq!(
        owner.records(admission, "archive", 25, 0).unwrap()[0].title,
        "Sample archive"
    );
    owner.lock();
    assert_eq!(owner.with_active_admission(admission, || true), None);
    assert!(matches!(
        owner.record(admission, id),
        Err(SessionError::Locked)
    ));
    assert!(matches!(
        owner.records(owner.admission(), "", 25, 0),
        Err(SessionError::Locked)
    ));
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    assert!(matches!(
        owner.edit_record(admission, id, revision + 1, fields),
        Err(SessionError::Locked)
    ));
}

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
