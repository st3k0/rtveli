use std::fmt;

use serde::{Deserialize, Serialize};

/// The longest person name we accept.
pub const MAX_PERSON_NAME_LEN: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct PersonId(pub i64);

impl fmt::Display for PersonId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "person#{}", self.0)
    }
}

/// Someone who uses a shared workspace through the server, with their own token.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub id: PersonId,
    pub name: String,
    pub role: Role,
}

impl Person {
    pub fn as_ref(&self) -> PersonRef {
        PersonRef { id: self.id, name: self.name.clone() }
    }
}

/// A person as named at the time, for message authors.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersonRef {
    pub id: PersonId,
    pub name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// Runs the server: may invite and remove people.
    Owner,
    Member,
}

impl Role {
    pub fn as_str(self) -> &'static str {
        match self {
            Role::Owner => "owner",
            Role::Member => "member",
        }
    }
}

/// Check a name someone is invited under.
pub fn validate_person_name(name: &str) -> Result<(), PersonError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(PersonError::NameEmpty);
    }
    if name.chars().count() > MAX_PERSON_NAME_LEN {
        return Err(PersonError::NameTooLong);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PersonError {
    #[error("Give the person a name.")]
    NameEmpty,
    #[error("Keep the name to {MAX_PERSON_NAME_LEN} characters or fewer.")]
    NameTooLong,
}
