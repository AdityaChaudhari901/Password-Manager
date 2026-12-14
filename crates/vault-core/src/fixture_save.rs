use rusqlite::{Connection, TransactionBehavior, params};

use crate::{
    CredentialInput, Uuid, Vault, VaultError, credentials::insert_credential, new_vault_id,
};

pub const FIXTURE_LOGIN_ORIGIN: &str = "https://fixture-login.example.test";
pub const FIXTURE_LOGIN_TITLE: &str = "Synthetic login";

/// The only account writable by the disposable browser save exercise.
pub struct FixtureSaveAccount {
    username: String,
}

impl FixtureSaveAccount {
    pub fn new(marker: &str) -> Result<Self, VaultError> {
        if !lowercase_hex(marker, 32) {
            return Err(VaultError::InvalidInput);
        }
        Ok(Self {
            username: format!("synthetic-{marker}"),
        })
    }

    pub fn username(&self) -> &str {
        &self.username
    }

    fn matches_password(&self, password: &str) -> bool {
        password
            .strip_prefix(&self.username)
            .and_then(|suffix| suffix.strip_prefix('-'))
            .is_some_and(|suffix| lowercase_hex(suffix, 16))
    }
}

fn lowercase_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct FixtureSaveRecord {
    pub id: Uuid,
    pub revision: i64,
}

impl Vault {
    pub(crate) fn fixture_save_state(
        &self,
        account: &FixtureSaveAccount,
    ) -> Result<Option<FixtureSaveRecord>, VaultError> {
        fixture_record(&self.connection, self.logical_id, account)
    }

    pub(crate) fn save_fixture_record(
        &mut self,
        account: &FixtureSaveAccount,
        expected: Option<FixtureSaveRecord>,
        password: &str,
    ) -> Result<FixtureSaveRecord, VaultError> {
        if !account.matches_password(password) {
            return Err(VaultError::InvalidInput);
        }
        let transaction = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if fixture_record(&transaction, self.logical_id, account)? != expected {
            return Err(VaultError::Conflict);
        }
        let record = if let Some(current) = expected {
            let revision = current
                .revision
                .checked_add(1)
                .ok_or(VaultError::Conflict)?;
            let changed = transaction.execute(
                "UPDATE credentials SET password = ?1, revision = ?2, updated_at = unixepoch()
                 WHERE id = ?3 AND vault_id = ?4 AND revision = ?5",
                params![
                    password.as_bytes(),
                    revision,
                    current.id.as_bytes(),
                    self.logical_id.as_bytes(),
                    current.revision
                ],
            )?;
            if changed != 1 {
                return Err(VaultError::Conflict);
            }
            FixtureSaveRecord {
                id: current.id,
                revision,
            }
        } else {
            let id = new_vault_id()?;
            insert_credential(
                &transaction,
                self.logical_id,
                id,
                CredentialInput {
                    title: FIXTURE_LOGIN_TITLE,
                    username: account.username(),
                    password: password.as_bytes(),
                    notes: &[],
                    favorite: false,
                    origins: &[FIXTURE_LOGIN_ORIGIN],
                },
                &[FIXTURE_LOGIN_ORIGIN.to_owned()].into(),
            )?;
            FixtureSaveRecord { id, revision: 1 }
        };
        transaction.commit()?;
        Ok(record)
    }
}

fn fixture_record(
    connection: &Connection,
    vault: Uuid,
    account: &FixtureSaveAccount,
) -> Result<Option<FixtureSaveRecord>, VaultError> {
    let mut statement = connection.prepare(
        "SELECT c.id, c.revision, c.username = ?1,
                EXISTS (SELECT 1 FROM credential_origins WHERE credential_id = c.id
                        AND canonical_origin = ?2),
                (SELECT count(*) FROM credential_origins WHERE credential_id = c.id)
         FROM credentials AS c WHERE c.vault_id = ?3 LIMIT 2",
    )?;
    let mut rows = statement.query(params![
        account.username(),
        FIXTURE_LOGIN_ORIGIN,
        vault.as_bytes()
    ])?;
    let Some(row) = rows.next()? else {
        return Ok(None);
    };
    let matches: bool = row.get(2)?;
    let reserved_origin: bool = row.get(3)?;
    let origins: i64 = row.get(4)?;
    let id: Vec<u8> = row.get(0)?;
    let revision: i64 = row.get(1)?;
    if !matches || !reserved_origin || origins != 1 || rows.next()?.is_some() {
        return Err(VaultError::Conflict);
    }
    Ok(Some(FixtureSaveRecord {
        id: Uuid::from_slice(&id).map_err(|_| VaultError::Integrity)?,
        revision,
    }))
}
