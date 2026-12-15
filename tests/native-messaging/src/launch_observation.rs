use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr::null_mut;

use serde::Serialize;
use windows_sys::Win32::Foundation::{
    APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, STILL_ACTIVE,
};
use windows_sys::Win32::Security::{GetTokenInformation, TOKEN_QUERY, TokenIsAppContainer};
use windows_sys::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    QueryFullProcessImageNameW,
};

#[derive(Serialize)]
pub(super) struct LaunchObservation {
    package_identity: bool,
    app_container: bool,
}

pub(super) fn observe(pid: u32) -> io::Result<LaunchObservation> {
    // SAFETY: OpenProcess accepts a numeric PID and returns an owned handle on success.
    let raw_process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if raw_process.is_null() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ownership of the non-null process handle transfers to the guard.
    let process = unsafe { OwnedHandle::from_raw_handle(raw_process) };
    let handle = process.as_raw_handle();
    let mut image = vec![0_u16; 32_768];
    let mut image_len = image.len() as u32;
    // SAFETY: handle stays open and image has room for the supplied number of UTF-16 units.
    if unsafe { QueryFullProcessImageNameW(handle, 0, image.as_mut_ptr(), &mut image_len) } == 0 {
        return Err(io::Error::last_os_error());
    }
    let image = OsString::from_wide(&image[..image_len as usize]);
    if fs::canonicalize(image)? != fs::canonicalize(std::env::current_exe()?)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "PID is not the expected probe",
        ));
    }

    let mut package_len = 0;
    // SAFETY: a null name buffer and zero initial length ask Windows for the required size.
    let package_identity =
        match unsafe { GetPackageFamilyName(handle, &mut package_len, null_mut()) } {
            APPMODEL_ERROR_NO_PACKAGE => false,
            ERROR_INSUFFICIENT_BUFFER if package_len > 0 => true,
            result => return Err(io::Error::from_raw_os_error(result as i32)),
        };

    let mut raw_token = null_mut();
    // SAFETY: handle is the observed process; Windows writes a new handle on success.
    if unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut raw_token) } == 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: ownership of the returned token handle transfers to the guard.
    let token = unsafe { OwnedHandle::from_raw_handle(raw_token) };
    let mut app_container = 0_u32;
    let mut returned = 0;
    let size = size_of::<u32>() as u32;
    // SAFETY: TokenIsAppContainer writes a DWORD to the supplied aligned output buffer.
    if unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenIsAppContainer,
            (&mut app_container as *mut u32).cast(),
            size,
            &mut returned,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    if returned != size || app_container > 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected AppContainer flag",
        ));
    }
    let mut exit = 0;
    // SAFETY: the same observed process handle stays open during the final liveness query.
    if unsafe { GetExitCodeProcess(handle, &mut exit) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if exit != STILL_ACTIVE as u32 {
        return Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "probe ended during observation",
        ));
    }
    Ok(LaunchObservation {
        package_identity,
        app_container: app_container == 1,
    })
}
