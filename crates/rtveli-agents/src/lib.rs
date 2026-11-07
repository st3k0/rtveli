//! Provider adapters: start an agent program and talk to it.
//!
//! Every provider Rtveli supports today is an ACP agent program (Claude Code and Codex through
//! their adapters, or any other ACP agent), so there is one client, in [`acp`]. HTTP providers
//! (Ollama, OpenAI-compatible) will sit next to it behind the same [`SessionEvent`] and
//! [`SessionCommand`] types.

pub mod acp;
mod event;
mod launch;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use acp::{Session, Wake, spawn};
pub use event::{SessionCommand, SessionEvent, ToolCallUpdate};
pub use launch::{CLAUDE_ACP_PACKAGE, CODEX_ACP_PACKAGE, Launch, LaunchError};
