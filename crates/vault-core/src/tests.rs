use super::*;
use std::fs;

const ONE: Uuid = Uuid::from_u128(0x00112233445546778899aabbccddeeff);
const TWO: Uuid = Uuid::from_u128(0x10112233445546778899aabbccddeeff);
const PASS: &[u8] = b"synthetic vault master fixture";

#[test]
fn create_reopens_an_encrypted_pair_and_refuses_to_replace_it() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    Vault::create(root, ONE, PASS).unwrap();
    let vault = root.join(ONE.to_string());
    let wrapper = fs::read(vault.join("key.wrap")).unwrap();
    let database = fs::read(vault.join("vault.db")).unwrap();
    assert_eq!(wrapper.len(), 109);
    assert!(!database.starts_with(b"SQLite format 3\0"));
    assert!(Vault::open(root, ONE, PASS).is_ok());
    assert_eq!(
        Vault::create(root, ONE, b"other synthetic phrase"),
        Err(VaultError::AlreadyExists)
    );
    assert_eq!(fs::read(vault.join("key.wrap")).unwrap(), wrapper);
    assert_eq!(fs::read(vault.join("vault.db")).unwrap(), database);
}

#[test]
fn rejected_opens_never_create_or_replace_the_database() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Missing)
    ));
    assert!(!root.join(ONE.to_string()).exists());
    Vault::create(root, ONE, PASS).unwrap();
    Vault::create(root, TWO, PASS).unwrap();
    let first = root.join(ONE.to_string());
    let second = root.join(TWO.to_string());
    let database = fs::read(first.join("vault.db")).unwrap();
    let wrapper = fs::read(first.join("key.wrap")).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, b"wrong synthetic passphrase"),
        Err(VaultError::Authentication)
    ));
    let saved_database = first.join("fixture-database-copy");
    fs::rename(first.join("vault.db"), &saved_database).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Missing)
    ));
    assert!(!first.join("vault.db").exists());
    fs::rename(saved_database, first.join("vault.db")).unwrap();
    fs::copy(second.join("key.wrap"), first.join("key.wrap")).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::InvalidPair)
    ));
    fs::write(first.join("key.wrap"), [0; 110]).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::InvalidPair)
    ));
    fs::write(first.join("key.wrap"), &wrapper[..108]).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::InvalidPair)
    ));
    assert_eq!(fs::read(first.join("vault.db")).unwrap(), database);

    fs::write(first.join("key.wrap"), wrapper).unwrap();
    let swapped = fs::read(second.join("vault.db")).unwrap();
    fs::write(first.join("vault.db"), &swapped).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Integrity)
    ));
    assert_eq!(fs::read(first.join("vault.db")).unwrap(), swapped);

    let mut corrupted = database;
    corrupted[128] ^= 1;
    fs::write(first.join("vault.db"), &corrupted).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Integrity)
    ));
    assert_eq!(fs::read(first.join("vault.db")).unwrap(), corrupted);
}

#[test]
fn an_open_vault_serializes_cooperating_writers() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    Vault::create(root, ONE, PASS).unwrap();
    let first = Vault::open(root, ONE, PASS).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Busy)
    ));
    drop(first);
    assert!(Vault::open(root, ONE, PASS).is_ok());
}

fn login<'a>(title: &'a str, origins: &'a [&'a str]) -> CredentialInput<'a> {
    CredentialInput {
        title,
        username: "fixture-user@example.invalid",
        password: b"vault-core-synthetic-password-sentinel",
        notes: b"vault-core-synthetic-notes-sentinel",
        favorite: false,
        origins,
    }
}

#[test]
fn fixture_password_update_preserves_metadata_and_survives_reopen() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let account = FixtureSaveAccount::new("00000000000000000000000000000000").unwrap();
    let initial = "synthetic-00000000000000000000000000000000-0000000000000001";
    let updated = "synthetic-00000000000000000000000000000000-0000000000000002";
    assert!(FixtureSaveAccount::new("0000000000000000000000000000000A").is_err());
    Vault::create(root, ONE, PASS).unwrap();
    let mut vault = Vault::open(root, ONE, PASS).unwrap();
    assert_eq!(vault.fixture_save_state(&account).unwrap(), None);
    assert_eq!(
        vault.save_fixture_record(&account, None, "invalid"),
        Err(VaultError::InvalidInput)
    );
    let created = vault.save_fixture_record(&account, None, initial).unwrap();
    assert_eq!(created.revision, 1);
    assert_eq!(
        vault.save_fixture_record(&account, None, updated),
        Err(VaultError::Conflict)
    );
    let before = vault.get_metadata(created.id).unwrap().unwrap();
    vault
        .connection
        .execute_batch(
            "CREATE TEMP TRIGGER reject_fixture_password BEFORE UPDATE OF password ON credentials
             BEGIN SELECT RAISE(ABORT, 'synthetic write failure'); END;",
        )
        .unwrap();
    assert_eq!(
        vault.save_fixture_record(&account, Some(created), updated),
        Err(VaultError::Storage)
    );
    assert_eq!(vault.fixture_save_state(&account).unwrap(), Some(created));
    let persisted_after_failure = vault
        .connection
        .query_row(
            "SELECT password FROM credentials WHERE id = ?1",
            [created.id.as_bytes().as_slice()],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .unwrap();
    assert!(persisted_after_failure == initial.as_bytes());
    vault
        .connection
        .execute_batch("DROP TRIGGER reject_fixture_password")
        .unwrap();
    vault
        .connection
        .execute(
            "UPDATE credentials SET notes = ?1, favorite = 1 WHERE id = ?2",
            rusqlite::params![
                b"preserved synthetic note".as_slice(),
                created.id.as_bytes()
            ],
        )
        .unwrap();
    let changed = vault
        .save_fixture_record(&account, Some(created), updated)
        .unwrap();
    assert_eq!(changed.id, created.id);
    assert_eq!(changed.revision, 2);
    assert_eq!(
        vault.save_fixture_record(&account, Some(created), initial),
        Err(VaultError::Conflict)
    );
    drop(vault);

    let reopened = Vault::open(root, ONE, PASS).unwrap();
    assert_eq!(
        reopened.fixture_save_state(&account).unwrap(),
        Some(changed)
    );
    let details = reopened.record_details(created.id).unwrap().unwrap();
    assert_eq!(details.origins, ["https://fixture-login.example.test"]);
    assert_eq!(details.metadata.created_at, before.created_at);
    assert_eq!(details.metadata.title, before.title);
    assert_eq!(details.metadata.username, before.username);
    assert!(details.metadata.favorite);
    let (password, notes) = reopened
        .connection
        .query_row(
            "SELECT password, notes FROM credentials WHERE id = ?1",
            [created.id.as_bytes().as_slice()],
            |row| Ok((row.get::<_, Vec<u8>>(0)?, row.get::<_, Vec<u8>>(1)?)),
        )
        .unwrap();
    assert!(password == updated.as_bytes());
    assert!(notes == b"preserved synthetic note");
}

#[test]
fn fixture_writer_rejects_a_different_account_origin_or_ambiguous_vault() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let account = FixtureSaveAccount::new("00000000000000000000000000000000").unwrap();
    let other_account = FixtureSaveAccount::new("00000000000000000000000000000001").unwrap();
    let password = "synthetic-00000000000000000000000000000000-0000000000000001";
    Vault::create(root, ONE, PASS).unwrap();
    let mut vault = Vault::open(root, ONE, PASS).unwrap();
    let insert = |vault: &mut Vault, origins| {
        vault
            .create_credential(CredentialInput {
                username: account.username(),
                ..login("Other synthetic login", origins)
            })
            .unwrap()
    };
    let unrelated = insert(&mut vault, &["https://other.example.test"]);
    assert_eq!(
        vault.fixture_save_state(&account),
        Err(VaultError::Conflict)
    );
    assert_eq!(
        vault.save_fixture_record(&account, None, password),
        Err(VaultError::Conflict)
    );
    vault.delete_credential(unrelated, 1).unwrap();
    let record = vault.save_fixture_record(&account, None, password).unwrap();
    assert_eq!(
        vault.fixture_save_state(&other_account),
        Err(VaultError::Conflict)
    );
    insert(&mut vault, &[FIXTURE_LOGIN_ORIGIN]);
    assert_eq!(
        vault.fixture_save_state(&account),
        Err(VaultError::Conflict)
    );
    assert_eq!(
        vault.save_fixture_record(&account, Some(record), password),
        Err(VaultError::Conflict)
    );
}

#[test]
fn credentials_are_durable_and_stale_edits_cannot_overwrite_them() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    Vault::create(root, ONE, PASS).unwrap();
    let mut vault = Vault::open(root, ONE, PASS).unwrap();
    let original = ["https://fixture.example.invalid/login"];
    let changed = ["https://fixture.example.invalid:8443/"];
    let id = vault
        .create_credential(login("Fixture login", &original))
        .unwrap();
    assert_eq!(vault.get_metadata(id).unwrap().unwrap().revision, 1);
    let transaction = vault.connection.transaction().unwrap();
    transaction
        .execute(
            "UPDATE credentials SET password = ?1 WHERE id = ?2",
            rusqlite::params![
                b"synthetic interrupted-update sentinel".as_slice(),
                id.as_bytes()
            ],
        )
        .unwrap();
    let journal = fs::read(root.join(ONE.to_string()).join("vault.db-journal")).unwrap();
    assert!(journal.len() >= 4096);
    for marker in [
        b"vault-core-synthetic-password-sentinel".as_slice(),
        b"synthetic interrupted-update sentinel",
    ] {
        assert!(!journal.windows(marker.len()).any(|chunk| chunk == marker));
    }
    transaction.rollback().unwrap();
    vault
        .update_credential(id, 1, login("Renamed fixture", &changed))
        .unwrap();
    assert_eq!(
        vault.update_credential(id, 1, login("Stale write", &original)),
        Err(VaultError::Conflict)
    );
    assert_eq!(vault.delete_credential(id, 1), Err(VaultError::Conflict));
    drop(vault);

    let bytes = fs::read(root.join(ONE.to_string()).join("vault.db")).unwrap();
    for marker in [
        b"vault-core-synthetic-password-sentinel".as_slice(),
        b"vault-core-synthetic-notes-sentinel",
        b"fixture-user@example.invalid",
    ] {
        assert!(!bytes.windows(marker.len()).any(|chunk| chunk == marker));
    }
    let mut vault = Vault::open(root, ONE, PASS).unwrap();
    let metadata = vault.get_metadata(id).unwrap().unwrap();
    assert_eq!(
        (metadata.title.as_str(), metadata.revision),
        ("Renamed fixture", 2)
    );
    assert!(
        vault
            .find_candidates(original[0], 10, 0)
            .unwrap()
            .is_empty()
    );
    assert_eq!(vault.find_candidates(changed[0], 10, 0).unwrap()[0].id, id);
    vault.delete_credential(id, 2).unwrap();
    assert!(vault.get_metadata(id).unwrap().is_none());
    assert!(vault.find_candidates(changed[0], 10, 0).unwrap().is_empty());
}

#[test]
fn search_is_bounded_literal_and_matches_only_the_exact_https_origin() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    Vault::create(root, ONE, PASS).unwrap();
    let mut vault = Vault::open(root, ONE, PASS).unwrap();
    let exact = "https://bücher.example.invalid:443/path?q=1";
    let mine = vault
        .create_credential(login("A_100%", &[exact, exact]))
        .unwrap();
    vault
        .create_credential(login("B sibling", &["https://sibling.example.invalid"]))
        .unwrap();
    assert_eq!(
        vault
            .find_candidates("https://xn--bcher-kva.example.invalid", 10, 0)
            .unwrap()[0]
            .id,
        mine
    );
    assert!(
        vault
            .find_candidates("https://xn--bcher-kva.example.invalid:444", 10, 0)
            .unwrap()
            .is_empty()
    );
    assert!(matches!(
        vault.find_candidates("https://@example.invalid", 10, 0),
        Err(VaultError::InvalidInput)
    ));
    assert!(matches!(
        vault.find_candidates(
            "https:someone@example.invalid/path://other.example.invalid",
            10,
            0
        ),
        Err(VaultError::InvalidInput)
    ));
    assert!(matches!(
        vault.find_candidates("http://example.invalid", 10, 0),
        Err(VaultError::InvalidInput)
    ));
    assert!(matches!(
        vault.list_credentials("", 101, 0),
        Err(VaultError::InvalidInput)
    ));
    assert_eq!(vault.list_credentials("_100%", 10, 0).unwrap()[0].id, mine);
    assert_eq!(
        vault.list_credentials("fixture-user", 1, 0).unwrap().len(),
        1
    );
    assert_eq!(
        vault.list_credentials("", 1, 1).unwrap()[0].title,
        "B sibling"
    );
}

fn secure_writer(root: &Path, id: Uuid) -> (storage::VaultFiles, Connection) {
    let files = storage::VaultFiles::new(&root.join(id.to_string()));
    let wrapped = files.read_wrapper().unwrap();
    let key = unwrap_key(PASS, id.as_bytes(), &wrapped).unwrap();
    let connection =
        connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_WRITE, &key).unwrap();
    (files, connection)
}

fn older_vault(root: &Path) -> (Uuid, storage::VaultFiles) {
    Vault::create(root, ONE, PASS).unwrap();
    let mut vault = Vault::open(root, ONE, PASS).unwrap();
    let id = vault
        .create_credential(login(
            "Older synthetic credential",
            &["https://legacy.example.invalid"],
        ))
        .unwrap();
    drop(vault);
    let (files, connection) = secure_writer(root, ONE);
    connection.execute_batch("DROP INDEX credential_origins_by_origin; DELETE FROM schema_migrations WHERE version = 2;").unwrap();
    (id, files)
}

#[test]
fn migration_checks_and_preserves_an_encrypted_copy_before_writing() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (id, files) = older_vault(root);
    let original = fs::read(&files.database).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::MigrationRequired)
    ));
    assert_eq!(fs::read(&files.database).unwrap(), original);
    let backup = files.database.with_file_name("pre-migration-1");
    // Model an earlier upgrade attempt interrupted after publishing its encrypted copy.
    fs::create_dir(&backup).unwrap();
    fs::copy(&files.database, backup.join("vault.db")).unwrap();
    fs::copy(&files.wrapper, backup.join("key.wrap")).unwrap();
    assert!(Vault::upgrade(root, ONE, PASS).is_ok());
    assert_eq!(fs::read(backup.join("vault.db")).unwrap(), original);
    assert_eq!(
        fs::read(backup.join("key.wrap")).unwrap(),
        fs::read(&files.wrapper).unwrap()
    );
    assert_ne!(fs::read(&files.database).unwrap(), original);
    let vault = Vault::open(root, ONE, PASS).unwrap();
    assert_eq!(
        vault.get_metadata(id).unwrap().unwrap().title,
        "Older synthetic credential"
    );
    assert_eq!(
        vault
            .find_candidates("https://legacy.example.invalid", 10, 0)
            .unwrap()[0]
            .id,
        id
    );
}

#[test]
fn a_bad_migration_copy_or_failing_migration_does_not_change_the_live_vault() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (_, files) = older_vault(root);
    let backup = files.database.with_file_name("pre-migration-1");
    fs::create_dir(&backup).unwrap();
    let original = fs::read(&files.database).unwrap();
    assert_eq!(Vault::upgrade(root, ONE, PASS), Err(VaultError::Integrity));
    assert_eq!(fs::read(&files.database).unwrap(), original);

    // Abort the ledger write after CREATE INDEX, so the migration must undo real DDL.
    let (_, connection) = secure_writer(root, ONE);
    connection
        .execute_batch("CREATE TRIGGER fixture_abort_migration BEFORE INSERT ON schema_migrations
                        WHEN NEW.version = 2 BEGIN SELECT RAISE(ABORT, 'synthetic ledger failure'); END;")
        .unwrap();
    connection.close().map_err(|(_, error)| error).unwrap();
    fs::remove_dir(&backup).unwrap();
    let original = fs::read(&files.database).unwrap();
    assert!(Vault::upgrade(root, ONE, PASS).is_err());
    assert_eq!(fs::read(&files.database).unwrap(), original);
    assert_eq!(fs::read(backup.join("vault.db")).unwrap(), original);
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::MigrationRequired)
    ));
    let (_, connection) = secure_writer(root, ONE);
    let indexes: i64 = connection
        .query_row(
            "SELECT count(*) FROM sqlite_schema WHERE name = 'credential_origins_by_origin'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(indexes, 0);
}

#[test]
fn migration_rejects_a_copy_hard_linked_to_the_live_database() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let (_, files) = older_vault(root);
    let backup = files.database.with_file_name("pre-migration-1");
    fs::create_dir(&backup).unwrap();
    fs::copy(&files.wrapper, backup.join("key.wrap")).unwrap();
    fs::hard_link(&files.database, backup.join("vault.db")).unwrap();
    let original = fs::read(&files.database).unwrap();
    assert_eq!(
        Vault::upgrade(root, ONE, PASS),
        Err(VaultError::InvalidPath)
    );
    assert_eq!(fs::read(&files.database).unwrap(), original);
    assert_eq!(fs::read(backup.join("vault.db")).unwrap(), original);
}

#[test]
fn encrypted_database_identity_and_future_schema_are_rejected_without_writes() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    Vault::create(root, ONE, PASS).unwrap();
    let (files, connection) = secure_writer(root, ONE);
    connection
        .execute(
            "UPDATE vault_identity SET vault_id = ?1 WHERE singleton = 1",
            [TWO.as_bytes().as_slice()],
        )
        .unwrap();
    connection.close().map_err(|(_, error)| error).unwrap();
    let mismatched = fs::read(&files.database).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::InvalidPair)
    ));
    assert_eq!(fs::read(&files.database).unwrap(), mismatched);

    let (_, connection) = secure_writer(root, ONE);
    connection
        .execute(
            "UPDATE vault_identity SET vault_id = ?1 WHERE singleton = 1",
            [ONE.as_bytes().as_slice()],
        )
        .unwrap();
    connection
        .execute("INSERT INTO schema_migrations (version) VALUES (999)", [])
        .unwrap();
    connection.close().map_err(|(_, error)| error).unwrap();
    let future = fs::read(&files.database).unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::IncompatibleSchema)
    ));
    assert_eq!(fs::read(&files.database).unwrap(), future);
}

#[test]
fn publication_never_replaces_a_destination_created_after_staging() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let stage = storage::staging_directory(root).unwrap();
    storage::write_new(&stage.path().join("candidate"), b"synthetic stage").unwrap();
    let stage_path = stage.path().to_owned();
    let target = root.join(ONE.to_string());
    fs::create_dir(&target).unwrap();
    let existing = target.join("existing");
    fs::write(&existing, b"previous synthetic vault").unwrap();
    assert_eq!(
        storage::publish(stage, &target),
        Err(VaultError::AlreadyExists)
    );
    assert_eq!(fs::read(existing).unwrap(), b"previous synthetic vault");
    assert!(!target.join("candidate").exists());
    assert!(!stage_path.exists());
}

#[test]
fn incomplete_creation_and_pending_recovery_do_not_publish_or_rewrite_a_vault() {
    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let stage = storage::staging_directory(root).unwrap();
    storage::write_new(
        &stage.path().join("key.wrap"),
        b"incomplete synthetic stage",
    )
    .unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Missing)
    ));
    assert!(!root.join(ONE.to_string()).exists());
    drop(stage);

    Vault::create(root, ONE, PASS).unwrap();
    let directory = root.join(ONE.to_string());
    let database = fs::read(directory.join("vault.db")).unwrap();
    let journal = directory.join("vault.db-journal");
    fs::write(&journal, b"synthetic pending journal").unwrap();
    assert!(matches!(
        Vault::open(root, ONE, PASS),
        Err(VaultError::Integrity)
    ));
    assert_eq!(fs::read(directory.join("vault.db")).unwrap(), database);
    assert_eq!(fs::read(journal).unwrap(), b"synthetic pending journal");
}

#[test]
fn quiesced_snapshot_substrate_opens_under_an_independent_fixture_root() {
    let original = tempfile::tempdir().unwrap();
    let second_install = tempfile::tempdir().unwrap();
    Vault::create(original.path(), ONE, PASS).unwrap();
    let mut vault = Vault::open(original.path(), ONE, PASS).unwrap();
    let entry = vault.create_credential(login("Before copy", &[])).unwrap();
    drop(vault);

    let files = storage::VaultFiles::new(&original.path().join(ONE.to_string()));
    let (ownership, key, _) = inspect_pair(&files, ONE, PASS).unwrap();
    assert!(matches!(
        Vault::open(original.path(), ONE, PASS),
        Err(VaultError::Busy)
    ));
    let target = second_install.path().join(ONE.to_string());
    let verify = |candidate: &storage::VaultFiles| {
        let reader =
            connection::keyed(&candidate.database, OpenFlags::SQLITE_OPEN_READ_ONLY, &key)?;
        schema::require_current(schema::inspect(&reader, ONE)?)?;
        reader.close().map_err(|_| VaultError::Storage)
    };
    assert_eq!(
        storage::snapshot(&files, &target, |candidate| {
            verify(candidate)?;
            Err(VaultError::Storage)
        }),
        Err(VaultError::Integrity)
    );
    assert!(!target.exists());
    storage::snapshot(&files, &target, verify).unwrap();
    storage::write_new(&target.join(".owner"), &[]).unwrap();
    let ciphertext = fs::read(target.join("vault.db")).unwrap();
    let sentinel = b"vault-core-synthetic-password-sentinel";
    assert!(
        !ciphertext
            .windows(sentinel.len())
            .any(|bytes| bytes == sentinel)
    );
    drop(key);
    drop(ownership);

    let mut source = Vault::open(original.path(), ONE, PASS).unwrap();
    source
        .update_credential(entry, 1, login("After copy", &[]))
        .unwrap();
    let independent = Vault::open(second_install.path(), ONE, PASS).unwrap();
    assert_eq!(
        source.get_metadata(entry).unwrap().unwrap().title,
        "After copy"
    );
    assert_eq!(
        independent.get_metadata(entry).unwrap().unwrap().title,
        "Before copy"
    );
    assert_eq!(fs::read(target.join("vault.db")).unwrap(), ciphertext);
}

#[test]
fn windows_selection_replacement_substrate_preserves_both_fixture_generations() {
    use std::{fs::OpenOptions, os::windows::fs::OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};

    let directory = tempfile::tempdir().unwrap();
    let root = directory.path();
    let first = root.join(ONE.to_string());
    let second = root.join(TWO.to_string());
    fs::create_dir(&first).unwrap();
    fs::create_dir(&second).unwrap();
    storage::write_new(&first.join("fixture"), b"old fixture generation").unwrap();
    storage::write_new(&second.join("fixture"), b"new fixture generation").unwrap();
    let active = root.join("active-fixture");
    let staged = root.join("next-fixture");
    storage::write_new(&active, ONE.as_bytes()).unwrap();
    storage::write_new(&staged, TWO.as_bytes()).unwrap();

    let deny_replacement = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(&active)
        .unwrap();
    assert!(storage::replace_file(&staged, &active).is_err());
    assert_eq!(fs::read(&active).unwrap(), ONE.as_bytes());
    drop(deny_replacement);
    storage::replace_file(&staged, &active).unwrap();
    assert_eq!(fs::read(&active).unwrap(), TWO.as_bytes());
    assert_eq!(
        fs::read(first.join("fixture")).unwrap(),
        b"old fixture generation"
    );
    assert_eq!(
        fs::read(second.join("fixture")).unwrap(),
        b"new fixture generation"
    );
}
