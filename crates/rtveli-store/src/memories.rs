//! What agents remember: an agent's notes, or the team's.

use rtveli_model::{AgentId, Memory, MemoryId, Timestamp};
use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// Every note, oldest first.
    pub fn memories(&self) -> Result<Vec<Memory>> {
        let mut stmt = self.conn.prepare_cached("SELECT id, agent_id, text, created_at FROM memories ORDER BY id")?;
        let rows = stmt.query_map([], |row| {
            Ok(Memory {
                id: MemoryId(row.get(0)?),
                agent: row.get::<_, Option<i64>>(1)?.map(AgentId),
                text: row.get(2)?,
                at: Timestamp(row.get(3)?),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn add_memory(&self, agent: Option<AgentId>, text: &str) -> Result<Memory> {
        let at = Timestamp::now();
        self.conn
            .prepare_cached("INSERT INTO memories (agent_id, text, created_at) VALUES (?1, ?2, ?3)")?
            .execute(params![agent.map(|a| a.0), text, at.0])?;
        Ok(Memory { id: MemoryId(self.conn.last_insert_rowid()), agent, text: text.to_string(), at })
    }

    pub fn forget(&self, memory: MemoryId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM memories WHERE id = ?1")?.execute([memory.0])?;
        Ok(())
    }
}
