//! People on a shared workspace (the server): who they are, their tokens, and acting as them.
//!
//! A token is 256 random bits, shown once when it is made; only its SHA-256 is stored, so a copy
//! of the database gives nobody access.

use rtveli_model::{Author, Person, PersonId, Role, validate_person_name};
use sha2::{Digest, Sha256};

use super::Core;
use crate::command::{Command, CoreError, Outcome};

impl Core {
    /// Run a command as `actor`: what it posts (messages, permission answers) is theirs.
    pub fn execute_as(&mut self, actor: Author, command: Command) -> Result<Outcome, CoreError> {
        let previous = std::mem::replace(&mut self.actor, actor);
        let result = self.execute(command);
        self.actor = previous;
        result
    }

    pub fn people(&self) -> Result<Vec<Person>, CoreError> {
        Ok(self.store.people()?)
    }

    /// Add a person. Returns them and their token, which is never shown again.
    pub fn invite(&mut self, name: &str, role: Role) -> Result<(Person, String), CoreError> {
        validate_person_name(name)?;
        let token = new_token()?;
        let person = self.store.create_person(name.trim(), role, &hash(&token))?;
        self.mark_all_read(Some(person.id))?;
        tracing::info!(person = %person.id, role = role.as_str(), "person invited");
        let as_what = if role == Role::Owner { "an owner" } else { "a member" };
        self.log(rtveli_model::ActivityKind::Invite, format!("Invited {} as {as_what}", person.name));
        Ok((person, token))
    }

    /// Who a token belongs to, if anyone.
    pub fn person_for_token(&self, token: &str) -> Result<Option<Person>, CoreError> {
        Ok(self.store.person_by_token(&hash(token))?)
    }

    /// A new token for someone; the old one stops working.
    pub fn renew_token(&mut self, person: PersonId) -> Result<String, CoreError> {
        let token = new_token()?;
        self.store.set_token(person, &hash(&token))?;
        Ok(token)
    }

    pub fn remove_person(&mut self, person: PersonId) -> Result<(), CoreError> {
        let name = self.store.people()?.into_iter().find(|p| p.id == person).map(|p| p.name);
        self.store.delete_person(person)?;
        self.pins.remove(&Some(person));
        self.drop_side_questions_where(|asker, _, _| asker == Some(person));
        if let Some(name) = name {
            self.log(rtveli_model::ActivityKind::Removal, format!("Removed {name}"));
        }
        Ok(())
    }
}

pub(super) fn new_token() -> Result<String, CoreError> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| CoreError::Io(format!("Could not make a token: {e}")))?;
    Ok(hex(&bytes))
}

pub(super) fn hash(token: &str) -> String {
    hex(&Sha256::digest(token.trim().as_bytes()))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
