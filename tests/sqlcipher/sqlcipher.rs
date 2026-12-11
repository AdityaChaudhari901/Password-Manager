use std::fs;
use std::path::Path;

use rusqlite::{Connection, Error, ErrorCode, OpenFlags, ffi};

// Public test vectors. This fixture never accepts a user key or database path.
const SYNTHETIC_KEY: &str = "x'000102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f'";
const WRONG_KEY: &str = "x'ff0102030405060708090a0b0c0d0e0f101112131415161718191a1b1c1d1e1f'";
const SENTINEL: &str = "sqlcipher-probe-synthetic-only";

fn open_keyed(path: &Path, flags: OpenFlags, key: &str) -> rusqlite::Result<Connection> {
    let connection = Connection::open_with_flags(path, flags)?;
    connection.pragma_update(None, "key", key)?;
    Ok(connection)
}

#[test]
fn encrypts_and_reopens_a_synthetic_database() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("probe.db");
    let create = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
    let read_only = OpenFlags::SQLITE_OPEN_READ_ONLY;

    let writer = open_keyed(&path, create, SYNTHETIC_KEY)?;
    let version: String = writer.pragma_query_value(None, "cipher_version", |row| row.get(0))?;
    let provider: String = writer.pragma_query_value(None, "cipher_provider", |row| row.get(0))?;
    let provider_version: String =
        writer.pragma_query_value(None, "cipher_provider_version", |row| row.get(0))?;
    assert!(version.starts_with("4."), "expected SQLCipher 4");
    assert_eq!(provider, "openssl");
    println!("SQLCipher {version}, {provider} {provider_version}");

    writer.execute("CREATE TABLE probe (value TEXT NOT NULL)", [])?;
    writer.execute("INSERT INTO probe (value) VALUES (?1)", [SENTINEL])?;
    writer.close().map_err(|(_, error)| error)?;

    let encrypted = fs::read(&path)?;
    assert!(encrypted.len() >= 16);
    assert!(!encrypted.starts_with(b"SQLite format 3\0"));
    assert!(
        !encrypted
            .windows(SENTINEL.len())
            .any(|window| window == SENTINEL.as_bytes())
    );

    let wrong = open_keyed(&path, read_only, WRONG_KEY)?;
    let unkeyed = Connection::open_with_flags(&path, read_only)?;
    let unkeyed_status: String =
        unkeyed.pragma_query_value(None, "cipher_status", |row| row.get(0))?;
    assert_eq!(unkeyed_status, "0");
    for connection in [wrong, unkeyed] {
        let result =
            connection.query_row("SELECT value FROM probe", [], |row| row.get::<_, String>(0));
        assert!(matches!(
            result,
            Err(Error::SqliteFailure(error, _)) if error.code == ErrorCode::NotADatabase
        ));
    }
    assert!(
        fs::read(&path)? == encrypted,
        "rejected reads changed the file"
    );

    let reader = open_keyed(&path, read_only, SYNTHETIC_KEY)?;
    let recovered: String = reader.query_row("SELECT value FROM probe", [], |row| row.get(0))?;
    assert_eq!(recovered, SENTINEL);
    Ok(())
}

#[test]
fn raw_key_api_reports_encryption_and_detects_changed_pages()
-> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("integrity.db");
    let writer = Connection::open(&path)?;
    // SAFETY: the live connection owns this handle. The public synthetic raw-key
    // literal is readable for the full supplied length during the call.
    let result = unsafe {
        ffi::sqlite3_key(
            writer.handle(),
            SYNTHETIC_KEY.as_ptr().cast(),
            i32::try_from(SYNTHETIC_KEY.len())?,
        )
    };
    assert_eq!(result, ffi::SQLITE_OK);
    let status: String = writer.pragma_query_value(None, "cipher_status", |row| row.get(0))?;
    assert_eq!(status, "1");
    let hmac: String = writer.pragma_query_value(None, "cipher_use_hmac", |row| row.get(0))?;
    assert_eq!(hmac, "1");
    let plaintext_header: String =
        writer.pragma_query_value(None, "cipher_plaintext_header_size", |row| row.get(0))?;
    assert_eq!(plaintext_header, "0");
    writer.execute("CREATE TABLE probe (value TEXT NOT NULL)", [])?;
    writer.execute("INSERT INTO probe (value) VALUES (?1)", [SENTINEL])?;
    let integrity: String = writer.pragma_query_value(None, "integrity_check", |row| row.get(0))?;
    assert_eq!(integrity, "ok");
    assert!(cipher_reports(&writer)?.is_empty());
    let page_size = checked_page_size(&writer)?;
    writer.close().map_err(|(_, error)| error)?;

    // Reopen through the existing PRAGMA probe to check raw-key API compatibility.
    let reader = open_keyed(&path, OpenFlags::SQLITE_OPEN_READ_ONLY, SYNTHETIC_KEY)?;
    let stored: String = reader.query_row("SELECT value FROM probe", [], |row| row.get(0))?;
    assert_eq!(stored, SENTINEL);
    reader.close().map_err(|(_, error)| error)?;

    let mut corrupted = fs::read(&path)?;
    // Keep the schema page intact and alter one byte of the encrypted data page.
    corrupted[page_size + 128] ^= 1;
    fs::write(&path, &corrupted)?;
    let reader = open_keyed(&path, OpenFlags::SQLITE_OPEN_READ_ONLY, SYNTHETIC_KEY)?;
    assert!(!cipher_reports(&reader)?.is_empty());
    assert_eq!(fs::read(&path)?, corrupted);
    Ok(())
}

fn cipher_reports(connection: &Connection) -> rusqlite::Result<Vec<String>> {
    connection
        .prepare("PRAGMA cipher_integrity_check")?
        .query_map([], |row| row.get(0))?
        .collect()
}

fn checked_page_size(connection: &Connection) -> Result<usize, Box<dyn std::error::Error>> {
    let size: String = connection.pragma_query_value(None, "cipher_page_size", |row| row.get(0))?;
    Ok(size.parse()?)
}

#[test]
fn rollback_journal_contains_encrypted_page_images() -> Result<(), Box<dyn std::error::Error>> {
    let directory = tempfile::tempdir()?;
    let path = directory.path().join("rollback.db");
    let journal_path = directory.path().join("rollback.db-journal");
    let create = OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE;
    let mut writer = open_keyed(&path, create, SYNTHETIC_KEY)?;
    let journal_mode: String = writer.pragma_query_value(None, "journal_mode", |row| row.get(0))?;
    assert_eq!(journal_mode, "delete");
    writer.execute("CREATE TABLE probe (value TEXT NOT NULL)", [])?;
    writer.execute("INSERT INTO probe (value) VALUES (?1)", [SENTINEL])?;

    let transaction = writer.transaction()?;
    transaction.execute(
        "UPDATE probe SET value = ?1",
        ["replacement-synthetic-only"],
    )?;
    let journal = fs::read(&journal_path)?;
    let page_size = checked_page_size(&transaction)?;
    assert!(journal.len() >= page_size);
    assert!(
        !journal
            .windows(SENTINEL.len())
            .any(|window| window == SENTINEL.as_bytes())
    );
    transaction.rollback()?;
    assert!(!journal_path.exists());
    let stored: String = writer.query_row("SELECT value FROM probe", [], |row| row.get(0))?;
    assert_eq!(stored, SENTINEL);
    Ok(())
}
