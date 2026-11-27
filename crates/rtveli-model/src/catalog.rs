//! The Marketplace's catalog: apps (MCP servers agents call), ready-made agents, and skills,
//! curated in `assets/catalog.json` and shipped with Rtveli. Both clients show the same file.

use serde::{Deserialize, Serialize};

use crate::{Look, McpServerSpec, SkillSpec};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalog {
    pub apps: Vec<CatalogApp>,
    pub agents: Vec<CatalogAgent>,
    pub skills: Vec<CatalogSkill>,
}

/// An MCP server agents can call, added to the agents chosen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogApp {
    pub id: String,
    pub name: String,
    /// One line on what it lets agents do.
    pub about: String,
    pub publisher: String,
    pub homepage: String,
    pub mcp: McpServerSpec,
    /// Environment variables the server reads: secrets in the vault, or variables set where
    /// Rtveli runs (its keys stay out of the agents' settings).
    #[serde(default)]
    pub needs: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
}

/// Where an app's [`needs`](CatalogApp::needs) stand: set in the vault, set in the environment
/// Rtveli runs in, or missing. Clients show it when an app is added.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSecrets {
    /// The app's id in the catalog.
    pub app: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vault: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub environment: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub missing: Vec<String>,
}

/// A ready-made agent: its name, what it's for, its instructions and how it looks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogAgent {
    pub id: String,
    pub name: String,
    pub about: String,
    pub instructions: String,
    pub look: Look,
}

/// A skill to add to the workspace.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CatalogSkill {
    pub id: String,
    #[serde(flatten)]
    pub skill: SkillSpec,
}

impl Catalog {
    pub fn app(&self, id: &str) -> Option<&CatalogApp> {
        self.apps.iter().find(|a| a.id == id)
    }

    pub fn agent(&self, id: &str) -> Option<&CatalogAgent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn skill(&self, id: &str) -> Option<&CatalogSkill> {
        self.skills.iter().find(|s| s.id == id)
    }
}
