//! The typed messages between the core and every client (desktop now; web and phone later).

use serde_json::Value;

/// Something that happened in an agent session.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentEvent {
    /// The agent program is starting (the first `npx` run may download the adapter).
    Starting,
    /// The session is open and ready for a prompt.
    Ready { session_id: String },
    /// Part of the agent's visible reply.
    MessageChunk(String),
    /// Part of the agent's private reasoning, when the agent shares it.
    ThoughtChunk(String),
    /// The agent started a tool call (read a file, run a command, edit...).
    ToolCall { id: String, title: String, kind: String, status: String },
    /// A tool call changed: new status (`in_progress`, `completed`, `failed`) or title.
    ToolCallUpdate { id: String, title: Option<String>, status: Option<String> },
    /// The agent's current plan, one line per step.
    Plan(Vec<String>),
    /// The agent asks before doing something; answer with [`AgentCommand::Permission`].
    PermissionRequest(PermissionRequest),
    /// Context window use, in tokens.
    Usage { used: u64, size: u64 },
    /// The prompt turn finished (`end_turn`, `cancelled`, `max_tokens`, `refusal`...).
    TurnEnded { stop_reason: String },
    /// Something went wrong; the text is shown to the user.
    Error(String),
    /// The agent program exited.
    Exited(Option<i32>),
}

/// A permission question from the agent.
#[derive(Clone, Debug, PartialEq)]
pub struct PermissionRequest {
    /// The JSON-RPC id to answer; opaque to clients.
    pub request_id: Value,
    pub title: String,
    pub options: Vec<PermissionOption>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PermissionOption {
    pub id: String,
    pub name: String,
    /// `allow_once`, `allow_always`, `reject_once` or `reject_always`.
    pub kind: String,
}

impl PermissionOption {
    pub fn allows(&self) -> bool {
        self.kind.starts_with("allow")
    }
}

/// What a client asks the agent to do.
#[derive(Clone, Debug, PartialEq)]
pub enum AgentCommand {
    /// Send a user message.
    Prompt(String),
    /// Answer a permission request: `Some(option id)`, or `None` to cancel it.
    Permission { request_id: Value, option_id: Option<String> },
    /// Stop the current turn.
    Cancel,
}
