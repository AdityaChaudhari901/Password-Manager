use crate::{
    launch_observation::observe,
    windows_pipe::{self, CLIENT_ACCESS},
};
use std::{
    io,
    os::windows::io::{AsRawHandle, OwnedHandle},
    ptr::null_mut,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{ERROR_SUCCESS, HANDLE, WAIT_TIMEOUT},
    Security::{FreeSid, Isolation::DeriveAppContainerSidFromAppContainerName},
    Storage::Packaging::Appx::GetPackageFullName,
    System::{
        Pipes::{GetNamedPipeClientProcessId, GetNamedPipeServerProcessId},
        Threading::{GetCurrentProcess, WaitForSingleObject},
    },
};

pub(super) const NAME: &str = r"\\.\pipe\LOCAL\LocalFirst.PasswordManager.NativeProbe.Status";
pub(super) const FAMILY: &str = "LocalFirst.PasswordManager.NativeProbe_g87vd3j5prz1p";
const PACKAGE: &str = "LocalFirst.PasswordManager.NativeProbe_0.0.1.0_x64__g87vd3j5prz1p";

fn deny(reason: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, reason)
}

fn verify_package(process: HANDLE) -> io::Result<()> {
    let mut name = [0u16; 256];
    let mut len = name.len() as u32;
    // SAFETY: the caller holds the process open and name has len writable units.
    let result = unsafe { GetPackageFullName(process, &mut len, name.as_mut_ptr()) };
    if result != ERROR_SUCCESS
        || !name
            .get(..len as usize)
            .is_some_and(|s| s.iter().copied().eq(PACKAGE.encode_utf16().chain([0])))
    {
        return Err(deny("unexpected installed package identity or version"));
    }
    Ok(())
}

pub(super) fn descriptor(logon: &str) -> io::Result<String> {
    let family: Vec<_> = FAMILY.encode_utf16().chain([0]).collect();
    let mut sid = null_mut();
    // SAFETY: the family string is terminated and sid is a writable pointer.
    if unsafe { DeriveAppContainerSidFromAppContainerName(family.as_ptr(), &mut sid) } < 0
        || sid.is_null()
    {
        return Err(deny("missing package SID"));
    }
    // SAFETY: use the derived SID before releasing the allocation, even on conversion failure.
    let package = unsafe {
        let value = windows_pipe::sid_string(sid);
        FreeSid(sid);
        value?
    };
    Ok(format!(
        "D:P(A;;0x{CLIENT_ACCESS:x};;;{logon})(A;;0x{CLIENT_ACCESS:x};;;{package})"
    ))
}

fn peer_pid(pipe: HANDLE, owner: bool) -> io::Result<u32> {
    let mut pid = 0;
    // SAFETY: the connected pipe is live and pid is a writable DWORD.
    let ok = unsafe {
        if owner {
            GetNamedPipeClientProcessId(pipe, &mut pid)
        } else {
            GetNamedPipeServerProcessId(pipe, &mut pid)
        }
    };
    if ok == 0 || pid == 0 || pid == std::process::id() {
        return Err(deny("could not identify pipe peer"));
    }
    Ok(pid)
}

pub(super) struct Peer {
    pid: u32,
    process: OwnedHandle,
}

impl Peer {
    pub(super) fn verify(pipe: HANDLE, owner: bool, logon: &str) -> io::Result<Self> {
        let pid = peer_pid(pipe, owner)?;
        let (_, process) = observe(
            pid,
            crate::launch_observation::ExpectedImage::InstalledProbe,
            Some(FAMILY),
        )?;
        verify_package(process.as_raw_handle())?;
        if windows_pipe::logon_sid(process.as_raw_handle())? != logon {
            return Err(deny("wrong logon"));
        }
        let peer = Self { pid, process };
        peer.recheck(pipe, owner)?;
        Ok(peer)
    }

    pub(super) fn recheck(&self, pipe: HANDLE, owner: bool) -> io::Result<()> {
        // SAFETY: observe retained a synchronizable process handle.
        if peer_pid(pipe, owner)? != self.pid
            || unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } != WAIT_TIMEOUT
        {
            return Err(deny("lost pipe peer"));
        }
        Ok(())
    }
}

pub(super) fn local_logon() -> io::Result<String> {
    // SAFETY: the current process pseudohandle is valid throughout this call.
    let process = unsafe { GetCurrentProcess() };
    verify_package(process)?;
    observe(
        std::process::id(),
        crate::launch_observation::ExpectedImage::InstalledProbe,
        Some(FAMILY),
    )?;
    windows_pipe::logon_sid(process)
}

pub(super) fn packaged() -> io::Result<bool> {
    use windows_sys::Win32::Foundation::{APPMODEL_ERROR_NO_PACKAGE, ERROR_INSUFFICIENT_BUFFER};
    let mut len = 0;
    // SAFETY: the null buffer requests only the package name length.
    match unsafe { GetPackageFullName(GetCurrentProcess(), &mut len, null_mut()) } {
        APPMODEL_ERROR_NO_PACKAGE => Ok(false),
        ERROR_INSUFFICIENT_BUFFER => Ok(true),
        _ => Err(deny("unknown package state")),
    }
}

pub(super) fn check(owner: bool) -> io::Result<()> {
    let logon = local_logon()?;
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .inspect_err(|_| eprintln!("Runtime"))?
        .block_on(async {
            let pipe: Box<dyn AsRawHandle> = if owner {
                let server = windows_pipe::listen(
                    NAME,
                    &descriptor(&logon).inspect_err(|_| eprintln!("Descriptor"))?,
                )
                .inspect_err(|_| eprintln!("Create pipe"))?;
                eprintln!("Waiting for installed adapter");
                tokio::time::timeout(Duration::from_secs(15), windows_pipe::accept(&server))
                    .await??;
                Box::new(server)
            } else {
                Box::new(windows_pipe::connect(NAME).inspect_err(|_| eprintln!("Connect pipe"))?)
            };
            let peer = Peer::verify(pipe.as_raw_handle(), owner, &logon)?;
            eprintln!("Verified installed pipe peer");
            // Allow the opposite endpoint to finish its own independent observation.
            tokio::time::sleep(Duration::from_secs(2)).await;
            drop(peer);
            Ok(())
        })
}
