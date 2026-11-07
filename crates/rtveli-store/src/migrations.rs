//! Schema migrations, applied in order and tracked in SQLite's `user_version`.
//!
//! Never edit a migration that has shipped: add a new one at the end.

use rusqlite::Connection;

use crate::StoreError;

const MIGRATIONS: &[&str] = &[
    // 1: agents and their conversations.
    r#"
    CREATE TABLE agents (
        id           INTEGER PRIMARY KEY,
        name         TEXT    NOT NULL UNIQUE COLLATE NOCASE,
        instructions TEXT    NOT NULL DEFAULT '',
        provider     TEXT    NOT NULL,          -- JSON rtveli_model::Provider
        folder       TEXT    NOT NULL,
        created_at   INTEGER NOT NULL,          -- unix ms
        updated_at   INTEGER NOT NULL
    ) STRICT;

    CREATE TABLE messages (
        id         INTEGER PRIMARY KEY,
        agent_id   INTEGER NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
        kind       TEXT    NOT NULL,            -- MessageBody::kind(), for queries
        body       TEXT    NOT NULL,            -- JSON rtveli_model::MessageBody
        created_at INTEGER NOT NULL
    ) STRICT;

    CREATE INDEX messages_by_agent ON messages(agent_id, id);
    "#,
];

/// The schema version this build writes.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

pub fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    let current: i64 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if current > SCHEMA_VERSION {
        return Err(StoreError::NewerSchema { found: current, supported: SCHEMA_VERSION });
    }
    let pending = usize::try_from(current).unwrap_or(0);
    for (i, sql) in MIGRATIONS.iter().enumerate().skip(pending) {
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.pragma_update(None, "user_version", i as i64 + 1)?;
        tx.commit()?;
    }
    Ok(())
}
