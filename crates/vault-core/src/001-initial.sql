CREATE TABLE vault_identity (
  singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
  vault_id BLOB NOT NULL CHECK (length(vault_id) = 16)
) STRICT;

CREATE TABLE schema_migrations (
  version INTEGER PRIMARY KEY CHECK (version > 0),
  applied_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE vaults (
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  name TEXT NOT NULL,
  created_at INTEGER NOT NULL DEFAULT (unixepoch()),
  updated_at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE credentials (
  id BLOB PRIMARY KEY CHECK (length(id) = 16),
  vault_id BLOB NOT NULL REFERENCES vaults(id),
  title TEXT NOT NULL,
  username TEXT NOT NULL,
  password BLOB NOT NULL,
  notes BLOB NOT NULL,
  favorite INTEGER NOT NULL CHECK (favorite IN (0, 1)),
  created_at INTEGER NOT NULL DEFAULT (unixepoch()),
  updated_at INTEGER NOT NULL DEFAULT (unixepoch()),
  revision INTEGER NOT NULL DEFAULT 1 CHECK (revision > 0)
) STRICT;

CREATE TABLE credential_origins (
  credential_id BLOB NOT NULL REFERENCES credentials(id) ON DELETE CASCADE,
  canonical_origin TEXT NOT NULL,
  PRIMARY KEY (credential_id, canonical_origin)
) STRICT;
