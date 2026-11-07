use rtveli_model::{Person, PersonId, Role, Timestamp};
use rusqlite::{OptionalExtension, Row, params};

use crate::{Result, Store, StoreError, unique_or};

impl Store {
    /// Everyone, the owner first, then in the order they joined.
    pub fn people(&self) -> Result<Vec<Person>> {
        let mut stmt = self.conn.prepare_cached("SELECT id, name, role FROM people ORDER BY role = 'member', id")?;
        let rows = stmt.query_map([], read_person)?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    /// Add a person, with the hash of their token.
    pub fn create_person(&self, name: &str, role: Role, token_hash: &str) -> Result<Person> {
        self.conn
            .prepare_cached("INSERT INTO people (name, role, token_hash, created_at) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![name, role.as_str(), token_hash, Timestamp::now().0])
            .map_err(|e| unique_or(e, || StoreError::PersonNameTaken(name.to_string())))?;
        Ok(Person { id: PersonId(self.conn.last_insert_rowid()), name: name.to_string(), role })
    }

    /// The person a token (by its hash) belongs to.
    pub fn person_by_token(&self, token_hash: &str) -> Result<Option<Person>> {
        Ok(self
            .conn
            .prepare_cached("SELECT id, name, role FROM people WHERE token_hash = ?1")?
            .query_row([token_hash], read_person)
            .optional()?)
    }

    /// Give a person a new token; the old one stops working.
    pub fn set_token(&self, id: PersonId, token_hash: &str) -> Result<()> {
        let changed = self
            .conn
            .prepare_cached("UPDATE people SET token_hash = ?2 WHERE id = ?1")?
            .execute(params![id.0, token_hash])?;
        if changed == 0 {
            return Err(StoreError::NoSuchPerson(id));
        }
        Ok(())
    }

    /// Remove a person; their token stops working. What they wrote stays, under their name.
    pub fn delete_person(&self, id: PersonId) -> Result<()> {
        let changed = self.conn.prepare_cached("DELETE FROM people WHERE id = ?1")?.execute([id.0])?;
        if changed == 0 {
            return Err(StoreError::NoSuchPerson(id));
        }
        Ok(())
    }
}

fn read_person(row: &Row<'_>) -> rusqlite::Result<Person> {
    let role: String = row.get(2)?;
    Ok(Person {
        id: PersonId(row.get(0)?),
        name: row.get(1)?,
        role: if role == "owner" { Role::Owner } else { Role::Member },
    })
}
