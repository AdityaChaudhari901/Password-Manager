use super::*;
use crate::{CredentialInput, Vault, VaultSession};
use std::fs;

const ID: Uuid = Uuid::from_u128(0x00112233445566778899aabbccddeeff);
const OTHER: Uuid = Uuid::from_u128(0x11112233445566778899aabbccddeeff);
const PASS: &[u8] = b"synthetic master passphrase";
const CHANGED: &[u8] = b"new synthetic master passphrase";
const SENTINEL: &[u8] = b"backup-only-credential-sentinel-4b721bc0";

fn item(title: &str) -> CredentialInput<'_> {
    CredentialInput {
        title,
        username: "fixture@example.invalid",
        password: SENTINEL,
        notes: &[],
        favorite: false,
        origins: &["https://fixture.example.invalid"],
    }
}

#[test]
fn encrypted_archive_round_trips_and_refuses_to_overwrite_a_backup() {
    let source = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let archive = source.path().join("backup.pmbk");
    Vault::create(source.path(), ID, PASS).unwrap();
    let mut vault = Vault::open(source.path(), ID, PASS).unwrap();
    let item_id = vault.create_credential(item("Before backup")).unwrap();
    assert_eq!(
        create_backup(source.path(), ID, PASS, &archive),
        Err(VaultError::Busy)
    );
    drop(vault);
    create_backup(source.path(), ID, PASS, &archive).unwrap();
    let bytes = fs::read(&archive).unwrap();
    assert!(
        !bytes
            .windows(SENTINEL.len())
            .any(|window| window == SENTINEL)
    );
    assert_eq!(
        create_backup(source.path(), ID, PASS, &archive),
        Err(VaultError::AlreadyExists)
    );
    assert_eq!(fs::read(&archive).unwrap(), bytes);
    let pending = stage_restore(destination.path(), &archive, PASS).unwrap();
    assert_eq!(pending.summary().vault_id, ID);
    assert_eq!(pending.summary().credentials, 1);
    assert_eq!(
        Vault::create(destination.path(), ID, PASS),
        Err(VaultError::Busy)
    );
    let staged_bytes =
        fs::read(pending.stage.path().join(ID.to_string()).join("vault.db")).unwrap();
    assert!(
        !staged_bytes
            .windows(SENTINEL.len())
            .any(|bytes| bytes == SENTINEL)
    );
    fs::write(&archive, b"synthetic input changed after verification").unwrap();
    pending.activate().unwrap();

    let session = VaultSession::new(destination.path().to_owned(), ID, None).unwrap();
    session.unlock(PASS).unwrap();
    assert_eq!(
        session.get_metadata(item_id).unwrap().unwrap().title,
        "Before backup"
    );
    drop(session);
    assert_eq!(
        Vault::create(destination.path(), ID, PASS),
        Err(VaultError::AlreadyExists)
    );
}

#[test]
fn malformed_backup_or_mixed_same_key_components_never_activate() {
    let source = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let archive = source.path().join("backup.pmbk");
    Vault::create(source.path(), ID, PASS).unwrap();
    create_backup(source.path(), ID, PASS, &archive).unwrap();
    let bytes = fs::read(&archive).unwrap();
    assert!(matches!(
        stage_restore(destination.path(), &archive, CHANGED),
        Err(VaultError::Authentication)
    ));
    let mismatched = VaultSession::new(destination.path().to_owned(), OTHER, None).unwrap();
    assert!(matches!(
        mismatched.stage_restore(&archive, PASS),
        Err(crate::SessionError::Vault(VaultError::InvalidPair))
    ));
    for index in [4, 21, 29, 146, bytes.len() - 1] {
        let mut changed = bytes.clone();
        changed[index] ^= 1;
        fs::write(&archive, changed).unwrap();
        assert!(stage_restore(destination.path(), &archive, PASS).is_err());
    }
    for bad in [
        &bytes[..bytes.len() - 1],
        &[bytes.clone(), vec![0]].concat(),
    ] {
        fs::write(&archive, bad).unwrap();
        assert!(stage_restore(destination.path(), &archive, PASS).is_err());
    }
    let session = VaultSession::new(source.path().to_owned(), ID, None).unwrap();
    session.unlock(PASS).unwrap();
    session.change_passphrase(PASS, CHANGED).unwrap();
    let mut mixed = bytes;
    mixed[37..146]
        .copy_from_slice(&fs::read(source.path().join(ID.to_string()).join("key.wrap")).unwrap());
    fs::write(&archive, mixed).unwrap();
    assert!(matches!(
        stage_restore(destination.path(), &archive, CHANGED),
        Err(VaultError::Integrity)
    ));
    assert_eq!(fs::read_dir(destination.path()).unwrap().count(), 0);
}

#[test]
fn restore_switch_retains_previous_encrypted_generation() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.join("backup.pmbk");
    Vault::create(root, ID, PASS).unwrap();
    let mut old = Vault::open(root, ID, PASS).unwrap();
    let id = old.create_credential(item("Original title")).unwrap();
    drop(old);
    create_backup(root, ID, PASS, &path).unwrap();
    let mut old = Vault::open(root, ID, PASS).unwrap();
    old.update_credential(id, 1, item("Modified title"))
        .unwrap();
    drop(old);
    let old_path = root.join(ID.to_string()).join("vault.db");
    let original_bytes = fs::read(&old_path).unwrap();
    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();
    session
        .stage_restore(&path, PASS)
        .unwrap()
        .activate()
        .unwrap();
    assert_eq!(fs::read(&old_path).unwrap(), original_bytes);
    session.unlock(PASS).unwrap();
    assert_eq!(
        session.get_metadata(id).unwrap().unwrap().title,
        "Original title"
    );
}

#[test]
fn a_partial_archive_write_publishes_nothing_and_preserves_the_source() {
    use std::io::{self, Write};

    struct FullAfterHeader<'a>(&'a mut File, usize);
    impl Write for FullAfterHeader<'_> {
        fn write(&mut self, input: &[u8]) -> io::Result<usize> {
            if self.1 == 0 {
                return Err(io::ErrorKind::StorageFull.into());
            }
            let limit = input.len().min(self.1);
            let written = self.0.write(&input[..limit])?;
            self.1 -= written;
            Ok(written)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.0.flush()
        }
    }

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    Vault::create(root, ID, PASS).unwrap();
    let original = fs::read(root.join(ID.to_string()).join("vault.db")).unwrap();
    let reserved = root.join(ID.to_string()).join("vault.db-journal");
    assert_eq!(
        create_backup(root, ID, PASS, &reserved),
        Err(VaultError::InvalidPath)
    );
    assert!(!reserved.exists());
    let target = root.join("partial.pmbk");
    let failed = create_backup_with(
        root,
        ID,
        PASS,
        &target,
        |source, id, now, key, file| {
            archive::write(source, id, now, key, &mut FullAfterHeader(file, 256))
        },
        storage::publish_file,
    );
    assert_eq!(failed, Err(VaultError::Storage));
    assert!(!target.exists());
    let denied = create_backup_checked(root, ID, PASS, &target, |_pending, _target| {
        Err(VaultError::AdmissionRevoked)
    });
    assert_eq!(denied, Err(VaultError::AdmissionRevoked));
    assert!(!target.exists());
    assert_eq!(
        fs::read(root.join(ID.to_string()).join("vault.db")).unwrap(),
        original
    );
    assert!(Vault::open(root, ID, PASS).is_ok());
}

#[test]
fn a_blocked_windows_switch_preserves_the_selected_generation() {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let path = root.join("backup.pmbk");
    Vault::create(root, ID, PASS).unwrap();
    create_backup(root, ID, PASS, &path).unwrap();
    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();
    session
        .stage_restore(&path, PASS)
        .unwrap()
        .activate()
        .unwrap();
    session.unlock(PASS).unwrap();
    let item_id = session
        .create_credential(item("Current generation"))
        .unwrap();
    drop(session);
    let pointer = active_path(root, ID);
    let original = fs::read(&pointer).unwrap();
    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();
    let staged = session.stage_restore(&path, PASS).unwrap();
    assert!(matches!(Vault::open(root, ID, PASS), Err(VaultError::Busy)));
    let denied = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&pointer)
        .unwrap();
    assert_eq!(staged.activate(), Err(VaultError::Storage));
    drop(denied);
    assert_eq!(fs::read(&pointer).unwrap(), original);
    session.unlock(PASS).unwrap();
    assert_eq!(
        session.get_metadata(item_id).unwrap().unwrap().title,
        "Current generation"
    );
}

#[test]
fn lock_expiry_and_lost_selection_never_silently_activate_or_fall_back() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let input = root.join("backup.pmbk");
    Vault::create(root, ID, PASS).unwrap();
    create_backup(root, ID, PASS, &input).unwrap();
    let original = fs::read(root.join(ID.to_string()).join("vault.db")).unwrap();
    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();

    let revoked = session.stage_restore(&input, PASS).unwrap();
    session.lock();
    assert_eq!(revoked.activate(), Err(VaultError::RestoreExpired));
    let mut expired = session.stage_restore(&input, PASS).unwrap();
    expired.expires_at = Instant::now();
    assert_eq!(expired.activate(), Err(VaultError::RestoreExpired));
    assert!(!active_path(root, ID).exists());

    session
        .stage_restore(&input, PASS)
        .unwrap()
        .activate()
        .unwrap();
    let failed = session
        .stage_restore(&input, PASS)
        .unwrap()
        .activate_with(|_, target| {
            fs::remove_file(target)?;
            Err(VaultError::Storage)
        });
    assert_eq!(failed, Err(VaultError::Integrity));
    assert!(matches!(
        Vault::open(root, ID, PASS),
        Err(VaultError::Integrity)
    ));
    assert_eq!(
        fs::read(root.join(ID.to_string()).join("vault.db")).unwrap(),
        original
    );
}

#[test]
fn restoration_migrates_a_supported_older_schema_and_keeps_failure_off_the_live_pair() {
    use password_manager_crypto_core::unwrap_key;

    let source = tempfile::tempdir().unwrap();
    let destination = tempfile::tempdir().unwrap();
    let source_root = source.path();
    let root = destination.path();
    Vault::create(source_root, ID, PASS).unwrap();
    let mut legacy = Vault::open(source_root, ID, PASS).unwrap();
    let entry = legacy
        .create_credential(item("Legacy restored entry"))
        .unwrap();
    legacy.connection.execute_batch("DROP INDEX credential_origins_by_origin; DELETE FROM schema_migrations WHERE version = 2;").unwrap();
    drop(legacy);
    let files = VaultFiles::new(&source_root.join(ID.to_string()));
    let key = unwrap_key(PASS, ID.as_bytes(), &files.read_wrapper().unwrap()).unwrap();
    let good = source_root.join("legacy.pmbk");
    archive::write(
        &files,
        ID,
        1_700_000_000,
        &key,
        &mut File::create_new(&good).unwrap(),
    )
    .unwrap();
    let stage = stage_restore(root, &good, PASS).unwrap();
    let premigration = stage
        .stage
        .path()
        .join(ID.to_string())
        .join("pre-migration-1")
        .join("vault.db");
    assert!(
        !fs::read(premigration)
            .unwrap()
            .windows(SENTINEL.len())
            .any(|bytes| bytes == SENTINEL)
    );
    stage.activate().unwrap();

    let live = Vault::open(root, ID, PASS).unwrap();
    assert_eq!(
        live.get_metadata(entry).unwrap().unwrap().title,
        "Legacy restored entry"
    );
    let live_database = live.directory.join("vault.db");
    let original = fs::read(&live_database).unwrap();
    drop(live);
    let pointer = fs::read(active_path(root, ID)).unwrap();
    let writer =
        connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_WRITE, &key).unwrap();
    writer.execute_batch("CREATE TRIGGER fixture_abort_restore_migration BEFORE INSERT ON schema_migrations WHEN NEW.version = 2 BEGIN SELECT RAISE(ABORT, 'synthetic restore migration failure'); END;").unwrap();
    writer.close().map_err(|(_, error)| error).unwrap();
    let bad = source_root.join("bad-legacy.pmbk");
    archive::write(
        &files,
        ID,
        1_700_000_000,
        &key,
        &mut File::create_new(&bad).unwrap(),
    )
    .unwrap();
    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();
    assert!(session.stage_restore(&bad, PASS).is_err());
    assert_eq!(fs::read(&live_database).unwrap(), original);
    assert_eq!(fs::read(active_path(root, ID)).unwrap(), pointer);
    session.unlock(PASS).unwrap();
}
