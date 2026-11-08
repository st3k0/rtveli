use rtveli_model::{Author, ChannelId, Message, MessageBody, MessageId, Timestamp};
use rusqlite::{Row, params};

use crate::{Result, Store, StoreError};

const COLUMNS: &str = "id, channel_id, author, created_at, body, spent";

impl Store {
    /// The channel's last `limit` messages, oldest first.
    pub fn recent_messages(&self, channel: ChannelId, limit: usize) -> Result<Vec<Message>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM (SELECT * FROM messages WHERE channel_id = ?1 ORDER BY id DESC LIMIT ?2) ORDER BY id"
        ))?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![channel.0, limit], MessageRow::read)?;
        rows.map(|row| row?.into_message()).collect()
    }

    /// Up to `limit` of the channel's messages from before `before`, oldest first: a page further
    /// back than what's shown.
    pub fn messages_before(&self, channel: ChannelId, before: MessageId, limit: usize) -> Result<Vec<Message>> {
        let mut stmt = self.conn.prepare_cached(&format!(
            "SELECT {COLUMNS} FROM (SELECT * FROM messages WHERE channel_id = ?1 AND id < ?2 ORDER BY id DESC LIMIT ?3) ORDER BY id"
        ))?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![channel.0, before.0, limit], MessageRow::read)?;
        rows.map(|row| row?.into_message()).collect()
    }

    /// One of the channel's messages, if it's there.
    pub fn message(&self, channel: ChannelId, id: MessageId) -> Result<Option<Message>> {
        let mut stmt =
            self.conn.prepare_cached(&format!("SELECT {COLUMNS} FROM messages WHERE channel_id = ?1 AND id = ?2"))?;
        let mut rows = stmt.query_map(params![channel.0, id.0], MessageRow::read)?;
        rows.next().transpose()?.map(MessageRow::into_message).transpose()
    }

    /// How many of the channel's messages are from `from` on and before `before`.
    pub fn count_messages_between(&self, channel: ChannelId, from: MessageId, before: MessageId) -> Result<usize> {
        let count: i64 = self.conn.query_row(
            "SELECT COUNT(*) FROM messages WHERE channel_id = ?1 AND id >= ?2 AND id < ?3",
            params![channel.0, from.0, before.0],
            |row| row.get(0),
        )?;
        Ok(usize::try_from(count).unwrap_or(0))
    }

    pub fn append_message(&self, channel: ChannelId, author: Author, body: MessageBody) -> Result<Message> {
        let at = Timestamp::now();
        self.conn
            .prepare_cached(
                "INSERT INTO messages (channel_id, author, author_agent, kind, body, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?
            .execute(params![
                channel.0,
                serde_json::to_string(&author)?,
                author.agent().map(|a| a.0),
                body.kind(),
                serde_json::to_string(&body)?,
                at.0
            ])
            .map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::NoSuchChannel(channel),
                _ => e.into(),
            })?;
        Ok(Message { id: MessageId(self.conn.last_insert_rowid()), channel, author, at, body, spent: None })
    }

    /// Rewrite the bodies of messages that changed (streamed text, tool status), in one
    /// transaction.
    pub fn update_messages<'a>(&mut self, changed: impl IntoIterator<Item = &'a Message>) -> Result<()> {
        let tx = self.conn.transaction()?;
        {
            let mut stmt = tx.prepare_cached("UPDATE messages SET kind = ?2, body = ?3, spent = ?4 WHERE id = ?1")?;
            for message in changed {
                let spent = message.spent.as_ref().map(serde_json::to_string).transpose()?;
                stmt.execute(params![message.id.0, message.body.kind(), serde_json::to_string(&message.body)?, spent])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

struct MessageRow {
    id: i64,
    channel: i64,
    author: String,
    at: i64,
    body: String,
    spent: Option<String>,
}

impl MessageRow {
    fn read(row: &Row<'_>) -> rusqlite::Result<MessageRow> {
        Ok(MessageRow {
            id: row.get(0)?,
            channel: row.get(1)?,
            author: row.get(2)?,
            at: row.get(3)?,
            body: row.get(4)?,
            spent: row.get(5)?,
        })
    }

    fn into_message(self) -> Result<Message> {
        Ok(Message {
            id: MessageId(self.id),
            channel: ChannelId(self.channel),
            author: serde_json::from_str(&self.author)?,
            at: Timestamp(self.at),
            body: serde_json::from_str(&self.body)?,
            spent: self.spent.as_deref().map(serde_json::from_str).transpose()?,
        })
    }
}
