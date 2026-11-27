//! Rtveli's team tools, which let any agent (whatever its provider) work with the others in its
//! channel: hand off a task, post a message, read the channel, see who is there.
//!
//! The agent program starts `rtveli-mcp`, a small MCP server over stdio ([`shim`]). It lists the
//! tools ([`tools`]) and forwards each call over a local TCP socket to the core's [`Hub`], with a
//! per-session token that says which agent in which channel is calling. The core runs the tool
//! and answers.
//!
//! ```text
//! agent ──stdio MCP──► rtveli-mcp ──TCP, one line each way──► Hub (in the app) ──► Core
//! ```

mod hub;
pub mod shim;
pub mod tools;

pub use hub::{Call, Hub, new_token};

/// The MCP server's name. Agents prefix its tools with it (`mcp__rtveli__handoff`).
pub const SERVER_NAME: &str = "rtveli";
/// Environment variables that tell `rtveli-mcp` where the hub is and who it speaks for.
pub const ENV_ADDR: &str = "RTVELI_HUB_ADDR";
pub const ENV_TOKEN: &str = "RTVELI_HUB_TOKEN";
/// Set to `1` for a session that may use the browser panel: its tools are listed too.
pub const ENV_PAGES: &str = "RTVELI_HUB_PAGES";
/// Set to `1` for a session inside a thread: tools that start threads aren't listed.
pub const ENV_THREAD: &str = "RTVELI_HUB_THREAD";

/// Whether this `rtveli-mcp` lists the browser panel's tools ([`ENV_PAGES`]).
pub fn pages_from_env() -> bool {
    std::env::var(ENV_PAGES).is_ok_and(|v| v == "1")
}

/// Whether this `rtveli-mcp` serves a session inside a thread ([`ENV_THREAD`]).
pub fn thread_from_env() -> bool {
    std::env::var(ENV_THREAD).is_ok_and(|v| v == "1")
}
