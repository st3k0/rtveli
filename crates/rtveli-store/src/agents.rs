use std::path::{Path, PathBuf};

use rtveli_model::{Access, Agent, AgentId, AgentSpec, AskedBy, Provider, Timestamp};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, StoreError, unique_or};

const COLUMNS: &str = "id, name, instructions, provider, folder, fallback, look, effort, isolated, mcp_servers, needs_review, plan_first, browser, browse, threads_at_once, compact_at, access, asked_by";

impl Store {
    /// Every agent, in the order they were created.
    pub fn agents(&self) -> Result<Vec<Agent>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM agents ORDER BY id"))?;
        let rows = stmt.query_map([], AgentRow::read)?;
        rows.map(|row| row?.into_agent()).collect()
    }

    pub fn agent(&self, id: AgentId) -> Result<Agent> {
        self.conn
            .prepare_cached(&format!("SELECT {COLUMNS} FROM agents WHERE id = ?1"))?
            .query_row([id.0], AgentRow::read)
            .optional()?
            .ok_or(StoreError::NoSuchAgent(id))?
            .into_agent()
    }

    /// Create an agent and its direct channel.
    pub fn create_agent(&mut self, spec: &AgentSpec) -> Result<Agent> {
        let now = Timestamp::now().0;
        let tx = self.conn.transaction()?;
        tx.prepare_cached(
            "INSERT INTO agents
             (name, instructions, provider, folder, fallback, look, effort, isolated, mcp_servers, needs_review,
              plan_first, browser, browse, threads_at_once, compact_at, access, asked_by, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18)",
        )?
        .execute(params![
            spec.name,
            spec.instructions,
            provider_json(&spec.provider)?,
            folder_text(&spec.folder),
            fallback_json(spec.fallback.as_ref())?,
            optional_json(spec.look.as_ref())?,
            optional_json(spec.effort.as_ref())?,
            spec.isolated,
            mcp_json(&spec.mcp_servers)?,
            spec.needs_review,
            spec.plan_first,
            spec.browser,
            spec.browse,
            spec.threads_at_once,
            spec.compact_at,
            spec.access.id(),
            spec.asked_by.id(),
            now
        ])
        .map_err(|e| unique_or(e, || StoreError::NameTaken(spec.name.clone())))?;
        let id = tx.last_insert_rowid();
        tx.prepare_cached(
            "INSERT INTO channels (kind, name, agent_id, created_at, updated_at) VALUES ('direct', ?1, ?2, ?3, ?3)",
        )?
        .execute(params![spec.name, id, now])?;
        let channel = tx.last_insert_rowid();
        tx.prepare_cached("INSERT INTO channel_members (channel_id, agent_id, position) VALUES (?1, ?2, 0)")?
            .execute(params![channel, id])?;
        tx.commit()?;
        Ok(Agent { id: AgentId(id), spec: spec.clone() })
    }

    /// Change an agent; its direct channel takes the new name.
    pub fn update_agent(&mut self, id: AgentId, spec: &AgentSpec) -> Result<Agent> {
        let now = Timestamp::now().0;
        let tx = self.conn.transaction()?;
        let changed = tx
            .prepare_cached(
                "UPDATE agents SET name = ?2, instructions = ?3, provider = ?4, folder = ?5, fallback = ?6,
                 look = ?7, effort = ?8, isolated = ?9, mcp_servers = ?10, needs_review = ?11, plan_first = ?12,
                 browser = ?13, browse = ?14, threads_at_once = ?15, compact_at = ?16, access = ?17,
                 asked_by = ?18, updated_at = ?19
                 WHERE id = ?1",
            )?
            .execute(params![
                id.0,
                spec.name,
                spec.instructions,
                provider_json(&spec.provider)?,
                folder_text(&spec.folder),
                fallback_json(spec.fallback.as_ref())?,
                optional_json(spec.look.as_ref())?,
                optional_json(spec.effort.as_ref())?,
                spec.isolated,
                mcp_json(&spec.mcp_servers)?,
                spec.needs_review,
                spec.plan_first,
                spec.browser,
                spec.browse,
                spec.threads_at_once,
                spec.compact_at,
                spec.access.id(),
                spec.asked_by.id(),
                now
            ])
            .map_err(|e| unique_or(e, || StoreError::NameTaken(spec.name.clone())))?;
        if changed == 0 {
            return Err(StoreError::NoSuchAgent(id));
        }
        tx.prepare_cached("UPDATE channels SET name = ?2, updated_at = ?3 WHERE agent_id = ?1")?
            .execute(params![id.0, spec.name, now])?;
        tx.commit()?;
        Ok(Agent { id, spec: spec.clone() })
    }

    /// Delete an agent, its direct channel and that channel's history. What it said in group
    /// channels stays, under its name.
    pub fn delete_agent(&self, id: AgentId) -> Result<()> {
        let changed = self.conn.prepare_cached("DELETE FROM agents WHERE id = ?1")?.execute([id.0])?;
        if changed == 0 {
            return Err(StoreError::NoSuchAgent(id));
        }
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

fn fallback_json(fallback: Option<&Provider>) -> Result<Option<String>> {
    fallback.map(provider_json).transpose()
}

fn optional_json<T: serde::Serialize>(value: Option<&T>) -> Result<Option<String>> {
    Ok(value.map(serde_json::to_string).transpose()?)
}

/// A row read as plain columns; JSON is decoded after, so its errors stay ours, not SQLite's.
struct AgentRow {
    id: i64,
    name: String,
    instructions: String,
    provider: String,
    folder: String,
    fallback: Option<String>,
    look: Option<String>,
    effort: Option<String>,
    isolated: bool,
    mcp_servers: Option<String>,
    needs_review: bool,
    plan_first: bool,
    browser: bool,
    browse: bool,
    threads_at_once: u8,
    compact_at: Option<u8>,
    access: String,
    asked_by: String,
}

/// An agent's MCP servers as stored: `None` for none.
fn mcp_json(servers: &[rtveli_model::McpServerSpec]) -> Result<Option<String>> {
    Ok(if servers.is_empty() { None } else { Some(serde_json::to_string(servers)?) })
}

impl AgentRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<AgentRow> {
        Ok(AgentRow {
            id: row.get(0)?,
            name: row.get(1)?,
            instructions: row.get(2)?,
            provider: row.get(3)?,
            folder: row.get(4)?,
            fallback: row.get(5)?,
            look: row.get(6)?,
            effort: row.get(7)?,
            isolated: row.get(8)?,
            mcp_servers: row.get(9)?,
            needs_review: row.get(10)?,
            plan_first: row.get(11)?,
            browser: row.get(12)?,
            browse: row.get(13)?,
            threads_at_once: row.get(14)?,
            compact_at: row.get(15)?,
            access: row.get(16)?,
            asked_by: row.get(17)?,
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
                fallback: self.fallback.map(|f| serde_json::from_str(&f)).transpose()?,
                look: self.look.map(|l| serde_json::from_str(&l)).transpose()?,
                effort: self.effort.map(|e| serde_json::from_str(&e)).transpose()?,
                isolated: self.isolated,
                mcp_servers: self.mcp_servers.map(|m| serde_json::from_str(&m)).transpose()?.unwrap_or_default(),
                needs_review: self.needs_review,
                plan_first: self.plan_first,
                browser: self.browser,
                browse: self.browse,
                threads_at_once: self.threads_at_once,
                compact_at: self.compact_at,
                // A value from a later version reads as the careful choice: ask first, owners only.
                access: Access::parse(&self.access).unwrap_or_default(),
                asked_by: AskedBy::parse(&self.asked_by).unwrap_or(AskedBy::Owners),
            },
        })
    }
}
