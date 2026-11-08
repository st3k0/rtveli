//! Pull requests Rtveli opened for agents' branches, one per agent (the latest), followed until
//! merged or closed.

use rtveli_model::{AgentId, PullRequest};
use rusqlite::params;

use crate::{Result, Store};

impl Store {
    pub fn pull_requests(&self) -> Result<Vec<PullRequest>> {
        let mut stmt = self.conn.prepare_cached("SELECT data FROM pull_requests ORDER BY agent_id")?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(serde_json::from_str(&row?)?);
        }
        Ok(out)
    }

    /// Keep it: the agent's earlier one, if any, is replaced.
    pub fn save_pull_request(&self, pull: &PullRequest) -> Result<()> {
        self.conn
            .prepare_cached("INSERT OR REPLACE INTO pull_requests (agent_id, data) VALUES (?1, ?2)")?
            .execute(params![pull.agent.0, serde_json::to_string(pull)?])?;
        Ok(())
    }

    pub fn remove_pull_request(&self, agent: AgentId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM pull_requests WHERE agent_id = ?1")?.execute([agent.0])?;
        Ok(())
    }
}
