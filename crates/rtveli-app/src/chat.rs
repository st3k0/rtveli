//! The conversation the window shows, built from agent events. No UI code here, so the same
//! rules can later move into the core for the web and phone clients.

use std::collections::HashMap;

use rune::TextEdit;
use rtveli_core::{AgentEvent, AgentHandle, PermissionOption, PermissionRequest};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Phase {
    Starting,
    Ready,
    Working,
    Stopped,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    User,
    Agent,
    Thought,
    Tool { status: String },
    Notice,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: u64,
    pub kind: Kind,
    pub text: String,
}

pub struct State {
    pub input: TextEdit,
    pub items: Vec<Item>,
    pub agent: Option<AgentHandle>,
    pub agent_name: String,
    pub phase: Phase,
    pub permission: Option<PermissionRequest>,
    /// Tool call id → the item showing it.
    tools: HashMap<String, u64>,
    /// The item receiving streamed text, if the last thing that arrived was text.
    streaming: Option<u64>,
    next_id: u64,
}

impl State {
    pub fn new(agent_name: String) -> State {
        let mut input = TextEdit::new("");
        input.focused = true;
        State {
            input,
            items: Vec::new(),
            agent: None,
            agent_name,
            phase: Phase::Starting,
            permission: None,
            tools: HashMap::new(),
            streaming: None,
            next_id: 0,
        }
    }

    pub fn push(&mut self, kind: Kind, text: impl Into<String>) -> u64 {
        self.next_id += 1;
        self.items.push(Item { id: self.next_id, kind, text: text.into() });
        self.next_id
    }

    /// The user sent `message`; the agent is now working on it.
    pub fn sent(&mut self, message: String) {
        self.streaming = None;
        self.push(Kind::User, message);
        self.phase = Phase::Working;
    }

    pub fn apply(&mut self, event: AgentEvent) {
        match event {
            AgentEvent::Starting => self.phase = Phase::Starting,
            AgentEvent::Ready { .. } => self.phase = Phase::Ready,
            AgentEvent::MessageChunk(text) => self.stream(Kind::Agent, &text),
            AgentEvent::ThoughtChunk(text) => self.stream(Kind::Thought, &text),
            AgentEvent::ToolCall { id, title, status, .. } => {
                self.streaming = None;
                let item = self.push(Kind::Tool { status }, title);
                self.tools.insert(id, item);
            }
            AgentEvent::ToolCallUpdate { id, title, status } => {
                let Some(&item) = self.tools.get(&id) else { return };
                if let Some(item) = self.items.iter_mut().find(|i| i.id == item) {
                    if let Some(title) = title.filter(|t| !t.is_empty()) {
                        item.text = title;
                    }
                    if let Some(status) = status {
                        item.kind = Kind::Tool { status };
                    }
                }
            }
            AgentEvent::Plan(steps) if !steps.is_empty() => {
                self.streaming = None;
                self.push(Kind::Notice, format!("Plan: {}", steps.join(" → ")));
            }
            AgentEvent::PermissionRequest(req) => self.permission = Some(req),
            AgentEvent::TurnEnded { stop_reason } => {
                self.streaming = None;
                self.permission = None;
                if self.phase != Phase::Stopped {
                    self.phase = Phase::Ready;
                }
                if stop_reason != "end_turn" {
                    self.push(Kind::Notice, format!("Turn ended: {}", stop_reason.replace('_', " ")));
                }
            }
            AgentEvent::Error(message) => {
                self.streaming = None;
                self.push(Kind::Notice, message);
            }
            AgentEvent::Exited(code) => {
                self.phase = Phase::Stopped;
                self.permission = None;
                let how = code.map_or("".into(), |c| format!(" (exit code {c})"));
                self.push(Kind::Notice, format!("{} stopped{how}.", self.agent_name));
            }
            AgentEvent::Plan(_) | AgentEvent::Usage { .. } => {}
        }
    }

    /// Append to the item being streamed when it is the same kind; otherwise start a new one.
    fn stream(&mut self, kind: Kind, text: &str) {
        if let Some(id) = self.streaming
            && let Some(item) = self.items.iter_mut().find(|i| i.id == id)
            && item.kind == kind
        {
            item.text.push_str(text);
            return;
        }
        let id = self.push(kind, text);
        self.streaming = Some(id);
    }
}

/// Headless scene: a short finished conversation.
pub fn scene_chat(s: &mut State) {
    s.phase = Phase::Ready;
    s.sent("What does this project do? Answer in two sentences.".into());
    s.apply(AgentEvent::ToolCall { id: "t1".into(), title: "Read README.md".into(), kind: "read".into(), status: "pending".into() });
    s.apply(AgentEvent::ToolCallUpdate { id: "t1".into(), title: None, status: Some("completed".into()) });
    for chunk in ["Rtveli is a desktop app where a team of AI agents ", "works together in shared channels. ",
        "It runs Claude Code, Codex and others on your own computer."] {
        s.apply(AgentEvent::MessageChunk(chunk.into()));
    }
    s.apply(AgentEvent::TurnEnded { stop_reason: "end_turn".into() });
}

/// Headless scene: the agent is mid-turn and waiting for approval.
pub fn scene_permission(s: &mut State) {
    scene_chat(s);
    s.sent("Run the tests.".into());
    s.apply(AgentEvent::MessageChunk("I'll run the test suite.".into()));
    s.apply(AgentEvent::ToolCall { id: "t2".into(), title: "cargo test".into(), kind: "execute".into(), status: "pending".into() });
    s.apply(AgentEvent::PermissionRequest(PermissionRequest {
        request_id: serde_json::json!(7),
        title: "cargo test".into(),
        options: vec![
            PermissionOption { id: "allow".into(), name: "Allow once".into(), kind: "allow_once".into() },
            PermissionOption { id: "always".into(), name: "Always allow".into(), kind: "allow_always".into() },
            PermissionOption { id: "reject".into(), name: "Reject".into(), kind: "reject_once".into() },
        ],
    }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(s: &State) -> Vec<(Kind, String)> {
        s.items.iter().map(|i| (i.kind.clone(), i.text.clone())).collect()
    }

    #[test]
    fn chunks_join_into_one_reply_until_something_else_arrives() {
        let mut s = State::new("Ada".into());
        s.apply(AgentEvent::Ready { session_id: "x".into() });
        s.sent("hi".into());
        s.apply(AgentEvent::ThoughtChunk("Let me ".into()));
        s.apply(AgentEvent::ThoughtChunk("look.".into()));
        s.apply(AgentEvent::MessageChunk("Hel".into()));
        s.apply(AgentEvent::MessageChunk("lo".into()));
        s.apply(AgentEvent::ToolCall { id: "t".into(), title: "ls".into(), kind: "execute".into(), status: "pending".into() });
        s.apply(AgentEvent::MessageChunk("Done".into()));
        assert_eq!(
            texts(&s),
            vec![
                (Kind::User, "hi".into()),
                (Kind::Thought, "Let me look.".into()),
                (Kind::Agent, "Hello".into()),
                (Kind::Tool { status: "pending".into() }, "ls".into()),
                (Kind::Agent, "Done".into()),
            ]
        );
        assert_eq!(s.phase, Phase::Working);
    }

    #[test]
    fn tool_updates_change_the_existing_row() {
        let mut s = State::new("Ada".into());
        s.apply(AgentEvent::ToolCall { id: "t".into(), title: "Read".into(), kind: "read".into(), status: "pending".into() });
        s.apply(AgentEvent::ToolCallUpdate { id: "t".into(), title: Some("Read main.rs".into()), status: Some("completed".into()) });
        s.apply(AgentEvent::ToolCallUpdate { id: "unknown".into(), title: None, status: Some("failed".into()) });
        assert_eq!(texts(&s), vec![(Kind::Tool { status: "completed".into() }, "Read main.rs".into())]);
    }

    #[test]
    fn a_turn_end_clears_the_permission_and_notes_unusual_endings() {
        let mut s = State::new("Ada".into());
        scene_permission(&mut s);
        assert!(s.permission.is_some());
        s.apply(AgentEvent::TurnEnded { stop_reason: "cancelled".into() });
        assert!(s.permission.is_none());
        assert_eq!(s.phase, Phase::Ready);
        assert_eq!(s.items.last().map(|i| i.text.as_str()), Some("Turn ended: cancelled"));
    }

    #[test]
    fn an_exit_stops_the_session() {
        let mut s = State::new("Ada".into());
        s.apply(AgentEvent::Exited(Some(1)));
        s.apply(AgentEvent::TurnEnded { stop_reason: "error".into() });
        assert_eq!(s.phase, Phase::Stopped);
        assert_eq!(s.items.first().map(|i| i.text.as_str()), Some("Ada stopped (exit code 1)."));
    }
}
