//! Threads: side conversations with one agent in a chat, with the branch an isolated agent works
//! on for each and how its runs went.

use std::path::PathBuf;

use rtveli_model::{AgentId, ChannelId, ChatThread, MessageId, ThreadId, ThreadOutcome, Timestamp};
use rusqlite::{Row, params};

use crate::{Result, Store};

/// A thread as stored: what clients see, and what only the core keeps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SavedThread {
    pub thread: ChatThread,
    /// An isolated agent's worktree for the thread, and the commit its branch forked at.
    pub worktree: Option<PathBuf>,
    pub base_commit: Option<String>,
    /// Its first run ended and the chat heard so: later runs don't report again.
    pub reported: bool,
    /// How its last run ended.
    pub outcome: Option<ThreadOutcome>,
}

/// What a new thread is.
#[derive(Clone, Debug)]
pub struct NewThread<'a> {
    pub channel: ChannelId,
    pub parent: MessageId,
    pub agent: AgentId,
    pub title: &'a str,
    pub started_by: &'a rtveli_model::Author,
    pub batch: Option<u64>,
}

/// One `start_threads` call's threads, as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SavedBatch {
    pub id: u64,
    /// The agent that split its work, where.
    pub agent: AgentId,
    pub channel: ChannelId,
    /// How deep in a chain of handoffs its threads are.
    pub depth: u8,
    pub state: BatchState,
}

/// Where a batch stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BatchState {
    /// Some of its threads haven't reported yet.
    Open,
    /// All reported: the agent's turn to combine them waits.
    Combine,
    /// Combined, or stopped: nothing more comes of it.
    Closed,
}

impl BatchState {
    fn id(self) -> &'static str {
        match self {
            BatchState::Open => "open",
            BatchState::Combine => "combine",
            BatchState::Closed => "closed",
        }
    }
}

const COLUMNS: &str = "id, channel_id, parent, agent_id, title, started_by, batch, branch, worktree, base_commit, \
                       archived, reported, outcome, created_at";

impl Store {
    /// Every thread, oldest first.
    pub fn threads(&self) -> Result<Vec<SavedThread>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM threads ORDER BY id"))?;
        let rows = stmt.query_map([], ThreadRow::read)?;
        rows.map(|row| row?.into_thread()).collect()
    }

    pub fn create_thread(&self, new: &NewThread<'_>) -> Result<SavedThread> {
        let created_at = Timestamp::now();
        let batch = new.batch.map(|b| i64::try_from(b).unwrap_or(i64::MAX));
        self.conn
            .prepare_cached(
                "INSERT INTO threads (channel_id, parent, agent_id, title, started_by, batch, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?
            .execute(params![
                new.channel.0,
                new.parent.0,
                new.agent.0,
                new.title,
                serde_json::to_string(new.started_by)?,
                batch,
                created_at.0
            ])?;
        Ok(SavedThread {
            thread: ChatThread {
                id: ThreadId(self.conn.last_insert_rowid()),
                channel: new.channel,
                parent: new.parent,
                agent: new.agent,
                title: new.title.to_string(),
                started_by: new.started_by.clone(),
                batch: new.batch,
                branch: None,
                archived: false,
                created_at,
            },
            worktree: None,
            base_commit: None,
            reported: false,
            outcome: None,
        })
    }

    /// Write what changes about a thread: its title, branch, archiving, report and outcome.
    pub fn save_thread(&self, saved: &SavedThread) -> Result<()> {
        let thread = &saved.thread;
        self.conn
            .prepare_cached(
                "UPDATE threads SET title = ?2, branch = ?3, worktree = ?4, base_commit = ?5, archived = ?6,
                 reported = ?7, outcome = ?8 WHERE id = ?1",
            )?
            .execute(params![
                thread.id.0,
                thread.title,
                thread.branch,
                saved.worktree.as_ref().map(|w| w.to_string_lossy().into_owned()),
                saved.base_commit,
                thread.archived,
                saved.reported,
                saved.outcome.map(ThreadOutcome::id),
            ])?;
        Ok(())
    }

    /// Every batch, oldest first.
    pub fn thread_batches(&self) -> Result<Vec<SavedBatch>> {
        let mut stmt = self
            .conn
            .prepare_cached("SELECT id, agent_id, channel_id, depth, state FROM thread_batches ORDER BY id")?;
        let rows = stmt.query_map([], |row| {
            let state: String = row.get(4)?;
            Ok(SavedBatch {
                id: u64::try_from(row.get::<_, i64>(0)?).unwrap_or_default(),
                agent: AgentId(row.get(1)?),
                channel: ChannelId(row.get(2)?),
                depth: row.get(3)?,
                state: match state.as_str() {
                    "open" => BatchState::Open,
                    "combine" => BatchState::Combine,
                    _ => BatchState::Closed,
                },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Write a batch as it stands now.
    pub fn save_batch(&self, batch: &SavedBatch) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO thread_batches (id, agent_id, channel_id, depth, state) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT (id) DO UPDATE SET state = excluded.state",
            )?
            .execute(params![
                i64::try_from(batch.id).unwrap_or(i64::MAX),
                batch.agent.0,
                batch.channel.0,
                batch.depth,
                batch.state.id()
            ])?;
        Ok(())
    }

    /// Delete a thread, its messages and its sessions.
    pub fn delete_thread(&self, thread: ThreadId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM threads WHERE id = ?1")?.execute([thread.0])?;
        Ok(())
    }
}

struct ThreadRow {
    id: i64,
    channel: i64,
    parent: i64,
    agent: i64,
    title: String,
    started_by: String,
    batch: Option<i64>,
    branch: Option<String>,
    worktree: Option<String>,
    base_commit: Option<String>,
    archived: bool,
    reported: bool,
    outcome: Option<String>,
    created_at: i64,
}

impl ThreadRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<ThreadRow> {
        Ok(ThreadRow {
            id: row.get(0)?,
            channel: row.get(1)?,
            parent: row.get(2)?,
            agent: row.get(3)?,
            title: row.get(4)?,
            started_by: row.get(5)?,
            batch: row.get(6)?,
            branch: row.get(7)?,
            worktree: row.get(8)?,
            base_commit: row.get(9)?,
            archived: row.get(10)?,
            reported: row.get(11)?,
            outcome: row.get(12)?,
            created_at: row.get(13)?,
        })
    }

    fn into_thread(self) -> Result<SavedThread> {
        Ok(SavedThread {
            thread: ChatThread {
                id: ThreadId(self.id),
                channel: ChannelId(self.channel),
                parent: MessageId(self.parent),
                agent: AgentId(self.agent),
                title: self.title,
                started_by: serde_json::from_str(&self.started_by)?,
                batch: self.batch.and_then(|b| u64::try_from(b).ok()),
                branch: self.branch,
                archived: self.archived,
                created_at: Timestamp(self.created_at),
            },
            worktree: self.worktree.map(PathBuf::from),
            base_commit: self.base_commit,
            reported: self.reported,
            outcome: self.outcome.as_deref().and_then(ThreadOutcome::from_id),
        })
    }
}
