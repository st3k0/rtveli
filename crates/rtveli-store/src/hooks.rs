//! Webhooks that put tasks on the board.

use rtveli_model::{AgentId, ChannelId, Hook, HookId, HookSpec, Timestamp};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store};

const COLUMNS: &str = "id, name, assignee_id, channel_id, start";

impl Store {
    pub fn hooks(&self) -> Result<Vec<Hook>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM hooks ORDER BY id"))?;
        let rows = stmt.query_map([], read)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn create_hook(&self, spec: &HookSpec, token_hash: &str) -> Result<Hook> {
        self.conn
            .prepare_cached(
                "INSERT INTO hooks (name, token_hash, assignee_id, channel_id, start, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                spec.name,
                token_hash,
                spec.assignee.map(|a| a.0),
                spec.channel.map(|c| c.0),
                spec.start,
                Timestamp::now().0
            ])?;
        Ok(Hook { id: HookId(self.conn.last_insert_rowid()), spec: spec.clone() })
    }

    /// The hook reached at the address whose token hashes to `token_hash`.
    pub fn hook_by_token(&self, token_hash: &str) -> Result<Option<Hook>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM hooks WHERE token_hash = ?1"))?;
        Ok(stmt.query_row([token_hash], read).optional()?)
    }

    pub fn delete_hook(&self, hook: HookId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM hooks WHERE id = ?1")?.execute([hook.0])?;
        Ok(())
    }
}

fn read(row: &Row<'_>) -> rusqlite::Result<Hook> {
    Ok(Hook {
        id: HookId(row.get(0)?),
        spec: HookSpec {
            name: row.get(1)?,
            assignee: row.get::<_, Option<i64>>(2)?.map(AgentId),
            channel: row.get::<_, Option<i64>>(3)?.map(ChannelId),
            start: row.get(4)?,
        },
    })
}
