//! What agents remember: notes people add and forget, on an agent's page (its own) and in
//! Settings (the team's).

use rtveli_core::Command;
use rtveli_core::model::{AgentId, MemoryId};
use rune::TextEdit;

use super::{App, Confirm};

#[derive(Default)]
pub struct MemoryForm {
    pub text: TextEdit,
    pub error: Option<String>,
}

impl App {
    /// Keep the form's note for `agent`, or the team.
    pub fn add_memory(&mut self, agent: Option<AgentId>) {
        let text = self.memory_form.text.text.clone();
        match self.core.execute(Command::Remember { agent, text }) {
            Ok(_) => self.memory_form = MemoryForm::default(),
            Err(e) => self.memory_form.error = Some(e.to_string()),
        }
    }

    /// The first press asks; the second forgets it.
    pub fn forget(&mut self, memory: MemoryId) {
        if !self.confirmed(Confirm::Memory(memory)) {
            return;
        }
        self.memory_form.error = self.core.execute(Command::Forget { memory }).err().map(|e| e.to_string());
    }
}
