//! How far each reader has read each channel. The reader is a person on a server, or `None`:
//! the person at this computer (stored as 0).

use rtveli_model::{ChannelId, MessageId, PersonId, ThreadId};
use rusqlite::params;

use crate::{Result, Store};

fn reader_id(reader: Option<PersonId>) -> i64 {
    reader.map_or(0, |p| p.0)
}

impl Store {
    /// Every reader's place in every channel they have read.
    pub fn reads(&self) -> Result<Vec<(Option<PersonId>, ChannelId, MessageId)>> {
        let mut stmt = self.conn.prepare_cached("SELECT reader, channel_id, message_id FROM reads")?;
        let rows = stmt.query_map([], |row| {
            let reader: i64 = row.get(0)?;
            Ok(((reader != 0).then_some(PersonId(reader)), ChannelId(row.get(1)?), MessageId(row.get(2)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// `reader` has read `channel` up to `message`. Never moves back.
    pub fn mark_read(&self, reader: Option<PersonId>, channel: ChannelId, message: MessageId) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO reads (reader, channel_id, message_id) VALUES (?1, ?2, ?3)
                 ON CONFLICT (reader, channel_id) DO UPDATE SET message_id = MAX(message_id, excluded.message_id)",
            )?
            .execute(params![reader_id(reader), channel.0, message.0])?;
        Ok(())
    }

    /// `reader` has read everything there is, as a newcomer starts.
    pub fn mark_all_read(&self, reader: Option<PersonId>) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO reads (reader, channel_id, message_id)
                 SELECT ?1, channel_id, MAX(id) FROM messages GROUP BY channel_id",
            )?
            .execute([reader_id(reader)])?;
        self.conn
            .prepare_cached(
                "INSERT OR REPLACE INTO thread_reads (reader, thread_id, message_id)
                 SELECT ?1, thread, MAX(id) FROM messages WHERE thread IS NOT NULL GROUP BY thread",
            )?
            .execute([reader_id(reader)])?;
        Ok(())
    }

    /// Every reader's place in every thread they have read.
    pub fn thread_reads(&self) -> Result<Vec<(Option<PersonId>, ThreadId, MessageId)>> {
        let mut stmt = self.conn.prepare_cached("SELECT reader, thread_id, message_id FROM thread_reads")?;
        let rows = stmt.query_map([], |row| {
            let reader: i64 = row.get(0)?;
            Ok(((reader != 0).then_some(PersonId(reader)), ThreadId(row.get(1)?), MessageId(row.get(2)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// `reader` has read `thread` up to `message`. Never moves back.
    pub fn mark_thread_read(&self, reader: Option<PersonId>, thread: ThreadId, message: MessageId) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT INTO thread_reads (reader, thread_id, message_id) VALUES (?1, ?2, ?3)
                 ON CONFLICT (reader, thread_id) DO UPDATE SET message_id = MAX(message_id, excluded.message_id)",
            )?
            .execute(params![reader_id(reader), thread.0, message.0])?;
        Ok(())
    }
}
