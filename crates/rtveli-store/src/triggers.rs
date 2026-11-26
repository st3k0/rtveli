//! What starts workflows besides schedules: a webhook trigger's secret address, how far a GitHub
//! trigger has seen, and each workflow's latest deliveries.

use rtveli_model::{DELIVERIES_KEPT, Delivery, Timestamp, WorkflowId};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// How far a GitHub trigger has watched: items opened before `since` start nothing, nor do
/// those numbered up to `seen_up_to`, which it has seen. `paused_at`: since when its workflow
/// has been paused, if it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WatchMark {
    pub since: Timestamp,
    pub seen_up_to: Option<u64>,
    pub paused_at: Option<Timestamp>,
}

impl Store {
    /// Give the workflow's webhook the address whose token hashes to `token_hash`; an address it
    /// had stops working.
    pub fn set_workflow_hook(&self, workflow: WorkflowId, token_hash: &str) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO workflow_hooks (workflow_id, token_hash, created_at) VALUES (?1, ?2, ?3)
                 ON CONFLICT (workflow_id) DO UPDATE SET token_hash = excluded.token_hash, created_at = excluded.created_at",
            )?
            .execute(params![workflow.0, token_hash, Timestamp::now().0])?;
        Ok(())
    }

    /// The workflow's webhook address stops working.
    pub fn delete_workflow_hook(&self, workflow: WorkflowId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM workflow_hooks WHERE workflow_id = ?1")?.execute([workflow.0])?;
        Ok(())
    }

    /// The workflow whose webhook is reached with the token hashing to `token_hash`.
    pub fn workflow_by_hook(&self, token_hash: &str) -> Result<Option<WorkflowId>> {
        Ok(self
            .conn
            .prepare_cached("SELECT workflow_id FROM workflow_hooks WHERE token_hash = ?1")?
            .query_row([token_hash], |r| r.get(0).map(WorkflowId))
            .optional()?)
    }

    /// Whether the workflow has a webhook address.
    pub fn has_workflow_hook(&self, workflow: WorkflowId) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM workflow_hooks WHERE workflow_id = ?1")?
            .query_row([workflow.0], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// How far the workflow's GitHub trigger has watched.
    pub fn watch(&self, workflow: WorkflowId) -> Result<Option<WatchMark>> {
        Ok(self
            .conn
            .prepare_cached("SELECT since, seen_up_to, paused_at FROM workflow_watches WHERE workflow_id = ?1")?
            .query_row([workflow.0], |r| {
                let seen: Option<i64> = r.get(1)?;
                Ok(WatchMark {
                    since: Timestamp(r.get(0)?),
                    seen_up_to: seen.and_then(|n| u64::try_from(n).ok()),
                    paused_at: r.get::<_, Option<i64>>(2)?.map(Timestamp),
                })
            })
            .optional()?)
    }

    pub fn set_watch(&self, workflow: WorkflowId, mark: &WatchMark) -> Result<()> {
        let seen = mark.seen_up_to.map(|n| i64::try_from(n).unwrap_or(i64::MAX));
        self.conn
            .prepare_cached(
                "INSERT INTO workflow_watches (workflow_id, since, seen_up_to, paused_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (workflow_id) DO UPDATE SET
                     since = excluded.since, seen_up_to = excluded.seen_up_to, paused_at = excluded.paused_at",
            )?
            .execute(params![workflow.0, mark.since.0, seen, mark.paused_at.map(|t| t.0)])?;
        Ok(())
    }

    pub fn delete_watch(&self, workflow: WorkflowId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM workflow_watches WHERE workflow_id = ?1")?.execute([workflow.0])?;
        Ok(())
    }

    /// Keep a delivery, and only the workflow's latest [`DELIVERIES_KEPT`].
    pub fn add_delivery(&mut self, workflow: WorkflowId, delivery: &Delivery) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.prepare_cached("INSERT INTO workflow_deliveries (workflow_id, delivery) VALUES (?1, ?2)")?
            .execute(params![workflow.0, serde_json::to_string(delivery)?])?;
        tx.prepare_cached(
            "DELETE FROM workflow_deliveries WHERE workflow_id = ?1 AND id NOT IN
                 (SELECT id FROM workflow_deliveries WHERE workflow_id = ?1 ORDER BY id DESC LIMIT ?2)",
        )?
        .execute(params![workflow.0, DELIVERIES_KEPT as i64])?;
        tx.commit()?;
        Ok(())
    }

    /// Forget the workflow's deliveries: its trigger changed, and they were for the old one.
    pub fn clear_deliveries(&self, workflow: WorkflowId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM workflow_deliveries WHERE workflow_id = ?1")?.execute([workflow.0])?;
        Ok(())
    }

    /// The workflow's latest deliveries, newest first. One that can't be read (from a newer
    /// build) is left out.
    pub fn deliveries(&self, workflow: WorkflowId) -> Result<Vec<Delivery>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT delivery FROM workflow_deliveries WHERE workflow_id = ?1 ORDER BY id DESC")?;
        let rows = stmt.query_map([workflow.0], |r| r.get::<_, String>(0))?;
        let mut deliveries = Vec::new();
        for row in rows {
            match serde_json::from_str(&row?) {
                Ok(delivery) => deliveries.push(delivery),
                Err(e) => tracing::warn!(workflow = %workflow, error = %e, "couldn't read a workflow's delivery"),
            }
        }
        Ok(deliveries)
    }
}
