//! The Marketplace: apps (MCP servers) to add to agents, ready-made agents to start from, and
//! skills to add, from the catalog shipped with Rtveli. Adding goes through the same commands as
//! the agent editor and Settings, so it works on a server too.

use std::collections::{BTreeMap, HashSet};

use rtveli_core::Command;
use rtveli_core::model::{AgentId, SecretValue};
use rune::TextEdit;

use super::{App, Pane, scope_with, value_field};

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
    /// Values typed for the keys the open app needs that aren't set, by name. They go once the
    /// app is added or its card closes.
    pub secrets: BTreeMap<String, TextEdit>,
    /// The key whose value shows as typed.
    pub revealed: Option<String>,
    /// Keys already set, kept for other agents, that the picked agents shouldn't get too.
    pub unshared: HashSet<String>,
    /// Why the open app wasn't added, in the core's words.
    pub error: Option<String>,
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
        if let Some(open) = self.market.open.clone() {
            self.toggle_market_app(&open);
        }
    }

    /// Open an app's card to choose agents for it, or close it again.
    pub fn toggle_market_app(&mut self, id: &str) {
        self.market.picked.clear();
        self.market.secrets.clear();
        self.market.revealed = None;
        self.market.unshared.clear();
        self.market.error = None;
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

    /// The field for a key the open app needs.
    pub fn market_secret(&mut self, name: &str) -> &mut TextEdit {
        self.market.secrets.entry(name.to_string()).or_insert_with(value_field)
    }

    pub fn toggle_market_secret_shown(&mut self, name: &str) {
        let shown = self.market.revealed.as_deref() == Some(name);
        self.market.revealed = (!shown).then(|| name.to_string());
    }

    /// Let the picked agents use a key that's kept for others, or not.
    pub fn toggle_market_share(&mut self, name: &str) {
        if !self.market.unshared.remove(name) {
            self.market.unshared.insert(name.to_string());
        }
    }

    /// Add the app to the agents chosen, in one step with the keys it needs: those typed are
    /// saved for those agents, and those kept for others are shared with them unless unticked.
    /// If a key can't be saved, nothing is added.
    pub fn add_app(&mut self, id: &str) {
        let Some(app) = rtveli_core::catalog().app(id) else { return };
        let agents = self.market.picked.clone();
        if agents.is_empty() {
            return;
        }
        let vault = self.core.secrets();
        let mut first = Vec::new();
        let mut typed = BTreeMap::new();
        for name in &app.needs {
            let value = self.market.secrets.get(name).map(|t| t.text.trim().to_string()).unwrap_or_default();
            match vault.iter().find(|s| &s.name == name) {
                // One that can't be read is set again for these agents too.
                Some(secret) if secret.unreadable && !value.is_empty() => first.push(Command::SetSecret {
                    name: name.clone(),
                    value: SecretValue::new(value),
                    scope: scope_with(&secret.scope, &agents),
                }),
                Some(secret)
                    if !secret.unreadable
                        && !self.market.unshared.contains(name)
                        && agents.iter().any(|&a| !secret.scope.allows(a)) =>
                {
                    first.push(Command::ScopeSecret { secret: secret.id, scope: scope_with(&secret.scope, &agents) })
                }
                Some(_) => {}
                None if !value.is_empty() => {
                    typed.insert(name.clone(), SecretValue::new(value));
                }
                None => {}
            }
        }
        for command in first {
            if let Err(e) = self.core.execute(command) {
                self.market.error = Some(e.to_string());
                self.market.revealed = None;
                return;
            }
        }
        if let Err(e) = self.core.execute(Command::AddApp { app: id.to_string(), agents, secrets: typed }) {
            self.market.error = Some(e.to_string());
            self.market.revealed = None;
            return;
        }
        tracing::info!(app = id, "added an app from the Marketplace");
        self.toggle_market_app(id);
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
