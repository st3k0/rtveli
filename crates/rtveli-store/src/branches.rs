//! Isolated agents' branches: where each forked, and the worktree it works in.

use std::path::PathBuf;

use rtveli_model::{AgentId, Branch, Timestamp};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

impl Store {
    pub fn branch(&self, agent: AgentId) -> Result<Option<Branch>> {
        let row = self
            .conn
            .prepare_cached(
                "SELECT repo, branch, base_branch, base_commit, worktree FROM branches WHERE agent_id = ?1",
            )?
            .query_row([agent.0], |row| {
                Ok(Branch {
                    agent,
                    repo: PathBuf::from(row.get::<_, String>(0)?),
                    name: row.get(1)?,
                    base_branch: row.get(2)?,
                    base_commit: row.get(3)?,
                    worktree: PathBuf::from(row.get::<_, String>(4)?),
                })
            })
            .optional()?;
        Ok(row)
    }

    /// Record an agent's branch, replacing the one it had.
    pub fn save_branch(&self, branch: &Branch) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO branches
                 (agent_id, repo, branch, base_branch, base_commit, worktree, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                branch.agent.0,
                branch.repo.to_string_lossy(),
                branch.name,
                branch.base_branch,
                branch.base_commit,
                branch.worktree.to_string_lossy(),
                Timestamp::now().0
            ])?;
        Ok(())
    }

    pub fn forget_branch(&self, agent: AgentId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM branches WHERE agent_id = ?1")?.execute([agent.0])?;
        Ok(())
    }
}
