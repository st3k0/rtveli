//! Rtveli's local storage: one SQLite file per workspace.
//!
//! The database is the source of truth for agents, channels and history. Providers keep their
//! own sessions, but those are disposable: a new session is rebuilt from what is stored here.

mod accounts;
mod activity;
mod agents;
mod attachments;
mod branches;
mod channels;
mod hooks;
mod memories;
mod messages;
mod migrations;
mod people;
mod pins;
mod pulls;
mod reads;
mod reviews;
mod rules;
mod search;
mod secrets;
pub use secrets::{NewValue, SavedSecret, SecretWrite};
mod sessions;
pub use sessions::SavedSession;
mod skills;
mod spend;
pub use spend::UsageRecord;
mod tasks;
mod threads;
pub use threads::{BatchState, NewThread, SavedBatch, SavedThread};
mod triggers;
pub use triggers::WatchMark;
mod workflows;

use std::path::Path;

use rtveli_model::{AgentId, ChannelId};
use rusqlite::{Connection, ErrorCode};

pub use migrations::SCHEMA_VERSION;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("An agent named “{0}” already exists.")]
    NameTaken(String),
    #[error("A channel named “{0}” already exists.")]
    ChannelNameTaken(String),
    #[error("No such agent ({0}).")]
    NoSuchAgent(AgentId),
    #[error("No such channel ({0}).")]
    NoSuchChannel(ChannelId),
    #[error("Someone called “{0}” is already here.")]
    PersonNameTaken(String),
    #[error("No such person ({0}).")]
    NoSuchPerson(rtveli_model::PersonId),
    #[error("No such workflow ({0}).")]
    NoSuchWorkflow(rtveli_model::WorkflowId),
    #[error(transparent)]
    Skill(#[from] rtveli_model::SkillError),
    #[error(transparent)]
    Secret(#[from] rtveli_model::SecretError),
    #[error(transparent)]
    Account(#[from] rtveli_model::AccountError),
    #[error("Could not keep the secret: {0}")]
    Seal(String),
    #[error("A direct channel belongs to its agent and changes with it.")]
    DirectChannel,
    #[error("This data was written by a newer Rtveli (schema {found}; this build reads up to {supported}).")]
    NewerSchema { found: i64, supported: i64 },
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("stored data is unreadable: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = StoreError> = std::result::Result<T, E>;

pub struct Store {
    conn: Connection,
}

impl Store {
    /// Open (or create) the database at `path` and bring its schema up to date.
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        Store::init(conn)
    }

    /// Write a consistent copy of the database to `path`, which mustn't exist yet, while it's open.
    /// Secrets' sealed values are left out of the copy, wiped rather than just unlinked: backups
    /// don't carry secrets.
    pub fn backup_to(&self, path: &Path) -> Result<()> {
        self.conn.execute("VACUUM INTO ?1", [path.to_string_lossy()])?;
        let copy = Connection::open(path)?;
        copy.pragma_update(None, "secure_delete", true)?;
        copy.execute("UPDATE secrets SET sealed = NULL", [])?;
        copy.close().map_err(|(_, e)| e)?;
        Ok(())
    }

    /// A throwaway database, for tests and previews.
    pub fn open_in_memory() -> Result<Store> {
        Store::init(Connection::open_in_memory()?)
    }

    fn init(mut conn: Connection) -> Result<Store> {
        conn.pragma_update(None, "foreign_keys", true)?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        migrations::migrate(&mut conn)?;
        Ok(Store { conn })
    }
}

/// A unique-constraint failure as `taken`; anything else as a database error.
fn unique_or(e: rusqlite::Error, taken: impl FnOnce() -> StoreError) -> StoreError {
    match e.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => taken(),
        _ => e.into(),
    }
}

#[cfg(test)]
mod tests;
