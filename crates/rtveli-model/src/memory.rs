//! What agents remember across sessions: short notes, an agent's own or the whole team's. Each
//! session starts with them.

use serde::{Deserialize, Serialize};

use crate::{AgentId, Timestamp};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    pub id: MemoryId,
    /// Whose it is; `None`: the whole team's.
    pub agent: Option<AgentId>,
    pub text: String,
    pub at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MemoryId(pub i64);

impl Memory {
    /// The longest note, in characters: a fact, not a document.
    pub const MAX_TEXT: usize = 500;
    /// The most notes an agent, or the team, keeps.
    pub const MAX_NOTES: usize = 100;
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum MemoryError {
    #[error("Write what to remember.")]
    Empty,
    #[error("Keep it to {max} characters: one fact, not a document.", max = Memory::MAX_TEXT)]
    TooLong,
    #[error("{whose} memory is full ({max} notes). Forget some first.", max = Memory::MAX_NOTES)]
    Full { whose: String },
}

/// A note as kept: trimmed, on one line, and within [`Memory::MAX_TEXT`].
pub fn memory_text(text: &str) -> Result<String, MemoryError> {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.is_empty() {
        return Err(MemoryError::Empty);
    }
    if text.chars().count() > Memory::MAX_TEXT {
        return Err(MemoryError::TooLong);
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_are_one_short_line() {
        assert_eq!(memory_text("  Tests run with\n `cargo test`  ").as_deref(), Ok("Tests run with `cargo test`"));
        assert_eq!(memory_text(" \n "), Err(MemoryError::Empty));
        assert_eq!(memory_text(&"x".repeat(Memory::MAX_TEXT + 1)), Err(MemoryError::TooLong));
    }
}
