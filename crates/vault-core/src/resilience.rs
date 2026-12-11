use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::Barrier,
    thread,
    time::{Duration, Instant},
};

use crate::{
    CredentialInput, SessionError, Uuid, Vault, VaultError, VaultSession, create_backup, storage,
};

const ID: Uuid = Uuid::from_u128(0x22883445556647778899aabbccddeeff);
const PASS: &[u8] = b"synthetic-resilience-passphrase-75a2";
const WRONG_PASS: &[u8] = b"wrong-synthetic-passphrase-51b2";
const PASSWORD: &[u8] = b"synthetic-resilience-password-3e7a";
const USERNAME: &str = "synthetic-resilience-user@example.invalid";
const UNCOMMITTED: &[u8] = b"synthetic-uncommitted-password-2a0f";
const SITE: &str = "https://resilience.example.invalid";
const OTHER_SITE: &str = "https://other.example.invalid";
const CHILD_ROOT: &str = "PASSWORD_MANAGER_RESILIENCE_FIXTURE";
const CHILD_MARKER: &[u8] = b"disposable process interruption fixture";
const JOURNAL_MAGIC: &[u8] = b"\xd9\xd5\x05\xf9\x20\xa1\x63\xd7";

fn credential<'a>(title: &'a str, notes: &'a [u8], origins: &'a [&'a str]) -> CredentialInput<'a> {
    CredentialInput {
        title,
        username: USERNAME,
        password: PASSWORD,
        notes,
        favorite: false,
        origins,
    }
}

#[test]
fn database_page_limit_rolls_back_the_failed_credential_update() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    Vault::create(root, ID, PASS).unwrap();
    let mut vault = Vault::open(root, ID, PASS).unwrap();
    let entry = vault
        .create_credential(credential("Committed", &[], &[SITE]))
        .unwrap();
    let database = vault.directory.join("vault.db");
    let original = fs::read(&database).unwrap();
    let page_count: i64 = vault
        .connection
        .pragma_query_value(None, "page_count", |row| row.get(0))
        .unwrap();
    vault
        .connection
        .pragma_update(None, "max_page_count", page_count)
        .unwrap();
    let large_notes = [0x41; 16_384];

    let probe = vault.connection.execute(
        "UPDATE credentials SET notes = ?1 WHERE id = ?2",
        rusqlite::params![large_notes.as_slice(), entry.as_bytes()],
    );
    assert!(
        matches!(probe, Err(rusqlite::Error::SqliteFailure(error, _)) if error.code == rusqlite::ErrorCode::DiskFull)
    );
    assert_eq!(
        vault.update_credential(
            entry,
            1,
            credential("Unwritten", &large_notes, &[OTHER_SITE])
        ),
        Err(VaultError::Storage)
    );
    drop(vault);

    let vault = Vault::open(root, ID, PASS).unwrap();
    let metadata = vault.get_metadata(entry).unwrap().unwrap();
    assert_eq!(
        (metadata.title.as_str(), metadata.revision),
        ("Committed", 1)
    );
    assert_eq!(vault.find_candidates(SITE, 10, 0).unwrap().len(), 1);
    assert!(vault.find_candidates(OTHER_SITE, 10, 0).unwrap().is_empty());
    assert!(fs::read(database).unwrap() == original);
}

#[test]
fn simultaneous_edits_can_commit_only_one_revision() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    Vault::create(root, ID, PASS).unwrap();
    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();
    session.unlock(PASS).unwrap();
    let entry = session
        .create_credential(credential("Original", &[], &[SITE]))
        .unwrap();
    let start = Barrier::new(2);
    let (left, right) = thread::scope(|scope| {
        let left = scope.spawn(|| {
            start.wait();
            session.update_credential(entry, 1, credential("First update", &[], &[SITE]))
        });
        let right = scope.spawn(|| {
            start.wait();
            session.update_credential(entry, 1, credential("Second update", &[], &[OTHER_SITE]))
        });
        (left.join().unwrap(), right.join().unwrap())
    });
    let (title, origin, excluded) = match (left, right) {
        (Ok(()), Err(SessionError::Busy | SessionError::Vault(VaultError::Conflict))) => {
            ("First update", SITE, OTHER_SITE)
        }
        (Err(SessionError::Busy | SessionError::Vault(VaultError::Conflict)), Ok(())) => {
            ("Second update", OTHER_SITE, SITE)
        }
        results => panic!("unexpected concurrent update results: {results:?}"),
    };
    assert_eq!(
        session.update_credential(entry, 1, credential("Stale replay", &[], &[SITE])),
        Err(SessionError::Vault(VaultError::Conflict))
    );
    session.lock();
    session.unlock(PASS).unwrap();
    let metadata = session.get_metadata(entry).unwrap().unwrap();
    assert_eq!((metadata.title.as_str(), metadata.revision), (title, 2));
    assert_eq!(session.find_candidates(origin, 10, 0).unwrap()[0].id, entry);
    assert!(session.find_candidates(excluded, 10, 0).unwrap().is_empty());
}

#[test]
fn forced_process_exit_preserves_crash_evidence_and_allows_verified_restore() {
    let fixture = tempfile::tempdir().unwrap();
    let root = fixture.path();
    storage::write_new(&root.join("fixture-guard"), CHILD_MARKER).unwrap();
    Vault::create(root, ID, PASS).unwrap();
    let mut vault = Vault::open(root, ID, PASS).unwrap();
    let notes = [0x42; 12_288];
    let entry = vault
        .create_credential(credential("Committed before interruption", &notes, &[SITE]))
        .unwrap();
    for _ in 0..15 {
        vault
            .create_credential(credential("Disposable row", &notes, &[]))
            .unwrap();
    }
    let crashed = vault.directory.clone();
    drop(vault);
    let database_path = crashed.join("vault.db");
    let wrapper_path = crashed.join("key.wrap");
    let journal_path = crashed.join("vault.db-journal");
    let before = fs::read(&database_path).unwrap();
    let archive = root.join("recovery.pmbk");
    create_backup(root, ID, PASS, &archive).unwrap();

    let mut child = FixtureChild(Some(
        Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "resilience::interrupted_writer_fixture",
                "--ignored",
                "--nocapture",
            ])
            .env(CHILD_ROOT, root)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    ));
    child.wait_until_ready(&root.join("writer-ready"));
    assert!(matches!(Vault::open(root, ID, PASS), Err(VaultError::Busy)));
    let output = child.terminate();
    assert!(!output.status.success());
    let interrupted_database = fs::read(&database_path).unwrap();
    let interrupted_journal = fs::read(&journal_path).unwrap();
    let original_wrapper = fs::read(&wrapper_path).unwrap();
    assert!(
        interrupted_database != before,
        "the child must spill real database pages"
    );
    assert!(interrupted_journal.starts_with(JOURNAL_MAGIC));
    assert!(interrupted_journal.len() > 512);
    assert_redacted(&interrupted_database);
    assert_redacted(&interrupted_journal);
    assert_redacted(&original_wrapper);
    assert_redacted(&fs::read(&archive).unwrap());
    assert_redacted(&output.stdout);
    assert_redacted(&output.stderr);
    assert!(
        String::from_utf8_lossy(&output.stderr)
            .contains("The passphrase or wrapped key could not be authenticated.")
    );

    let session = VaultSession::new(root.to_owned(), ID, None).unwrap();
    assert_eq!(
        session.unlock(PASS),
        Err(SessionError::Vault(VaultError::Integrity))
    );
    let rejected = root.join("rejected.pmbk");
    assert_eq!(
        create_backup(root, ID, PASS, &rejected),
        Err(VaultError::Integrity)
    );
    assert!(!rejected.exists());
    let staged = session.stage_restore(&archive, PASS).unwrap();
    assert_eq!(staged.summary().credentials, 16);
    staged.activate().unwrap();

    session.unlock(PASS).unwrap();
    let recovered = session.get_metadata(entry).unwrap().unwrap();
    assert_eq!(
        (recovered.title.as_str(), recovered.revision),
        ("Committed before interruption", 1)
    );
    assert!(fs::read(database_path).unwrap() == interrupted_database);
    assert!(fs::read(journal_path).unwrap() == interrupted_journal);
    assert!(fs::read(wrapper_path).unwrap() == original_wrapper);
}

fn assert_redacted(bytes: &[u8]) {
    for sentinel in [PASS, WRONG_PASS, PASSWORD, USERNAME.as_bytes(), UNCOMMITTED] {
        assert!(
            !bytes
                .windows(sentinel.len())
                .any(|window| window == sentinel),
            "a synthetic secret or identity appeared outside the vault"
        );
    }
}

struct FixtureChild(Option<Child>);

impl FixtureChild {
    fn wait_until_ready(&mut self, ready: &Path) {
        let deadline = Instant::now() + Duration::from_secs(45);
        while !ready.is_file() {
            assert!(
                self.0.as_mut().unwrap().try_wait().unwrap().is_none(),
                "fixture child exited before starting its transaction"
            );
            assert!(
                Instant::now() < deadline,
                "fixture child did not start its transaction"
            );
            thread::sleep(Duration::from_millis(15));
        }
    }

    fn terminate(mut self) -> std::process::Output {
        self.0.as_mut().unwrap().kill().unwrap();
        self.0.take().unwrap().wait_with_output().unwrap()
    }
}

impl Drop for FixtureChild {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
#[ignore = "launched by the disposable process interruption test"]
fn interrupted_writer_fixture() {
    let Some(root) = std::env::var_os(CHILD_ROOT).map(PathBuf::from) else {
        return;
    };
    assert_eq!(fs::read(root.join("fixture-guard")).unwrap(), CHILD_MARKER);
    let error = Vault::open(&root, ID, WRONG_PASS).err().unwrap();
    assert_eq!(error, VaultError::Authentication);
    eprintln!("fixture diagnostic: {error}");
    let vault = Vault::open(&root, ID, PASS).unwrap();
    vault
        .connection
        .execute_batch("PRAGMA cache_size = 4; PRAGMA cache_spill = ON; BEGIN IMMEDIATE")
        .unwrap();
    let replacement_notes = [0x43u8; 12_288];
    vault.connection.execute(
        "UPDATE credentials SET title = 'Uncommitted', revision = revision + 1, notes = ?1, password = ?2",
        rusqlite::params![replacement_notes.as_slice(), UNCOMMITTED],
    ).unwrap();
    assert!(vault.directory.join("vault.db-journal").is_file());
    storage::write_new(&root.join("writer-ready"), b"ready").unwrap();
    // The parent terminates this dedicated child instead of running SQLite destructors.
    thread::sleep(Duration::from_secs(60));
}
