use std::{
    ffi::{OsString, c_void},
    fs::{self, File, OpenOptions},
    io,
    os::windows::{
        ffi::OsStringExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    ptr::null_mut,
    slice,
};

use windows_sys::Win32::{
    Foundation::{ERROR_ALREADY_EXISTS, ERROR_SUCCESS, LocalFree},
    Security::{
        Authorization::{
            ConvertSecurityDescriptorToStringSecurityDescriptorW, ConvertSidToStringSidW,
            ConvertStringSecurityDescriptorToSecurityDescriptorW, GetSecurityInfo, SDDL_REVISION_1,
            SE_FILE_OBJECT,
        },
        DACL_SECURITY_INFORMATION, GetTokenInformation, OWNER_SECURITY_INFORMATION,
        SECURITY_ATTRIBUTES, SECURITY_MAX_SID_SIZE, TOKEN_QUERY, TOKEN_USER, TokenUser,
    },
    Storage::FileSystem::{
        CreateDirectoryW, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
        FILE_SHARE_WRITE, GetDriveTypeW, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW,
        READ_CONTROL, VOLUME_NAME_GUID,
    },
    System::{
        SystemServices::FILE_PERSISTENT_ACLS,
        Threading::{GetCurrentProcess, OpenProcessToken},
        WindowsProgramming::DRIVE_FIXED,
    },
};

use crate::{
    VaultError,
    storage::{is_volume_guid, managed_file, validate_disk_path, windows_path},
};

const OWNER_AND_DACL: u32 = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;

/// An application-owned vault root pinned against path replacement for its lifetime.
pub struct ProtectedVaultDirectory {
    path: PathBuf,
    _directories: Vec<File>,
}

impl ProtectedVaultDirectory {
    /// The native caller chooses the root inside the platform's local app-data directory.
    pub fn open_or_create(path: &Path) -> Result<Self, VaultError> {
        Self::open_or_create_outside(path, None)
    }

    pub(crate) fn open_or_create_outside(
        path: &Path,
        excluded: Option<&Path>,
    ) -> Result<Self, VaultError> {
        let (qualified, mut directories) = pin_parent_chain(path)?;
        if excluded
            .is_some_and(|source| qualified.starts_with(source) || source.starts_with(&qualified))
        {
            return Err(VaultError::InvalidPath);
        }
        let account = process_account()?;
        let permissions = private_permissions(&account)?;
        // Publication needs write sharing on its private destination parent.
        let open_root =
            || pin_directory(&qualified, READ_CONTROL, FILE_SHARE_READ | FILE_SHARE_WRITE);
        let directory = match open_root() {
            Err(VaultError::Missing) => {
                permissions.create_directory(&qualified)?;
                open_root()?
            }
            opened => opened?,
        };
        if volume_path(&directory)? != qualified
            || SecurityDescriptor::read(&directory)?.sddl()? != permissions.sddl()?
        {
            return Err(VaultError::InvalidPath);
        }
        check_descendants(&qualified, &account)?;
        directories.push(directory);
        Ok(Self {
            path: qualified,
            _directories: directories,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn revalidate(&self) -> Result<(), VaultError> {
        self.revalidate_boundary()?;
        check_descendants(&self.path, &process_account()?)
    }

    pub(crate) fn revalidate_boundary(&self) -> Result<(), VaultError> {
        let directory = self._directories.last().ok_or(VaultError::InvalidPath)?;
        let account = process_account()?;
        if directory.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
            || volume_path(directory)? != self.path
            || SecurityDescriptor::read(directory)?.sddl()?
                != private_permissions(&account)?.sddl()?
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(())
    }

    pub(crate) fn open_inherited_file(&self, name: &str) -> Result<File, VaultError> {
        self.revalidate_boundary()?;
        let handle = managed_file(&self.path.join(name), false)?;
        let permissions = inherited_permissions(&process_account()?, "ID")?;
        check_file_permissions(&handle, &permissions)?;
        Ok(handle)
    }
}

pub(crate) fn open_restore_file(path: &Path) -> Result<File, VaultError> {
    let (qualified, _parents) = pin_parent_chain(path)?;
    let file = crate::storage::selected_archive(&qualified)?;
    if volume_path(&file)? != qualified {
        return Err(VaultError::InvalidPath);
    }
    Ok(file)
}

fn pin_parent_chain(path: &Path) -> Result<(PathBuf, Vec<File>), VaultError> {
    validate_disk_path(path)?;
    if path.components().any(|component| match component {
        Component::Normal(part) => part
            .to_str()
            .is_none_or(|part| part.contains(':') || part.ends_with(['.', ' '])),
        _ => false,
    }) {
        return Err(VaultError::InvalidPath);
    }
    let drive_root: PathBuf = path.components().take(2).collect();
    let relative = path
        .strip_prefix(&drive_root)
        .map_err(|_| VaultError::InvalidPath)?;
    let parent_parts = relative.parent().ok_or(VaultError::InvalidPath)?;
    let name = relative.file_name().ok_or(VaultError::InvalidPath)?;
    let drive_handle = pin_directory(&drive_root, 0, FILE_SHARE_READ)?;
    let mut qualified = volume_path(&drive_handle)?;
    validate_disk_path(&qualified)?;
    // A drive alias that resolves to a subdirectory is not a volume root.
    if !matches!(qualified.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Verbatim(volume) if is_volume_guid(volume)))
        || qualified.components().count() != 2
    {
        return Err(VaultError::InvalidPath);
    }
    let drive = windows_path(&qualified)?;
    // SAFETY: drive is the NUL-terminated volume GUID root obtained from drive_handle.
    if unsafe { GetDriveTypeW(drive.as_ptr()) } != DRIVE_FIXED {
        return Err(VaultError::InvalidPath);
    }
    let mut directories = vec![drive_handle];
    for component in parent_parts.components() {
        qualified.push(component.as_os_str());
        let directory = pin_directory(&qualified, 0, FILE_SHARE_READ)?;
        if volume_path(&directory)? != qualified {
            return Err(VaultError::InvalidPath);
        }
        directories.push(directory);
    }
    let parent = directories.last().ok_or(VaultError::InvalidPath)?;
    let mut flags = 0;
    // SAFETY: parent is open, flags is writable, and the other outputs are optional.
    if unsafe {
        GetVolumeInformationByHandleW(
            parent.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            null_mut(),
            &mut flags,
            null_mut(),
            0,
        )
    } == 0
        || flags & FILE_PERSISTENT_ACLS == 0
    {
        return Err(VaultError::InvalidPath);
    }

    qualified.push(name);
    Ok((qualified, directories))
}

fn private_permissions(account: &str) -> Result<SecurityDescriptor, VaultError> {
    SecurityDescriptor::from_sddl(&format!(
        "O:{account}D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{account})"
    ))
}

fn volume_path(directory: &File) -> Result<PathBuf, VaultError> {
    let mut buffer = vec![0u16; 32_768];
    // SAFETY: directory is open and buffer has space for the stated number of UTF-16 elements.
    let length = unsafe {
        GetFinalPathNameByHandleW(
            directory.as_raw_handle(),
            buffer.as_mut_ptr(),
            buffer.len() as u32,
            VOLUME_NAME_GUID,
        )
    } as usize;
    if length == 0 || length >= buffer.len() {
        return Err(VaultError::InvalidPath);
    }
    Ok(PathBuf::from(OsString::from_wide(&buffer[..length])))
}

fn pin_directory(path: &Path, additional_access: u32, share: u32) -> Result<File, VaultError> {
    // Directory list access makes the handle participate in delete-sharing checks.
    let directory = OpenOptions::new()
        .access_mode(FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | additional_access)
        .share_mode(share)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(VaultError::InvalidPath);
    }
    Ok(directory)
}

fn check_descendants(root: &Path, account: &str) -> Result<(), VaultError> {
    let directory_permissions = inherited_permissions(account, "OICIID")?;
    let file_permissions = inherited_permissions(account, "ID")?;
    let mut directories = vec![(root.to_owned(), 0usize)];
    let mut remaining = 8192usize;
    while let Some((directory, depth)) = directories.pop() {
        for entry in fs::read_dir(directory)? {
            remaining = remaining.checked_sub(1).ok_or(VaultError::InvalidPath)?;
            if depth >= 8 {
                return Err(VaultError::InvalidPath);
            }
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                let handle = pin_directory(&path, READ_CONTROL, FILE_SHARE_READ)?;
                if !directory_permissions
                    .contains(&SecurityDescriptor::read(&handle)?.inherited_sddl()?)
                {
                    return Err(VaultError::InvalidPath);
                }
                directories.push((path, depth + 1));
            } else {
                let handle = managed_file(&path, false)?;
                check_file_permissions(&handle, &file_permissions)?;
            }
        }
    }
    Ok(())
}

fn check_file_permissions(handle: &File, permitted: &[String]) -> Result<(), VaultError> {
    if !permitted.contains(&SecurityDescriptor::read(handle)?.inherited_sddl()?) {
        return Err(VaultError::InvalidPath);
    }
    Ok(())
}

fn inherited_permissions(account: &str, ace_flags: &str) -> Result<Vec<String>, VaultError> {
    [account, "SY", "BA"]
        .into_iter()
        .map(|owner| {
            SecurityDescriptor::from_sddl(&format!(
                "O:{owner}D:(A;{ace_flags};FA;;;SY)(A;{ace_flags};FA;;;BA)(A;{ace_flags};FA;;;{account})"
            ))?.sddl()
        })
        .collect()
}

fn process_account() -> Result<String, VaultError> {
    let mut token = null_mut();
    // SAFETY: GetCurrentProcess supplies a pseudo-handle and token points to writable storage.
    if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) } == 0 {
        return Err(VaultError::InvalidPath);
    }
    // SAFETY: OpenProcessToken transferred this handle to the caller.
    let token = unsafe { OwnedHandle::from_raw_handle(token) };
    const WORDS: usize =
        (size_of::<TOKEN_USER>() + SECURITY_MAX_SID_SIZE as usize).div_ceil(size_of::<usize>());
    let mut buffer = [0usize; WORDS];
    let mut used = 0;
    // SAFETY: buffer is aligned for TOKEN_USER and large enough for it and a maximum-length SID.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut used,
        )
    } == 0
    {
        return Err(VaultError::InvalidPath);
    }
    let mut text = null_mut();
    // SAFETY: the successful TokenUser query populated a SID within the live buffer.
    if unsafe {
        ConvertSidToStringSidW((*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid, &mut text)
    } == 0
    {
        return Err(VaultError::InvalidPath);
    }
    // SAFETY: ConvertSidToStringSidW allocated a NUL-terminated UTF-16 SID string.
    unsafe { LocalAllocation(text.cast()).read_wide() }
}

struct LocalAllocation(*mut c_void);

impl LocalAllocation {
    /// The caller has established this allocation contains a NUL-terminated UTF-16 string.
    unsafe fn read_wide(&self) -> Result<String, VaultError> {
        let pointer = self.0.cast::<u16>();
        let mut length = 0;
        // SAFETY: the pointer and terminator belong to the live Win32 string allocation.
        unsafe {
            while *pointer.add(length) != 0 {
                length += 1;
            }
            String::from_utf16(slice::from_raw_parts(pointer, length))
                .map_err(|_| VaultError::InvalidPath)
        }
    }
}

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: this owns the allocation returned by a Win32 security API.
        unsafe { LocalFree(self.0) };
    }
}

struct SecurityDescriptor(LocalAllocation);

impl SecurityDescriptor {
    fn from_sddl(sddl: &str) -> Result<Self, VaultError> {
        let input: Vec<_> = sddl.encode_utf16().chain([0]).collect();
        let mut output = null_mut();
        // SAFETY: input is a NUL-terminated SDDL string, and output is writable.
        if unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                input.as_ptr(),
                SDDL_REVISION_1,
                &mut output,
                null_mut(),
            )
        } == 0
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(Self(LocalAllocation(output)))
    }

    fn read(directory: &File) -> Result<Self, VaultError> {
        let mut output = null_mut();
        // SAFETY: directory is open with READ_CONTROL, output is writable, and other outputs are optional.
        if unsafe {
            GetSecurityInfo(
                directory.as_raw_handle(),
                SE_FILE_OBJECT,
                OWNER_AND_DACL,
                null_mut(),
                null_mut(),
                null_mut(),
                null_mut(),
                &mut output,
            )
        } != ERROR_SUCCESS
        {
            return Err(VaultError::InvalidPath);
        }
        Ok(Self(LocalAllocation(output)))
    }

    fn sddl(&self) -> Result<String, VaultError> {
        let mut text = null_mut();
        // SAFETY: self owns a live descriptor, text is writable, and size is optional.
        if unsafe {
            ConvertSecurityDescriptorToStringSecurityDescriptorW(
                self.0.0,
                SDDL_REVISION_1,
                OWNER_AND_DACL,
                &mut text,
                null_mut(),
            )
        } == 0
        {
            return Err(VaultError::InvalidPath);
        }
        // SAFETY: the successful conversion allocated a NUL-terminated UTF-16 string.
        unsafe { LocalAllocation(text.cast()).read_wide() }
    }

    fn inherited_sddl(&self) -> Result<String, VaultError> {
        // Windows can omit the auto-inherit control bit while retaining inherited ACEs.
        Ok(self.sddl()?.replace("D:AI(", "D:("))
    }

    fn create_directory(&self, path: &Path) -> Result<(), VaultError> {
        let path = windows_path(path)?;
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: self.0.0,
            bInheritHandle: 0,
        };
        // SAFETY: the path is NUL-terminated and both attributes and its descriptor are live.
        if unsafe { CreateDirectoryW(path.as_ptr(), &attributes) } == 0 {
            let error = io::Error::last_os_error();
            if error.raw_os_error() != Some(ERROR_ALREADY_EXISTS as i32) {
                return Err(error.into());
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, process::Command};

    #[test]
    fn creates_reopens_and_pins_a_private_directory() {
        let fixture = tempfile::tempdir().unwrap();
        let parent = fixture.path().join("parent");
        let renamed_parent = fixture.path().join("renamed-parent");
        fs::create_dir(&parent).unwrap();
        let path = parent.join("vaults");
        let moved = parent.join("moved");
        {
            let first = ProtectedVaultDirectory::open_or_create(&path).unwrap();
            assert!(
                first
                    .path()
                    .as_os_str()
                    .to_string_lossy()
                    .starts_with(r"\\?\Volume{")
            );
            let second = ProtectedVaultDirectory::open_or_create(&path).unwrap();
            assert_eq!(second.path(), first.path());
            assert!(fs::rename(&path, &moved).is_err());
            assert!(fs::rename(&parent, &renamed_parent).is_err());
        }
        fs::rename(&path, &moved).unwrap();
        fs::rename(&parent, &renamed_parent).unwrap();
    }

    #[test]
    fn opens_the_encrypted_vault_on_the_guarded_volume_after_restart() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("vaults");
        let id = crate::new_vault_id().unwrap();
        let passphrase = b"test-only guarded volume fixture";
        {
            let root = ProtectedVaultDirectory::open_or_create(&path).unwrap();
            crate::Vault::create(root.path(), id, passphrase).unwrap();
        }
        let root = ProtectedVaultDirectory::open_or_create(&path).unwrap();
        let session = crate::VaultSession::new(root.path().to_owned(), id, None).unwrap();
        assert_eq!(session.status(), crate::SessionStatus::Locked);
        session.unlock(passphrase).unwrap();
        assert!(session.list_credentials("", 1, 0).unwrap().is_empty());
        session.lock();
        assert_eq!(session.status(), crate::SessionStatus::Locked);
    }

    #[test]
    fn rejects_an_existing_child_with_an_unexpected_grant() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("vaults");
        drop(ProtectedVaultDirectory::open_or_create(&path).unwrap());
        let account = process_account().unwrap();
        let other_account = "S-1-5-21-123456789-233529860-342171716-12121";
        let permissions = SecurityDescriptor::from_sddl(&format!(
            "O:{account}D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;BA)(A;OICI;FA;;;{account})(A;OICI;FA;;;{other_account})"
        )).unwrap();
        let child = path.join("unexpected");
        permissions.create_directory(&child).unwrap();
        let before = SecurityDescriptor::read(
            &pin_directory(&child, READ_CONTROL, FILE_SHARE_READ).unwrap(),
        )
        .unwrap()
        .sddl()
        .unwrap();

        assert!(matches!(
            ProtectedVaultDirectory::open_or_create(&path),
            Err(VaultError::InvalidPath)
        ));
        assert_eq!(
            SecurityDescriptor::read(
                &pin_directory(&child, READ_CONTROL, FILE_SHARE_READ).unwrap()
            )
            .unwrap()
            .sddl()
            .unwrap(),
            before
        );
    }

    #[test]
    fn refuses_existing_inherited_permissions_without_modifying_the_directory() {
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("inherited");
        fs::create_dir(&path).unwrap();
        let marker = path.join("marker.txt");
        fs::write(&marker, b"synthetic marker").unwrap();

        assert!(matches!(
            ProtectedVaultDirectory::open_or_create(&path),
            Err(VaultError::InvalidPath)
        ));
        assert_eq!(fs::read(marker).unwrap(), b"synthetic marker");
    }

    #[test]
    fn refuses_a_reparse_point_in_the_path() {
        let fixture = tempfile::tempdir().unwrap();
        let real = fixture.path().join("real");
        let link = fixture.path().join("redirect");
        fs::create_dir(&real).unwrap();
        let output = Command::new("powershell.exe")
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "New-Item -ItemType Junction -Path $env:PM_FIXTURE_LINK -Target $env:PM_FIXTURE_TARGET -ErrorAction Stop | Out-Null",
            ])
            .env("PM_FIXTURE_LINK", &link)
            .env("PM_FIXTURE_TARGET", &real)
            .output()
            .unwrap();
        assert!(output.status.success(), "could not create fixture junction");
        assert!(matches!(
            ProtectedVaultDirectory::open_or_create(&link),
            Err(VaultError::InvalidPath)
        ));
        assert!(matches!(
            ProtectedVaultDirectory::open_or_create(&link.join("vaults")),
            Err(VaultError::InvalidPath)
        ));
        assert!(fs::read_dir(real).unwrap().next().is_none());
        fs::remove_dir(link).unwrap();
    }
}
