mod archive;

use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use password_manager_crypto_core::DatabaseKey;
use rusqlite::OpenFlags;
use tempfile::TempDir;

use crate::{
    Uuid, Vault, VaultError, connection, inspect_pair, new_vault_id, schema,
    session::RestoreBinding,
    storage::{self, VaultFiles},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RestoreSummary {
    pub vault_id: Uuid,
    pub created_at: u64,
    pub credentials: u64,
}

/// The read-only file opened for a native path selection.
pub struct RestoreArchive(File);

impl RestoreArchive {
    pub fn open(path: &Path) -> Result<Self, VaultError> {
        if !path
            .extension()
            .and_then(|value| value.to_str())
            .is_some_and(|value| value.eq_ignore_ascii_case("pmbk"))
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(Self(crate::protected_directory::open_restore_file(path)?))
    }
}

/// The exact verified restore staged for a trusted caller's explicit confirmation.
/// Dropping the value cancels the restore.
pub struct VerifiedRestore {
    root: PathBuf,
    stage: TempDir,
    summary: RestoreSummary,
    fingerprint: [u8; 32],
    previous: Option<Uuid>,
    expires_at: Instant,
    binding: Option<RestoreBinding>,
    _active_ownership: Option<File>,
    _selection: File,
}

impl VerifiedRestore {
    pub fn summary(&self) -> RestoreSummary {
        self.summary
    }

    pub(crate) fn expires_at(&self) -> Instant {
        self.expires_at
    }

    /// Activates this verified stage and leaves every previous generation in place.
    pub fn activate(self) -> Result<(), VaultError> {
        self.activate_with(storage::replace_wrapper)
    }

    fn activate_with(
        mut self,
        replace: impl FnOnce(&Path, &Path) -> Result<(), VaultError>,
    ) -> Result<(), VaultError> {
        if Instant::now() >= self.expires_at {
            return Err(VaultError::RestoreExpired);
        }
        let id = self.summary.vault_id;
        let files = VaultFiles::new(&self.stage.path().join(id.to_string()));
        if archive::fingerprint(&files)? != self.fingerprint
            || generation(&self.root, id)? != self.previous
        {
            return Err(VaultError::Integrity);
        }
        drop(files.lock()?);
        let binding = self.binding.take();
        let switch = || self.switch(replace);
        if let Some(binding) = binding {
            binding.activate(switch)
        } else {
            switch()
        }
    }

    fn switch(
        self,
        replace: impl FnOnce(&Path, &Path) -> Result<(), VaultError>,
    ) -> Result<(), VaultError> {
        if Instant::now() >= self.expires_at {
            return Err(VaultError::RestoreExpired);
        }
        let id = self.summary.vault_id;
        let next = new_vault_id()?;
        let generations = generations_path(&self.root, id);
        let generation_root = generations.join(next.to_string());
        let pointer = active_path(&self.root, id);
        let selection_stage = storage::staging_directory(&self.root)?;
        let mut previous = self.previous;
        if previous.is_none() && self._active_ownership.is_some() {
            // Record the verified existing selection before publishing any alternative.
            let legacy = selection_stage.path().join("legacy");
            storage::write_new(&legacy, Uuid::nil().as_bytes())?;
            storage::publish_file(&legacy, &pointer)?;
            previous = Some(Uuid::nil());
        }
        match fs::create_dir(&generations) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                storage::require_directory(&generations)?
            }
            Err(error) => return Err(error.into()),
        }
        let pending_pointer = selection_stage.path().join("active");
        storage::write_new(&pending_pointer, next.as_bytes())?;
        storage::publish(self.stage, &generation_root)?;

        let result = if previous.is_some() {
            replace(&pending_pointer, &pointer)
        } else {
            storage::publish_file(&pending_pointer, &pointer)
        };
        match generation(&self.root, id) {
            Ok(Some(observed)) if observed == next => {
                let files = VaultFiles::new(&generation_root.join(id.to_string()));
                files.require_clean_pair()?;
                drop(files.lock()?);
                Ok(())
            }
            Ok(observed) if observed == previous => {
                Err(result.err().unwrap_or(VaultError::Storage))
            }
            _ => Err(VaultError::Integrity),
        }
    }
}

/// Writes a verified encrypted backup to a new file chosen by a trusted native caller.
/// The selected vault must be closed so this operation can acquire exclusive ownership.
/// The caller supplies an access-restricted destination directory.
pub fn create_backup(
    root: &Path,
    id: Uuid,
    passphrase: &[u8],
    destination: &Path,
) -> Result<(), VaultError> {
    create_backup_checked(root, id, passphrase, destination, storage::publish_file)
}

pub(crate) fn create_backup_checked(
    root: &Path,
    id: Uuid,
    passphrase: &[u8],
    destination: &Path,
    publish: impl FnOnce(&Path, &Path) -> Result<(), VaultError>,
) -> Result<(), VaultError> {
    if !destination
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pmbk"))
        || destination
            .file_name()
            .and_then(|name| name.to_str())
            .is_none_or(|name| name.contains(':') || name.ends_with(['.', ' ']))
    {
        return Err(VaultError::InvalidPath);
    }
    create_backup_with(root, id, passphrase, destination, archive::write, publish)
}

fn create_backup_with(
    root: &Path,
    id: Uuid,
    passphrase: &[u8],
    destination: &Path,
    write: impl FnOnce(&VaultFiles, Uuid, u64, &DatabaseKey, &mut File) -> Result<(), VaultError>,
    publish: impl FnOnce(&Path, &Path) -> Result<(), VaultError>,
) -> Result<(), VaultError> {
    let parent = destination.parent().ok_or(VaultError::InvalidPath)?;
    storage::validate_root(parent)?;
    storage::require_absent(destination, VaultError::AlreadyExists)?;
    let (active, _selection) = active_lease(root, id)?;
    let source = VaultFiles::new(&active.join(id.to_string()));
    let (_ownership, key, existing_schema) = inspect_pair(&source, id, passphrase)?;
    schema::require_current(existing_schema)?;
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| VaultError::Storage)?
        .as_secs();

    let pending = storage::staging_directory(parent)?;
    let temporary = pending.path().join("backup");
    let mut writer = File::create_new(&temporary)?;
    write(&source, id, now, &key, &mut writer)?;
    writer.sync_all()?;
    drop(writer);
    let staged = archive::read(root, &temporary, Some(id), passphrase)?;
    schema::require_current(inspect_staged(&staged.files, id, &staged.key)?.0)?;
    publish(&temporary, destination)
}

/// Authenticates and prepares a backup for creating a vault in a new installation.
/// Existing-vault confirmation is managed by `VaultSession::stage_restore`.
pub fn stage_restore(
    root: &Path,
    input: &Path,
    passphrase: &[u8],
) -> Result<VerifiedRestore, VaultError> {
    stage(root, None, input, passphrase, None)
}

pub(crate) fn stage(
    root: &Path,
    selected: Option<Uuid>,
    input: &Path,
    passphrase: &[u8],
    binding: Option<RestoreBinding>,
) -> Result<VerifiedRestore, VaultError> {
    storage::validate_root(root)?;
    let staged = archive::read(root, input, selected, passphrase)?;
    verify_stage(root, selected, staged, passphrase, binding)
}

pub(crate) fn stage_selected(
    root: &Path,
    selected: Uuid,
    input: RestoreArchive,
    passphrase: &[u8],
    binding: RestoreBinding,
) -> Result<VerifiedRestore, VaultError> {
    storage::validate_root(root)?;
    let staged = archive::read_file(root, input.0, Some(selected), passphrase)?;
    verify_stage(root, Some(selected), staged, passphrase, Some(binding))
}

fn verify_stage(
    root: &Path,
    selected: Option<Uuid>,
    staged: archive::StagedArchive,
    passphrase: &[u8],
    binding: Option<RestoreBinding>,
) -> Result<VerifiedRestore, VaultError> {
    let id = staged.header.id;
    let (schema, credentials) = inspect_staged(&staged.files, id, &staged.key)?;
    if schema.version != schema::CURRENT_VERSION {
        Vault::upgrade_local(staged.stage.path(), id, passphrase)?;
        schema::require_current(inspect_staged(&staged.files, id, &staged.key)?.0)?;
    }
    let fingerprint = archive::fingerprint(&staged.files)?;
    let selection = selection_lock(root, id)?;
    let previous = generation(root, id)?;
    let active_root = selected_root(root, id, previous);
    let active = active_root.join(id.to_string());
    let active_ownership = if selected.is_some() {
        storage::validate_root(&active_root)?;
        storage::require_directory(&active)?;
        Some(VaultFiles::new(&active).lock()?)
    } else {
        if previous.is_some() {
            return Err(VaultError::AlreadyExists);
        }
        storage::require_absent(&active, VaultError::AlreadyExists)?;
        None
    };
    Ok(VerifiedRestore {
        root: root.to_owned(),
        stage: staged.stage,
        summary: RestoreSummary {
            vault_id: id,
            created_at: staged.header.created_at,
            credentials,
        },
        fingerprint,
        previous,
        expires_at: Instant::now() + Duration::from_secs(300),
        binding,
        _active_ownership: active_ownership,
        _selection: selection,
    })
}

fn inspect_staged(
    files: &VaultFiles,
    id: Uuid,
    key: &DatabaseKey,
) -> Result<(schema::Schema, u64), VaultError> {
    let reader = connection::keyed(&files.database, OpenFlags::SQLITE_OPEN_READ_ONLY, key)
        .map_err(|_| VaultError::Integrity)?;
    let schema = schema::inspect(&reader, id)?;
    let count: i64 = reader.query_row(
        "SELECT count(*) FROM credentials WHERE vault_id = ?1",
        [schema.logical_id.as_bytes().as_slice()],
        |row| row.get(0),
    )?;
    let count = u64::try_from(count).map_err(|_| VaultError::Integrity)?;
    reader.close().map_err(|_| VaultError::Storage)?;
    Ok((schema, count))
}

/// The returned guard keeps another cooperating native session or restore from changing selection.
pub(crate) fn active_lease(root: &Path, id: Uuid) -> Result<(PathBuf, File), VaultError> {
    storage::validate_root(root)?;
    let lock = selection_lock(root, id)?;
    let selected = generation(root, id)?;
    let active = selected_root(root, id, selected);
    storage::validate_root(&active)?;
    storage::require_directory(&active.join(id.to_string()))?;
    Ok((active, lock))
}

pub(crate) fn selection_lock(root: &Path, id: Uuid) -> Result<File, VaultError> {
    let path = root.join(format!(".selection-{id}.lock"));
    match storage::write_new(&path, &[]) {
        Ok(()) | Err(VaultError::AlreadyExists) => storage::lock_file(&path),
        Err(error) => Err(error),
    }
}

fn active_path(root: &Path, id: Uuid) -> PathBuf {
    root.join(format!(".active-{id}"))
}

pub(crate) fn generation(root: &Path, id: Uuid) -> Result<Option<Uuid>, VaultError> {
    let pointer = active_path(root, id);
    // Inspect the directory entry so an unusable existing pointer cannot look like no pointer.
    match storage::require_absent(&pointer, VaultError::AlreadyExists) {
        Ok(()) => {
            let generations = generations_path(root, id);
            match storage::require_absent(&generations, VaultError::AlreadyExists) {
                Ok(()) => {}
                Err(VaultError::AlreadyExists) => {
                    storage::require_directory(&generations)?;
                    if fs::read_dir(generations)?.next().transpose()?.is_some() {
                        return Err(VaultError::Integrity);
                    }
                }
                Err(error) => return Err(error),
            }
            Ok(None)
        }
        Err(VaultError::AlreadyExists) => {
            let mut bytes = [0; 16];
            let mut file =
                storage::managed_file(&pointer, false).map_err(|_| VaultError::Integrity)?;
            file.read_exact(&mut bytes)
                .map_err(|_| VaultError::Integrity)?;
            if file.read(&mut [0])? != 0 {
                return Err(VaultError::Integrity);
            }
            Ok(Some(Uuid::from_bytes(bytes)))
        }
        Err(error) => Err(error),
    }
}

fn generations_path(root: &Path, id: Uuid) -> PathBuf {
    root.join(format!(".generations-{id}"))
}

pub(crate) fn selected_root(root: &Path, id: Uuid, selected: Option<Uuid>) -> PathBuf {
    selected
        .filter(|generation| !generation.is_nil())
        .map_or_else(
            || root.to_owned(),
            |generation| generations_path(root, id).join(generation.to_string()),
        )
}

#[cfg(test)]
mod tests;
