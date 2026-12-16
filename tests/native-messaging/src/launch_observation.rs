use std::ffi::OsString;
use std::fs;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::null_mut;

use serde::Serialize;
use windows_sys::Win32::Foundation::{
    APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS, HANDLE, STILL_ACTIVE,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows_sys::Win32::Security::Isolation::DeriveAppContainerSidFromAppContainerName;
use windows_sys::Win32::Security::{
    EqualSid, FreeSid, GetTokenInformation, TOKEN_APPCONTAINER_INFORMATION, TOKEN_QUERY,
    TokenAppContainerSid, TokenIsAppContainer,
};
use windows_sys::Win32::Storage::Packaging::Appx::GetPackageFamilyName;
use windows_sys::Win32::System::Threading::{
    GetExitCodeProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
    PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW, WaitForSingleObject,
};

#[derive(Serialize)]
pub(super) struct LaunchObservation {
    package_identity: bool,
    app_container: bool,
}

pub(super) enum ExpectedImage<'a> {
    ObserverPath(&'a Path),
    InstalledProbe,
}

fn matches_image(image: OsString, expected: ExpectedImage<'_>) -> io::Result<bool> {
    match expected {
        ExpectedImage::ObserverPath(path) => {
            Ok(fs::canonicalize(image)? == fs::canonicalize(path)?)
        }
        ExpectedImage::InstalledProbe => {
            let mut path = vec![0u16; 32768];
            let mut len = path.len() as u32;
            // SAFETY: path has len writable UTF-16 units. The returned count includes the NUL.
            let result = unsafe {
                windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackagePath(
                    &mut len,
                    path.as_mut_ptr(),
                )
            };
            if result != ERROR_SUCCESS || len < 2 || path.get(len as usize - 1) != Some(&0) {
                return Err(io::Error::other("package directory unavailable"));
            }
            let directory = OsString::from_wide(&path[..len as usize - 1]);
            let expected = Path::new(&directory).join("native-messaging-probe.exe");
            Ok(image == expected.as_os_str())
        }
    }
}

pub(super) fn observe(
    pid: u32,
    expected_image: ExpectedImage<'_>,
    expected_family: Option<&str>,
) -> io::Result<(LaunchObservation, OwnedHandle)> {
    let mut access = PROCESS_QUERY_LIMITED_INFORMATION;
    if expected_family.is_some() {
        access |= PROCESS_SYNCHRONIZE;
    }
    // SAFETY: OpenProcess accepts a numeric PID and returns an owned handle on success.
    let raw_process = unsafe { OpenProcess(access, 0, pid) };
    if raw_process.is_null() {
        return Err(system_error("OpenProcess"));
    }
    // SAFETY: ownership of the non-null process handle transfers to the guard.
    let process = unsafe { OwnedHandle::from_raw_handle(raw_process) };
    let handle = process.as_raw_handle();
    let mut image = vec![0_u16; 32_768];
    let mut image_len = image.len() as u32;
    // SAFETY: handle stays open and image has room for the supplied number of UTF-16 units.
    if unsafe { QueryFullProcessImageNameW(handle, 0, image.as_mut_ptr(), &mut image_len) } == 0 {
        return Err(system_error("QueryFullProcessImageNameW"));
    }
    let image = OsString::from_wide(&image[..image_len as usize]);
    if !matches_image(image, expected_image)? {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "PID is not the expected probe",
        ));
    }

    let expected_family =
        expected_family.map(|family| family.encode_utf16().chain([0]).collect::<Vec<_>>());
    let package_identity = if let Some(expected) = &expected_family {
        let mut package = vec![0_u16; expected.len()];
        let mut package_len = package.len() as u32;
        // SAFETY: the process handle is live and the supplied length matches the buffer.
        let result =
            unsafe { GetPackageFamilyName(handle, &mut package_len, package.as_mut_ptr()) };
        match result {
            ERROR_SUCCESS if package == *expected && package_len as usize == expected.len() => (),
            ERROR_SUCCESS | APPMODEL_ERROR_NO_PACKAGE | ERROR_INSUFFICIENT_BUFFER => {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "PID does not have the expected probe package family",
                ));
            }
            result => return Err(io::Error::from_raw_os_error(result as i32)),
        }
        true
    } else {
        let mut package_len = 0;
        // SAFETY: a null name buffer and zero initial length ask Windows for the required size.
        match unsafe { GetPackageFamilyName(handle, &mut package_len, null_mut()) } {
            APPMODEL_ERROR_NO_PACKAGE => false,
            ERROR_INSUFFICIENT_BUFFER if package_len > 0 => true,
            result => return Err(io::Error::from_raw_os_error(result as i32)),
        }
    };

    let mut raw_token = null_mut();
    // SAFETY: handle is the observed process; Windows writes a new handle on success.
    if unsafe { OpenProcessToken(handle, TOKEN_QUERY, &mut raw_token) } == 0 {
        return Err(system_error("OpenProcessToken"));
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
        return Err(system_error("TokenIsAppContainer"));
    }
    if returned != size || app_container > 1 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unexpected AppContainer flag",
        ));
    }
    if let Some(expected) = &expected_family
        && (app_container == 0 || !matches_app_container_sid(token.as_raw_handle(), expected)?)
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "PID does not have the expected probe AppContainer SID",
        ));
    }
    let mut exit = 0;
    // SAFETY: the same observed process handle stays open during the final liveness query.
    if unsafe { GetExitCodeProcess(handle, &mut exit) } == 0 {
        return Err(system_error("GetExitCodeProcess"));
    }
    if exit != STILL_ACTIVE as u32 {
        return Err(io::Error::new(
            io::ErrorKind::NotConnected,
            "probe ended during observation",
        ));
    }
    Ok((
        LaunchObservation {
            package_identity,
            app_container: app_container == 1,
        },
        process,
    ))
}

pub(super) fn wait_for_exit(process: &OwnedHandle) -> io::Result<()> {
    // SAFETY: the observed process handle stays open and was acquired with PROCESS_SYNCHRONIZE.
    match unsafe { WaitForSingleObject(process.as_raw_handle(), 30_000) } {
        WAIT_OBJECT_0 => Ok(()),
        WAIT_TIMEOUT => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "probe was still running after 30 seconds",
        )),
        _ => Err(io::Error::last_os_error()),
    }
}

fn matches_app_container_sid(token: HANDLE, expected_family: &[u16]) -> io::Result<bool> {
    // This pointer-aligned buffer holds the output structure and its SID (max 68 bytes).
    let mut buffer = [0_usize; 32];
    let mut returned = 0;
    // SAFETY: the writable buffer is aligned and has the advertised size.
    if unsafe {
        GetTokenInformation(
            token,
            TokenAppContainerSid,
            buffer.as_mut_ptr().cast(),
            size_of_val(&buffer) as u32,
            &mut returned,
        )
    } == 0
    {
        return Err(system_error("TokenAppContainerSid"));
    }
    if (returned as usize) < size_of::<TOKEN_APPCONTAINER_INFORMATION>() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "missing token AppContainer SID",
        ));
    }
    // SAFETY: the successful token query populated the aligned structure.
    let observed =
        unsafe { (*buffer.as_ptr().cast::<TOKEN_APPCONTAINER_INFORMATION>()).TokenAppContainer };
    if observed.is_null() {
        return Ok(false);
    }

    let mut expected = null_mut();
    // SAFETY: the family buffer is null-terminated and Windows returns an allocated SID.
    let result = unsafe {
        DeriveAppContainerSidFromAppContainerName(expected_family.as_ptr(), &mut expected)
    };
    if result < 0 || expected.is_null() {
        return Err(io::Error::other(
            "could not derive the probe AppContainer SID",
        ));
    }
    // SAFETY: both SIDs stay live for comparison. Windows requires FreeSid for the derived SID.
    let matches = unsafe {
        let matches = EqualSid(observed, expected) != 0;
        FreeSid(expected);
        matches
    };
    Ok(matches)
}

fn system_error(operation: &str) -> io::Error {
    let error = io::Error::last_os_error();
    eprintln!("{operation} failed");
    error
}
