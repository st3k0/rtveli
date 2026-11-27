//! Provider adapters: start an agent session and talk to it.
//!
//! Three kinds of provider sit behind one [`Session`] with the same [`SessionEvent`]s and
//! [`SessionCommand`]s:
//! - ACP agent programs ([`acp`]): Claude Code through its adapter, the Gemini CLI, or any ACP
//!   agent as a custom command;
//! - Codex, through its own app-server protocol (`codex`);
//! - chat models behind an HTTP API (`http`): Ollama and OpenAI-compatible servers.

pub mod acp;
pub mod browse;
pub mod checkup;
mod codex;
mod event;
mod http;
mod launch;
mod limits;
mod plan_usage;
mod process;
mod rpc;
pub mod scripted;
mod session;
#[cfg(feature = "test-support")]
pub mod test_support;

pub use event::{SessionCommand, SessionEvent, Summary, ToolCallUpdate};
pub use launch::{
    AcpLaunch, CLAUDE_ACP_PACKAGE, CODEX_PROGRAM, CodexLaunch, Env, GEMINI_CLI_PACKAGE, HttpApi, HttpLaunch, Launch,
    LaunchError, McpServer, OLLAMA_DEFAULT_URL,
};
pub use limits::{is_limit_error, limit_resets_at};
pub use session::{Session, Wake, spawn};
