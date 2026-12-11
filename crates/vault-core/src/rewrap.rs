use std::path::Path;

use password_manager_crypto_core::{DatabaseKey, WRAPPED_KEY_LEN, unwrap_key, wrap_key};
use rusqlite::OpenFlags;
use tempfile::TempDir;

use crate::{
    Uuid, Vault, VaultError, connection, schema,
    storage::{self, VaultFiles},
};

pub(crate) enum Publication {
    Changed,
    Unchanged(VaultError),
    Uncertain,
}

pub(crate) struct Prepared {
    stage: TempDir,
    original: [u8; WRAPPED_KEY_LEN],
    replacement: [u8; WRAPPED_KEY_LEN],
}

impl Prepared {
    pub fn publish(
        self,
        files: &VaultFiles,
        replace: impl FnOnce(&Path, &Path) -> Result<(), VaultError>,
    ) -> Publication {
        if files.read_wrapper().ok().as_ref() != Some(&self.original) {
            return Publication::Uncertain;
        }
        let result = replace(&VaultFiles::new(self.stage.path()).wrapper, &files.wrapper);
        match files.read_wrapper() {
            Ok(observed) if observed == self.replacement => Publication::Changed,
            Ok(observed) if observed == self.original => {
                Publication::Unchanged(result.err().unwrap_or(VaultError::Storage))
            }
            _ => Publication::Uncertain,
        }
    }
}

/// The live repository keeps its ownership lock for the lifetime of this operation.
pub(crate) fn prepare(
    vault: &Vault,
    files: &VaultFiles,
    id: Uuid,
    current: &[u8],
    new: &[u8],
) -> Result<Prepared, VaultError> {
    files.require_clean_pair()?;
    let original = files.read_wrapper()?;
    let key = unwrap_key(current, id.as_bytes(), &original)?;
    check_database(vault, files, id, &key)?;
    let replacement = wrap_key(new, id.as_bytes(), &key)?;
    let stage = storage::staging_directory(files.wrapper.parent().ok_or(VaultError::InvalidPath)?)?;
    let staged = VaultFiles::new(stage.path());
    storage::write_new(&staged.wrapper, &replacement)?;
    let verified = staged.read_wrapper()?;
    if verified != replacement {
        return Err(VaultError::Integrity);
    }
    let staged_key =
        unwrap_key(new, id.as_bytes(), &verified).map_err(|_| VaultError::Integrity)?;
    check_database(vault, files, id, &staged_key)?;
    Ok(Prepared {
        stage,
        original,
        replacement,
    })
}

fn check_database(
    vault: &Vault,
    files: &VaultFiles,
    id: Uuid,
    key: &DatabaseKey,
) -> Result<(), VaultError> {
    let reader = connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_ONLY, key)
        .map_err(|_| VaultError::Integrity)?;
    let logical_id = schema::require_current(schema::inspect(&reader, id)?)?;
    if logical_id != vault.logical_id {
        return Err(VaultError::InvalidPair);
    }
    reader.close().map_err(|_| VaultError::Storage)
}
