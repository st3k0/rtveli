//! Skills: instructions saved under a name and used with a slash, `/review src/session.rs`. The
//! agents a message goes to get the skill's instructions with the rest of the message.

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Skill {
    pub id: SkillId,
    #[serde(flatten)]
    pub spec: SkillSpec,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SkillId(pub i64);

/// What people choose about a skill.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkillSpec {
    /// What follows the slash: lowercase letters, digits and dashes (`fix-tests`).
    pub name: String,
    /// One line for the list.
    pub description: String,
    /// The instructions agents get.
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SkillError {
    #[error("Name the skill with lowercase letters, digits and dashes, up to {max} characters, like fix-tests.", max = SkillSpec::MAX_NAME)]
    BadName,
    #[error("Keep the description to one line of up to {max} characters.", max = SkillSpec::MAX_DESCRIPTION)]
    BadDescription,
    #[error("Write the skill's instructions (up to {max} characters).", max = SkillSpec::MAX_TEXT)]
    BadText,
    #[error("There is already a skill called /{0}.")]
    Taken(String),
}

impl SkillSpec {
    pub const MAX_NAME: usize = 32;
    pub const MAX_DESCRIPTION: usize = 120;
    pub const MAX_TEXT: usize = 4_000;

    /// The spec as kept: trimmed, and the name lowercased without a leading slash.
    pub fn normalized(&self) -> SkillSpec {
        SkillSpec {
            name: self.name.trim().trim_start_matches('/').to_lowercase(),
            description: self.description.trim().to_string(),
            text: self.text.trim().to_string(),
        }
    }

    pub fn validate(&self) -> Result<(), SkillError> {
        let name = &self.name;
        let good_name = !name.is_empty()
            && name.len() <= Self::MAX_NAME
            && name.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
            && !name.starts_with('-');
        if !good_name {
            return Err(SkillError::BadName);
        }
        if self.description.contains('\n') || self.description.chars().count() > Self::MAX_DESCRIPTION {
            return Err(SkillError::BadDescription);
        }
        if self.text.is_empty() || self.text.chars().count() > Self::MAX_TEXT {
            return Err(SkillError::BadText);
        }
        Ok(())
    }
}

/// The skill a message uses and what follows it: `/review src/session.rs` → ("review",
/// "src/session.rs"). Only at the very start of the message.
pub fn skill_call(text: &str) -> Option<(&str, &str)> {
    let rest = text.trim_start().strip_prefix('/')?;
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let name = &rest[..end];
    (!name.is_empty()).then(|| (name, rest[end..].trim()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_slugs() {
        let spec = |name: &str| SkillSpec { name: name.into(), description: "d".into(), text: "t".into() }.normalized();
        assert_eq!(spec(" /Fix-Tests ").name, "fix-tests");
        assert_eq!(spec("fix-tests").validate(), Ok(()));
        assert_eq!(spec("fix tests").validate(), Err(SkillError::BadName));
        assert_eq!(spec("-x").validate(), Err(SkillError::BadName));
        let empty = SkillSpec { name: "x".into(), ..SkillSpec::default() };
        assert_eq!(empty.validate(), Err(SkillError::BadText));
    }

    #[test]
    fn a_skill_is_called_at_the_start() {
        assert_eq!(skill_call("/review src/session.rs"), Some(("review", "src/session.rs")));
        assert_eq!(skill_call("  /explain"), Some(("explain", "")));
        assert_eq!(skill_call("look at /review"), None);
        assert_eq!(skill_call("/"), None);
    }
}
