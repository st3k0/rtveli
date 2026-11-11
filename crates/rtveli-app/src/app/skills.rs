//! Skills in Settings: instructions used by starting a message with `/name`.

use rtveli_core::Command;
use rtveli_core::model::{SkillId, SkillSpec};
use rune::TextEdit;

use super::{App, Confirm, focused};

/// The skill being written: a new one, or (`editing`) one that exists.
#[derive(Default)]
pub struct SkillForm {
    pub open: bool,
    pub editing: Option<SkillId>,
    pub name: TextEdit,
    pub description: TextEdit,
    pub text: TextEdit,
    pub error: Option<String>,
}

impl App {
    pub fn new_skill(&mut self) {
        self.skill_form = SkillForm { open: true, name: focused(""), ..SkillForm::default() };
    }

    pub fn edit_skill(&mut self, id: SkillId) {
        let Some(skill) = self.core.skills().iter().find(|s| s.id == id) else { return };
        self.skill_form = SkillForm {
            open: true,
            editing: Some(id),
            name: TextEdit::new(&skill.spec.name),
            description: TextEdit::new(&skill.spec.description),
            text: focused(&skill.spec.text),
            error: None,
        };
    }

    pub fn save_skill(&mut self) {
        let form = &self.skill_form;
        let spec = SkillSpec {
            name: form.name.text.clone(),
            description: form.description.text.clone(),
            text: form.text.text.clone(),
        };
        let command = match form.editing {
            Some(skill) => Command::UpdateSkill { skill, spec },
            None => Command::CreateSkill { spec },
        };
        match self.core.execute(command) {
            Ok(_) => self.skill_form = SkillForm::default(),
            Err(e) => self.skill_form.error = Some(e.to_string()),
        }
    }

    pub fn cancel_skill(&mut self) {
        self.skill_form = SkillForm::default();
    }

    /// The first press asks; the second deletes the skill.
    pub fn delete_skill(&mut self, skill: SkillId) {
        if !self.confirmed(Confirm::Skill(skill)) {
            return;
        }
        self.skill_form.error = self.core.execute(Command::DeleteSkill { skill }).err().map(|e| e.to_string());
    }
}
