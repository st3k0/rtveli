//! Rtveli's core: agents, channels, their sessions and history, behind one [`Core`].
//!
//! A client never talks to an agent program directly: it sends a [`Command`], reads state, and
//! calls `poll` when woken, through the [`Workspace`] trait, on this computer's [`Core`] or a
//! server's.
//! Every message and tool call is stored as it happens, so history survives a restart, and a new
//! agent session is told what came before by the [`prompt`] builder.

pub mod backup;
mod command;
mod conversation;
mod core;
pub mod demo;
pub mod git;
mod needs;
pub mod paths;
pub mod prompt;
mod schedule;
mod workspace;

pub use crate::command::{Command, CoreError, Outcome, PlanAnswer};
pub use crate::core::{Core, MAX_HANDOFF_DEPTH, MAX_HANDOFFS_PER_HOUR, Status, Usage, Waiting, WaitingKind, WorkId};
pub use crate::needs::Need;
pub use crate::workspace::{
    AgentState, Asking, BranchState, ChannelMessages, ChannelState, EarlierMessages, Place, Posted, Preview,
    ProviderModels, ProviderUsage, Seen, SessionState, Snapshot, Ticket, WorkflowState, Workspace, time_in,
};
pub use jiff::tz::TimeZone;
pub use rtveli_agents::browse::INSTALL_PAGE as BROWSE_INSTALL_PAGE;
pub use rtveli_agents::{SessionEvent, ToolCallUpdate, Wake};
pub use rtveli_model as model;
