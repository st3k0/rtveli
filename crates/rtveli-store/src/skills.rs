//! Skills: instructions used with a slash.

use rtveli_model::{Skill, SkillError, SkillId, SkillSpec, Timestamp};
use rusqlite::params;

use crate::{Result, Store, StoreError};

impl Store {
    /// Every skill, by name.
    pub fn skills(&self) -> Result<Vec<Skill>> {
        let mut stmt = self.conn.prepare_cached("SELECT id, name, description, text FROM skills ORDER BY name")?;
        let rows = stmt.query_map([], |row| {
            Ok(Skill {
                id: SkillId(row.get(0)?),
                spec: SkillSpec { name: row.get(1)?, description: row.get(2)?, text: row.get(3)? },
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    pub fn create_skill(&self, spec: &SkillSpec) -> Result<Skill> {
        self.conn
            .prepare_cached("INSERT INTO skills (name, description, text, created_at) VALUES (?1, ?2, ?3, ?4)")?
            .execute(params![spec.name, spec.description, spec.text, Timestamp::now().0])
            .map_err(|e| taken(e, &spec.name))?;
        Ok(Skill { id: SkillId(self.conn.last_insert_rowid()), spec: spec.clone() })
    }

    pub fn update_skill(&self, skill: SkillId, spec: &SkillSpec) -> Result<()> {
        self.conn
            .prepare_cached("UPDATE skills SET name = ?2, description = ?3, text = ?4 WHERE id = ?1")?
            .execute(params![skill.0, spec.name, spec.description, spec.text])
            .map_err(|e| taken(e, &spec.name))?;
        Ok(())
    }

    pub fn delete_skill(&self, skill: SkillId) -> Result<()> {
        self.conn.prepare_cached("DELETE FROM skills WHERE id = ?1")?.execute([skill.0])?;
        Ok(())
    }
}

fn taken(e: rusqlite::Error, name: &str) -> StoreError {
    match e.sqlite_error_code() {
        Some(rusqlite::ErrorCode::ConstraintViolation) => StoreError::Skill(SkillError::Taken(name.to_string())),
        _ => e.into(),
    }
}
