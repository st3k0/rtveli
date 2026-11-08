//! Skills: instructions saved under a name. A message that starts with `/name` gives the agents it
//! goes to the skill's instructions, with the rest of the message as what it's for.

use rtveli_model::{Skill, SkillId, SkillSpec, skill_call};

use super::Core;
use crate::CoreError;

impl Core {
    /// Every skill, by name.
    pub fn skills(&self) -> &[Skill] {
        &self.skills
    }

    pub(super) fn create_skill(&mut self, spec: &SkillSpec) -> Result<SkillId, CoreError> {
        let spec = spec.normalized();
        spec.validate().map_err(rtveli_store::StoreError::from)?;
        let skill = self.store.create_skill(&spec)?;
        let id = skill.id;
        self.skills.push(skill);
        self.skills.sort_by(|a, b| a.spec.name.cmp(&b.spec.name));
        Ok(id)
    }

    pub(super) fn update_skill(&mut self, skill: SkillId, spec: &SkillSpec) -> Result<(), CoreError> {
        let spec = spec.normalized();
        spec.validate().map_err(rtveli_store::StoreError::from)?;
        self.store.update_skill(skill, &spec)?;
        self.skills = self.store.skills()?;
        Ok(())
    }

    pub(super) fn delete_skill(&mut self, skill: SkillId) -> Result<(), CoreError> {
        self.store.delete_skill(skill)?;
        self.skills.retain(|s| s.id != skill);
        Ok(())
    }

    /// What agents are asked for a message: a skill's instructions when it starts with one's name,
    /// else the message itself.
    pub(super) fn with_skill(&self, text: &str) -> String {
        let Some((name, rest)) = skill_call(text) else { return text.to_string() };
        let Some(skill) = self.skills.iter().find(|s| s.spec.name.eq_ignore_ascii_case(name)) else {
            return text.to_string();
        };
        let about =
            if skill.spec.description.is_empty() { String::new() } else { format!(" ({})", skill.spec.description) };
        let what = if rest.is_empty() { "Nothing more was given.".to_string() } else { format!("It's for: {rest}") };
        format!("Use the skill /{}{about}:\n{}\n\n{what}", skill.spec.name, skill.spec.text)
    }
}
