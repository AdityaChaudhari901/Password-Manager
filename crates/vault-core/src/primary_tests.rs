use std::fs;

use crate::{
    PrimaryVault, PrimaryVaultStatus, ProtectedVaultDirectory, SessionError, SystemEvent,
    VaultError,
};

const SAMPLE: &[u8] = b"public synthetic onboarding fixture";

#[test]
fn desktop_settings_survive_restart_and_reject_revoked_saves() {
    use crate::{DesktopSettings, DesktopTheme};

    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("fixture");
    let open =
        || PrimaryVault::open(ProtectedVaultDirectory::open_or_create(&root).unwrap()).unwrap();
    let owner = open();
    let default = owner.settings().unwrap();
    assert_eq!(default.theme, DesktopTheme::System);
    assert_eq!(default.idle_minutes, 5);

    let dark = DesktopSettings {
        theme: DesktopTheme::Dark,
        idle_minutes: 1,
    };
    owner.save_settings(owner.admission(), dark).unwrap();
    owner.create(SAMPLE).unwrap();
    let locked = owner.admission();
    owner.unlock(SAMPLE, locked).unwrap();
    assert!(matches!(
        owner.save_settings(owner.admission(), default),
        Err(SessionError::Locked)
    ));
    owner.lock();
    assert!(matches!(
        owner.save_settings(locked, default),
        Err(SessionError::Locked)
    ));
    drop(owner);

    let owner = open();
    assert_eq!(owner.settings().unwrap(), dark);
    assert!(matches!(
        owner.save_settings(
            owner.admission(),
            DesktopSettings {
                idle_minutes: 61,
                ..dark
            }
        ),
        Err(SessionError::Vault(VaultError::InvalidInput))
    ));
    owner.save_settings(owner.admission(), default).unwrap();
    assert_eq!(owner.settings().unwrap(), default);
    fs::write(root.join("settings.json"), vec![b' '; 1025]).unwrap();
    assert_eq!(owner.settings(), Err(VaultError::InvalidInput));
    fs::write(root.join("settings.json"), br#"["dark",60]"#).unwrap();
    assert_eq!(owner.settings(), Err(VaultError::InvalidInput));
    owner.save_settings(owner.admission(), dark).unwrap();
    assert_eq!(owner.settings().unwrap(), dark);
}

#[test]
fn first_run_restore_publishes_authenticated_vault_only_after_confirmation() {
    use crate::{RestoreArchive, Vault};

    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source");
    fs::create_dir(&source).unwrap();
    let id = crate::new_vault_id().unwrap();
    Vault::create(&source, id, SAMPLE).unwrap();
    let mut vault = Vault::open(&source, id, SAMPLE).unwrap();
    let record = vault
        .create_credential(crate::CredentialInput {
            title: "First-run fixture",
            username: "sample",
            password: b"sample-only",
            notes: &[],
            favorite: false,
            origins: &[],
        })
        .unwrap();
    drop(vault);
    let file = temp.path().join("onboarding.pmbk");
    crate::create_backup(&source, id, SAMPLE, &file).unwrap();
    let nil_root = temp.path().join("nil-source");
    fs::create_dir(&nil_root).unwrap();
    Vault::create(&nil_root, crate::Uuid::nil(), SAMPLE).unwrap();
    let nil_file = nil_root.join("nil.pmbk");
    crate::create_backup(&nil_root, crate::Uuid::nil(), SAMPLE, &nil_file).unwrap();
    let root = temp.path().join("target");
    let open =
        || PrimaryVault::open(ProtectedVaultDirectory::open_or_create(&root).unwrap()).unwrap();
    let owner = open();
    let admission = owner.admission();
    assert!(matches!(
        owner.preview_restore(admission, RestoreArchive::open(&nil_file).unwrap(), SAMPLE),
        Err(SessionError::Vault(VaultError::InvalidPair))
    ));
    assert!(!root.join("primary").exists());
    let preview = || {
        owner
            .preview_restore(
                owner.admission(),
                RestoreArchive::open(&file).unwrap(),
                SAMPLE,
            )
            .unwrap()
    };

    let cancelled = preview();
    assert_eq!(cancelled.summary.vault_id, id);
    assert_eq!(cancelled.summary.credentials, 1);
    assert_eq!(owner.status(), PrimaryVaultStatus::Missing);
    assert!(!root.join("primary").exists());
    owner.cancel_restore(admission, cancelled.token).unwrap();
    assert!(matches!(
        owner.confirm_restore(admission, cancelled.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    let revoked = preview();
    owner.system_event(SystemEvent::Suspend);
    owner.system_event(SystemEvent::Resume);
    assert!(matches!(
        owner.confirm_restore(owner.admission(), revoked.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    assert!(!root.join("primary").exists());

    let accepted = preview();
    owner
        .confirm_restore(owner.admission(), accepted.token)
        .unwrap();
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    assert!(matches!(
        owner.confirm_restore(owner.admission(), accepted.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    drop(owner);
    let owner = open();
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    assert_eq!(
        owner
            .record(owner.admission(), record)
            .unwrap()
            .unwrap()
            .metadata
            .title,
        "First-run fixture"
    );
    drop(owner);

    let competing_root = temp.path().join("competing");
    let competing =
        PrimaryVault::open(ProtectedVaultDirectory::open_or_create(&competing_root).unwrap())
            .unwrap();
    let accepted = competing
        .preview_restore(
            competing.admission(),
            RestoreArchive::open(&file).unwrap(),
            SAMPLE,
        )
        .unwrap();
    competing.create(SAMPLE).unwrap();
    let marker = competing_root.join("primary").join("vault-id");
    let created_id = fs::read(&marker).unwrap();
    assert!(created_id.as_slice() != id.as_bytes());
    assert!(matches!(
        competing.confirm_restore(competing.admission(), accepted.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    assert_eq!(fs::read(marker).unwrap(), created_id);
    drop(competing);

    let collision_root = temp.path().join("collision");
    let collision =
        PrimaryVault::open(ProtectedVaultDirectory::open_or_create(&collision_root).unwrap())
            .unwrap();
    let accepted = collision
        .preview_restore(
            collision.admission(),
            RestoreArchive::open(&file).unwrap(),
            SAMPLE,
        )
        .unwrap();
    let occupied = collision_root.join("primary");
    fs::create_dir(&occupied).unwrap();
    let sentinel = occupied.join("fixture-marker");
    fs::write(&sentinel, b"keep this fixture").unwrap();
    assert!(matches!(
        collision.confirm_restore(collision.admission(), accepted.token),
        Err(SessionError::Vault(VaultError::AlreadyExists))
    ));
    assert_eq!(fs::read(sentinel).unwrap(), b"keep this fixture");
}

#[test]
fn restore_preview_is_revocable_and_commits_only_the_confirmed_stage() {
    use crate::CredentialFields;
    let temp = tempfile::tempdir().unwrap();
    let root = ProtectedVaultDirectory::open_or_create(&temp.path().join("source")).unwrap();
    let owner = PrimaryVault::open(root).unwrap();
    owner.create(SAMPLE).unwrap();
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    let fields = |title| CredentialFields {
        title,
        username: "fixture",
        favorite: false,
        origins: &[],
    };
    let id = owner
        .add_record(owner.admission(), fields("Backed up"), b"sample-only")
        .unwrap();
    owner.lock();
    let destination = owner
        .prepare_backup_destination(owner.admission(), temp.path())
        .unwrap();
    let filename = std::ffi::OsStr::new("sample.pmbk");
    owner
        .backup_sample(owner.admission(), SAMPLE, &destination, filename)
        .unwrap();
    let path = destination.path().join(filename);
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    owner
        .edit_record(owner.admission(), id, 1, fields("Later edit"))
        .unwrap();
    owner.lock();
    let admission = owner.admission();
    let input = crate::RestoreArchive::open(&path).unwrap();
    let moved = path.with_file_name("moved.pmbk");
    assert!(fs::rename(&path, &moved).is_err());
    let stale = owner.preview_restore(admission, input, SAMPLE).unwrap();
    assert_eq!(stale.summary.credentials, 1);
    owner.lock();
    assert!(matches!(
        owner.confirm_restore(admission, stale.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    let admission = owner.admission();
    let current = owner
        .preview_restore(
            admission,
            crate::RestoreArchive::open(&path).unwrap(),
            SAMPLE,
        )
        .unwrap();
    assert!(matches!(
        owner.confirm_restore(admission, stale.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    let previous = temp
        .path()
        .join("source")
        .join("primary")
        .join(current.summary.vault_id.to_string())
        .join("vault.db");
    let preserved = fs::read(&previous).unwrap();
    fs::rename(&path, &moved).unwrap();
    fs::write(&path, b"invalid replacement fixture").unwrap();
    owner.confirm_restore(admission, current.token).unwrap();
    assert!(preserved == fs::read(previous).unwrap());
    assert!(matches!(
        owner.confirm_restore(admission, current.token),
        Err(SessionError::Vault(VaultError::RestoreExpired))
    ));
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    owner.unlock(SAMPLE, owner.admission()).unwrap();
    assert_eq!(
        owner
            .record(owner.admission(), id)
            .unwrap()
            .unwrap()
            .metadata
            .title,
        "Backed up"
    );
}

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
