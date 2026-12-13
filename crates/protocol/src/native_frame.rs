//! Bounded framing for Chromium native messaging over standard streams.

use std::io::{self, Read, Write};

use crate::MAX_MESSAGE_BYTES;

/// Reads one frame into caller-owned storage. EOF between frames returns `None`.
/// Other errors terminate the stream.
pub fn read<'a>(
    input: &mut impl Read,
    buffer: &'a mut [u8; MAX_MESSAGE_BYTES],
) -> io::Result<Option<&'a [u8]>> {
    let mut prefix = [0; 4];
    match input.read_exact(&mut prefix[..1]) {
        Ok(()) => input.read_exact(&mut prefix[1..])?,
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => return Ok(None),
        Err(error) => return Err(error),
    }
    let length = u32::from_ne_bytes(prefix) as usize;
    validate_length(length)?;
    input.read_exact(&mut buffer[..length])?;
    Ok(Some(&buffer[..length]))
}

/// Writes and flushes one frame. The caller provides the encoded message body.
pub fn write(output: &mut impl Write, body: &[u8]) -> io::Result<()> {
    validate_length(body.len())?;
    output.write_all(&(body.len() as u32).to_ne_bytes())?;
    output.write_all(body)?;
    output.flush()
}

fn validate_length(length: usize) -> io::Result<()> {
    if !(1..=MAX_MESSAGE_BYTES).contains(&length) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "invalid frame size",
        ));
    }
    Ok(())
}
