use std::{
    ffi::OsString,
    io,
    os::windows::ffi::OsStringExt,
    path::{Component, Path, PathBuf},
    ptr::null_mut,
};

use password_manager_vault_core::{
    PrimaryVault, PrimaryVaultStatus, ProtectedVaultDirectory, new_vault_id,
};
use windows_sys::Win32::{
    System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoTaskMemFree, CoUninitialize},
    UI::Shell::{
        FOLDERID_LocalAppData, KF_FLAG_CREATE, KF_FLAG_FORCE_PACKAGE_REDIRECTION,
        SHGetKnownFolderPath,
    },
};

use crate::installed_pipe;

fn package_local(path: &Path) -> bool {
    let package = Path::new("Packages").join(installed_pipe::FAMILY);
    path.is_absolute()
        && !path.components().any(|part| part == Component::ParentDir)
        && (path.ends_with(package.join("LocalState"))
            || path.ends_with(package.join("LocalCache").join("Local")))
}

fn storage_path() -> io::Result<PathBuf> {
    // SAFETY: initialize COM on this fixture thread for the shell call only.
    let init = unsafe { CoInitializeEx(null_mut(), COINIT_APARTMENTTHREADED as u32) };
    if init < 0 {
        return Err(io::Error::other(format!("COM unavailable: {init:#x}")));
    }
    let mut raw = null_mut();
    // SAFETY: Windows supplies a task-allocated, terminated path for the current token.
    let result = unsafe {
        SHGetKnownFolderPath(
            &FOLDERID_LocalAppData,
            (KF_FLAG_FORCE_PACKAGE_REDIRECTION | KF_FLAG_CREATE) as u32,
            null_mut(),
            &mut raw,
        )
    };
    // SAFETY: copy only a successful result. Free any allocation even on failure
    // and balance the successful COM initialization on this same thread.
    let path = unsafe {
        let path = (result >= 0 && !raw.is_null()).then(|| {
            let len = (0..).find(|i| *raw.add(*i) == 0).unwrap();
            PathBuf::from(OsString::from_wide(std::slice::from_raw_parts(raw, len)))
        });
        CoTaskMemFree(raw.cast());
        CoUninitialize();
        path
    }
    .ok_or_else(|| io::Error::other(format!("package storage unavailable: {result:#x}")))?;
    if !package_local(&path) {
        return Err(io::Error::other("unrecognized package storage boundary"));
    }
    Ok(path)
}

// Disposable guest only. No IPC, unlock, credentials or caller-selected path.
pub(super) fn check() -> io::Result<()> {
    installed_pipe::local_logon()?;
    let base = storage_path()?;
    eprintln!("Verified package-local storage location");
    let id = new_vault_id().map_err(|_| io::Error::other("fixture ID unavailable"))?;
    let path = base.join(format!("owner-check-{id}"));
    if path
        .try_exists()
        .map_err(|_| io::Error::other("cannot check fresh destination"))?
    {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    let root = ProtectedVaultDirectory::open_or_create(&path)
        .map_err(|error| io::Error::other(format!("protected directory rejected: {error:?}")))?;
    eprintln!("Protected directory accepted");
    let owner = PrimaryVault::open(root).map_err(|_| io::Error::other("owner lease failed"))?;
    if owner.status() != PrimaryVaultStatus::Missing {
        return Err(io::Error::other("expected an empty fixture"));
    }
    eprintln!("Exclusive owner opened an empty fixture");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_public_or_foreign_package_storage() {
        let parent = Path::new(r"C:\Users\Fixture\AppData\Local");
        let root = parent.join("Packages").join(installed_pipe::FAMILY);
        assert!(package_local(&root.join("LocalState")));
        assert!(package_local(&root.join(r"LocalCache\Local")));
        assert!(!package_local(parent));
        assert!(!package_local(&parent.join(r"Packages\Other\LocalState")));
        assert!(!package_local(&root.join(r"LocalState\child")));
        assert!(!package_local(
            &Path::new("Packages")
                .join(installed_pipe::FAMILY)
                .join("LocalState")
        ));
    }
}
