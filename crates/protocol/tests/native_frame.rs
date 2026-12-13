use std::io::{self, BufWriter, Cursor, Write};

use password_manager_protocol::{MAX_MESSAGE_BYTES, native_frame, parse_request, parse_response};

#[test]
fn reads_consecutive_v1_messages_and_detects_clean_disconnect() -> io::Result<()> {
    let ping = br#"{"version":1,"id":"fixture-1","op":"ping","payload":{}}"#;
    let status = br#"{"version":1,"id":"fixture-2","op":"status","payload":{}}"#;
    let mut input = Vec::new();
    for body in [ping.as_slice(), status.as_slice()] {
        input.extend_from_slice(&(body.len() as u32).to_ne_bytes());
        input.extend_from_slice(body);
    }
    let mut input = input.as_slice();
    let mut buffer = [0; MAX_MESSAGE_BYTES];
    for id in ["fixture-1", "fixture-2"] {
        let body = native_frame::read(&mut input, &mut buffer)?.unwrap();
        assert_eq!(parse_request(body).unwrap().id, id);
    }
    assert!(native_frame::read(&mut input, &mut buffer)?.is_none());
    Ok(())
}

#[test]
fn rejects_bad_lengths_before_reading_the_body() {
    let mut buffer = [0; MAX_MESSAGE_BYTES];
    for length in [0_u32, 1025, u32::MAX] {
        let mut bytes = length.to_ne_bytes().to_vec();
        bytes.push(b'x');
        let mut input = Cursor::new(bytes);
        let error = native_frame::read(&mut input, &mut buffer).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(input.position(), 4);
    }

    let mut partial_body = 2_u32.to_ne_bytes().to_vec();
    partial_body.push(b'{');
    for mut truncated in [&partial_body[..2], &partial_body[..]] {
        let error = native_frame::read(&mut truncated, &mut buffer).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::UnexpectedEof);
    }
}

#[test]
fn writes_the_exact_wire_format_and_rejects_overlong_output() -> io::Result<()> {
    let mut body = br#"{"version":1,"id":"fixture","ok":true,"result":"pong"}"#.to_vec();
    body.resize(1024, b' ');
    let mut output = Vec::new();
    native_frame::write(&mut output, &body)?;
    assert_eq!(&output[..4], &1024_u32.to_ne_bytes());
    assert_eq!(&output[4..], body);
    assert!(parse_response(&output[4..]).is_ok());
    let length = output.len();
    body.push(b' ');
    for invalid in [body.as_slice(), &[]] {
        let error = native_frame::write(&mut output, invalid).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::InvalidData);
        assert_eq!(output.len(), length);
    }
    Ok(())
}

#[test]
fn flushes_a_frame_and_propagates_disconnect() {
    struct ClosedPipe;

    impl Write for ClosedPipe {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::ErrorKind::BrokenPipe.into())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    let mut output = BufWriter::new(ClosedPipe);
    let error = native_frame::write(&mut output, b"{}").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::BrokenPipe);
}
