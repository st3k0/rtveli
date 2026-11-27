//! The secrets vault's rows. Values come and go sealed: the core seals and opens them, so the
//! database never holds one in the clear.

use rtveli_model::{AgentId, SecretError, SecretId, SecretScope, Timestamp};
use rusqlite::params;

use crate::{Result, Store, StoreError};

/// A secret as kept: what clients see, and its sealed value (`None` in a backup's copy).
#[derive(Clone, PartialEq, Eq)]
pub struct SavedSecret {
    pub id: SecretId,
    pub name: String,
    pub scope: SecretScope,
    pub hint: String,
    pub sealed: Option<Vec<u8>>,
    pub set_by: String,
    pub updated_at: Timestamp,
}

impl std::fmt::Debug for SavedSecret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SavedSecret").field("id", &self.id).field("name", &self.name).finish_non_exhaustive()
    }
}

/// One secret to write with [`Store::save_secrets`].
pub struct SecretWrite<'a> {
    /// `None`: a new one.
    pub id: Option<SecretId>,
    pub name: &'a str,
    pub scope: &'a SecretScope,
    pub value: Option<NewValue<'a>>,
}

/// A new value for a secret: its hint, who set it, and how to seal it for the secret's id (which
/// a new secret has only once its row is written).
pub struct NewValue<'a> {
    pub hint: &'a str,
    pub set_by: &'a str,
    pub seal: &'a dyn Fn(SecretId) -> std::result::Result<Vec<u8>, String>,
}

impl Store {
    /// Every secret, by name.
    pub fn secrets(&self) -> Result<Vec<SavedSecret>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, name, everyone, hint, sealed, set_by, updated_at FROM secrets ORDER BY name")?;
        let rows = stmt.query_map([], |row| {
            Ok((
                SecretId(row.get(0)?),
                row.get::<_, String>(1)?,
                row.get::<_, bool>(2)?,
                row.get::<_, String>(3)?,
                row.get::<_, Option<Vec<u8>>>(4)?,
                row.get::<_, String>(5)?,
                Timestamp(row.get(6)?),
            ))
        })?;
        let rows = rows.collect::<rusqlite::Result<Vec<_>>>()?;
        let mut agents =
            self.conn.prepare_cached("SELECT agent_id FROM secret_agents WHERE secret_id = ?1 ORDER BY agent_id")?;
        let mut out = Vec::with_capacity(rows.len());
        for (id, name, everyone, hint, sealed, set_by, updated_at) in rows {
            let scope = if everyone {
                SecretScope::All
            } else {
                let ids = agents.query_map([id.0], |row| Ok(AgentId(row.get(0)?)))?;
                SecretScope::Agents(ids.collect::<rusqlite::Result<Vec<_>>>()?)
            };
            out.push(SavedSecret { id, name, scope, hint, sealed, set_by, updated_at });
        }
        Ok(out)
    }

    /// Write secrets in one transaction: each one new (`id: None`) or changed, its name and
    /// scope as given, and with `value`, a new value. All or none: a failure leaves the vault as
    /// it was. Returns each one's id, in order.
    pub fn save_secrets(&mut self, writes: &[SecretWrite<'_>]) -> Result<Vec<SecretId>> {
        let tx = self.conn.transaction()?;
        let now = Timestamp::now().0;
        let mut ids = Vec::with_capacity(writes.len());
        for write in writes {
            let everyone = matches!(write.scope, SecretScope::All);
            let id = match write.id {
                Some(id) => {
                    let changed = tx
                        .prepare_cached("UPDATE secrets SET name = ?2, everyone = ?3, updated_at = ?4 WHERE id = ?1")?
                        .execute(params![id.0, write.name, everyone, now])
                        .map_err(|e| taken(e, write.name))?;
                    gone_unless(changed)?;
                    id
                }
                None => {
                    // A value is sealed for the row it's in, so the row comes first.
                    tx.prepare_cached(
                        "INSERT INTO secrets (name, everyone, hint, sealed, set_by, updated_at) \
                         VALUES (?1, ?2, '', NULL, '', ?3)",
                    )?
                    .execute(params![write.name, everyone, now])
                    .map_err(|e| taken(e, write.name))?;
                    SecretId(tx.last_insert_rowid())
                }
            };
            tx.prepare_cached("DELETE FROM secret_agents WHERE secret_id = ?1")?.execute([id.0])?;
            write_agents(&tx, id, write.scope)?;
            if let Some(value) = &write.value {
                let sealed = (value.seal)(id).map_err(StoreError::Seal)?;
                tx.prepare_cached("UPDATE secrets SET hint = ?2, sealed = ?3, set_by = ?4 WHERE id = ?1")?
                    .execute(params![id.0, value.hint, sealed, value.set_by])?;
            }
            ids.push(id);
        }
        tx.commit()?;
        Ok(ids)
    }

    pub fn delete_secret(&self, secret: SecretId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM secrets WHERE id = ?1")?.execute([secret.0])?;
        Ok(())
    }
}

fn write_agents(conn: &rusqlite::Connection, secret: SecretId, scope: &SecretScope) -> Result<()> {
    if let SecretScope::Agents(agents) = scope {
        let mut insert =
            conn.prepare_cached("INSERT OR IGNORE INTO secret_agents (secret_id, agent_id) VALUES (?1, ?2)")?;
        for agent in agents {
            insert.execute(params![secret.0, agent.0]).map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchAgent(*agent),
                _ => e.into(),
            })?;
        }
    }
    Ok(())
}

fn gone_unless(changed: usize) -> Result<()> {
    if changed == 0 { Err(StoreError::Secret(SecretError::NoSuchSecret)) } else { Ok(()) }
}

fn taken(e: rusqlite::Error, name: &str) -> StoreError {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::Secret(SecretError::Taken(name.to_string())),
        _ => e.into(),
    }
}
