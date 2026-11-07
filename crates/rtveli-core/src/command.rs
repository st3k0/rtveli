use rtveli_agents::LaunchError;
use rtveli_model::{AgentId, AgentSpec, SpecError};
use rtveli_store::StoreError;
use serde::{Deserialize, Serialize};

/// Everything a client can ask the core to do. Typed and serializable, so a remote client (web,
/// phone) can send the same commands the desktop window does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    CreateAgent {
        spec: AgentSpec,
    },
    /// Change an agent. Its running session, if any, ends; the next message starts a new one.
    UpdateAgent {
        agent: AgentId,
        spec: AgentSpec,
    },
    /// Delete an agent and its history.
    DeleteAgent {
        agent: AgentId,
    },
    /// Send the user's message to an agent, starting its session if needed.
    Send {
        agent: AgentId,
        text: String,
    },
    /// Answer the agent's pending permission question: `Some(option id)`, or `None` to dismiss.
    AnswerPermission {
        agent: AgentId,
        option_id: Option<String>,
    },
    /// Stop the agent's current turn.
    Cancel {
        agent: AgentId,
    },
}

/// What a command produced, beyond the state change.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    AgentCreated(AgentId),
}

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Spec(#[from] SpecError),
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("Could not read the agent's command: {0}")]
    Launch(#[from] LaunchError),
    #[error("{0}")]
    Io(String),
    #[error("{name} is busy. Wait for the reply, or press Stop.")]
    Busy { name: String },
    #[error("Type a message first.")]
    EmptyMessage,
}
