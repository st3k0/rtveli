//! The secrets vault: API keys and tokens kept by name, given to agents' programs and their MCP
//! servers as environment variables. A secret's value never travels in these types except in
//! [`SecretValue`], which only commands carry and which never prints.

use std::borrow::Cow;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::{AgentId, Timestamp};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretId(pub i64);

impl fmt::Display for SecretId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "secret#{}", self.0)
    }
}

/// Which agents get a secret in their environment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "agents", rename_all = "snake_case")]
pub enum SecretScope {
    /// Every agent, those made later too.
    All,
    /// Only these.
    Agents(Vec<AgentId>),
}

impl SecretScope {
    pub fn allows(&self, agent: AgentId) -> bool {
        match self {
            SecretScope::All => true,
            SecretScope::Agents(agents) => agents.contains(&agent),
        }
    }
}

/// A secret as clients see it: everything but its value.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Secret {
    pub id: SecretId,
    /// As an environment variable: `OPENAI_API_KEY`.
    pub name: String,
    pub scope: SecretScope,
    /// "••••" and the value's last four characters, or just "••••" for a short value.
    pub hint: String,
    /// Who set its value, as named then.
    pub set_by: String,
    pub updated_at: Timestamp,
    /// Its value can't be read here: it came from a backup, which doesn't carry values, or the
    /// vault's key isn't this one. It reaches no agent until it's set again.
    #[serde(default)]
    pub unreadable: bool,
    /// Agents running now that still hold what it was before its latest change (its old value,
    /// its old name, or a scope that no longer reaches them): they keep that until they start
    /// again, since a change restarts nothing.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub next_start: Vec<AgentId>,
}

impl Secret {
    /// The longest name.
    pub const MAX_NAME: usize = 64;
    /// The longest value, in characters.
    pub const MAX_VALUE: usize = 16_384;
    /// What a hint shows in place of the value.
    pub const DOTS: &'static str = "••••";
    /// Values this long or longer show their last four characters in the hint.
    pub const HINT_FROM: usize = 12;
    /// Names the system or Rtveli sets for programs, which a secret mustn't replace.
    pub const RESERVED: [&'static str; 4] = ["PATH", "HOME", "USER", "SHELL"];
    /// Why an unreadable secret is, for clients to show.
    pub const UNREADABLE: &'static str = "Set it again: backups don't carry secrets.";

    /// A name as kept: trimmed, spaces and dashes as `_`, upper-case (`openai-api key` →
    /// `OPENAI_API_KEY`).
    pub fn normalize_name(name: &str) -> String {
        name.trim().chars().map(|c| if c == ' ' || c == '-' { '_' } else { c.to_ascii_uppercase() }).collect()
    }

    /// Check a name as kept (see [`normalize_name`](Self::normalize_name)): `[A-Z_][A-Z0-9_]{0,63}`,
    /// and not one the system sets.
    pub fn validate_name(name: &str) -> Result<(), SecretError> {
        let mut chars = name.chars();
        let first = chars.next().is_some_and(|c| c.is_ascii_uppercase() || c == '_');
        let rest = chars.all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
        if !first || !rest || name.len() > Self::MAX_NAME {
            return Err(SecretError::BadName);
        }
        if Self::RESERVED.contains(&name) || name.starts_with("RTVELI_") {
            return Err(SecretError::Reserved(name.to_string()));
        }
        Ok(())
    }

    /// The hint for a value: dots, then its last four characters when it's long enough that
    /// they give little away.
    pub fn hint_for(value: &str) -> String {
        let count = value.chars().count();
        if count < Self::HINT_FROM {
            return Self::DOTS.to_string();
        }
        let last: String = value.chars().skip(count - 4).collect();
        format!("{}{last}", Self::DOTS)
    }
}

/// A secret deleted while agents ran: they keep it in their environment until they start again.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GoneSecret {
    pub name: String,
    pub held_by: Vec<AgentId>,
}

/// A secret's value, as a command carries it. It never prints: `{:?}` shows dots, and it has no
/// `Display`, so it can't end up in a log or an error by accident.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SecretValue(String);

impl SecretValue {
    pub fn new(value: impl Into<String>) -> SecretValue {
        SecretValue(value.into())
    }

    /// The value itself, for the one place that needs it.
    pub fn expose(&self) -> &str {
        &self.0
    }

    /// The value as kept: trimmed (a pasted key often ends in a line break), and checked.
    pub fn normalized(&self) -> Result<SecretValue, SecretError> {
        let value = self.0.trim();
        if value.is_empty() {
            return Err(SecretError::EmptyValue);
        }
        if value.chars().count() > Secret::MAX_VALUE || value.contains('\0') {
            return Err(SecretError::BadValue);
        }
        Ok(SecretValue(value.to_string()))
    }
}

impl fmt::Debug for SecretValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "SecretValue({})", Secret::DOTS)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SecretError {
    #[error("A name uses capital letters, digits and _, and doesn't start with a digit.")]
    BadName,
    #[error("{0} is set by the system. Pick another name.")]
    Reserved(String),
    #[error("A secret named \u{201c}{0}\u{201d} already exists.")]
    Taken(String),
    #[error("Paste the secret's value.")]
    EmptyValue,
    #[error("A secret's value can be up to {max} characters, without NUL characters.", max = Secret::MAX_VALUE)]
    BadValue,
    #[error("Choose at least one agent for the secret, or give it to every agent.")]
    NoAgents,
    #[error("That secret is gone.")]
    NoSuchSecret,
}

/// Replaces secrets' values in text agents send back with `•••• (NAME)`. Only values of
/// [`MIN_LEN`](Self::MIN_LEN) characters or more: shorter ones would match ordinary words.
#[derive(Clone, Default)]
pub struct Redactor {
    /// (value, name), longest value first, so a value inside another goes after it.
    secrets: Vec<(String, String)>,
}

impl Redactor {
    pub const MIN_LEN: usize = 8;

    /// From (name, value) pairs.
    pub fn new<'a>(secrets: impl IntoIterator<Item = (&'a str, &'a str)>) -> Redactor {
        let mut secrets: Vec<(String, String)> = secrets
            .into_iter()
            .filter(|(_, value)| value.chars().count() >= Self::MIN_LEN)
            .map(|(name, value)| (value.to_string(), name.to_string()))
            .collect();
        secrets.sort_by(|a, b| b.0.len().cmp(&a.0.len()).then_with(|| a.1.cmp(&b.1)));
        Redactor { secrets }
    }

    pub fn is_empty(&self) -> bool {
        self.secrets.is_empty()
    }

    /// What a value is replaced with.
    pub fn mark(name: &str) -> String {
        format!("{} ({name})", Secret::DOTS)
    }

    /// `text` with every value in it replaced.
    pub fn redact<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let mut out = Cow::Borrowed(text);
        for (value, name) in &self.secrets {
            if out.contains(value.as_str()) {
                out = Cow::Owned(out.replace(value.as_str(), &Self::mark(name)));
            }
        }
        out
    }

    /// Replace values in `text` in place.
    pub fn redact_in(&self, text: &mut String) {
        if let Cow::Owned(redacted) = self.redact(text) {
            *text = redacted;
        }
    }

    /// How many bytes at the end of `text` could be the start of a value: text streamed in
    /// pieces holds those back until the next piece says whether a value follows.
    pub fn hold_back(&self, text: &str) -> usize {
        let mut longest = 0;
        for (value, _) in &self.secrets {
            for end in (1..value.len()).rev().filter(|&end| value.is_char_boundary(end)) {
                if end <= longest {
                    break;
                }
                if text.ends_with(&value[..end]) {
                    longest = end;
                    break;
                }
            }
        }
        longest
    }
}

impl fmt::Debug for Redactor {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&str> = self.secrets.iter().map(|(_, name)| name.as_str()).collect();
        f.debug_struct("Redactor").field("names", &names).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_normalized_like_environment_variables() {
        assert_eq!(Secret::normalize_name(" openai-api key "), "OPENAI_API_KEY");
        assert_eq!(Secret::validate_name("OPENAI_API_KEY"), Ok(()));
        assert_eq!(Secret::validate_name("_X1"), Ok(()));
        assert_eq!(Secret::validate_name("1X"), Err(SecretError::BadName));
        assert_eq!(Secret::validate_name(""), Err(SecretError::BadName));
        assert_eq!(Secret::validate_name("A.B"), Err(SecretError::BadName));
        assert_eq!(Secret::validate_name(&"A".repeat(65)), Err(SecretError::BadName));
        assert_eq!(Secret::validate_name(&"A".repeat(64)), Ok(()));
        assert_eq!(Secret::validate_name("PATH"), Err(SecretError::Reserved("PATH".into())));
        assert_eq!(
            Secret::validate_name("RTVELI_HUB_TOKEN").unwrap_err().to_string(),
            "RTVELI_HUB_TOKEN is set by the system. Pick another name."
        );
        assert_eq!(
            SecretError::BadName.to_string(),
            "A name uses capital letters, digits and _, and doesn't start with a digit."
        );
        assert_eq!(SecretError::Taken("X".into()).to_string(), "A secret named \u{201c}X\u{201d} already exists.");
    }

    #[test]
    fn hints_show_the_last_four_only_of_long_values() {
        assert_eq!(Secret::hint_for("123456"), "••••");
        assert_eq!(Secret::hint_for("12345678901"), "••••");
        assert_eq!(Secret::hint_for("sk-abcdefgh1234"), "••••1234");
    }

    #[test]
    fn a_value_never_prints() {
        let value = SecretValue::new("sk-very-secret");
        assert_eq!(format!("{value:?}"), "SecretValue(••••)");
        assert_eq!(serde_json::to_string(&value).unwrap(), "\"sk-very-secret\"");
        assert_eq!(SecretValue::new("  \n").normalized(), Err(SecretError::EmptyValue));
        assert_eq!(SecretValue::new(" k \n").normalized().unwrap().expose(), "k");
    }

    #[test]
    fn scopes_read_as_tagged_json() {
        assert_eq!(serde_json::to_value(SecretScope::All).unwrap(), serde_json::json!({ "kind": "all" }));
        assert_eq!(
            serde_json::to_value(SecretScope::Agents(vec![AgentId(2)])).unwrap(),
            serde_json::json!({ "kind": "agents", "agents": [2] })
        );
    }

    #[test]
    fn values_of_eight_characters_or_more_are_redacted() {
        let redactor = Redactor::new([("KEY", "sk-12345678"), ("PIN", "1234"), ("INNER", "12345678")]);
        assert_eq!(redactor.redact("key sk-12345678, pin 1234"), "key •••• (KEY), pin 1234");
        assert_eq!(redactor.redact("just 12345678"), "just •••• (INNER)");
        assert!(matches!(redactor.redact("nothing"), Cow::Borrowed(_)));
        assert_eq!(format!("{redactor:?}"), "Redactor { names: [\"KEY\", \"INNER\"] }");
    }

    #[test]
    fn the_start_of_a_value_is_held_back() {
        let redactor = Redactor::new([("KEY", "sk-12345678")]);
        assert_eq!(redactor.hold_back("my key is sk-123"), "sk-123".len());
        assert_eq!(redactor.hold_back("my key is s"), 1);
        assert_eq!(redactor.hold_back("done."), 0);
        assert_eq!(redactor.hold_back("sk-12345678"), 0);
    }
}
