//! Searching what people and agents said (`message_search`, an FTS5 index the triggers of
//! migration 10 keep in step with `messages`).

use rtveli_model::{Author, ChannelId, MessageId, SearchHit, Timestamp};
use rusqlite::params;

use crate::{Result, Store};

impl Store {
    /// Messages with every word of `query` (each also as the start of a longer word), best match
    /// first, then the latest.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let Some(matching) = fts_query(query) else { return Ok(Vec::new()) };
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.id, m.channel_id, m.author, m.created_at,
                    snippet(message_search, 0, char(2), char(3), '…', 12)
             FROM message_search JOIN messages m ON m.id = message_search.rowid
             WHERE message_search MATCH ?1
             ORDER BY bm25(message_search), m.id DESC
             LIMIT ?2",
        )?;
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let rows = stmt.query_map(params![matching, limit], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get(4)?,
            ))
        })?;
        rows.map(|row| {
            let (id, channel, author, at, snippet) = row?;
            Ok(SearchHit {
                channel: ChannelId(channel),
                message: MessageId(id),
                author: serde_json::from_str::<Author>(&author)?,
                at: Timestamp(at),
                snippet,
            })
        })
        .collect()
    }
}

/// `query`'s words as an FTS5 query: each a quoted prefix, all of them needed. FTS5's own
/// syntax (`OR`, `NEAR`, `-`) is read as words.
fn fts_query(query: &str) -> Option<String> {
    let words: Vec<String> = query
        .split_whitespace()
        .map(|word| word.trim_matches(|c: char| !c.is_alphanumeric()))
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

#[cfg(test)]
mod tests {
    use super::fts_query;

    #[test]
    fn queries_become_quoted_prefixes() {
        assert_eq!(fts_query("sign-in test").as_deref(), Some(r#""sign-in"* "test"*"#));
        assert_eq!(fts_query(r#"NEAR "x" OR -y"#).as_deref(), Some(r#""NEAR"* "x"* "OR"* "y"*"#));
        assert_eq!(fts_query("  ... "), None);
    }
}
