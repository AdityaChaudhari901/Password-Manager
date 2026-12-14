use std::{
    env,
    fmt::Write,
    fs, io,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::Mutex,
};

use password_manager_vault_core::{
    CredentialDetails, CredentialFields, DesktopSettings, FIXTURE_LOGIN_ORIGIN as FILL_ORIGIN,
    FIXTURE_LOGIN_TITLE as FILL_TITLE, FixtureSaveAccount, FixtureSaveRecord, PrimaryVault,
    PrimaryVaultStatus, ProtectedVaultDirectory, SessionError, SystemEvent, UnlockAdmission, Uuid,
    VaultError,
};
use sha2::{Digest, Sha256};
use windows_sys::Win32::Storage::FileSystem::FILE_ATTRIBUTE_REPARSE_POINT;
use zeroize::Zeroizing;

#[path = "fill_checks.rs"]
pub(crate) mod fill_checks;

const SCRATCH_PREFIX: &str = "password-manager-shared-owner-";
const SAMPLE: &[u8] = b"synthetic native IPC owner fixture only";

struct FillSample {
    id: Uuid,
    revision: Option<i64>,
    username: Zeroizing<String>,
    password: Zeroizing<String>,
    seed_digest: Option<String>,
}

pub(super) struct SharedVault {
    owner: PrimaryVault,
    vault_path: PathBuf,
    sample: Mutex<Option<FillSample>>,
}

impl SharedVault {
    pub(super) fn open(scratch: &Path) -> io::Result<Self> {
        let invalid_path =
            || io::Error::new(io::ErrorKind::InvalidInput, "Invalid fixture directory");
        let name = scratch
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or_else(invalid_path)?;
        if !name.starts_with(SCRATCH_PREFIX) || name == SCRATCH_PREFIX {
            return Err(invalid_path());
        }

        let temp = env::temp_dir();
        let canonical_scratch = temp.canonicalize()?.join(name);
        if scratch != temp.join(name) && scratch != canonical_scratch {
            return Err(invalid_path());
        }
        let metadata = fs::symlink_metadata(scratch)?;
        if !metadata.is_dir()
            || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || scratch.canonicalize()? != canonical_scratch
        {
            return Err(invalid_path());
        }

        // The protected directory also pins the scratch directory and each ancestor.
        let vault_path = scratch.join("vault");
        let root =
            ProtectedVaultDirectory::open_or_create(&vault_path).map_err(io::Error::other)?;
        let owner = PrimaryVault::open(root).map_err(io::Error::other)?;
        if owner.status() == PrimaryVaultStatus::Missing {
            owner
                .save_settings(
                    owner.admission(),
                    DesktopSettings {
                        idle_minutes: 1,
                        ..DesktopSettings::default()
                    },
                )
                .map_err(io::Error::other)?;
            owner.create(SAMPLE).map_err(io::Error::other)?;
        }
        Ok(Self {
            owner,
            vault_path,
            sample: Mutex::new(None),
        })
    }

    pub(super) fn admission(&self) -> UnlockAdmission {
        // Observing status applies any expired idle deadline before taking the snapshot.
        self.owner.status();
        self.owner.admission()
    }

    pub(super) fn status(&self) -> PrimaryVaultStatus {
        self.owner.status()
    }

    pub(super) fn publish_unlocked<T>(
        &self,
        expected: UnlockAdmission,
        publish: impl FnOnce() -> T,
    ) -> Option<T> {
        self.owner.with_active_admission(expected, publish)
    }

    pub(super) fn unlock(&self) -> io::Result<()> {
        self.owner
            .unlock(SAMPLE, self.admission())
            .map_err(io::Error::other)
    }

    pub(super) fn lock(&self) {
        self.owner.lock();
    }

    pub(super) fn event(&self, event: SystemEvent) {
        self.owner.system_event(event);
    }

    pub(super) fn single_owner(&self) -> bool {
        matches!(
            ProtectedVaultDirectory::open_or_create(&self.vault_path).and_then(PrimaryVault::open),
            Err(VaultError::Busy)
        )
    }

    pub(super) fn seed_fill(&self) -> io::Result<String> {
        if self.status() != PrimaryVaultStatus::Unlocked {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let mut sample = self.sample.lock().map_err(|_| io::ErrorKind::Other)?;
        if let Some(existing) = sample.as_ref() {
            return existing
                .seed_digest
                .clone()
                .ok_or_else(|| io::ErrorKind::AlreadyExists.into());
        }
        let expected = self.admission();
        if !self
            .owner
            .records(expected, "", 1, 0)
            .map_err(io::Error::other)?
            .is_empty()
        {
            return Err(io::ErrorKind::AlreadyExists.into());
        }
        let username = Zeroizing::new(Uuid::new_v4().simple().to_string());
        let password = Zeroizing::new(Uuid::new_v4().simple().to_string());
        let bytes = Sha256::new()
            .chain_update(username.as_bytes())
            .chain_update(b":")
            .chain_update(password.as_bytes())
            .finalize();
        let mut digest = String::with_capacity(64);
        for byte in bytes {
            write!(digest, "{byte:02x}").map_err(io::Error::other)?;
        }
        let id = self
            .owner
            .add_record(
                expected,
                CredentialFields {
                    title: FILL_TITLE,
                    username: &username,
                    favorite: false,
                    origins: &[FILL_ORIGIN],
                },
                password.as_bytes(),
            )
            .map_err(io::Error::other)?;
        *sample = Some(FillSample {
            id,
            revision: None,
            username,
            password,
            seed_digest: Some(digest.clone()),
        });
        Ok(digest)
    }

    pub(super) fn fill_record(
        &self,
        expected: UnlockAdmission,
    ) -> io::Result<Option<CredentialDetails>> {
        let sample = self.sample.lock().map_err(|_| io::ErrorKind::Other)?;
        let Some(sample) = sample.as_ref() else {
            return Ok(None);
        };
        let details = self
            .owner
            .record(expected, sample.id)
            .map_err(io::Error::other)?;
        Ok(details.filter(|row| {
            row.origins == [FILL_ORIGIN]
                && row.metadata.username == *sample.username
                && match sample.revision {
                    Some(revision) => row.metadata.revision == revision,
                    None => row.metadata.title == FILL_TITLE,
                }
        }))
    }

    pub(super) fn save_state(
        &self,
        admission: UnlockAdmission,
        account: &FixtureSaveAccount,
    ) -> Result<Option<FixtureSaveRecord>, SessionError> {
        self.owner.fixture_save_state(admission, account)
    }

    pub(super) fn save_record(
        &self,
        admission: UnlockAdmission,
        account: &FixtureSaveAccount,
        expected: Option<FixtureSaveRecord>,
        password: &str,
        port_active: impl FnOnce() -> bool,
    ) -> Result<(), SessionError> {
        let mut sample = self.sample.lock().map_err(|_| VaultError::Storage)?;
        let record =
            self.owner
                .save_fixture_record(admission, account, expected, password, port_active)?;
        *sample = Some(FillSample {
            id: record.id,
            revision: Some(record.revision),
            username: Zeroizing::new(account.username().to_owned()),
            password: Zeroizing::new(password.to_owned()),
            seed_digest: None,
        });
        Ok(())
    }

    pub(super) fn with_fill_sample<T>(
        &self,
        id: Uuid,
        encode: impl FnOnce(&str, &str) -> T,
    ) -> Option<T> {
        let sample = self.sample.lock().ok()?;
        let sample = sample.as_ref().filter(|sample| sample.id == id)?;
        Some(encode(&sample.username, &sample.password))
    }
}

pub(super) fn checks() -> io::Result<()> {
    let unrelated = tempfile::tempdir()?;
    assert!(SharedVault::open(unrelated.path()).is_err());
    assert!(!unrelated.path().join("vault").exists());
    let nested = tempfile::Builder::new()
        .prefix(SCRATCH_PREFIX)
        .tempdir_in(unrelated.path())?;
    assert!(SharedVault::open(nested.path()).is_err());
    assert!(!nested.path().join("vault").exists());
    let file = tempfile::Builder::new().prefix(SCRATCH_PREFIX).tempfile()?;
    assert!(SharedVault::open(file.path()).is_err());

    let scratch = tempfile::Builder::new().prefix(SCRATCH_PREFIX).tempdir()?;
    let absent = scratch.path().to_owned();
    scratch.close()?;
    assert!(SharedVault::open(&absent).is_err());
    assert!(!absent.exists());

    let scratch = tempfile::Builder::new().prefix(SCRATCH_PREFIX).tempdir()?;
    let owner = SharedVault::open(scratch.path())?;
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    assert!(owner.single_owner());
    let locked = owner.admission();
    assert_eq!(owner.publish_unlocked(locked, || ()), None);
    owner.unlock()?;
    assert_eq!(owner.status(), PrimaryVaultStatus::Unlocked);
    assert_eq!(owner.publish_unlocked(locked, || ()), None);
    let unlocked = owner.admission();
    assert_eq!(
        owner.publish_unlocked(unlocked, || "synthetic"),
        Some("synthetic")
    );
    owner.lock();
    assert_eq!(owner.publish_unlocked(unlocked, || ()), None);

    owner.unlock()?;
    owner.event(SystemEvent::SessionLocked);
    owner.event(SystemEvent::Suspend);
    owner.event(SystemEvent::Resume);
    assert!(owner.unlock().is_err());
    owner.event(SystemEvent::SessionUnlocked);
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    owner.unlock()?;
    owner.event(SystemEvent::Suspend);
    owner.event(SystemEvent::SessionLocked);
    owner.event(SystemEvent::SessionUnlocked);
    assert!(owner.unlock().is_err());
    owner.event(SystemEvent::Resume);
    assert_eq!(owner.status(), PrimaryVaultStatus::Locked);
    owner.unlock()?;

    let marker = scratch
        .path()
        .join("vault")
        .join("primary")
        .join("vault-id");
    let original = fs::read(&marker)?;
    drop(owner);
    let reopened = SharedVault::open(scratch.path())?;
    assert_eq!(reopened.status(), PrimaryVaultStatus::Locked);
    assert_eq!(
        reopened
            .owner
            .settings()
            .map_err(io::Error::other)?
            .idle_minutes,
        1
    );
    assert_eq!(fs::read(&marker)?, original);
    reopened.unlock()?;
    drop(reopened);

    fs::write(&marker, b"damaged fixture marker")?;
    assert!(SharedVault::open(scratch.path()).is_err());
    assert_eq!(fs::read(marker)?, b"damaged fixture marker");
    println!("Shared synthetic vault checks passed.");
    Ok(())
}
