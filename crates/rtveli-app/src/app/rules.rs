//! Permission rules: "Always allow" on a question, and the list in Settings and on an agent's
//! page, where rules are added for every agent and removed.

use rtveli_core::Command;
use rtveli_core::model::{AgentId, RuleId};
use rune::TextEdit;

use super::{App, Confirm, Followup};

/// Settings' form for a rule that answers every agent.
#[derive(Default)]
pub struct RuleForm {
    pub pattern: TextEdit,
    pub error: Option<String>,
}

impl App {
    /// Answer `agent`'s questions titled `title` with yes from now on, the one waiting included.
    pub fn always_allow(&mut self, agent: AgentId, title: String) {
        self.post(Command::AddPermissionRule { agent: Some(agent), pattern: title, allow: true }, Followup::Chat);
    }

    /// Add the form's rule for every agent.
    pub fn add_rule(&mut self, allow: bool) {
        let pattern = self.rule_form.pattern.text.trim().to_string();
        match self.core.execute(Command::AddPermissionRule { agent: None, pattern, allow }) {
            Ok(_) => self.rule_form = RuleForm::default(),
            Err(e) => self.rule_form.error = Some(e.to_string()),
        }
    }

    /// The first press asks; the second removes the rule.
    pub fn remove_rule(&mut self, rule: RuleId) {
        if !self.confirmed(Confirm::Rule(rule)) {
            return;
        }
        self.rule_form.error = self.core.execute(Command::RemovePermissionRule { rule }).err().map(|e| e.to_string());
    }
}
