//! Rtveli's domain types, shared by every crate and, later, every client (web, phone).
//!
//! Plain data with serde derives and validation, and no I/O, so they can cross a process or
//! network boundary unchanged.

mod agent;
mod channel;
mod mention;
mod message;
mod permission;
mod time;

pub use agent::{Agent, AgentId, AgentSpec, ModelOption, Provider, ProviderKind, SpecError};
pub use channel::{Channel, ChannelError, ChannelId, ChannelKind, ChannelSpec};
pub use mention::{MENTION_ALL, mentions};
pub use message::{AgentRef, Author, FileEdit, Message, MessageBody, MessageId, ToolCall, ToolStatus};
pub use permission::{PermissionKind, PermissionOption, PermissionRequest, RequestId};
pub use time::Timestamp;
