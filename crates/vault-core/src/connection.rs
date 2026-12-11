use std::path::Path;

use password_manager_crypto_core::DatabaseKey;
use rusqlite::{Connection, OpenFlags, ffi};
use zeroize::Zeroizing;

use crate::VaultError;

pub(crate) fn keyed(
    path: &Path,
    flags: OpenFlags,
    key: &DatabaseKey,
) -> Result<Connection, VaultError> {
    let connection = Connection::open_with_flags(path, flags | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    apply_key(&connection, key)?;
    let version = text_pragma(&connection, "cipher_version")?;
    if !version.starts_with("4.")
        || text_pragma(&connection, "cipher_status")? != "1"
        || text_pragma(&connection, "cipher_use_hmac")? != "1"
        || text_pragma(&connection, "cipher_plaintext_header_size")? != "0"
    {
        return Err(VaultError::Crypto);
    }
    connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA temp_store = MEMORY; PRAGMA trusted_schema = OFF; PRAGMA synchronous = EXTRA;")?;
    if text_pragma(&connection, "journal_mode")? != "delete" {
        return Err(VaultError::Integrity);
    }
    let foreign_keys: i32 =
        connection.pragma_query_value(None, "foreign_keys", |row| row.get(0))?;
    let temp_store: i32 = connection.pragma_query_value(None, "temp_store", |row| row.get(0))?;
    if foreign_keys != 1 || temp_store != 2 {
        return Err(VaultError::Integrity);
    }
    Ok(connection)
}

fn text_pragma(connection: &Connection, pragma: &str) -> Result<String, VaultError> {
    Ok(connection.pragma_query_value(None, pragma, |row| row.get(0))?)
}

fn apply_key(connection: &Connection, key: &DatabaseKey) -> Result<(), VaultError> {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    const RAW_KEY_LEN: i32 = 67;
    let mut raw = Zeroizing::new([0u8; RAW_KEY_LEN as usize]);
    raw[..2].copy_from_slice(b"x'");
    for (byte, pair) in key.as_bytes().iter().zip(raw[2..66].as_chunks_mut::<2>().0) {
        *pair = [HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 0x0f)]];
    }
    raw[66] = b'\'';
    // SAFETY: the fresh connection owns a live handle. SQLCipher copies the key and
    // reads at most RAW_KEY_LEN bytes. The guarded buffer stays alive through the call.
    let status = unsafe { ffi::sqlite3_key(connection.handle(), raw.as_ptr().cast(), RAW_KEY_LEN) };
    if status != ffi::SQLITE_OK {
        return Err(VaultError::Crypto);
    }
    Ok(())
}

pub(crate) fn verify_integrity(connection: &Connection) -> Result<(), VaultError> {
    if !no_rows(connection, "PRAGMA cipher_integrity_check")?
        || !no_rows(connection, "PRAGMA foreign_key_check")?
    {
        return Err(VaultError::Integrity);
    }
    let mut statement = connection
        .prepare("PRAGMA integrity_check")
        .map_err(|_| VaultError::Integrity)?;
    let mut rows = statement.query([]).map_err(|_| VaultError::Integrity)?;
    if rows
        .next()
        .map_err(|_| VaultError::Integrity)?
        .and_then(|row| row.get::<_, String>(0).ok())
        .as_deref()
        != Some("ok")
        || rows.next().map_err(|_| VaultError::Integrity)?.is_some()
    {
        return Err(VaultError::Integrity);
    }
    Ok(())
}

fn no_rows(connection: &Connection, sql: &str) -> Result<bool, VaultError> {
    let mut statement = connection.prepare(sql).map_err(|_| VaultError::Integrity)?;
    let mut rows = statement.query([]).map_err(|_| VaultError::Integrity)?;
    Ok(rows.next().map_err(|_| VaultError::Integrity)?.is_none())
}
