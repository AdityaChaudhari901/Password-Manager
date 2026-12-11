use rusqlite::{Connection, TransactionBehavior};

use crate::{Uuid, VaultError, connection::verify_integrity, new_vault_id};

const INITIAL_SCHEMA: &str = include_str!("001-initial.sql");
const ORIGIN_INDEX: &str = include_str!("002-origin-index.sql");
pub(crate) const CURRENT_VERSION: i64 = 2;

pub(crate) struct Schema {
    pub version: i64,
    pub logical_id: Uuid,
}

pub(crate) fn initialize(connection: &mut Connection, id: Uuid) -> Result<(), VaultError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    transaction.execute_batch(INITIAL_SCHEMA)?;
    transaction.execute(
        "INSERT INTO vault_identity (singleton, vault_id) VALUES (1, ?1)",
        [id.as_bytes().as_slice()],
    )?;
    let default = new_vault_id()?;
    transaction.execute(
        "INSERT INTO vaults (id, name) VALUES (?1, 'Personal')",
        [default.as_bytes().as_slice()],
    )?;
    transaction.execute("INSERT INTO schema_migrations (version) VALUES (1)", [])?;
    apply_origin_index(&transaction)?;
    transaction.commit()?;
    Ok(())
}

pub(crate) fn inspect(connection: &Connection, expected: Uuid) -> Result<Schema, VaultError> {
    verify_integrity(connection)?;
    let id = connection
        .query_row(
            "SELECT vault_id FROM vault_identity WHERE singleton = 1",
            [],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .map_err(|_| VaultError::InvalidPair)?;
    if id.as_slice() != expected.as_bytes() {
        return Err(VaultError::InvalidPair);
    }
    let versions = connection
        .query_row(
            "SELECT count(*), min(version), max(version) FROM schema_migrations",
            [],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, Option<i64>>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            },
        )
        .map_err(|_| VaultError::IncompatibleSchema)?;
    let version = match versions {
        (1, Some(1), Some(1)) => 1,
        (CURRENT_VERSION, Some(1), Some(CURRENT_VERSION)) => CURRENT_VERSION,
        _ => return Err(VaultError::IncompatibleSchema),
    };
    // Current schema has exactly one logical vault. Validate the projections that the
    // repository needs before returning a connection to its caller.
    connection.prepare("SELECT id, vault_id, title, username, password, notes, favorite, created_at, updated_at, revision FROM credentials LIMIT 0")
        .map_err(|_| VaultError::IncompatibleSchema)?;
    connection
        .prepare("SELECT credential_id, canonical_origin FROM credential_origins LIMIT 0")
        .map_err(|_| VaultError::IncompatibleSchema)?;
    let mut statement = connection
        .prepare("SELECT id FROM vaults LIMIT 2")
        .map_err(|_| VaultError::IncompatibleSchema)?;
    let mut rows = statement
        .query([])
        .map_err(|_| VaultError::IncompatibleSchema)?;
    let id = rows
        .next()
        .map_err(|_| VaultError::IncompatibleSchema)?
        .and_then(|row| row.get::<_, Vec<u8>>(0).ok())
        .ok_or(VaultError::IncompatibleSchema)?;
    if rows
        .next()
        .map_err(|_| VaultError::IncompatibleSchema)?
        .is_some()
    {
        return Err(VaultError::IncompatibleSchema);
    }
    if version == CURRENT_VERSION {
        connection.prepare("SELECT credential_id FROM credential_origins INDEXED BY credential_origins_by_origin WHERE canonical_origin = '' LIMIT 0")
            .map_err(|_| VaultError::IncompatibleSchema)?;
    }
    let logical_id = Uuid::from_slice(&id).map_err(|_| VaultError::IncompatibleSchema)?;
    Ok(Schema {
        version,
        logical_id,
    })
}

pub(crate) fn require_current(schema: Schema) -> Result<Uuid, VaultError> {
    if schema.version != CURRENT_VERSION {
        return Err(VaultError::MigrationRequired);
    }
    Ok(schema.logical_id)
}

pub(crate) fn upgrade(connection: &mut Connection, id: Uuid) -> Result<(), VaultError> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if inspect(&transaction, id)?.version != 1 {
        return Err(VaultError::IncompatibleSchema);
    }
    apply_origin_index(&transaction)?;
    require_current(inspect(&transaction, id)?)?;
    transaction.commit()?;
    Ok(())
}

fn apply_origin_index(transaction: &rusqlite::Transaction<'_>) -> Result<(), VaultError> {
    transaction.execute_batch(ORIGIN_INDEX)?;
    transaction.execute("INSERT INTO schema_migrations (version) VALUES (2)", [])?;
    Ok(())
}
