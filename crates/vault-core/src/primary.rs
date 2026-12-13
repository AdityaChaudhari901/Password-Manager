use std::{
    ffi::OsStr,
    fs::File,
    io::Read,
    path::{Component, Path},
    sync::{
        Mutex, MutexGuard, OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use crate::{
    CredentialDetails, CredentialFields, CredentialInput, CredentialMetadata,
    ProtectedVaultDirectory, RestoreArchive, RestorePreview, SessionError, SessionStatus,
    SystemEvent, Uuid, Vault, VaultError, VaultSession, backup, new_vault_id, storage,
};

const SUSPENDED: u64 = 1;
const WINDOWS_LOCKED: u64 = 2;
const INHIBITED: u64 = SUSPENDED | WINDOWS_LOCKED;
// The low bits record Windows availability. The remaining bits identify the admission generation.
const NEXT_ADMISSION: u64 = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PrimaryVaultStatus {
    Missing,
    Locked,
    Unlocked,
}

#[derive(Clone, Copy, Eq, PartialEq)]
pub struct UnlockAdmission {
    owner: u64,
    session: Option<u64>,
}

impl UnlockAdmission {
    pub fn ticket(self) -> String {
        match self.session {
            Some(generation) => format!("{}/{}", self.owner, generation),
            None => format!("{}/-", self.owner),
        }
    }
}

/// Owns one application vault for the lifetime of the native desktop process.
pub struct PrimaryVault {
    session: OnceLock<VaultSession>,
    operation: Mutex<()>,
    admission: AtomicU64,
    _lease: File,
    root: ProtectedVaultDirectory,
}

impl PrimaryVault {
    pub fn open(root: ProtectedVaultDirectory) -> Result<Self, VaultError> {
        let lease = backup::selection_lock(root.path(), Uuid::nil())?;
        root.revalidate()?;
        let primary = root.path().join("primary");
        let session = match storage::require_directory(&primary) {
            Ok(()) => Some(selected_session(&primary)?),
            Err(VaultError::Missing) => None,
            Err(error) => return Err(error),
        };
        Ok(Self {
            session: session.map_or_else(OnceLock::new, OnceLock::from),
            operation: Mutex::new(()),
            admission: AtomicU64::new(0),
            _lease: lease,
            root,
        })
    }

    pub fn status(&self) -> PrimaryVaultStatus {
        match self.session.get().map(VaultSession::status) {
            None => PrimaryVaultStatus::Missing,
            Some(SessionStatus::Locked) => PrimaryVaultStatus::Locked,
            Some(SessionStatus::Unlocked) => PrimaryVaultStatus::Unlocked,
        }
    }

    pub fn create(&self, passphrase: &[u8]) -> Result<(), SessionError> {
        let _operation = self.operation()?;
        if self.session.get().is_some() {
            return Err(VaultError::AlreadyExists.into());
        }
        self.root.revalidate()?;
        let primary = self.root.path().join("primary");
        storage::require_absent(&primary, VaultError::AlreadyExists)?;
        let id = new_vault_id()?;
        let stage = storage::staging_directory(self.root.path())?;
        storage::write_new(&stage.path().join("vault-id"), id.as_bytes())?;
        Vault::create(stage.path(), id, passphrase)?;
        let session = VaultSession::new(primary.clone(), id, None)?;
        storage::publish(stage, &primary)?;
        self.session
            .set(session)
            .map_err(|_| VaultError::Integrity)?;
        Ok(())
    }

    pub fn admission(&self) -> UnlockAdmission {
        UnlockAdmission {
            owner: self.admission.load(Ordering::Acquire),
            session: self.session.get().map(VaultSession::generation),
        }
    }

    pub fn unlock(
        &self,
        passphrase: &[u8],
        admission: UnlockAdmission,
    ) -> Result<(), SessionError> {
        let _operation = self.operation()?;
        let allowed = || {
            admission.owner & INHIBITED == 0
                && self.admission.load(Ordering::Acquire) == admission.owner
        };
        if !allowed() {
            return Err(SessionError::Locked);
        }
        let session = self.session.get().ok_or(VaultError::Missing)?;
        if session.status() == SessionStatus::Unlocked {
            return Err(SessionError::AlreadyUnlocked);
        }
        self.root.revalidate()?;
        session.unlock_if(passphrase, |generation| {
            allowed() && admission.session == Some(generation)
        })
    }

    pub fn lock(&self) {
        self.revoke(0, 0);
    }

    pub fn records(
        &self,
        admission: UnlockAdmission,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<CredentialMetadata>, SessionError> {
        self.with_record(admission, false, |vault| {
            vault.list_credentials(query, limit, offset)
        })
    }

    pub fn record(
        &self,
        admission: UnlockAdmission,
        id: Uuid,
    ) -> Result<Option<CredentialDetails>, SessionError> {
        self.with_record(admission, false, |vault| vault.record_details(id))
    }

    pub fn add_record(
        &self,
        admission: UnlockAdmission,
        fields: CredentialFields<'_>,
        sample_password: &[u8],
    ) -> Result<Uuid, SessionError> {
        self.with_record(admission, true, |vault| {
            vault.create_credential(CredentialInput {
                title: fields.title,
                username: fields.username,
                favorite: fields.favorite,
                origins: fields.origins,
                password: sample_password,
                notes: &[],
            })
        })
    }

    pub fn edit_record(
        &self,
        admission: UnlockAdmission,
        id: Uuid,
        revision: i64,
        fields: CredentialFields<'_>,
    ) -> Result<(), SessionError> {
        self.with_record(admission, true, |vault| {
            vault.update_metadata(id, revision, fields)
        })
    }

    fn with_record<T>(
        &self,
        admission: UnlockAdmission,
        write: bool,
        operation: impl FnOnce(&mut Vault) -> Result<T, VaultError>,
    ) -> Result<T, SessionError> {
        let session = self.session.get().ok_or(SessionError::Locked)?;
        session.with_vault_if(
            write,
            |generation| self.current_record_admission(admission, generation),
            operation,
        )
    }

    /// Check admission and run a short callback synchronized with session revocation.
    /// The callback must not call back into the vault owner.
    pub fn with_active_admission<T>(
        &self,
        admission: UnlockAdmission,
        publish: impl FnOnce() -> T,
    ) -> Option<T> {
        self.session.get()?.while_unlocked(
            |generation| self.current_record_admission(admission, generation),
            publish,
        )
    }

    pub fn permits_backup(&self, admission: UnlockAdmission) -> bool {
        self.with_locked_admission(admission, || ()).is_some()
    }

    /// Bind the native selection before handing the archive work to a worker.
    pub fn prepare_backup_destination(
        &self,
        admission: UnlockAdmission,
        selected_folder: &Path,
    ) -> Result<ProtectedVaultDirectory, SessionError> {
        if self.status() == PrimaryVaultStatus::Unlocked {
            return Err(SessionError::AlreadyUnlocked);
        }
        if !self.permits_backup(admission) {
            return Err(SessionError::Locked);
        }
        Ok(ProtectedVaultDirectory::open_or_create_outside(
            &selected_folder.join("Password Manager Backups"),
            Some(self.root.path()),
        )?)
    }

    pub fn backup_sample(
        &self,
        admission: UnlockAdmission,
        passphrase: &[u8],
        destination: &ProtectedVaultDirectory,
        file_name: &OsStr,
    ) -> Result<(), SessionError> {
        let _operation = self.operation()?;
        if self.status() == PrimaryVaultStatus::Unlocked {
            return Err(SessionError::AlreadyUnlocked);
        }
        if !self.permits_backup(admission) {
            return Err(SessionError::Locked);
        }
        let name = Path::new(file_name);
        if !matches!(name.components().next(), Some(Component::Normal(part)) if part == file_name) {
            return Err(VaultError::InvalidPath.into());
        }
        self.root.revalidate()?;
        if destination.path().starts_with(self.root.path())
            || self.root.path().starts_with(destination.path())
        {
            return Err(VaultError::InvalidPath.into());
        }
        destination.revalidate()?;
        let session = self.session.get().ok_or(SessionError::Locked)?;
        let (root, id) = session.backup_selection();
        let target = destination.path().join(file_name);
        backup::create_backup_checked(root, id, passphrase, &target, |pending, target| {
            self.with_locked_admission(admission, || {
                destination.revalidate_boundary()?;
                storage::publish_file(pending, target)
            })
            .ok_or(VaultError::AdmissionRevoked)?
        })?;
        Ok(())
    }

    pub fn preview_restore(
        &self,
        admission: UnlockAdmission,
        source: RestoreArchive,
        passphrase: &[u8],
    ) -> Result<RestorePreview, SessionError> {
        let _operation = self.operation()?;
        let session = self.session.get().ok_or(SessionError::Locked)?;
        self.root.revalidate()?;
        session.preview_restore(
            |generation| self.current_record_admission(admission, generation),
            source,
            passphrase,
        )
    }

    pub fn begin_restore_picker(&self, admission: UnlockAdmission) -> Result<(), SessionError> {
        let _operation = self.operation()?;
        let session = self.session.get().ok_or(SessionError::Locked)?;
        session.clear_restore(|generation| self.current_record_admission(admission, generation))
    }

    /// Submit a preview only while its specific verified stage is still held by Rust.
    pub fn with_restore_preview<T>(
        &self,
        admission: UnlockAdmission,
        token: Uuid,
        publish: impl FnOnce(std::time::Duration) -> T,
    ) -> Option<T> {
        self.session.get()?.with_restore_preview(
            |generation| self.current_record_admission(admission, generation),
            token,
            publish,
        )
    }

    pub fn confirm_restore(
        &self,
        admission: UnlockAdmission,
        token: Uuid,
    ) -> Result<(), SessionError> {
        let _operation = self.operation()?;
        let session = self.session.get().ok_or(VaultError::RestoreExpired)?;
        self.root.revalidate()?;
        let stage = session.take_restore(
            |generation| self.current_record_admission(admission, generation),
            token,
        )?;
        stage.activate()?;
        Ok(())
    }

    pub fn cancel_restore(
        &self,
        admission: UnlockAdmission,
        token: Uuid,
    ) -> Result<(), SessionError> {
        let _operation = self.operation()?;
        let session = self.session.get().ok_or(VaultError::RestoreExpired)?;
        drop(session.take_restore(
            |generation| self.current_record_admission(admission, generation),
            token,
        )?);
        Ok(())
    }

    fn with_locked_admission<T>(
        &self,
        admission: UnlockAdmission,
        apply: impl FnOnce() -> T,
    ) -> Option<T> {
        self.session.get()?.while_locked(
            |generation| self.current_record_admission(admission, generation),
            apply,
        )
    }

    fn current_record_admission(&self, admission: UnlockAdmission, generation: u64) -> bool {
        admission.owner & INHIBITED == 0
            && self.admission.load(Ordering::Acquire) == admission.owner
            && admission.session == Some(generation)
    }

    pub fn system_event(&self, event: SystemEvent) {
        match event {
            SystemEvent::Suspend => self.revoke(SUSPENDED, 0),
            SystemEvent::Resume => self.revoke(0, SUSPENDED),
            SystemEvent::SessionLocked => self.revoke(WINDOWS_LOCKED, 0),
            SystemEvent::SessionUnlocked => self.revoke(0, WINDOWS_LOCKED),
        }
    }

    fn operation(&self) -> Result<MutexGuard<'_, ()>, SessionError> {
        self.operation.try_lock().map_err(|error| match error {
            std::sync::TryLockError::WouldBlock => SessionError::Busy,
            std::sync::TryLockError::Poisoned(_) => VaultError::Storage.into(),
        })
    }

    fn revoke(&self, set: u64, clear: u64) {
        let invalidate = || {
            let _ = self
                .admission
                .try_update(Ordering::AcqRel, Ordering::Acquire, |current| {
                    Some((current.wrapping_add(NEXT_ADMISSION) | set) & !clear)
                });
        };
        match self.session.get() {
            Some(session) => session.revoke(invalidate),
            None => {
                invalidate();
                if let Some(session) = self.session.get() {
                    session.lock();
                }
            }
        }
    }
}

fn selected_session(path: &Path) -> Result<VaultSession, VaultError> {
    let mut marker =
        storage::managed_file(&path.join("vault-id"), false).map_err(|_| VaultError::Integrity)?;
    let mut id = [0; 16];
    marker
        .read_exact(&mut id)
        .map_err(|_| VaultError::Integrity)?;
    let id = Uuid::from_bytes(id);
    if id.is_nil() || marker.read(&mut [0])? != 0 {
        return Err(VaultError::Integrity);
    }
    let active = backup::selected_root(path, id, backup::generation(path, id)?);
    let files = storage::VaultFiles::new(&active.join(id.to_string()));
    storage::managed_file(&files.ownership, false).map_err(|_| VaultError::Integrity)?;
    files
        .require_clean_pair()
        .map_err(|_| VaultError::Integrity)?;
    VaultSession::new(path.to_owned(), id, None).map_err(|_| VaultError::Storage)
}
