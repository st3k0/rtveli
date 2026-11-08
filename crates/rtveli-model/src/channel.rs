use std::fmt;

use serde::{Deserialize, Serialize};

use crate::AgentId;

/// The longest channel name we accept.
pub const MAX_CHANNEL_NAME_LEN: usize = 40;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ChannelId(pub i64);

impl fmt::Display for ChannelId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "channel#{}", self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChannelKind {
    /// A shared conversation: the user and any number of agents.
    Group,
    /// The user and one agent. Every agent has exactly one; it goes when the agent does.
    Direct,
}

/// A conversation between the user and agents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Channel {
    pub id: ChannelId,
    pub kind: ChannelKind,
    #[serde(flatten)]
    pub spec: ChannelSpec,
}

impl Channel {
    pub fn name(&self) -> &str {
        &self.spec.name
    }

    pub fn is_member(&self, agent: AgentId) -> bool {
        self.spec.members.contains(&agent)
    }
}

/// What the user chooses about a group channel.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChannelSpec {
    /// Unique among group channels (case-insensitive). A direct channel carries its agent's name.
    pub name: String,
    /// What the channel is for; agents are told it.
    pub topic: String,
    /// The agents in the channel, in the order they were added.
    pub members: Vec<AgentId>,
    /// The member a message mentioning nobody goes to, who splits the work up: a group
    /// channel's, and one of its members.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead: Option<AgentId>,
}

impl ChannelSpec {
    pub fn validate(&self) -> Result<(), ChannelError> {
        let name = self.name.as_str();
        if name.is_empty() {
            return Err(ChannelError::NameEmpty);
        }
        if name.chars().count() > MAX_CHANNEL_NAME_LEN {
            return Err(ChannelError::NameTooLong);
        }
        if !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            return Err(ChannelError::NameInvalid);
        }
        if self.lead.is_some_and(|lead| !self.members.contains(&lead)) {
            return Err(ChannelError::LeadNotMember);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum ChannelError {
    #[error("Give the channel a name.")]
    NameEmpty,
    #[error("The lead must be one of the channel's agents.")]
    LeadNotMember,
    #[error("Keep the name to {MAX_CHANNEL_NAME_LEN} characters or fewer.")]
    NameTooLong,
    #[error("Use only letters, digits, - or _ in the name, like launch-week.")]
    NameInvalid,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn channel_names_are_slugs() {
        let spec = |name: &str| ChannelSpec { name: name.into(), ..ChannelSpec::default() };
        assert_eq!(spec("launch-week").validate(), Ok(()));
        assert_eq!(spec("").validate(), Err(ChannelError::NameEmpty));
        assert_eq!(spec("launch week").validate(), Err(ChannelError::NameInvalid));
        assert_eq!(spec("#launch").validate(), Err(ChannelError::NameInvalid));
    }
}
