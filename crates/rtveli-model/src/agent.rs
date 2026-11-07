use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The longest agent name we accept. Names are short handles (`@Ada`), not descriptions.
pub const MAX_NAME_LEN: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentId(pub i64);

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "agent#{}", self.0)
    }
}

/// How an agent's AI runs: an agent program spoken to over ACP, or a model behind an HTTP API.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Provider {
    /// Claude Code through its ACP adapter, on the user's own Claude login.
    #[default]
    ClaudeCode,
    /// OpenAI Codex through its ACP adapter, on the user's own ChatGPT or API login.
    Codex,
    /// Any other ACP agent program, as a command line (`program arg ...`).
    Custom { command: String },
    /// A local model served by Ollama (`OLLAMA_HOST`, default `http://localhost:11434`). Chat only:
    /// it has no tools, so it reads no files and cannot hand off.
    Ollama { model: String },
}

impl Provider {
    pub fn label(&self) -> &'static str {
        match self {
            Provider::ClaudeCode => "Claude Code",
            Provider::Codex => "Codex",
            Provider::Custom { .. } => "Custom command",
            Provider::Ollama { .. } => "Ollama",
        }
    }

    /// Whether the agent runs as an ACP program, with its own tools and Rtveli's team tools.
    pub fn is_acp(&self) -> bool {
        !matches!(self, Provider::Ollama { .. })
    }
}

/// Everything the user chooses about an agent: what [`Agent`] holds besides its id.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    /// A short handle, unique per workspace (case-insensitive).
    pub name: String,
    /// Standing instructions: role, style, rules. Sent at the start of every session.
    pub instructions: String,
    pub provider: Provider,
    /// The folder the agent works in. Created when missing.
    pub folder: PathBuf,
}

impl AgentSpec {
    /// Check the fields a user typed. Uniqueness is the store's job.
    pub fn validate(&self) -> Result<(), SpecError> {
        let name = self.name.as_str();
        if name.is_empty() {
            return Err(SpecError::NameEmpty);
        }
        if name.chars().count() > MAX_NAME_LEN {
            return Err(SpecError::NameTooLong);
        }
        // A handle that can follow an `@` in a message: starts with a letter, then letters,
        // digits, `-` or `_`.
        let mut chars = name.chars();
        let starts_with_letter = chars.next().is_some_and(char::is_alphabetic);
        if !starts_with_letter || !chars.all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            return Err(SpecError::NameInvalid);
        }
        match &self.provider {
            Provider::Custom { command } if command.trim().is_empty() => return Err(SpecError::CommandEmpty),
            Provider::Ollama { model } if model.trim().is_empty() => return Err(SpecError::ModelEmpty),
            _ => {}
        }
        if !self.folder.is_absolute() {
            return Err(SpecError::FolderNotAbsolute);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpecError {
    #[error("Give the agent a name.")]
    NameEmpty,
    #[error("Keep the name to {MAX_NAME_LEN} characters or fewer.")]
    NameTooLong,
    #[error("Start the name with a letter, then use only letters, digits, - or _.")]
    NameInvalid,
    #[error("Enter the command that starts the agent program.")]
    CommandEmpty,
    #[error("Enter the Ollama model to use, such as llama3.2.")]
    ModelEmpty,
    #[error("Choose a full folder path, such as /Users/you/projects/app.")]
    FolderNotAbsolute,
}

/// A named AI worker with a role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: AgentId,
    #[serde(flatten)]
    pub spec: AgentSpec,
}

impl Agent {
    pub fn name(&self) -> &str {
        &self.spec.name
    }

    /// The first line of the instructions, as a one-line role ("You fix failing tests.").
    pub fn role(&self) -> &str {
        self.spec.instructions.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> AgentSpec {
        AgentSpec { name: name.into(), folder: PathBuf::from("/tmp/ada"), ..AgentSpec::default() }
    }

    #[test]
    fn names_are_mentionable_handles() {
        assert_eq!(spec("Ada").validate(), Ok(()));
        assert_eq!(spec("code-reviewer_2").validate(), Ok(()));
        assert_eq!(spec("ნინო").validate(), Ok(()), "non-Latin letters are fine");
        assert_eq!(spec("").validate(), Err(SpecError::NameEmpty));
        assert_eq!(spec("2fast").validate(), Err(SpecError::NameInvalid));
        assert_eq!(spec("Ada Lovelace").validate(), Err(SpecError::NameInvalid));
        assert_eq!(spec(&"a".repeat(MAX_NAME_LEN + 1)).validate(), Err(SpecError::NameTooLong));
    }

    #[test]
    fn custom_commands_and_folders_are_checked() {
        let custom = AgentSpec { provider: Provider::Custom { command: "  ".into() }, ..spec("Ada") };
        assert_eq!(custom.validate(), Err(SpecError::CommandEmpty));
        let ollama = AgentSpec { provider: Provider::Ollama { model: " ".into() }, ..spec("Ada") };
        assert_eq!(ollama.validate(), Err(SpecError::ModelEmpty));
        let relative = AgentSpec { folder: "work/ada".into(), ..spec("Ada") };
        assert_eq!(relative.validate(), Err(SpecError::FolderNotAbsolute));
    }

    #[test]
    fn providers_serialize_with_a_kind_tag() {
        let json = serde_json::to_string(&Provider::Custom { command: "my-agent --acp".into() }).unwrap();
        assert_eq!(json, r#"{"kind":"custom","command":"my-agent --acp"}"#);
        assert_eq!(serde_json::from_str::<Provider>(r#"{"kind":"codex"}"#).unwrap(), Provider::Codex);
    }
}
