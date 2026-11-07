//! Rtveli core.
//!
//! M0 scope: start one agent program (Claude Code through its ACP adapter, or any other ACP
//! agent), stream its replies as [`AgentEvent`]s and accept [`AgentCommand`]s back. The UI never
//! talks to the agent directly; it only sends commands and reads events, so a phone or web client
//! can later use the same stream.

pub mod acp;
mod event;

pub use acp::{AgentConfig, AgentHandle, Wake, spawn_agent};
pub use event::{AgentCommand, AgentEvent, PermissionOption, PermissionRequest};
