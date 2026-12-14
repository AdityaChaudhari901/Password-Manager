//! Standalone Windows vault repository for synthetic development.
#![cfg(windows)]
#![deny(unsafe_op_in_unsafe_fn)]

mod backup;
mod connection;
mod credentials;
mod first_run;
#[cfg(any(test, feature = "synthetic-fixture-save"))]
mod fixture_save;
mod primary;
#[cfg(test)]
mod primary_tests;
mod protected_directory;
mod rewrap;
mod schema;
mod session;
mod settings;
mod storage;

use std::{fmt, fs::File, path::Path};

pub use backup::{RestoreArchive, RestoreSummary, VerifiedRestore, create_backup, stage_restore};
pub use credentials::{CredentialDetails, CredentialFields, CredentialInput, CredentialMetadata};
#[cfg(any(test, feature = "synthetic-fixture-save"))]
pub use fixture_save::{
    FIXTURE_LOGIN_ORIGIN, FIXTURE_LOGIN_TITLE, FixtureSaveAccount, FixtureSaveRecord,
};
use password_manager_crypto_core::{
    CryptoError, DatabaseKey, generate_database_key, unwrap_key, wrap_key,
};
pub use primary::{PrimaryVault, PrimaryVaultStatus, UnlockAdmission};
pub use protected_directory::ProtectedVaultDirectory;
use rusqlite::{Connection, OpenFlags};
pub use session::{RestorePreview, SessionError, SessionStatus, SystemEvent, VaultSession};
pub use settings::{DesktopSettings, DesktopTheme};
pub use uuid::Uuid;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VaultError {
    Missing,
    AlreadyExists,
    Busy,
    InvalidPath,
    InvalidInput,
    Authentication,
    InvalidPair,
    Integrity,
    IncompatibleSchema,
    MigrationRequired,
    RestoreExpired,
    AdmissionRevoked,
    Conflict,
    Crypto,
    Storage,
}

impl fmt::Display for VaultError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Missing => "The vault or a required vault file is missing.",
            Self::AlreadyExists => "A vault already exists at the selected location.",
            Self::Busy => "The vault is already open.",
            Self::InvalidPath => "The selected vault path is unsafe.",
            Self::InvalidInput => "The supplied data is invalid or exceeds the allowed size.",
            Self::Authentication => "The passphrase or wrapped key could not be authenticated.",
            Self::InvalidPair => "The files do not belong to the selected vault.",
            Self::Integrity => "The vault failed validation or needs recovery.",
            Self::IncompatibleSchema => "The vault uses an unsupported schema version.",
            Self::MigrationRequired => {
                "The vault requires an upgrade with a verified encrypted copy."
            }
            Self::RestoreExpired => "Verify the backup again before restoring it.",
            Self::AdmissionRevoked => "The authorization expired before the operation finished.",
            Self::Conflict => "The entry changed. Reload it and try again.",
            Self::Crypto => "The vault's cryptographic operation failed.",
            Self::Storage => "The vault storage operation failed.",
        })
    }
}

impl std::error::Error for VaultError {}

impl From<std::io::Error> for VaultError {
    fn from(error: std::io::Error) -> Self {
        match error.kind() {
            std::io::ErrorKind::NotFound => Self::Missing,
            std::io::ErrorKind::AlreadyExists => Self::AlreadyExists,
            _ => Self::Storage,
        }
    }
}

impl From<rusqlite::Error> for VaultError {
    fn from(_: rusqlite::Error) -> Self {
        // Connection and SQL errors can carry paths or SQL text. Keep them internal.
        Self::Storage
    }
}

impl From<CryptoError> for VaultError {
    fn from(error: CryptoError) -> Self {
        match error {
            CryptoError::InvalidPassphrase => Self::InvalidInput,
            CryptoError::InvalidEnvelope => Self::InvalidPair,
            CryptoError::Authentication => Self::Authentication,
            _ => Self::Crypto,
        }
    }
}

pub struct Vault {
    connection: Connection,
    logical_id: Uuid,
    directory: std::path::PathBuf,
    _ownership: File,
    _selection: Option<File>,
}

impl Vault {
    /// Applies a supported forward migration after accepting a verified encrypted copy.
    pub fn upgrade(root: &Path, id: Uuid, passphrase: &[u8]) -> Result<(), VaultError> {
        let (active, _selection) = backup::active_lease(root, id)?;
        Self::upgrade_local(&active, id, passphrase)
    }

    pub(crate) fn upgrade_local(
        root: &Path,
        id: Uuid,
        passphrase: &[u8],
    ) -> Result<(), VaultError> {
        storage::validate_root(root)?;
        let directory = root.join(id.to_string());
        storage::require_directory(&directory)?;
        let files = storage::VaultFiles::new(&directory);
        let (_ownership, key, schema) = inspect_pair(&files, id, passphrase)?;
        if schema.version == schema::CURRENT_VERSION {
            return Ok(());
        }

        let backup = directory.join(format!("pre-migration-{}", schema.version));
        storage::snapshot(&files, &backup, |copy| {
            let reader = connection::keyed(&copy.database, OpenFlags::SQLITE_OPEN_READ_ONLY, &key)?;
            let snapshot_schema = schema::inspect(&reader, id)?;
            if snapshot_schema.version != schema.version
                || snapshot_schema.logical_id != schema.logical_id
            {
                return Err(VaultError::Integrity);
            }
            reader.close().map_err(|_| VaultError::Storage)
        })?;

        let mut writer =
            connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_WRITE, &key)?;
        schema::upgrade(&mut writer, id)?;
        writer.close().map_err(|_| VaultError::Storage)
    }

    /// Creates a vault inside an existing, access-restricted native application directory.
    /// The caller supplies the selected ID separately from the vault files.
    pub fn create(root: &Path, id: Uuid, passphrase: &[u8]) -> Result<(), VaultError> {
        storage::validate_root(root)?;
        let _selection = backup::selection_lock(root, id)?;
        if backup::generation(root, id)?.is_some() {
            return Err(VaultError::AlreadyExists);
        }
        let target = root.join(id.to_string());
        storage::require_absent(&target, VaultError::AlreadyExists)?;
        let key = generate_database_key()?;
        let wrapper = wrap_key(passphrase, id.as_bytes(), &key)?;
        let stage = storage::staging_directory(root)?;
        let files = storage::VaultFiles::new(stage.path());
        storage::write_new(&files.wrapper, &wrapper)?;
        storage::write_new(&files.ownership, &[])?;
        let mut writer = connection::keyed(
            &files.database,
            OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_CREATE,
            &key,
        )?;
        schema::initialize(&mut writer, id)?;
        writer.close().map_err(|_| VaultError::Storage)?;
        storage::flush(&files.database)?;

        // Verify the bytes that will actually be published, then close all handles for the move.
        drop(Self::open_pair(&files, id, passphrase)?);
        storage::publish(stage, &target)
    }

    /// Opens an existing selected vault while holding exclusive application ownership.
    pub fn open(root: &Path, id: Uuid, passphrase: &[u8]) -> Result<Self, VaultError> {
        let (active, selection) = backup::active_lease(root, id)?;
        let mut vault = Self::open_pair(
            &storage::VaultFiles::new(&active.join(id.to_string())),
            id,
            passphrase,
        )?;
        vault._selection = Some(selection);
        Ok(vault)
    }

    fn open_pair(
        files: &storage::VaultFiles,
        id: Uuid,
        passphrase: &[u8],
    ) -> Result<Self, VaultError> {
        let (ownership, key, schema) = inspect_pair(files, id, passphrase)?;
        schema::require_current(schema)?;

        let connection =
            connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_WRITE, &key)
                .map_err(|_| VaultError::Integrity)?;
        let logical_id = schema::require_current(schema::inspect(&connection, id)?)?;
        Ok(Self {
            connection,
            logical_id,
            directory: files
                .database
                .parent()
                .ok_or(VaultError::InvalidPath)?
                .to_owned(),
            _ownership: ownership,
            _selection: None,
        })
    }
}

fn inspect_pair(
    files: &storage::VaultFiles,
    id: Uuid,
    passphrase: &[u8],
) -> Result<(File, DatabaseKey, schema::Schema), VaultError> {
    let ownership = files.lock()?;
    files.require_clean_pair()?;
    let wrapper = files.read_wrapper()?;
    let key = unwrap_key(passphrase, id.as_bytes(), &wrapper)?;
    let reader = connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_ONLY, &key)
        .map_err(|_| VaultError::Integrity)?;
    let schema = schema::inspect(&reader, id)?;
    reader.close().map_err(|_| VaultError::Storage)?;
    Ok((ownership, key, schema))
}

pub fn new_vault_id() -> Result<Uuid, VaultError> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|_| VaultError::Crypto)?;
    Ok(uuid::Builder::from_random_bytes(bytes).into_uuid())
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod resilience;
