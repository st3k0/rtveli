//! The palette (Cmd+K): go to a chat, an agent or a workflow by name, start something new, or
//! find what was said, by typing. The arrow keys choose, Return goes, Escape closes.

use rtveli_core::model::{AgentId, ChannelId, ChannelKind, SearchHit, Timestamp, WorkflowId};
use rtveli_i18n::{tr, trf};
use rune::{TextEdit, Tx};

use super::{App, Pane, focused};

/// The fewest characters a search of what was said needs.
const SEARCH_FROM: usize = 2;
/// The most names listed above the messages.
const NAMES: usize = 8;

pub struct Palette {
    pub query: TextEdit,
    /// The highlighted item.
    pub chosen: usize,
    /// Messages that match the query, or why the search failed.
    pub hits: Result<Vec<SearchHit>, String>,
}

/// Where an item goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    Channel(ChannelId),
    Agent(AgentId),
    /// A side question to an agent of the open chat.
    Aside(AgentId),
    Workflow(WorkflowId),
    /// A message, in its channel.
    Message(SearchHit),
    NewAgent,
    NewChannel,
    NewTask,
    NewWorkflow,
    ImportWorkflow,
    Settings,
    Usage,
    ToggleLeft,
    ToggleRight,
    /// Settings → About, looking for a new version.
    CheckUpdates,
    RestartToUpdate,
}

/// One line of the palette.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub target: Target,
    pub title: String,
    pub detail: String,
}

impl App {
    /// Cmd+K: open the palette, or close it.
    pub fn toggle_palette(&mut self) {
        if self.palette.is_some() {
            self.close_palette();
        } else {
            self.composer.focused = false;
            self.palette = Some(Palette { query: focused(""), chosen: 0, hits: Ok(Vec::new()) });
        }
    }

    pub fn close_palette(&mut self) {
        self.palette = None;
        self.composer.focused = self.pane == Pane::Chat;
    }

    /// The query changed: search again, and choose the first item.
    pub fn palette_edited(&mut self) {
        let Some(query) = self.palette.as_ref().map(|p| p.query.text.trim().to_string()) else { return };
        let hits = if query.chars().count() >= SEARCH_FROM {
            self.core.search(&query).map_err(|e| e.to_string())
        } else {
            Ok(Vec::new())
        };
        if let Some(palette) = &mut self.palette {
            palette.hits = hits;
            palette.chosen = 0;
        }
    }

    /// Move the highlight by `by` items, wrapping around.
    pub fn palette_move(&mut self, by: isize) {
        let count = self.palette_items().len();
        if let Some(palette) = &mut self.palette
            && count > 0
        {
            palette.chosen = (palette.chosen as isize + by).rem_euclid(count as isize) as usize;
        }
    }

    /// What the palette lists for its query: with none, recent chats and things to start; else
    /// what's named like it, then messages that say it.
    pub fn palette_items(&self) -> Vec<Item> {
        let Some(palette) = &self.palette else { return Vec::new() };
        let query = palette.query.text.trim().to_lowercase();
        let named = |name: &str| query.is_empty() || name.to_lowercase().contains(&query);
        let mut chats: Vec<(Option<Timestamp>, Item)> = Vec::new();
        for channel in self.core.channels() {
            let at = self.core.preview(channel.id).map(|p| p.at);
            match channel.kind {
                ChannelKind::Group if named(channel.name()) => chats.push((
                    at,
                    Item {
                        target: Target::Channel(channel.id),
                        title: format!("# {}", channel.name()),
                        detail: if channel.spec.topic.is_empty() { tr("Channel") } else { channel.spec.topic.clone() },
                    },
                )),
                ChannelKind::Direct => {
                    let Some(agent) = channel.spec.members.first().and_then(|&a| self.core.agent(a)) else { continue };
                    if named(agent.name()) {
                        let runs_on = self.core.active_provider(agent.id).map(|p| p.describe()).unwrap_or_default();
                        chats.push((
                            at,
                            Item {
                                target: Target::Agent(agent.id),
                                title: agent.name().to_string(),
                                detail: trf("Agent · {provider}", &[("provider", &runs_on)]),
                            },
                        ));
                    }
                }
                ChannelKind::Group => {}
            }
        }
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.0));
        let mut items: Vec<Item> = chats.into_iter().map(|(_, item)| item).collect();
        items.extend(self.core.workflows().iter().filter(|w| named(w.name())).map(|w| Item {
            target: Target::Workflow(w.id),
            title: w.name().to_string(),
            detail: tr("Workflow"),
        }));
        let manage = self.core.place().can_manage();
        let actions = [
            (Target::NewAgent, tr("New agent"), manage),
            (Target::NewChannel, tr("New channel"), manage),
            (Target::NewTask, tr("New task"), manage),
            (Target::NewWorkflow, tr("New workflow"), manage),
            (Target::ImportWorkflow, tr("Import a workflow…"), manage),
            (Target::Settings, tr("Settings"), true),
            (Target::Usage, tr("Usage"), true),
            (Target::ToggleLeft, if self.left.is_open() { tr("Hide the list") } else { tr("Show the list") }, true),
            (Target::ToggleRight, if self.right_shown() { tr("Hide details") } else { tr("Show details") }, true),
            (Target::RestartToUpdate, tr("Restart to update"), self.update_ready().is_some()),
            (Target::CheckUpdates, tr("Check for updates"), self.updates_offered()),
        ];
        items.truncate(if query.is_empty() { 6 } else { NAMES });
        // Asking on the side is about the open chat, so it lists only its agents.
        if self.pane == Pane::Chat
            && let Some(channel) = self.selected_channel()
        {
            for agent in channel.spec.members.iter().filter_map(|&a| self.core.agent(a)) {
                let title = trf("Ask {name} on the side…", &[("name", agent.name())]);
                if named(&title) {
                    items.push(Item { target: Target::Aside(agent.id), title, detail: tr("Action") });
                }
            }
        }
        items.extend(
            actions
                .into_iter()
                .filter(|(_, title, allowed)| *allowed && named(title.as_str()))
                .map(|(target, title, _)| Item { target, title, detail: tr("Action") }),
        );
        if let Ok(hits) = &palette.hits {
            let now = Timestamp::now();
            items.extend(hits.iter().map(|hit| {
                let who = match &hit.author {
                    rtveli_core::model::Author::Agent(a) => a.name.clone(),
                    rtveli_core::model::Author::Person(p) => p.name.clone(),
                    rtveli_core::model::Author::User => tr("You"),
                    rtveli_core::model::Author::System => "Rtveli".into(),
                };
                let when = crate::ui::time::short(hit.at, now);
                let detail = match self.core.channel(hit.channel) {
                    Some(c) if c.kind == ChannelKind::Group => trf(
                        "{name} in #{channel} \u{b7} {time}",
                        &[("name", &who), ("channel", c.name()), ("time", &when)],
                    ),
                    _ => format!("{who} \u{b7} {when}"),
                };
                Item {
                    target: Target::Message(hit.clone()),
                    title: hit.runs().into_iter().map(|(text, _)| text).collect(),
                    detail,
                }
            }));
        }
        items
    }

    /// Go where the chosen item (or `index`) goes, and close the palette.
    pub fn palette_go(&mut self, index: Option<usize>, tx: &mut Tx) {
        let Some(chosen) = index.or_else(|| self.palette.as_ref().map(|p| p.chosen)) else { return };
        let Some(item) = self.palette_items().into_iter().nth(chosen) else { return };
        self.close_palette();
        match item.target {
            Target::Channel(channel) => self.open_channel(channel),
            Target::Agent(agent) => self.open_agent(agent),
            Target::Aside(agent) => self.ask_on_the_side(agent),
            Target::Workflow(workflow) => self.edit_workflow(workflow),
            Target::NewAgent => self.new_agent(),
            Target::NewChannel => self.new_channel(),
            Target::NewTask => self.new_task(),
            Target::NewWorkflow => self.new_workflow(),
            Target::ImportWorkflow => self.new_workflow_from_file(tx),
            Target::Settings => self.open_settings(),
            Target::Usage => self.open_usage(),
            Target::ToggleLeft => self.toggle_left(),
            Target::ToggleRight => self.toggle_right(),
            Target::CheckUpdates => self.check_for_updates_in_about(),
            Target::RestartToUpdate => self.restart_to_update(),
            Target::Message(hit) => {
                self.open_channel(hit.channel);
                // Further back than what's held: bring everything back to it first.
                if let Err(e) = self.core.load_earlier_to(hit.channel, hit.message) {
                    self.error = Some(e.to_string());
                }
                self.highlight = Some(hit.message);
                tx.scroll_center_in("conversation", format!("message-{}", hit.message.0));
            }
        }
    }
}
