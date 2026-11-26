//! The Marketplace: apps (MCP servers) to add to agents, ready-made agents to start from, and
//! skills to add, from the catalog shipped with Rtveli. Adding goes through the same commands as
//! the agent editor and Settings, so it works on a server too.

use rtveli_core::Command;
use rtveli_core::model::AgentId;
use rune::TextEdit;

use super::{App, Pane};

/// Which listings the Marketplace shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MarketTab {
    #[default]
    Apps,
    Agents,
    Skills,
}

impl MarketTab {
    pub const ALL: [MarketTab; 3] = [MarketTab::Apps, MarketTab::Agents, MarketTab::Skills];
}

/// The Marketplace as it's being looked at.
#[derive(Clone, Debug, Default)]
pub struct MarketView {
    pub tab: MarketTab,
    pub search: TextEdit,
    /// The app whose card is open to choose agents for it.
    pub open: Option<String>,
    /// The agents chosen for the open app.
    pub picked: Vec<AgentId>,
}

impl App {
    /// A logo in its own colours (an SVG, as `bytes`) for `size` points: rasterized off the
    /// window's thread once for each name and size, at 2× as thumbnails are, so it stays sharp on
    /// a Retina screen and uses its smaller copy elsewhere. It paints nothing until it's ready, and
    /// the window wakes when it is. `None` if it couldn't be drawn, so the card shows its letter.
    pub fn colour_logo(&self, name: &'static str, bytes: &'static [u8], size: f32) -> Option<rune::Pixels> {
        let mut logos = self.logos.borrow_mut();
        let image = logos.entry((name, size.to_bits())).or_insert_with(|| {
            let mut images = self.images.borrow_mut();
            let cache = images.get_or_insert_with(|| rune::ImageCache::new(self.wake.clone()));
            cache.svg(bytes, size, 2.0)
        });
        image.error().is_none().then(|| image.pixels().clone())
    }

    pub fn open_market(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.pane = Pane::Market;
        self.error = None;
        self.menu = None;
    }

    pub fn set_market_tab(&mut self, tab: MarketTab) {
        self.market.tab = tab;
        self.market.open = None;
    }

    /// Open an app's card to choose agents for it, or close it again.
    pub fn toggle_market_app(&mut self, id: &str) {
        self.market.picked.clear();
        self.market.open = if self.market.open.as_deref() == Some(id) { None } else { Some(id.to_string()) };
    }

    pub fn toggle_market_agent(&mut self, agent: AgentId) {
        if let Some(i) = self.market.picked.iter().position(|&a| a == agent) {
            self.market.picked.remove(i);
        } else {
            self.market.picked.push(agent);
        }
    }

    /// The agents that already call the app's server, by its name.
    pub fn agents_with_app(&self, id: &str) -> Vec<AgentId> {
        let Some(app) = rtveli_core::catalog().app(id) else { return Vec::new() };
        self.core
            .agents()
            .iter()
            .filter(|a| a.spec.mcp_servers.iter().any(|m| m.name.eq_ignore_ascii_case(&app.mcp.name)))
            .map(|a| a.id)
            .collect()
    }

    /// Add the app's server to each agent chosen that doesn't have it yet.
    pub fn add_app(&mut self, id: &str) {
        let Some(app) = rtveli_core::catalog().app(id) else { return };
        let has = self.agents_with_app(id);
        for agent in std::mem::take(&mut self.market.picked) {
            if has.contains(&agent) {
                continue;
            }
            let Some(mut spec) = self.core.agent(agent).map(|a| a.spec.clone()) else { continue };
            spec.mcp_servers.push(app.mcp.clone());
            if let Err(e) = self.core.execute(Command::UpdateAgent { agent, spec }) {
                self.error = Some(e.to_string());
                return;
            }
        }
        self.market.open = None;
    }

    /// Whether the workspace has a skill by the catalog skill's name.
    pub fn has_skill(&self, id: &str) -> bool {
        rtveli_core::catalog()
            .skill(id)
            .is_some_and(|s| self.core.skills().iter().any(|have| have.spec.name == s.skill.name))
    }

    /// Add a skill from the catalog, once.
    pub fn add_skill(&mut self, id: &str) {
        let Some(skill) = rtveli_core::catalog().skill(id) else { return };
        if self.has_skill(id) {
            return;
        }
        if let Err(e) = self.core.execute(Command::CreateSkill { spec: skill.skill.clone() }) {
            self.error = Some(e.to_string());
        }
    }

    /// Start a new agent from the catalog's `index`th: the agent page, filled in.
    pub fn use_catalog_agent(&mut self, index: usize) {
        self.new_agent();
        if self.pane == Pane::AgentEditor {
            self.take_template(index);
        }
    }
}
