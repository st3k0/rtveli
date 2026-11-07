//! Provider adapters: start an agent program and talk to it.
//!
//! Two kinds of provider sit behind one [`Session`] with the same [`SessionEvent`]s and
//! [`SessionCommand`]s: ACP agent programs (Claude Code and Codex through their adapters, or any
//! other ACP agent), in [`acp`], and Ollama's HTTP chat API, in `ollama`.

pub mod acp;
mod event;
mod launch;
mod ollama;
mod session;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use event::{SessionCommand, SessionEvent, ToolCallUpdate};
pub use launch::{
    AcpLaunch, CLAUDE_ACP_PACKAGE, CODEX_ACP_PACKAGE, Launch, LaunchError, McpServer, OLLAMA_DEFAULT_URL, OllamaLaunch,
};
pub use session::{Session, Wake, spawn};
