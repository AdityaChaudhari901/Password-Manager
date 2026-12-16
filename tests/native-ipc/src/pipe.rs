use std::io;
use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

#[path = "../../windows_pipe.rs"]
mod windows_pipe;
use windows_pipe::CLIENT_ACCESS;
pub(super) use windows_pipe::accept;

const PIPE_PREFIX: &str = r"\\.\pipe\password-manager-synthetic-";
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
    // SAFETY: the current process pseudohandle is valid for token queries.
    let logon_sid = windows_pipe::logon_sid(unsafe { GetCurrentProcess() })?;
    windows_pipe::listen(
        name,
        &format!("D:P(A;;GA;;;SY)(A;;0x{CLIENT_ACCESS:x};;;{logon_sid})"),
    )
}

pub(super) fn connect(name: &str) -> io::Result<NamedPipeClient> {
    validate_name(name)?;
    windows_pipe::connect(name)
}
