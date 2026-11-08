//! The task board.

use rtveli_model::{AgentId, ChannelId, MessageId, Task, TaskId, TaskSpec, TaskStatus, Timestamp};
use rusqlite::{Row, params};

use crate::{Result, Store};

const COLUMNS: &str =
    "id, title, notes, assignee_id, channel_id, source, status, message_id, created_at, updated_at, asked_in";

impl Store {
    /// Every task, oldest first.
    pub fn tasks(&self) -> Result<Vec<Task>> {
        let mut stmt = self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM tasks ORDER BY id"))?;
        let rows = stmt.query_map([], read)?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn create_task(&self, spec: &TaskSpec) -> Result<Task> {
        let now = Timestamp::now();
        self.conn
            .prepare_cached(
                "INSERT INTO tasks (title, notes, assignee_id, channel_id, source, status, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 'todo', ?6, ?6)",
            )?
            .execute(params![
                spec.title,
                spec.notes,
                spec.assignee.map(|a| a.0),
                spec.channel.map(|c| c.0),
                spec.source,
                now.0
            ])?;
        let id = TaskId(self.conn.last_insert_rowid());
        Ok(Task {
            id,
            spec: spec.clone(),
            status: TaskStatus::Todo,
            message: None,
            asked_in: None,
            created_at: now,
            updated_at: now,
        })
    }

    /// Keep the task as it is now.
    pub fn save_task(&self, task: &Task) -> Result<()> {
        self.conn
            .prepare_cached(
                "UPDATE tasks SET title = ?2, notes = ?3, assignee_id = ?4, channel_id = ?5, source = ?6, status = ?7,
                 message_id = ?8, updated_at = ?9, asked_in = ?10 WHERE id = ?1",
            )?
            .execute(params![
                task.id.0,
                task.spec.title,
                task.spec.notes,
                task.spec.assignee.map(|a| a.0),
                task.spec.channel.map(|c| c.0),
                task.spec.source,
                task.status.as_str(),
                task.message.map(|m| m.0),
                task.updated_at.0,
                task.asked_in.map(|m| m.0)
            ])?;
        Ok(())
    }

    pub fn delete_task(&self, task: TaskId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM tasks WHERE id = ?1")?.execute([task.0])?;
        Ok(())
    }
}

fn read(row: &Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: TaskId(row.get(0)?),
        spec: TaskSpec {
            title: row.get(1)?,
            notes: row.get(2)?,
            assignee: row.get::<_, Option<i64>>(3)?.map(AgentId),
            channel: row.get::<_, Option<i64>>(4)?.map(ChannelId),
            source: row.get(5)?,
        },
        status: TaskStatus::parse(&row.get::<_, String>(6)?).unwrap_or_default(),
        message: row.get::<_, Option<i64>>(7)?.map(MessageId),
        created_at: Timestamp(row.get(8)?),
        updated_at: Timestamp(row.get(9)?),
        asked_in: row.get::<_, Option<i64>>(10)?.map(MessageId),
    })
}
