#[cfg(windows)]
mod endpoint;
#[cfg(windows)]
mod enrollment;
#[cfg(windows)]
mod enrollment_gate;
#[cfg(windows)]
mod enrollment_identity;
#[cfg(windows)]
mod fill;
#[cfg(windows)]
#[path = "../../fixture_review.rs"]
mod fixture_review;
#[cfg(windows)]
mod fixture_save;
#[cfg(windows)]
#[path = "../../fixture_tls.rs"]
mod fixture_tls;
#[cfg(windows)]
mod pipe;
#[cfg(windows)]
mod scenarios;
#[cfg(windows)]
mod shared_transport;
#[cfg(windows)]
mod shared_vault;

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    let mut args = std::env::args().skip(1);
    let first = args.next();
    let child = matches!(
        first.as_deref(),
        Some(
            "--native-ipc-child"
                | "--browser-enrollment-desktop"
                | "--browser-shared-owner"
                | "--browser-fill-owner"
                | "--browser-save-owner"
        )
    ) || first
        .as_deref()
        .is_some_and(|role| role.starts_with("chrome-extension://"));
    let result = match first.as_deref() {
        Some("--browser-shared-owner") => {
            shared_transport::owner(args, shared_transport::Mode::Legacy)
        }
        Some("--browser-fill-owner") => shared_transport::owner(args, shared_transport::Mode::Fill),
        Some("--browser-save-owner") => shared_transport::owner(args, shared_transport::Mode::Save),
        Some("--browser-fill-checks") => shared_vault::fill_checks::run(),
        Some("--browser-save-checks") => shared_transport::save_checks::run(),
        Some("--shared-vault-checks") => shared_vault::checks(),
        Some("--browser-enrollment-desktop") => args
            .next()
            .ok_or(std::io::ErrorKind::InvalidInput.into())
            .and_then(|name| enrollment::desktop(&name)),
        Some(origin) if origin.starts_with("chrome-extension://") => enrollment::adapter(origin),
        Some("--native-ipc-child") => args
            .next()
            .filter(|role| matches!(role.as_str(), "server" | "client" | "hold"))
            .ok_or(std::io::ErrorKind::InvalidInput.into())
            .and_then(|role| endpoint::child(&role)),
        _ => enrollment::checks()
            .and_then(|()| pipe_checks())
            .and_then(|()| scenarios::run()),
    };
    match result {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) if !child => {
            eprintln!("Native IPC fixture failed: {error}");
            std::process::ExitCode::FAILURE
        }
        Err(_) => std::process::ExitCode::FAILURE,
    }
}

#[cfg(windows)]
fn pipe_checks() -> std::io::Result<()> {
    use std::{fs::OpenOptions, io, time::Duration};

    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        endpoint::check_revocation_priority().await?;
        let name = pipe::new_name();
        let server = pipe::listen(&name)?;
        let collision = pipe::listen(&name).unwrap_err();
        assert_eq!(collision.kind(), io::ErrorKind::PermissionDenied);
        // Windows maps generic write to a mask that includes pipe-instance creation.
        let broad_access = OpenOptions::new().read(true).write(true).open(&name).unwrap_err();
        assert_eq!(broad_access.kind(), io::ErrorKind::PermissionDenied);
        let mut client = pipe::connect(&name)?;
        tokio::time::timeout(Duration::from_secs(2), pipe::accept(&server)).await??;
        let mut server = server;
        client.write_all(b"ping").await?;
        let mut message = [0; 4];
        tokio::time::timeout(Duration::from_secs(2), server.read_exact(&mut message)).await??;
        assert_eq!(&message, b"ping");
        drop(client);
        let closed = tokio::time::timeout(Duration::from_secs(2), server.read(&mut message)).await??;
        assert_eq!(closed, 0);
        println!("Local pipe accepted synthetic traffic, rejected a second first instance and observed EOF.");
        Ok(())
    })
}

#[cfg(not(windows))]
fn main() {
    println!("The native IPC fixture requires Windows.");
}
