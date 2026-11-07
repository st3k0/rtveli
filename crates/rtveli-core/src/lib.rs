//! Rtveli's core: agents, channels, their sessions and history, behind one [`Core`].
//!
//! The window (and later the web and phone clients) never talks to an agent program directly:
//! it sends a [`Command`], reads state from the [`Core`], and calls [`Core::poll`] when woken.
//! Every message and tool call is stored as it happens, so history survives a restart, and a new
//! agent session is told what came before by the [`prompt`] builder.

mod command;
mod conversation;
mod core;
pub mod demo;
pub mod paths;
pub mod prompt;
mod schedule;

pub use crate::command::{Command, CoreError, Outcome};
pub use crate::core::{Core, MAX_HANDOFF_DEPTH, MAX_HANDOFFS_PER_HOUR, Status, Usage};
pub use jiff::tz::TimeZone;
pub use rtveli_agents::{SessionEvent, ToolCallUpdate, Wake};
pub use rtveli_model as model;
