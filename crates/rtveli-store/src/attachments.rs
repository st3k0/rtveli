//! Files people attached to messages. The files themselves live where the core put them.

use std::path::Path;

use rtveli_model::{Attachment, AttachmentId, Timestamp};
use rusqlite::{OptionalExtension, params};

use crate::{Result, Store};

impl Store {
    pub fn create_attachment(&self, name: &str, size: u64, path: &Path) -> Result<Attachment> {
        self.conn
            .prepare_cached("INSERT INTO attachments (name, size, path, created_at) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![
                name,
                i64::try_from(size).unwrap_or(i64::MAX),
                path.to_string_lossy(),
                Timestamp::now().0
            ])?;
        Ok(Attachment {
            id: AttachmentId(self.conn.last_insert_rowid()),
            name: name.to_string(),
            size,
            path: path.to_path_buf(),
        })
    }

    pub fn attachment(&self, id: AttachmentId) -> Result<Option<Attachment>> {
        let mut stmt = self.conn.prepare_cached("SELECT name, size, path FROM attachments WHERE id = ?1")?;
        let found = stmt
            .query_row([id.0], |row| {
                Ok(Attachment {
                    id,
                    name: row.get(0)?,
                    size: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
                    path: row.get::<_, String>(2)?.into(),
                })
            })
            .optional()?;
        Ok(found)
    }
}
