use std::collections::BTreeSet;

use rusqlite::{OptionalExtension, Row, Transaction, TransactionBehavior, params};
use url::Url;

use crate::{Uuid, Vault, VaultError, new_vault_id};

pub struct CredentialInput<'a> {
    pub title: &'a str,
    pub username: &'a str,
    pub password: &'a [u8],
    pub notes: &'a [u8],
    pub favorite: bool,
    pub origins: &'a [&'a str],
}

pub struct CredentialMetadata {
    pub id: Uuid,
    pub title: String,
    pub username: String,
    pub favorite: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub revision: i64,
}

impl Vault {
    pub fn create_credential(&mut self, input: CredentialInput<'_>) -> Result<Uuid, VaultError> {
        let origins = validate_input(&input)?;
        let id = new_vault_id()?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        transaction.execute(
            "INSERT INTO credentials (id, vault_id, title, username, password, notes, favorite)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                id.as_bytes(),
                self.logical_id.as_bytes(),
                input.title,
                input.username,
                input.password,
                input.notes,
                input.favorite
            ],
        )?;
        insert_origins(&transaction, id, &origins)?;
        transaction.commit()?;
        Ok(id)
    }

    pub fn update_credential(
        &mut self,
        id: Uuid,
        expected_revision: i64,
        input: CredentialInput<'_>,
    ) -> Result<(), VaultError> {
        if !(1..i64::MAX).contains(&expected_revision) {
            return Err(VaultError::InvalidInput);
        }
        let origins = validate_input(&input)?;
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let changed = transaction.execute(
            "UPDATE credentials SET title = ?1, username = ?2, password = ?3, notes = ?4, favorite = ?5,
                   revision = revision + 1, updated_at = unixepoch()
             WHERE id = ?6 AND vault_id = ?7 AND revision = ?8",
            params![input.title, input.username, input.password, input.notes, input.favorite, id.as_bytes(), self.logical_id.as_bytes(), expected_revision],
        )?;
        if changed != 1 {
            return Err(VaultError::Conflict);
        }
        transaction.execute(
            "DELETE FROM credential_origins WHERE credential_id = ?1",
            [id.as_bytes().as_slice()],
        )?;
        insert_origins(&transaction, id, &origins)?;
        transaction.commit()?;
        Ok(())
    }

    pub fn delete_credential(
        &mut self,
        id: Uuid,
        expected_revision: i64,
    ) -> Result<(), VaultError> {
        if expected_revision < 1 {
            return Err(VaultError::InvalidInput);
        }
        let changed = self.connection.execute(
            "DELETE FROM credentials WHERE id = ?1 AND vault_id = ?2 AND revision = ?3",
            params![id.as_bytes(), self.logical_id.as_bytes(), expected_revision],
        )?;
        if changed != 1 {
            return Err(VaultError::Conflict);
        }
        Ok(())
    }

    pub fn list_credentials(
        &self,
        query: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<CredentialMetadata>, VaultError> {
        validate_page(limit, offset)?;
        if query.len() > 256 {
            return Err(VaultError::InvalidInput);
        }
        let mut statement = self.connection.prepare(
            "SELECT id, title, username, favorite, created_at, updated_at, revision FROM credentials
             WHERE vault_id = ?1 AND (instr(lower(title), lower(?2)) > 0 OR instr(lower(username), lower(?2)) > 0)
             ORDER BY title COLLATE NOCASE, id LIMIT ?3 OFFSET ?4",
        )?;
        let rows = statement.query_map(
            params![self.logical_id.as_bytes(), query, limit, offset],
            metadata,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn find_candidates(
        &self,
        origin: &str,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<CredentialMetadata>, VaultError> {
        validate_page(limit, offset)?;
        let origin = canonical_origin(origin)?;
        let mut statement = self.connection.prepare(
            "SELECT c.id, c.title, c.username, c.favorite, c.created_at, c.updated_at, c.revision
             FROM credential_origins AS o JOIN credentials AS c ON o.credential_id = c.id
             WHERE c.vault_id = ?1 AND o.canonical_origin = ?2
             ORDER BY c.title COLLATE NOCASE, c.id LIMIT ?3 OFFSET ?4",
        )?;
        let rows = statement.query_map(
            params![self.logical_id.as_bytes(), origin, limit, offset],
            metadata,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn get_metadata(&self, id: Uuid) -> Result<Option<CredentialMetadata>, VaultError> {
        let mut statement = self.connection.prepare(
            "SELECT id, title, username, favorite, created_at, updated_at, revision
             FROM credentials WHERE id = ?1 AND vault_id = ?2",
        )?;
        Ok(statement
            .query_row(params![id.as_bytes(), self.logical_id.as_bytes()], metadata)
            .optional()?)
    }
}

fn metadata(row: &Row<'_>) -> rusqlite::Result<CredentialMetadata> {
    let id = row.get::<_, Vec<u8>>(0)?;
    Ok(CredentialMetadata {
        id: Uuid::from_slice(&id).map_err(|_| rusqlite::Error::InvalidQuery)?,
        title: row.get(1)?,
        username: row.get(2)?,
        favorite: row.get(3)?,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
        revision: row.get(6)?,
    })
}

fn validate_page(limit: u32, offset: u32) -> Result<(), VaultError> {
    if !(1..=100).contains(&limit) || offset > 100_000 {
        return Err(VaultError::InvalidInput);
    }
    Ok(())
}

fn validate_input(input: &CredentialInput<'_>) -> Result<BTreeSet<String>, VaultError> {
    if input.title.trim().is_empty()
        || input.title.len() > 256
        || input.username.len() > 512
        || input.password.is_empty()
        || input.password.len() > 4096
        || input.notes.len() > 16_384
        || input.origins.len() > 16
    {
        return Err(VaultError::InvalidInput);
    }
    input
        .origins
        .iter()
        .map(|origin| canonical_origin(origin))
        .collect()
}

fn canonical_origin(input: &str) -> Result<String, VaultError> {
    if input.len() > 2048
        || input.trim() != input
        || input.contains('\\')
        || input.chars().any(char::is_control)
    {
        return Err(VaultError::InvalidInput);
    }
    let (scheme, rest) = input.split_once("://").ok_or(VaultError::InvalidInput)?;
    let authority = rest
        .split(['/', '?', '#'])
        .next()
        .ok_or(VaultError::InvalidInput)?;
    if !scheme.eq_ignore_ascii_case("https") || authority.is_empty() || authority.contains('@') {
        return Err(VaultError::InvalidInput);
    }
    let url = Url::parse(input).map_err(|_| VaultError::InvalidInput)?;
    if url.scheme() != "https"
        || !url.has_host()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err(VaultError::InvalidInput);
    }
    Ok(url.origin().ascii_serialization())
}

fn insert_origins(
    transaction: &Transaction<'_>,
    id: Uuid,
    origins: &BTreeSet<String>,
) -> Result<(), VaultError> {
    let mut insert = transaction.prepare(
        "INSERT INTO credential_origins (credential_id, canonical_origin) VALUES (?1, ?2)",
    )?;
    for origin in origins {
        insert.execute(params![id.as_bytes(), origin])?;
    }
    Ok(())
}
