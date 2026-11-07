//! Standing answers to agents' permission questions.

use rtveli_model::{AgentId, PermissionRule, RuleId, Timestamp};
use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// Every rule, oldest first.
    pub fn rules(&self) -> Result<Vec<PermissionRule>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT id, agent_id, pattern, allow FROM permission_rules ORDER BY id")?;
        let rows = stmt.query_map([], |row| {
            Ok(PermissionRule {
                id: RuleId(row.get(0)?),
                agent: row.get::<_, Option<i64>>(1)?.map(AgentId),
                pattern: row.get(2)?,
                allow: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// Add a rule; one with the same agent and pattern is replaced.
    pub fn add_rule(&self, agent: Option<AgentId>, pattern: &str, allow: bool) -> Result<PermissionRule> {
        self.conn
            .prepare_cached("DELETE FROM permission_rules WHERE agent_id IS ?1 AND pattern = ?2")?
            .execute(params![agent.map(|a| a.0), pattern])?;
        self.conn
            .prepare_cached(
                "INSERT INTO permission_rules (agent_id, pattern, allow, created_at) VALUES (?1, ?2, ?3, ?4)",
            )?
            .execute(params![agent.map(|a| a.0), pattern, allow, Timestamp::now().0])?;
        Ok(PermissionRule { id: RuleId(self.conn.last_insert_rowid()), agent, pattern: pattern.to_string(), allow })
    }

    pub fn remove_rule(&self, rule: RuleId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM permission_rules WHERE id = ?1")?.execute([rule.0])?;
        Ok(())
    }
}
