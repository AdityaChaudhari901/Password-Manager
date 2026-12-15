use std::io::{self, Read, Write};

use password_manager_protocol::{MAX_MESSAGE_BYTES, native_frame};
use serde::Deserialize;
use serde_json::json;

#[cfg(windows)]
mod launch_observation;

const VERSION: u32 = 1;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    version: u32,
    id: u32,
    op: Operation,
    #[serde(rename = "payload")]
    _payload: EmptyPayload,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Operation {
    Ping,
    Status,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyPayload {}

fn main() -> io::Result<()> {
    #[cfg(windows)]
    {
        let mut args = std::env::args_os().skip(1);
        let mode = args.next();
        if let Some(mode) = mode
            && (mode == "--observe-launch" || mode == "--observe-installed-launch")
        {
            let invalid_arguments = || {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "invalid probe observation arguments",
                )
            };
            let pid = args
                .next()
                .and_then(|arg| arg.to_str()?.parse::<u32>().ok())
                .filter(|pid| *pid != 0)
                .ok_or_else(invalid_arguments)?;
            let (image, family) = if mode == "--observe-installed-launch" {
                let image = args
                    .next()
                    .map(std::path::PathBuf::from)
                    .filter(|path| path.is_absolute())
                    .ok_or_else(invalid_arguments)?;
                let family = args
                    .next()
                    .and_then(|arg| arg.into_string().ok())
                    .filter(|family| {
                        family.starts_with("LocalFirst.PasswordManager.NativeProbe_")
                            && family.len() == "LocalFirst.PasswordManager.NativeProbe_".len() + 13
                            && family
                                .bytes()
                                .all(|byte| byte.is_ascii_alphanumeric() || b"._".contains(&byte))
                    })
                    .ok_or_else(invalid_arguments)?;
                (image, Some(family))
            } else {
                (std::env::current_exe()?, None)
            };
            if args.next().is_some() {
                return Err(invalid_arguments());
            }
            let (evidence, process) = launch_observation::observe(pid, &image, family.as_deref())?;
            let mut output = io::stdout().lock();
            serde_json::to_writer(&mut output, &evidence)?;
            if family.is_some() {
                writeln!(output)?;
                output.flush()?;
                launch_observation::wait_for_exit(&process)?;
            }
            return Ok(());
        }
    }
    run(io::stdin().lock(), io::stdout().lock())
}

fn run(mut input: impl Read, mut output: impl Write) -> io::Result<()> {
    let mut buffer = [0; MAX_MESSAGE_BYTES];
    while let Some(body) = native_frame::read(&mut input, &mut buffer)? {
        let request: Request = serde_json::from_slice(body)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "invalid probe request"))?;
        if request.version != VERSION {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "unsupported probe version",
            ));
        }
        let result = match request.op {
            Operation::Ping => "pong",
            Operation::Status => "synthetic",
        };
        let reply = serde_json::to_vec(&json!({
            "version": VERSION, "id": request.id, "ok": true, "result": result,
            "pid": std::process::id(),
        }))?;
        native_frame::write(&mut output, &reply)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn frame(body: &[u8]) -> Vec<u8> {
        let mut bytes = (body.len() as u32).to_ne_bytes().to_vec();
        bytes.extend(body);
        bytes
    }

    #[test]
    fn replies_to_ping_and_status_on_one_stream() -> io::Result<()> {
        let mut input = frame(br#"{"version":1,"id":1,"op":"ping","payload":{}}"#);
        input.extend(frame(br#"{"version":1,"id":2,"op":"status","payload":{}}"#));
        let mut output = Vec::new();
        run(input.as_slice(), &mut output)?;

        let mut output = output.as_slice();
        for (id, result) in [(1, "pong"), (2, "synthetic")] {
            let mut prefix = [0; 4];
            output.read_exact(&mut prefix)?;
            let (body, remaining) = output.split_at(u32::from_ne_bytes(prefix) as usize);
            assert_eq!(
                serde_json::from_slice::<Value>(body)?,
                json!({"version":1, "id":id, "ok":true, "result":result, "pid":std::process::id()})
            );
            output = remaining;
        }
        assert!(output.is_empty());
        Ok(())
    }

    #[test]
    fn rejects_invalid_requests_without_replying() {
        let mut truncated = frame(b"{}");
        truncated.pop();
        for input in [
            vec![1, 0],
            truncated,
            0_u32.to_ne_bytes().to_vec(),
            1025_u32.to_ne_bytes().to_vec(),
            frame(b"invalid JSON"),
            frame(br#"{"version":2,"id":1,"op":"ping","payload":{}}"#),
            frame(br#"{"version":1,"id":1,"op":"unknown","payload":{}}"#),
            frame(br#"{"version":1,"id":1,"op":"status","payload":{"extra":true}}"#),
            frame(br#"{"version":1,"id":1,"op":"ping","payload":{},"extra":true}"#),
        ] {
            let mut output = Vec::new();
            assert!(run(input.as_slice(), &mut output).is_err());
            assert!(output.is_empty());
        }
    }
}
