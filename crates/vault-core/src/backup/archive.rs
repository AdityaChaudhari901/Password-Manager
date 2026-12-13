use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

use hkdf::Hkdf;
use hmac::{Hmac, KeyInit, Mac};
use password_manager_crypto_core::{DatabaseKey, WRAPPED_KEY_LEN, unwrap_key};
use sha2::{Digest, Sha256};
use tempfile::TempDir;
use zeroize::{Zeroize, Zeroizing};

use crate::{
    Uuid, VaultError,
    storage::{self, VaultFiles},
};

const HEADER_LEN: usize = 37;
const TAG_LEN: usize = 32;
const MAX_DB_LEN: u64 = 1024 * 1024 * 1024;
const MAGIC: &[u8; 5] = b"PMBK\x01";
const CONTEXT: &[u8] = b"Password-Manager backup manifest v1\0";
type BackupMac = Hmac<Sha256>;

#[derive(Clone, Copy)]
pub(super) struct Header {
    pub id: Uuid,
    pub created_at: u64,
    pub db_len: u64,
}

impl Header {
    fn encode(self) -> [u8; HEADER_LEN] {
        let mut bytes = [0; HEADER_LEN];
        bytes[..5].copy_from_slice(MAGIC);
        bytes[5..21].copy_from_slice(self.id.as_bytes());
        bytes[21..29].copy_from_slice(&self.created_at.to_be_bytes());
        bytes[29..].copy_from_slice(&self.db_len.to_be_bytes());
        bytes
    }

    fn decode(bytes: [u8; HEADER_LEN], actual: u64) -> Result<Self, VaultError> {
        if &bytes[..5] != MAGIC {
            return Err(VaultError::Integrity);
        }
        let id = Uuid::from_slice(&bytes[5..21]).map_err(|_| VaultError::Integrity)?;
        let created_at = u64::from_be_bytes(
            bytes[21..29]
                .try_into()
                .map_err(|_| VaultError::Integrity)?,
        );
        let db_len = u64::from_be_bytes(bytes[29..].try_into().map_err(|_| VaultError::Integrity)?);
        if !(1..=MAX_DB_LEN).contains(&db_len)
            || db_len + (HEADER_LEN + WRAPPED_KEY_LEN + TAG_LEN) as u64 != actual
        {
            return Err(VaultError::Integrity);
        }
        Ok(Self {
            id,
            created_at,
            db_len,
        })
    }
}

fn authenticator(key: &[u8; 32], id: Uuid) -> Result<BackupMac, VaultError> {
    let mut derived = Zeroizing::new([0; TAG_LEN]);
    let (mut prk, hkdf) = Hkdf::<Sha256>::extract(None, key);
    prk.as_mut_slice().zeroize();
    hkdf.expand_multi_info(&[CONTEXT, id.as_bytes()], &mut derived[..])
        .map_err(|_| VaultError::Crypto)?;
    <BackupMac as KeyInit>::new_from_slice(&derived[..]).map_err(|_| VaultError::Crypto)
}

pub(super) fn write(
    files: &VaultFiles,
    id: Uuid,
    created_at: u64,
    key: &DatabaseKey,
    output: &mut impl Write,
) -> Result<(), VaultError> {
    let wrapper = files.read_wrapper()?;
    let mut database = storage::managed_file(&files.database, false)?;
    let db_len = database.metadata()?.len();
    if !(1..=MAX_DB_LEN).contains(&db_len) {
        return Err(VaultError::InvalidInput);
    }
    let header = Header {
        id,
        created_at,
        db_len,
    }
    .encode();
    let mut mac = authenticator(key.as_bytes(), id)?;
    mac.update(&header);
    mac.update(&wrapper);
    output.write_all(&header)?;
    output.write_all(&wrapper)?;
    transfer(&mut database, output, db_len, &mut mac)?;
    output.write_all(&mac.finalize().into_bytes())?;
    Ok(())
}

pub(super) struct StagedArchive {
    pub stage: TempDir,
    pub header: Header,
    pub files: VaultFiles,
    pub key: DatabaseKey,
}

pub(super) fn read(
    root: &Path,
    input: &Path,
    selected: Option<Uuid>,
    passphrase: &[u8],
) -> Result<StagedArchive, VaultError> {
    storage::validate_root(input.parent().ok_or(VaultError::InvalidPath)?)?;
    read_file(
        root,
        storage::managed_file(input, false)?,
        selected,
        passphrase,
    )
}

pub(super) fn read_file(
    root: &Path,
    mut archive: File,
    selected: Option<Uuid>,
    passphrase: &[u8],
) -> Result<StagedArchive, VaultError> {
    let mut raw = [0; HEADER_LEN];
    archive
        .read_exact(&mut raw)
        .map_err(|_| VaultError::Integrity)?;
    let header = Header::decode(raw, archive.metadata()?.len())?;
    if selected.is_some_and(|id| id != header.id) {
        return Err(VaultError::InvalidPair);
    }
    let mut wrapper = [0; WRAPPED_KEY_LEN];
    archive
        .read_exact(&mut wrapper)
        .map_err(|_| VaultError::Integrity)?;
    let key = unwrap_key(passphrase, header.id.as_bytes(), &wrapper)?;
    let mut mac = authenticator(key.as_bytes(), header.id)?;
    mac.update(&raw);
    mac.update(&wrapper);

    let stage = storage::staging_directory(root)?;
    let pair = stage.path().join(header.id.to_string());
    std::fs::create_dir(&pair)?;
    let files = VaultFiles::new(&pair);
    let mut ciphertext = File::create_new(&files.database)?;
    transfer(&mut archive, &mut ciphertext, header.db_len, &mut mac)?;
    let mut tag = [0; TAG_LEN];
    archive
        .read_exact(&mut tag)
        .map_err(|_| VaultError::Integrity)?;
    mac.verify_slice(&tag).map_err(|_| VaultError::Integrity)?;
    if archive.read(&mut [0])? != 0 {
        return Err(VaultError::Integrity);
    }
    ciphertext.sync_all()?;
    drop(ciphertext);
    storage::write_new(&files.wrapper, &wrapper)?;
    storage::write_new(&files.ownership, &[])?;
    Ok(StagedArchive {
        stage,
        header,
        files,
        key,
    })
}

fn transfer(
    input: &mut impl Read,
    output: &mut impl Write,
    mut remaining: u64,
    mac: &mut BackupMac,
) -> Result<(), VaultError> {
    let mut buffer = [0; 32 * 1024];
    while remaining != 0 {
        let length = remaining.min(buffer.len() as u64) as usize;
        let bytes = &mut buffer[..length];
        input.read_exact(bytes).map_err(|_| VaultError::Integrity)?;
        mac.update(bytes);
        output.write_all(bytes)?;
        remaining -= length as u64;
    }
    Ok(())
}

pub(super) fn fingerprint(files: &VaultFiles) -> Result<[u8; TAG_LEN], VaultError> {
    files.require_clean_pair()?;
    let mut hash = Sha256::new();
    hash.update(files.read_wrapper()?);
    let mut database = storage::managed_file(&files.database, false)?;
    let length = database.metadata()?.len();
    if !(1..=MAX_DB_LEN).contains(&length) {
        return Err(VaultError::Integrity);
    }
    let mut buffer = [0; 32 * 1024];
    let mut remaining = length;
    while remaining != 0 {
        let count = remaining.min(buffer.len() as u64) as usize;
        database.read_exact(&mut buffer[..count])?;
        hash.update(&buffer[..count]);
        remaining -= count as u64;
    }
    if database.read(&mut [0])? != 0 {
        return Err(VaultError::Integrity);
    }
    Ok(hash.finalize().into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn v1_header_and_mac_match_independent_node_vector() {
        let header = Header {
            id: Uuid::from_u128(0x00112233445566778899aabbccddeeff),
            created_at: 1_700_000_000,
            db_len: 4,
        };
        let key = *b"\x00\x01\x02\x03\x04\x05\x06\x07\x08\x09\x0a\x0b\x0c\x0d\x0e\x0f\x10\x11\x12\x13\x14\x15\x16\x17\x18\x19\x1a\x1b\x1c\x1d\x1e\x1f";
        let bytes = header.encode();
        assert_eq!(
            bytes,
            [
                0x50, 0x4d, 0x42, 0x4b, 0x01, 0x00, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88,
                0x99, 0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff, 0x00, 0x00, 0x00, 0x00, 0x65, 0x53, 0xf1,
                0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04,
            ]
        );
        let mut mac = authenticator(&key, header.id).unwrap();
        mac.update(&bytes);
        mac.update(&[0; WRAPPED_KEY_LEN]);
        mac.update(&[1, 2, 3, 4]);
        assert!(
            mac.verify_slice(&[
                0xdc, 0xa1, 0x4b, 0x73, 0x36, 0x09, 0x03, 0x4b, 0x5f, 0x1a, 0x91, 0x43, 0x1c, 0x70,
                0xd9, 0xce, 0x27, 0x23, 0xcc, 0x06, 0xb5, 0xe0, 0xe0, 0xc8, 0x0f, 0xe5, 0x80, 0x80,
                0xc0, 0xd4, 0x30, 0x4a,
            ])
            .is_ok()
        );
    }

    #[test]
    fn v1_header_rejects_excessive_lengths_before_any_database_io() {
        let oversized = Header {
            id: Uuid::nil(),
            created_at: 0,
            db_len: MAX_DB_LEN + 1,
        };
        assert!(matches!(
            Header::decode(oversized.encode(), oversized.db_len + 178),
            Err(VaultError::Integrity)
        ));
        let hostile = Header {
            db_len: u64::MAX,
            ..oversized
        };
        assert!(matches!(
            Header::decode(hostile.encode(), u64::MAX),
            Err(VaultError::Integrity)
        ));
    }
}
