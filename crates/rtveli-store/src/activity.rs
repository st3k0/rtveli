//! The activity log: who answered, merged, invited, and what webhooks posted.

use rtveli_model::{Activity, ActivityId, ActivityKind, Timestamp};
use rusqlite::params;

use crate::{Result, Store};

/// How much of the log is kept: the oldest entries go past this.
const KEPT: i64 = 20_000;

impl Store {
    pub fn log_activity(&self, who: &str, kind: ActivityKind, text: &str) -> Result<Activity> {
        let at = Timestamp::now();
        self.conn
            .prepare_cached("INSERT INTO activity (at, who, kind, text) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![at.0, who, kind.id(), text])?;
        let id = ActivityId(self.conn.last_insert_rowid());
        if id.0 % 100 == 0 {
            self.conn.prepare_cached("DELETE FROM activity WHERE id <= ?1")?.execute([id.0 - KEPT])?;
        }
        Ok(Activity { id, at, who: who.into(), kind, text: text.into() })
    }

    /// The latest `limit` entries, newest first.
    pub fn activity(&self, limit: usize) -> Result<Vec<Activity>> {
        let mut stmt =
            self.conn.prepare_cached("SELECT id, at, who, kind, text FROM activity ORDER BY id DESC LIMIT ?1")?;
        let rows = stmt.query_map([limit as i64], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?, row.get(2)?, row.get::<_, String>(3)?, row.get(4)?))
        })?;
        let mut out = Vec::new();
        for row in rows {
            let (id, at, who, kind, text) = row?;
            // A kind this build doesn't know (written by a newer one) is skipped, not an error.
            if let Some(kind) = ActivityKind::parse(&kind) {
                out.push(Activity { id: ActivityId(id), at: Timestamp(at), who, kind, text });
            }
        }
        Ok(out)
    }
}
