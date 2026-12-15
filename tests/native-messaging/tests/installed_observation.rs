#![cfg(windows)]

use std::io;
use std::process::{Command, Stdio};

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
