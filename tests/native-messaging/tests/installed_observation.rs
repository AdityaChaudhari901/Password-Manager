#![cfg(windows)]

use std::io;
use std::process::{Command, Stdio};

#[test]
fn installed_pipe_roles_refuse_unpacked_execution_without_reply() -> io::Result<()> {
    for role in [
        #[cfg(feature = "owner-compatibility")]
        "--check-vault-owner",
        "--check-owner",
        "--check-adapter",
        #[cfg(feature = "installed-status")]
        "--status-owner",
        #[cfg(feature = "installed-status")]
        "chrome-extension://ogkanpdkejoiioahbmlmekkojngacbfk/",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_native-messaging-probe"))
            .arg(role)
            .stdin(Stdio::null())
            .output()?;
        assert!(
            !output.status.success(),
            "{role} accepted unpackaged launch"
        );
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8_lossy(&output.stderr).contains("package identity"));
    }
    Ok(())
}

#[test]
fn installed_observer_rejects_the_loose_probe_even_when_its_image_matches() -> io::Result<()> {
    let probe = env!("CARGO_BIN_EXE_native-messaging-probe");
    let mut loose = Command::new(probe).stdin(Stdio::piped()).spawn()?;
    let observation = Command::new(probe)
        .args([
            "--observe-installed-launch",
            &loose.id().to_string(),
            probe,
            "LocalFirst.PasswordManager.NativeProbe_0123456789abc",
        ])
        .stdin(Stdio::null())
        .output();
    drop(loose.stdin.take());
    assert!(loose.wait()?.success(), "loose probe must exit normally");
    let observation = observation?;
    assert!(
        !observation.status.success(),
        "unpackaged image was accepted"
    );
    assert!(observation.stdout.is_empty());
    assert!(String::from_utf8_lossy(&observation.stderr).contains("expected probe package family"));
    Ok(())
}
