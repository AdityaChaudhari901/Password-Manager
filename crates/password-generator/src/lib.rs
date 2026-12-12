//! Standalone password generation from the operating system's random source.
#![forbid(unsafe_code)]

use zeroize::Zeroizing;

pub const DEFAULT_LENGTH: usize = 20;
pub const VALID_LENGTH: std::ops::RangeInclusive<usize> = 12..=128;
const AMBIGUOUS: &[u8] = b"Il1O0o";
const MAX_CANDIDATES: usize = 256;
const MAX_DRAWS_PER_CHARACTER: usize = 32;

#[derive(Clone, Copy)]
pub enum CharacterGroup {
    Lowercase,
    Uppercase,
    Digits,
    Symbols,
}

impl CharacterGroup {
    fn alphabet(self) -> &'static [u8] {
        match self {
            Self::Lowercase => b"abcdefghijklmnopqrstuvwxyz",
            Self::Uppercase => b"ABCDEFGHIJKLMNOPQRSTUVWXYZ",
            Self::Digits => b"0123456789",
            Self::Symbols => b"!@#$%^&*()-_=+[]{}:,.?",
        }
    }
}

pub struct Options<'a> {
    pub length: usize,
    pub groups: &'a [CharacterGroup],
    pub exclude_ambiguous: bool,
}

/// An owned password that clears its buffer on drop and has no formatting traits.
pub struct GeneratedPassword(Zeroizing<String>);

impl GeneratedPassword {
    /// Borrows the password. The caller is responsible for any copies it makes.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GenerateError {
    InvalidOptions,
    EntropyUnavailable,
    AttemptLimit,
}

pub fn generate(options: Options<'_>) -> Result<GeneratedPassword, GenerateError> {
    generate_with(options, || {
        getrandom::u32().map_err(|_| GenerateError::EntropyUnavailable)
    })
}

fn generate_with(
    options: Options<'_>,
    mut draw: impl FnMut() -> Result<u32, GenerateError>,
) -> Result<GeneratedPassword, GenerateError> {
    if !VALID_LENGTH.contains(&options.length) || options.groups.is_empty() {
        return Err(GenerateError::InvalidOptions);
    }

    let mut required = 0u8;
    let mut alphabet = Vec::new();
    for &group in options.groups {
        let bit = 1 << (group as u8);
        if required & bit != 0 {
            continue;
        }
        required |= bit;
        alphabet.extend(
            group
                .alphabet()
                .iter()
                .copied()
                .filter(|byte| !options.exclude_ambiguous || !AMBIGUOUS.contains(byte))
                .map(|byte| (byte, bit)),
        );
    }

    // Discard an entire candidate if it misses a group. Every accepted sequence
    // then has the same probability and no position is reserved for a group.
    for _ in 0..MAX_CANDIDATES {
        let mut candidate = Zeroizing::new(String::with_capacity(options.length));
        let mut seen = 0;
        for _ in 0..options.length {
            let (byte, group) = alphabet[uniform_index(alphabet.len(), &mut draw)?];
            candidate.push(char::from(byte));
            seen |= group;
        }
        if seen == required {
            return Ok(GeneratedPassword(candidate));
        }
    }
    Err(GenerateError::AttemptLimit)
}

fn uniform_index(
    alphabet_len: usize,
    draw: &mut impl FnMut() -> Result<u32, GenerateError>,
) -> Result<usize, GenerateError> {
    let size = alphabet_len as u64;
    let range = 1u64 << u32::BITS;
    let limit = range - range % size;
    for _ in 0..MAX_DRAWS_PER_CHARACTER {
        let word = u64::from(draw()?);
        if word < limit {
            return Ok((word % size) as usize);
        }
    }
    Err(GenerateError::AttemptLimit)
}

#[cfg(test)]
mod tests;
