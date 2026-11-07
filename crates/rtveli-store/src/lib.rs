//! Rtveli's local storage: one SQLite file per workspace.
//!
//! The database is the source of truth for agents and history. Providers keep their own
//! sessions, but those are disposable: a new session is rebuilt from what is stored here.

mod migrations;

use std::path::{Path, PathBuf};

use rtveli_model::{Agent, AgentId, AgentSpec, Message, MessageBody, MessageId, Provider, Timestamp};
use rusqlite::{Connection, ErrorCode, OptionalExtension, Row, params};

pub use migrations::SCHEMA_VERSION;

#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    #[error("An agent named “{0}” already exists.")]
    NameTaken(String),
    #[error("No such agent ({0}).")]
    NoSuchAgent(AgentId),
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

    // Agents

    /// Every agent, in the order they were created.
    pub fn agents(&self) -> Result<Vec<Agent>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT id, name, instructions, provider, folder FROM agents ORDER BY id")?;
        let rows = stmt.query_map([], AgentRow::read)?;
        rows.map(|row| row?.into_agent()).collect()
    }

    pub fn agent(&self, id: AgentId) -> Result<Agent> {
        self.conn
            .prepare_cached("SELECT id, name, instructions, provider, folder FROM agents WHERE id = ?1")?
            .query_row([id.0], AgentRow::read)
            .optional()?
            .ok_or(StoreError::NoSuchAgent(id))?
            .into_agent()
    }

    pub fn create_agent(&self, spec: &AgentSpec) -> Result<Agent> {
        let now = Timestamp::now().0;
        self.conn
            .prepare_cached(
                "INSERT INTO agents (name, instructions, provider, folder, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
            )?
            .execute(params![
                spec.name,
                spec.instructions,
                provider_json(&spec.provider)?,
                folder_text(&spec.folder),
                now
            ])
            .map_err(|e| name_taken(e, &spec.name))?;
        Ok(Agent { id: AgentId(self.conn.last_insert_rowid()), spec: spec.clone() })
    }

    pub fn update_agent(&self, id: AgentId, spec: &AgentSpec) -> Result<Agent> {
        let changed = self
            .conn
            .prepare_cached(
                "UPDATE agents SET name = ?2, instructions = ?3, provider = ?4, folder = ?5, updated_at = ?6
                 WHERE id = ?1",
            )?
            .execute(params![
                id.0,
                spec.name,
                spec.instructions,
                provider_json(&spec.provider)?,
                folder_text(&spec.folder),
                Timestamp::now().0
            ])
            .map_err(|e| name_taken(e, &spec.name))?;
        if changed == 0 {
            return Err(StoreError::NoSuchAgent(id));
        }
        Ok(Agent { id, spec: spec.clone() })
    }

    /// Delete an agent and its whole history.
    pub fn delete_agent(&self, id: AgentId) -> Result<()> {
        let changed = self.conn.prepare_cached("DELETE FROM agents WHERE id = ?1")?.execute([id.0])?;
        if changed == 0 {
            return Err(StoreError::NoSuchAgent(id));
        }
        Ok(())
    }

    // Messages

    /// The agent's last `limit` messages, oldest first.
    pub fn recent_messages(&self, agent: AgentId, limit: usize) -> Result<Vec<Message>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, agent_id, created_at, body FROM
               (SELECT * FROM messages WHERE agent_id = ?1 ORDER BY id DESC LIMIT ?2)
             ORDER BY id",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![agent.0, limit], MessageRow::read)?;
        rows.map(|row| row?.into_message()).collect()
    }

    pub fn append_message(&self, agent: AgentId, body: MessageBody) -> Result<Message> {
        let at = Timestamp::now();
        self.conn
            .prepare_cached("INSERT INTO messages (agent_id, kind, body, created_at) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![agent.0, body.kind(), serde_json::to_string(&body)?, at.0])
            .map_err(|e| match e.sqlite_error_code() {
                Some(ErrorCode::ConstraintViolation) => StoreError::NoSuchAgent(agent),
                _ => e.into(),
            })?;
        Ok(Message { id: MessageId(self.conn.last_insert_rowid()), agent, at, body })
    }

    /// Rewrite the bodies of messages that changed (streamed text, tool status), in one
    /// transaction.
    pub fn update_messages<'a>(&mut self, changed: impl IntoIterator<Item = &'a Message>) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached("UPDATE messages SET kind = ?2, body = ?3 WHERE id = ?1")?;
            for message in changed {
                stmt.execute(params![message.id.0, message.body.kind(), serde_json::to_string(&message.body)?])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

/// Folders are stored as text. Paths that aren't valid UTF-8 are stored lossily; agent folders
/// are chosen in the app, so in practice they are always UTF-8.
fn folder_text(folder: &Path) -> String {
    folder.to_string_lossy().into_owned()
}

fn provider_json(provider: &Provider) -> Result<String> {
    Ok(serde_json::to_string(provider)?)
}

fn name_taken(e: rusqlite::Error, name: &str) -> StoreError {
    match e.sqlite_error_code() {
        Some(ErrorCode::ConstraintViolation) => StoreError::NameTaken(name.to_string()),
        _ => e.into(),
    }
}

/// A row read as plain columns; JSON is decoded after, so its errors stay ours, not SQLite's.
struct AgentRow {
    id: i64,
    name: String,
    instructions: String,
    provider: String,
    folder: String,
}

impl AgentRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<AgentRow> {
        Ok(AgentRow {
            id: row.get(0)?,
            name: row.get(1)?,
            instructions: row.get(2)?,
            provider: row.get(3)?,
            folder: row.get(4)?,
        })
    }

    fn into_agent(self) -> Result<Agent> {
        Ok(Agent {
            id: AgentId(self.id),
            spec: AgentSpec {
                name: self.name,
                instructions: self.instructions,
                provider: serde_json::from_str(&self.provider)?,
                folder: PathBuf::from(self.folder),
            },
        })
    }
}

struct MessageRow {
    id: i64,
    agent: i64,
    at: i64,
    body: String,
}

impl MessageRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<MessageRow> {
        Ok(MessageRow { id: row.get(0)?, agent: row.get(1)?, at: row.get(2)?, body: row.get(3)? })
    }

    fn into_message(self) -> Result<Message> {
        Ok(Message {
            id: MessageId(self.id),
            agent: AgentId(self.agent),
            at: Timestamp(self.at),
            body: serde_json::from_str(&self.body)?,
        })
    }
}

#[cfg(test)]
mod tests {
    use rtveli_model::{ToolCall, ToolStatus};

    use super::*;

    fn spec(name: &str) -> AgentSpec {
        AgentSpec {
            name: name.into(),
            instructions: "Fix bugs.".into(),
            provider: Provider::Codex,
            folder: PathBuf::from("/work/ada"),
        }
    }

    #[test]
    fn agents_are_created_listed_updated_and_deleted() {
        let store = Store::open_in_memory().unwrap();
        let ada = store.create_agent(&spec("Ada")).unwrap();
        let linus = store.create_agent(&spec("Linus")).unwrap();
        assert_eq!(store.agents().unwrap(), [ada.clone(), linus.clone()]);

        let renamed = AgentSpec { name: "Grace".into(), provider: Provider::ClaudeCode, ..ada.spec.clone() };
        store.update_agent(ada.id, &renamed).unwrap();
        assert_eq!(store.agent(ada.id).unwrap().spec, renamed);

        store.delete_agent(linus.id).unwrap();
        assert!(matches!(store.agent(linus.id), Err(StoreError::NoSuchAgent(_))));
        assert!(matches!(store.delete_agent(linus.id), Err(StoreError::NoSuchAgent(_))));
    }

    #[test]
    fn names_are_unique_ignoring_case() {
        let store = Store::open_in_memory().unwrap();
        let ada = store.create_agent(&spec("Ada")).unwrap();
        assert!(matches!(store.create_agent(&spec("ADA")), Err(StoreError::NameTaken(n)) if n == "ADA"));
        let linus = store.create_agent(&spec("Linus")).unwrap();
        assert!(matches!(store.update_agent(linus.id, &spec("ada")), Err(StoreError::NameTaken(_))));
        // Renaming to your own name (in another case) is fine.
        store.update_agent(ada.id, &spec("ada")).unwrap();
    }

    #[test]
    fn messages_keep_their_order_and_updates() {
        let mut store = Store::open_in_memory().unwrap();
        let ada = store.create_agent(&spec("Ada")).unwrap();
        for i in 0..5 {
            store.append_message(ada.id, MessageBody::User { text: format!("m{i}") }).unwrap();
        }
        let mut tool = store
            .append_message(ada.id, MessageBody::Tool(ToolCall { call_id: "t".into(), ..ToolCall::default() }))
            .unwrap();
        if let MessageBody::Tool(call) = &mut tool.body {
            call.status = ToolStatus::Completed;
        }
        store.update_messages([&tool]).unwrap();

        let recent = store.recent_messages(ada.id, 3).unwrap();
        assert_eq!(recent.iter().map(|m| m.body.kind()).collect::<Vec<_>>(), ["user", "user", "tool"]);
        assert_eq!(recent[0].body.text(), Some("m3"));
        assert_eq!(recent[2], tool);
    }

    #[test]
    fn deleting_an_agent_deletes_its_history() {
        let store = Store::open_in_memory().unwrap();
        let ada = store.create_agent(&spec("Ada")).unwrap();
        store.append_message(ada.id, MessageBody::User { text: "hi".into() }).unwrap();
        store.delete_agent(ada.id).unwrap();
        assert!(store.recent_messages(ada.id, 10).unwrap().is_empty());
        let orphan = store.append_message(ada.id, MessageBody::User { text: "late".into() });
        assert!(matches!(orphan, Err(StoreError::NoSuchAgent(_))));
    }

    #[test]
    fn data_survives_reopening_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rtveli.db");
        let ada = {
            let store = Store::open(&path).unwrap();
            let ada = store.create_agent(&spec("Ada")).unwrap();
            store.append_message(ada.id, MessageBody::Agent { text: "Fixed it.".into() }).unwrap();
            ada
        };
        let store = Store::open(&path).unwrap();
        assert_eq!(store.agents().unwrap(), std::slice::from_ref(&ada));
        assert_eq!(store.recent_messages(ada.id, 10).unwrap()[0].body.text(), Some("Fixed it."));
    }

    #[test]
    fn a_newer_schema_is_refused_not_damaged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("rtveli.db");
        Connection::open(&path).unwrap().pragma_update(None, "user_version", SCHEMA_VERSION + 1).unwrap();
        assert!(matches!(Store::open(&path), Err(StoreError::NewerSchema { .. })));
    }
}
