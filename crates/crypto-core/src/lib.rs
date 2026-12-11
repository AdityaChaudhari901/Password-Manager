//! Wraps the native vault's database key in an authenticated v1 envelope.
#![forbid(unsafe_code)]

use aes_gcm::{
    Aes256Gcm, Nonce, Tag,
    aead::{AeadInOut, KeyInit},
};
use argon2::{Algorithm, Argon2, Block, Params, Version};
use zeroize::Zeroizing;

pub const WRAPPED_KEY_LEN: usize = 109;

const PREFIX_LEN: usize = 33;
const NONCE_OFFSET: usize = 49;
const HEADER_LEN: usize = 61;
const TAG_OFFSET: usize = 93;
const MEMORY_KIB: u32 = 65_536;
const ITERATIONS: u32 = 3;
const LANES: u32 = 1;
const MAX_PASSPHRASE_BYTES: usize = 1024;

/// A database key whose owned buffer is cleared on drop.
pub struct DatabaseKey(Zeroizing<[u8; 32]>);

impl DatabaseKey {
    /// Borrows the key for native database use. The caller is responsible for any copies.
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CryptoError {
    InvalidPassphrase,
    InvalidEnvelope,
    Entropy,
    KeyDerivation,
    Seal,
    Authentication,
}

pub fn generate_database_key() -> Result<DatabaseKey, CryptoError> {
    generate_with_entropy(os_random)
}

/// Wraps a key with a fresh salt and nonce. The passphrase bytes are borrowed verbatim.
pub fn wrap_key(
    passphrase: &[u8],
    vault_id: &[u8; 16],
    key: &DatabaseKey,
) -> Result<[u8; WRAPPED_KEY_LEN], CryptoError> {
    wrap_with_entropy(passphrase, vault_id, key, os_random)
}

/// Unwraps a key using a vault ID obtained independently of the envelope.
pub fn unwrap_key(
    passphrase: &[u8],
    expected_vault_id: &[u8; 16],
    envelope: &[u8],
) -> Result<DatabaseKey, CryptoError> {
    unwrap_with_kdf(passphrase, expected_vault_id, envelope, derive_wrapping_key)
}

fn os_random(output: &mut [u8]) -> Result<(), CryptoError> {
    getrandom::fill(output).map_err(|_| CryptoError::Entropy)
}

fn generate_with_entropy(
    fill: impl FnOnce(&mut [u8]) -> Result<(), CryptoError>,
) -> Result<DatabaseKey, CryptoError> {
    let mut key = Zeroizing::new([0; 32]);
    fill(&mut key[..])?;
    Ok(DatabaseKey(key))
}

fn wrap_with_entropy(
    passphrase: &[u8],
    vault_id: &[u8; 16],
    key: &DatabaseKey,
    mut fill: impl FnMut(&mut [u8]) -> Result<(), CryptoError>,
) -> Result<[u8; WRAPPED_KEY_LEN], CryptoError> {
    validate_passphrase(passphrase)?;
    let mut salt = [0; 16];
    let mut nonce = [0; 12];
    fill(&mut salt)?;
    fill(&mut nonce)?;

    let mut envelope = [0; WRAPPED_KEY_LEN];
    let (header, body) = envelope.split_at_mut(HEADER_LEN);
    header[..PREFIX_LEN].copy_from_slice(&header_prefix(vault_id));
    header[PREFIX_LEN..NONCE_OFFSET].copy_from_slice(&salt);
    header[NONCE_OFFSET..].copy_from_slice(&nonce);

    let cipher = Aes256Gcm::new_from_slice(&derive_wrapping_key(passphrase, &salt)?[..])
        .map_err(|_| CryptoError::Seal)?;
    let mut buffer = Zeroizing::new([0; 32]);
    buffer.copy_from_slice(key.as_bytes());
    let tag = cipher
        .encrypt_inout_detached(&Nonce::from(nonce), header, (&mut buffer[..]).into())
        .map_err(|_| CryptoError::Seal)?;
    let (ciphertext, stored_tag) = body.split_at_mut(buffer.len());
    ciphertext.copy_from_slice(&buffer[..]);
    stored_tag.copy_from_slice(&tag);
    Ok(envelope)
}

fn unwrap_with_kdf(
    passphrase: &[u8],
    expected_vault_id: &[u8; 16],
    envelope: &[u8],
    derive: impl FnOnce(&[u8], &[u8]) -> Result<Zeroizing<[u8; 32]>, CryptoError>,
) -> Result<DatabaseKey, CryptoError> {
    validate_passphrase(passphrase)?;
    if envelope.len() != WRAPPED_KEY_LEN
        || envelope[..PREFIX_LEN] != header_prefix(expected_vault_id)
    {
        return Err(CryptoError::InvalidEnvelope);
    }

    let header = &envelope[..HEADER_LEN];
    let salt = &header[PREFIX_LEN..NONCE_OFFSET];
    let nonce =
        Nonce::try_from(&header[NONCE_OFFSET..]).map_err(|_| CryptoError::InvalidEnvelope)?;
    let tag = Tag::try_from(&envelope[TAG_OFFSET..]).map_err(|_| CryptoError::InvalidEnvelope)?;
    let cipher = Aes256Gcm::new_from_slice(&derive(passphrase, salt)?[..])
        .map_err(|_| CryptoError::KeyDerivation)?;
    let mut key = Zeroizing::new([0; 32]);
    key.copy_from_slice(&envelope[HEADER_LEN..TAG_OFFSET]);
    cipher
        .decrypt_inout_detached(&nonce, header, (&mut key[..]).into(), &tag)
        .map_err(|_| CryptoError::Authentication)?;
    Ok(DatabaseKey(key))
}

fn header_prefix(vault_id: &[u8; 16]) -> [u8; PREFIX_LEN] {
    let mut prefix = [0; PREFIX_LEN];
    prefix[..5].copy_from_slice(b"PMWK\x01");
    prefix[5..21].copy_from_slice(vault_id);
    let (fields, _) = prefix[21..].as_chunks_mut::<4>();
    for (field, value) in fields.iter_mut().zip([MEMORY_KIB, ITERATIONS, LANES]) {
        *field = value.to_be_bytes();
    }
    prefix
}

fn validate_passphrase(passphrase: &[u8]) -> Result<(), CryptoError> {
    if passphrase.is_empty()
        || passphrase.len() > MAX_PASSPHRASE_BYTES
        || std::str::from_utf8(passphrase).is_err()
    {
        return Err(CryptoError::InvalidPassphrase);
    }
    Ok(())
}

fn derive_wrapping_key(passphrase: &[u8], salt: &[u8]) -> Result<Zeroizing<[u8; 32]>, CryptoError> {
    let mut key = Zeroizing::new([0; 32]);
    let params = Params::new(MEMORY_KIB, ITERATIONS, LANES, Some(key.len()))
        .map_err(|_| CryptoError::KeyDerivation)?;
    let mut blocks = Zeroizing::new(Vec::new());
    blocks
        .try_reserve_exact(params.block_count())
        .map_err(|_| CryptoError::KeyDerivation)?;
    blocks.resize(params.block_count(), Block::default());
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into_with_memory(passphrase, salt, &mut key[..], &mut blocks[..])
        .map_err(|_| CryptoError::KeyDerivation)?;
    Ok(key)
}

#[cfg(test)]
mod tests;
