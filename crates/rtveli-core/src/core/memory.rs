//! What agents remember across sessions. People add and forget notes; agents add their own with
//! the `remember` tool. A session's first prompt carries the agent's notes and the team's.

use rtveli_model::{AgentId, Memory, MemoryError, MemoryId, memory_text};

use super::Core;
use crate::CoreError;

impl Core {
    /// Every note, oldest first.
    pub fn memories(&self) -> &[Memory] {
        &self.memories
    }

    /// The notes an agent starts a session with: its own, then the team's.
    pub(super) fn memory_of(&self, agent: AgentId) -> Vec<&Memory> {
        let mine = self.memories.iter().filter(|m| m.agent == Some(agent));
        mine.chain(self.memories.iter().filter(|m| m.agent.is_none())).collect()
    }

    /// Keep a note for `agent`, or the team (`None`).
    pub(super) fn remember(&mut self, agent: Option<AgentId>, text: &str) -> Result<Memory, CoreError> {
        let text = memory_text(text)?;
        if let Some(agent) = agent {
            self.agent(agent).ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        }
        if self.memories.iter().filter(|m| m.agent == agent).count() >= Memory::MAX_NOTES {
            let whose = match agent {
                Some(agent) => format!("{}'s", self.agent_name(agent)),
                None => "The team's".into(),
            };
            return Err(MemoryError::Full { whose }.into());
        }
        let memory = self.store.add_memory(agent, &text)?;
        self.memories.push(memory.clone());
        Ok(memory)
    }

    pub(super) fn forget(&mut self, memory: MemoryId) -> Result<(), CoreError> {
        self.store.forget(memory)?;
        self.memories.retain(|m| m.id != memory);
        Ok(())
    }
}
