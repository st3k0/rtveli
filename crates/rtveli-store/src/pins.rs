//! The chats each reader pinned, in the order they pinned them. The reader is a person on a
//! server, or `None`: the person at this computer (stored as 0, as in `reads`).

use rtveli_model::{ChannelId, PersonId};
use rusqlite::params;

use crate::{Result, Store};

fn reader_id(reader: Option<PersonId>) -> i64 {
    reader.map_or(0, |p| p.0)
}

impl Store {
    /// Every reader's pins, each reader's in the order they were pinned.
    pub fn pins(&self) -> Result<Vec<(Option<PersonId>, ChannelId)>> {
        let mut stmt = self.conn.prepare_cached("SELECT reader, channel_id FROM pins ORDER BY reader, position")?;
        let rows = stmt.query_map([], |row| {
            let reader: i64 = row.get(0)?;
            Ok(((reader != 0).then_some(PersonId(reader)), ChannelId(row.get(1)?)))
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    /// `reader` pins `channel`, after their other pins. Pinning it again changes nothing.
    pub fn pin(&self, reader: Option<PersonId>, channel: ChannelId) -> Result<()> {
        self.conn
            .prepare_cached(
                "INSERT OR IGNORE INTO pins (reader, channel_id, position)
                 SELECT ?1, ?2, COALESCE(MAX(position) + 1, 0) FROM pins WHERE reader = ?1",
            )?
            .execute(params![reader_id(reader), channel.0])?;
        Ok(())
    }

    /// `reader` unpins `channel`, if they had pinned it.
    pub fn unpin(&self, reader: Option<PersonId>, channel: ChannelId) -> Result<()> {
        self.conn
            .prepare_cached("DELETE FROM pins WHERE reader = ?1 AND channel_id = ?2")?
            .execute(params![reader_id(reader), channel.0])?;
        Ok(())
    }
}
