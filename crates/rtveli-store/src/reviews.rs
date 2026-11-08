//! Reviews of isolated agents' branches.

use rtveli_model::{AgentId, Review, Timestamp};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

impl Store {
    pub fn add_review(&self, agent: AgentId, review: &Review) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO reviews (agent_id, approved, note, by_name, commit_id, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![agent.0, review.approved, review.note, review.by, review.commit, review.at.0])?;
        Ok(())
    }

    /// The agent's latest review, whatever commit it was on.
    pub fn latest_review(&self, agent: AgentId) -> Result<Option<Review>> {
        let review = self
            .conn
            .prepare_cached(
                "SELECT approved, note, by_name, commit_id, at FROM reviews WHERE agent_id = ?1 ORDER BY id DESC LIMIT 1",
            )?
            .query_row([agent.0], |r| {
                Ok(Review {
                    approved: r.get(0)?,
                    note: r.get(1)?,
                    by: r.get(2)?,
                    commit: r.get(3)?,
                    at: Timestamp(r.get(4)?),
                })
            })
            .optional()?;
        Ok(review)
    }
}
