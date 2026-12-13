use std::{
    fs::{self, File, Metadata, OpenOptions, TryLockError},
    io::{self, BufRead, BufReader, Read, Write},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Path, PathBuf, Prefix},
};

use password_manager_crypto_core::WRAPPED_KEY_LEN;
use tempfile::{Builder, TempDir};
use windows_sys::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetFileInformationByHandle, MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
};

use crate::VaultError;

pub(crate) struct VaultFiles {
    pub database: PathBuf,
    pub wrapper: PathBuf,
    pub ownership: PathBuf,
}

impl VaultFiles {
    pub fn new(directory: &Path) -> Self {
        Self {
            database: directory.join("vault.db"),
            wrapper: directory.join("key.wrap"),
            ownership: directory.join(".owner"),
        }
    }

    pub fn lock(&self) -> Result<File, VaultError> {
        lock_file(&self.ownership)
    }

    pub fn require_clean_pair(&self) -> Result<(), VaultError> {
        require_file(&self.wrapper)?;
        require_file(&self.database)?;
        for sidecar in ["vault.db-journal", "vault.db-wal", "vault.db-shm"] {
            require_absent(
                &self.database.with_file_name(sidecar),
                VaultError::Integrity,
            )?;
        }
        Ok(())
    }

    pub fn read_wrapper(&self) -> Result<[u8; WRAPPED_KEY_LEN], VaultError> {
        let mut public_metadata = Vec::with_capacity(WRAPPED_KEY_LEN + 1);
        managed_file(&self.wrapper, false)?
            .take((WRAPPED_KEY_LEN + 1) as u64)
            .read_to_end(&mut public_metadata)?;
        public_metadata
            .try_into()
            .map_err(|_| VaultError::InvalidPair)
    }
}

pub(crate) fn validate_root(root: &Path) -> Result<(), VaultError> {
    validate_disk_path(root)?;
    for directory in root.ancestors() {
        // A bare drive prefix, unlike the drive root, is relative to a drive's current directory.
        if directory.is_absolute() {
            require_directory(directory)?;
        }
    }
    Ok(())
}

pub(crate) fn validate_disk_path(root: &Path) -> Result<(), VaultError> {
    if !root.is_absolute()
        || !root
            .components()
            .next()
            .is_some_and(|component| match component {
                Component::Prefix(prefix) => match prefix.kind() {
                    Prefix::Disk(_) | Prefix::VerbatimDisk(_) => true,
                    Prefix::Verbatim(volume) => is_volume_guid(volume),
                    _ => false,
                },
                _ => false,
            })
        || root
            .components()
            .any(|component| component == Component::ParentDir)
    {
        return Err(VaultError::InvalidPath);
    }
    Ok(())
}

pub(crate) fn is_volume_guid(volume: &std::ffi::OsStr) -> bool {
    volume
        .to_str()
        .and_then(|value| value.strip_prefix("Volume{")?.strip_suffix('}'))
        .is_some_and(|value| value.len() == 36 && crate::Uuid::try_parse(value).is_ok())
}

fn plain_metadata(path: &Path) -> Result<Metadata, VaultError> {
    let metadata = fs::symlink_metadata(path)?;
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(VaultError::InvalidPath);
    }
    Ok(metadata)
}

pub(crate) fn require_directory(path: &Path) -> Result<(), VaultError> {
    if !plain_metadata(path)?.is_dir() {
        return Err(VaultError::InvalidPath);
    }
    Ok(())
}

fn require_file(path: &Path) -> Result<(), VaultError> {
    managed_file(path, false).map(drop)
}

pub(crate) fn managed_file(path: &Path, write: bool) -> Result<File, VaultError> {
    open_managed_file(
        path,
        write,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
    )
}

pub(crate) fn selected_archive(path: &Path) -> Result<File, VaultError> {
    open_managed_file(path, false, FILE_SHARE_READ)
}

fn open_managed_file(path: &Path, write: bool, share: u32) -> Result<File, VaultError> {
    let file = OpenOptions::new()
        .read(true)
        .write(write)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(share)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file handle remains open and info is writable for the Win32 call.
    let result = unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) };
    if result == 0 {
        return Err(io::Error::last_os_error().into());
    }
    if info.dwFileAttributes & (FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_REPARSE_POINT) != 0
        || info.nNumberOfLinks != 1
    {
        return Err(VaultError::InvalidPath);
    }
    Ok(file)
}

pub(crate) fn lock_file(path: &Path) -> Result<File, VaultError> {
    let file = open_managed_file(path, true, FILE_SHARE_READ | FILE_SHARE_WRITE)?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(VaultError::Busy),
        Err(TryLockError::Error(error)) => Err(error.into()),
    }
}

pub(crate) fn require_absent(path: &Path, existing: VaultError) -> Result<(), VaultError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Err(existing),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn staging_directory(parent: &Path) -> Result<TempDir, VaultError> {
    Ok(Builder::new().prefix(".vault-stage-").tempdir_in(parent)?)
}

pub(crate) fn write_new(path: &Path, bytes: &[u8]) -> Result<(), VaultError> {
    let mut file = File::create_new(path)?;
    file.write_all(bytes)?;
    Ok(file.sync_all()?)
}

pub(crate) fn flush(path: &Path) -> Result<(), VaultError> {
    Ok(managed_file(path, true)?.sync_all()?)
}

pub(crate) fn snapshot(
    source: &VaultFiles,
    target: &Path,
    verify: impl Fn(&VaultFiles) -> Result<(), VaultError>,
) -> Result<(), VaultError> {
    let verify_copy = |copy: &VaultFiles| {
        copy.require_clean_pair()?;
        if source.read_wrapper()? != copy.read_wrapper()?
            || !same_bytes(&source.database, &copy.database)?
        {
            return Err(VaultError::Integrity);
        }
        verify(copy)
    };

    match require_absent(target, VaultError::AlreadyExists) {
        Ok(()) => {
            let parent = target.parent().ok_or(VaultError::InvalidPath)?;
            let stage = staging_directory(parent)?;
            let copy = VaultFiles::new(stage.path());
            write_new(&copy.wrapper, &source.read_wrapper()?)?;
            let mut destination = File::create_new(&copy.database)?;
            io::copy(
                &mut managed_file(&source.database, false)?,
                &mut destination,
            )?;
            destination.sync_all()?;
            drop(destination);
            verify_copy(&copy).map_err(|_| VaultError::Integrity)?;
            publish(stage, target)
        }
        Err(VaultError::AlreadyExists) => {
            require_directory(target).map_err(|_| VaultError::Integrity)?;
            verify_copy(&VaultFiles::new(target)).map_err(|_| VaultError::Integrity)
        }
        Err(error) => Err(error),
    }
}

fn same_bytes(first: &Path, second: &Path) -> Result<bool, VaultError> {
    let mut first = BufReader::new(managed_file(first, false)?);
    let mut second = BufReader::new(managed_file(second, false)?);
    loop {
        let left = first.fill_buf()?;
        let right = second.fill_buf()?;
        if left.is_empty() || right.is_empty() {
            return Ok(left.is_empty() && right.is_empty());
        }
        let length = left.len().min(right.len());
        if left[..length] != right[..length] {
            return Ok(false);
        }
        first.consume(length);
        second.consume(length);
    }
}

pub(crate) fn publish(stage: TempDir, target: &Path) -> Result<(), VaultError> {
    let source = windows_path(stage.path())?;
    let destination = windows_path(target)?;
    // SAFETY: both buffers are NUL-terminated Windows paths valid throughout the call.
    // No replace or copy flags are supplied. The caller creates the stage beside the target.
    let success = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    };
    if success == 0 {
        let error = io::Error::last_os_error();
        require_absent(target, VaultError::AlreadyExists)?;
        return Err(error.into());
    }
    let _ = stage.keep();
    Ok(())
}

pub(crate) fn windows_path(path: &Path) -> Result<Vec<u16>, VaultError> {
    let mut wide: Vec<_> = path.as_os_str().encode_wide().collect();
    if wide.contains(&0) {
        return Err(VaultError::InvalidPath);
    }
    wide.push(0);
    Ok(wide)
}

pub(crate) fn replace_wrapper(source: &Path, target: &Path) -> Result<(), VaultError> {
    require_file(source)?;
    require_file(target)?;
    move_file(
        source,
        target,
        MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
    )
}

pub(crate) fn publish_file(source: &Path, target: &Path) -> Result<(), VaultError> {
    require_file(source)?;
    if let Err(error) = move_file(source, target, MOVEFILE_WRITE_THROUGH) {
        require_absent(target, VaultError::AlreadyExists)?;
        return Err(error);
    }
    Ok(())
}

fn move_file(source: &Path, target: &Path, flags: u32) -> Result<(), VaultError> {
    let source = windows_path(source)?;
    let target = windows_path(target)?;
    // SAFETY: both paths are NUL-terminated and valid through the call. The staging
    // directory is inside the owned vault directory, on the same volume.
    let success = unsafe { MoveFileExW(source.as_ptr(), target.as_ptr(), flags) };
    if success == 0 {
        return Err(io::Error::last_os_error().into());
    }
    Ok(())
}
