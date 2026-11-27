//! Each agent's session in each channel, to pick it up again after a restart.

use rtveli_model::{AccountId, AgentId, ChannelId, MessageId, ThreadId};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

/// An agent's last session in a channel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedSession {
    /// The provider kind it ran on (`ProviderKind::id`).
    pub provider: String,
    pub session_id: String,
    /// The last channel message the agent was shown.
    pub seen: Option<MessageId>,
    /// Notes the agent wrote before Rtveli started it afresh to keep its context short, for its
    /// next session's first prompt. Such a session has no id: it isn't picked up again.
    pub notes: Option<String>,
    /// The account it ran on; `None`: the computer's own sign-in. A session lives in its
    /// account's settings, so it's picked up only on the same one.
    pub account: Option<AccountId>,
}

impl Store {
    pub fn saved_session(&self, agent: AgentId, channel: ChannelId) -> Result<Option<SavedSession>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT provider, session_id, seen, notes, account FROM sessions WHERE agent_id = ?1 AND channel_id = ?2",
        )?;
        let found = stmt
            .query_row(params![agent.0, channel.0], |row| {
                Ok(SavedSession {
                    provider: row.get(0)?,
                    session_id: row.get(1)?,
                    seen: row.get::<_, Option<i64>>(2)?.map(MessageId),
                    notes: row.get(3)?,
                    account: row.get::<_, Option<i64>>(4)?.map(AccountId),
                })
            })
            .optional()?;
        Ok(found)
    }

    pub fn save_session(&self, agent: AgentId, channel: ChannelId, session: &SavedSession) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO sessions (agent_id, channel_id, provider, session_id, seen, notes, account)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                agent.0,
                channel.0,
                session.provider,
                session.session_id,
                session.seen.map(|m| m.0),
                session.notes,
                session.account.map(|a| a.0)
            ])?;
        Ok(())
    }

    /// The agent has now been shown the channel up to `seen`.
    pub fn session_seen(&self, agent: AgentId, channel: ChannelId, seen: Option<MessageId>) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE sessions SET seen = ?3 WHERE agent_id = ?1 AND channel_id = ?2")?
            .execute(params![agent.0, channel.0, seen.map(|m| m.0)])?;
        Ok(())
    }

    /// The agent's last session in a thread.
    pub fn saved_thread_session(&self, agent: AgentId, thread: ThreadId) -> Result<Option<SavedSession>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT provider, session_id, seen, notes, account FROM thread_sessions WHERE agent_id = ?1 AND thread_id = ?2",
        )?;
        let found = stmt
            .query_row(params![agent.0, thread.0], |row| {
                Ok(SavedSession {
                    provider: row.get(0)?,
                    session_id: row.get(1)?,
                    seen: row.get::<_, Option<i64>>(2)?.map(MessageId),
                    notes: row.get(3)?,
                    account: row.get::<_, Option<i64>>(4)?.map(AccountId),
                })
            })
            .optional()?;
        Ok(found)
    }

    pub fn save_thread_session(&self, agent: AgentId, thread: ThreadId, session: &SavedSession) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO thread_sessions (agent_id, thread_id, provider, session_id, seen, notes, account)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                agent.0,
                thread.0,
                session.provider,
                session.session_id,
                session.seen.map(|m| m.0),
                session.notes,
                session.account.map(|a| a.0)
            ])?;
        Ok(())
    }

    /// The agent has now been shown the thread up to `seen`.
    pub fn thread_session_seen(&self, agent: AgentId, thread: ThreadId, seen: Option<MessageId>) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE thread_sessions SET seen = ?3 WHERE agent_id = ?1 AND thread_id = ?2")?
            .execute(params![agent.0, thread.0, seen.map(|m| m.0)])?;
        Ok(())
    }

    /// The agent's next session in the channel has had its notes: they go.
    pub fn clear_session_notes(&self, agent: AgentId, channel: ChannelId) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE sessions SET notes = NULL WHERE agent_id = ?1 AND channel_id = ?2")?
            .execute(params![agent.0, channel.0])?;
        Ok(())
    }

    /// The agent's next session in the thread has had its notes: they go.
    pub fn clear_thread_session_notes(&self, agent: AgentId, thread: ThreadId) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE thread_sessions SET notes = NULL WHERE agent_id = ?1 AND thread_id = ?2")?
            .execute(params![agent.0, thread.0])?;
        Ok(())
    }

    /// The agent starts afresh everywhere (its instructions or folder changed).
    pub fn forget_sessions(&self, agent: AgentId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM sessions WHERE agent_id = ?1")?.execute([agent.0])?;
        self.conn.prepare_cached("DELETE FROM thread_sessions WHERE agent_id = ?1")?.execute([agent.0])?;
        Ok(())
    }
}
