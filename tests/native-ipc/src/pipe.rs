use std::{
    ffi::c_void,
    fs::OpenOptions,
    io,
    mem::size_of,
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, IntoRawHandle, OwnedHandle},
    },
    ptr::{NonNull, null_mut},
};

use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer, ServerOptions};
use windows_sys::Win32::{
    Foundation::{HANDLE, LocalFree},
    Security::{
        Authorization::{
            ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW,
            SDDL_REVISION_1,
        },
        GetTokenInformation, SECURITY_ATTRIBUTES, TOKEN_GROUPS, TOKEN_QUERY, TokenLogonSid,
    },
    Storage::FileSystem::{
        FILE_FLAG_OVERLAPPED, FILE_READ_ATTRIBUTES, FILE_READ_DATA, FILE_WRITE_DATA,
        SECURITY_IDENTIFICATION, SYNCHRONIZE,
    },
    System::{
        Pipes::{GetNamedPipeClientSessionId, GetNamedPipeServerSessionId},
        RemoteDesktop::ProcessIdToSessionId,
        Threading::{GetCurrentProcess, GetCurrentProcessId, OpenProcessToken},
    },
};

const PIPE_PREFIX: &str = r"\\.\pipe\password-manager-synthetic-";
const CLIENT_ACCESS: u32 = FILE_READ_DATA | FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE;

pub(super) fn new_name() -> String {
    format!("{PIPE_PREFIX}{}", uuid::Uuid::new_v4().simple())
}

pub(super) fn validate_name(name: &str) -> io::Result<()> {
    if name.strip_prefix(PIPE_PREFIX).is_some_and(|suffix| {
        suffix.len() == 32 && suffix.bytes().all(|byte| byte.is_ascii_hexdigit())
    }) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "invalid fixture pipe name",
        ))
    }
}

pub(super) fn listen(name: &str) -> io::Result<NamedPipeServer> {
    validate_name(name)?;
    let logon_sid = logon_sid()?;
    let sddl: Vec<u16> = format!("D:P(A;;GA;;;SY)(A;;0x{CLIENT_ACCESS:x};;;{logon_sid})")
        .encode_utf16()
        .chain([0])
        .collect();
    let mut raw_descriptor = null_mut();
    // SAFETY: sddl is a terminated UTF-16 string and the output pointer is writable.
    succeeded(unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            sddl.as_ptr(),
            SDDL_REVISION_1,
            &mut raw_descriptor,
            null_mut(),
        )
    })?;
    let descriptor = LocalAllocation::new(raw_descriptor)?;
    let mut attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: descriptor.0.as_ptr(),
        bInheritHandle: 0,
    };
    // SAFETY: both the attributes and the descriptor stay live through the Win32 call.
    unsafe {
        ServerOptions::new()
            .first_pipe_instance(true)
            .max_instances(1)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast())
    }
}

pub(super) async fn accept(server: &NamedPipeServer) -> io::Result<()> {
    server.connect().await?;
    require_same_session(server.as_raw_handle(), GetNamedPipeClientSessionId)
}

pub(super) fn connect(name: &str) -> io::Result<NamedPipeClient> {
    validate_name(name)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .access_mode(CLIENT_ACCESS)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OVERLAPPED)
        .security_qos_flags(SECURITY_IDENTIFICATION)
        .open(name)?;
    require_same_session(file.as_raw_handle(), GetNamedPipeServerSessionId)?;
    // SAFETY: the local named pipe was opened for overlapped I/O; Tokio takes ownership.
    unsafe { NamedPipeClient::from_raw_handle(file.into_raw_handle()) }
}

fn require_same_session(
    pipe: HANDLE,
    query_peer: unsafe extern "system" fn(HANDLE, *mut u32) -> i32,
) -> io::Result<()> {
    let mut own = 0;
    let mut peer = 0;
    // SAFETY: both output values are writable and pipe is a connected, live handle.
    unsafe {
        succeeded(ProcessIdToSessionId(GetCurrentProcessId(), &mut own))?;
        succeeded(query_peer(pipe, &mut peer))?;
    }
    if own == peer {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "unexpected Windows session",
        ))
    }
}

fn logon_sid() -> io::Result<String> {
    let mut raw_token = null_mut();
    // SAFETY: the process pseudohandle is valid and raw_token receives the owned handle.
    succeeded(unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut raw_token) })?;
    // SAFETY: OpenProcessToken succeeded and handed ownership of this handle to us.
    let token = unsafe { OwnedHandle::from_raw_handle(raw_token) };
    let mut buffer = [0usize; 64];
    let mut returned = 0;
    // SAFETY: buffer is aligned for TOKEN_GROUPS and its actual size is passed to Win32.
    succeeded(unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenLogonSid,
            buffer.as_mut_ptr().cast(),
            size_of::<[usize; 64]>() as u32,
            &mut returned,
        )
    })?;
    if (returned as usize) < size_of::<TOKEN_GROUPS>() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    // SAFETY: the successful query returned at least a TOKEN_GROUPS into aligned storage.
    let groups = unsafe { &*buffer.as_ptr().cast::<TOKEN_GROUPS>() };
    if groups.GroupCount != 1 || groups.Groups[0].Sid.is_null() {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut text = null_mut();
    // SAFETY: the copied SID is valid in the live buffer and text is a writable output pointer.
    succeeded(unsafe { ConvertSidToStringSidW(groups.Groups[0].Sid, &mut text) })?;
    let string = LocalAllocation::new(text.cast())?;
    let wide = string.0.as_ptr().cast::<u16>();
    // SAFETY: the successful conversion returned a NUL-terminated UTF-16 SID string.
    let length = (0..)
        .find(|offset| unsafe { *wide.add(*offset) } == 0)
        .unwrap();
    // SAFETY: length was obtained from the allocated string while it is still live.
    String::from_utf16(unsafe { std::slice::from_raw_parts(wide, length) })
        .map_err(|_| io::ErrorKind::InvalidData.into())
}

fn succeeded(result: i32) -> io::Result<()> {
    if result == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

struct LocalAllocation(NonNull<c_void>);

impl LocalAllocation {
    fn new(pointer: *mut c_void) -> io::Result<Self> {
        NonNull::new(pointer)
            .map(Self)
            .ok_or(io::ErrorKind::InvalidData.into())
    }
}

impl Drop for LocalAllocation {
    fn drop(&mut self) {
        // SAFETY: this pointer was returned by a documented LocalAlloc-backed Win32 API.
        unsafe { LocalFree(self.0.as_ptr()) };
    }
}
