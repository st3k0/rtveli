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
mod vault;
pub mod workflow_file;
mod workspace;

pub use crate::command::{Command, CoreError, Outcome, PlanAnswer, SecretReply};
pub use crate::core::{
    BrowseWork, CompactHow, Compaction, Core, GitHubItem, GitHubLister, GitHubQuery, HookPost, MAX_HANDOFF_DEPTH,
    MAX_HANDOFFS_PER_HOUR, PageCall, SideQuestion, SideState, Status, Usage, Waiting, WaitingKind, WorkId, site_of,
    site_rule,
};
pub use crate::needs::Need;
pub use crate::workspace::{
    AccountState, AgentState, Asking, BranchState, ChannelMessages, ChannelState, EarlierMessages, OwnSignIn, Place,
    Posted, Preview, ProviderModels, ProviderUsage, Seen, SessionState, Snapshot, ThreadInfo, Ticket, WorkflowState,
    Workspace, time_in,
};
pub use jiff::tz::TimeZone;
pub use rtveli_agents::browse::INSTALL_PAGE as BROWSE_INSTALL_PAGE;
pub use rtveli_agents::{SessionEvent, Summary, ToolCallUpdate, Wake};
pub use rtveli_model as model;

/// The Marketplace's catalog, as shipped in `assets/catalog.json`. A file that doesn't read is a
/// bug the catalog's test catches; here it means an empty Marketplace rather than no window.
pub fn catalog() -> &'static model::Catalog {
    static CATALOG: std::sync::OnceLock<model::Catalog> = std::sync::OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(CATALOG_JSON).unwrap_or_else(|error| {
            tracing::error!(%error, "the catalog doesn't read");
            model::Catalog::default()
        })
    })
}

/// The catalog as shipped, for the server to serve as it is.
pub const CATALOG_JSON: &str = include_str!("../../../assets/catalog.json");

#[cfg(test)]
mod catalog_tests {
    use std::collections::HashSet;

    /// Every listing is one Rtveli can use: each app's server is a valid MCP server, each skill a
    /// valid skill, each agent a valid agent; and ids are unique within their kind.
    #[test]
    fn the_catalog_lists_only_what_rtveli_can_use() {
        let catalog: crate::model::Catalog = serde_json::from_str(super::CATALOG_JSON).unwrap();
        assert!(!catalog.apps.is_empty() && !catalog.agents.is_empty() && !catalog.skills.is_empty());
        for app in &catalog.apps {
            assert_eq!(app.mcp.validate(), Ok(()), "{}", app.id);
            for need in &app.needs {
                assert_eq!(crate::model::Secret::validate_name(need), Ok(()), "{}: {need}", app.id);
            }
            // What its headers name, it says it needs, so the Marketplace can ask for it.
            for header in &app.mcp.headers {
                for name in crate::model::secret_refs(&header.value) {
                    assert!(app.needs.iter().any(|n| n == name), "{}: {name} isn't in its needs", app.id);
                }
            }
        }
        for skill in &catalog.skills {
            assert_eq!(skill.skill.validate(), Ok(()), "{}", skill.id);
        }
        for agent in &catalog.agents {
            let spec = crate::model::AgentSpec {
                name: agent.name.clone(),
                instructions: agent.instructions.clone(),
                folder: "/tmp/x".into(),
                look: Some(agent.look),
                ..crate::model::AgentSpec::default()
            };
            assert_eq!(spec.validate(), Ok(()), "{}", agent.id);
        }
        let unique = |ids: Vec<&str>| ids.iter().collect::<HashSet<_>>().len() == ids.len();
        assert!(unique(catalog.apps.iter().map(|a| a.id.as_str()).collect()));
        assert!(unique(catalog.agents.iter().map(|a| a.id.as_str()).collect()));
        assert!(unique(catalog.skills.iter().map(|s| s.id.as_str()).collect()));
    }
}
