//! Side questions: a person asks an agent something about the open chat, and only they see the
//! answer, on a card over the bottom of the chat. The question and its answer are the core's
//! (`Workspace::side_questions`); the window holds which cards are open in which chat and what's
//! typed in one.

use std::collections::HashMap;

use rtveli_core::model::{AgentId, ChannelId};
use rtveli_core::{Command, SideQuestion, SideState};
use rune::{Key, KeyEvent, TextEdit};

use super::{App, Followup, focused};

/// The side cards, as the window keeps them.
#[derive(Default)]
pub struct Asides {
    /// The cards open, by chat, in the order they opened.
    pub open: Vec<(ChannelId, AgentId)>,
    /// The card shown in each chat that has several.
    pub shown: HashMap<ChannelId, AgentId>,
    /// What's typed in the shown card's field.
    pub field: TextEdit,
    /// Answers a preview scene shows: previews start no agent program to answer, so the scene
    /// puts them here. Empty everywhere else.
    pub preview: Vec<SideQuestion>,
    /// Why the last question to an agent was refused.
    pub refused: HashMap<AgentId, String>,
}

impl App {
    /// The agents with a side card in `channel`, the most recently asked or opened last: any the
    /// core answers here that this window didn't open (asked from another window of the same
    /// person), then those opened here. Only agents still in the chat.
    pub fn aside_cards(&self, channel: ChannelId) -> Vec<AgentId> {
        let Some(members) = self.core.channel(channel).map(|c| c.spec.members.clone()) else { return Vec::new() };
        let opened: Vec<AgentId> = self.asides.open.iter().filter(|(c, _)| *c == channel).map(|(_, a)| *a).collect();
        let mut cards: Vec<AgentId> = self
            .core
            .side_questions()
            .iter()
            .filter(|q| q.channel == channel && !opened.contains(&q.agent))
            .map(|q| q.agent)
            .collect();
        cards.extend(opened);
        cards.retain(|a| members.contains(a) && self.core.agent(*a).is_some());
        cards
    }

    /// The card that shows in `channel`, if it has any.
    pub fn shown_aside(&self, channel: ChannelId) -> Option<AgentId> {
        let cards = self.aside_cards(channel);
        self.asides.shown.get(&channel).copied().filter(|a| cards.contains(a)).or_else(|| cards.last().copied())
    }

    /// The question asked of `agent` about `channel` and its answer so far, if one was.
    pub fn side_answer(&self, channel: ChannelId, agent: AgentId) -> Option<SideQuestion> {
        self.core
            .side_questions()
            .into_iter()
            .find(|q| q.agent == agent && q.channel == channel)
            .or_else(|| self.asides.preview.iter().find(|q| q.agent == agent && q.channel == channel).cloned())
    }

    /// Whether `agent` is answering a side question now.
    pub fn side_asking(&self, agent: AgentId) -> bool {
        self.core.side_questions().iter().any(|q| q.agent == agent && q.state == SideState::Asking)
    }

    /// Open `agent`'s side card in the open chat, with the keyboard in its field.
    pub fn open_aside(&mut self, agent: AgentId) {
        let Some(channel) = self.selected else { return };
        self.bring_forward(channel, agent);
        if self.asides.shown.insert(channel, agent) != Some(agent) {
            self.asides.field = TextEdit::default();
        }
        self.asides.field.focused = true;
        self.composer.focused = false;
    }

    /// From an agent's menu or the palette: its side card, in the open chat if it's there, else
    /// in its own chat.
    pub fn ask_on_the_side(&mut self, agent: AgentId) {
        self.menu = None;
        self.palette = None;
        let here = self.selected_channel().is_some_and(|c| c.spec.members.contains(&agent));
        if !here {
            self.open_agent(agent);
        }
        if self.selected_channel().is_some_and(|c| c.spec.members.contains(&agent)) {
            self.open_aside(agent);
        }
    }

    /// ⌥Return, or the message box's Ask on the side: what's typed goes to the one agent the
    /// message would, as a side question. With nothing typed it opens the card to ask in, and
    /// while that agent still answers it only shows its card.
    pub fn aside_from_composer(&mut self) {
        let Some(agent) = self.chip_agent() else { return };
        let text = self.composer.text.trim().to_string();
        self.open_aside(agent);
        if text.is_empty() || self.side_asking(agent) {
            return;
        }
        self.composer = TextEdit::new("");
        self.asides.field.focused = false;
        self.ask_aside(agent, text);
    }

    /// Ask what's typed in the shown card.
    pub fn submit_aside(&mut self) {
        let Some(channel) = self.selected else { return };
        let Some(agent) = self.shown_aside(channel) else { return };
        let text = self.asides.field.text.trim().to_string();
        if text.is_empty() || self.side_asking(agent) {
            return;
        }
        self.asides.field = focused("");
        self.ask_aside(agent, text);
    }

    /// Ask the question that stopped again.
    pub fn retry_aside(&mut self, agent: AgentId) {
        let Some(channel) = self.selected else { return };
        if let Some(asked) = self.side_answer(channel, agent) {
            self.ask_aside(agent, asked.question);
        }
    }

    /// The card most recently asked or opened comes last, and so shows by default.
    fn bring_forward(&mut self, channel: ChannelId, agent: AgentId) {
        self.asides.open.retain(|&card| card != (channel, agent));
        self.asides.open.push((channel, agent));
    }

    fn ask_aside(&mut self, agent: AgentId, text: String) {
        let Some(channel) = self.selected else { return };
        self.ask_aside_about(channel, agent, text, None);
    }

    /// Ask `agent` on the side about the chat, or about one of its threads.
    pub(super) fn ask_aside_about(
        &mut self,
        channel: ChannelId,
        agent: AgentId,
        text: String,
        thread: Option<rtveli_core::model::ThreadId>,
    ) {
        self.bring_forward(channel, agent);
        self.asides.refused.remove(&agent);
        self.post(
            Command::AskSideQuestion { channel, agent, text: text.clone(), thread },
            Followup::Aside { agent, text },
        );
    }

    /// The core refused a side question: the card says why, and the question comes back.
    pub(super) fn aside_refused(&mut self, agent: AgentId, text: String, why: String) {
        self.asides.refused.insert(agent, why);
        if self.asides.field.text.trim().is_empty() {
            self.asides.field = focused(&text);
        }
    }

    /// Stop the answer coming: what came stays on the card.
    pub fn stop_aside(&mut self, agent: AgentId) {
        self.post(Command::StopSideQuestion { agent }, Followup::Chat);
    }

    /// Close `agent`'s card in the open chat, stopping the answer if it's still coming. The answer
    /// isn't kept.
    pub fn close_aside(&mut self, agent: AgentId) {
        let Some(channel) = self.selected else { return };
        self.asides.open.retain(|&(c, a)| !(c == channel && a == agent));
        if self.asides.shown.get(&channel) == Some(&agent) {
            self.asides.shown.remove(&channel);
        }
        self.asides.refused.remove(&agent);
        self.asides.field = TextEdit::default();
        if self.core.side_questions().iter().any(|q| q.agent == agent && q.channel == channel) {
            self.post(Command::DismissSideQuestion { agent }, Followup::Chat);
        }
        self.composer.focused = true;
    }

    /// Show another of the open chat's side cards.
    pub fn show_aside(&mut self, agent: AgentId) {
        let Some(channel) = self.selected else { return };
        if self.asides.shown.insert(channel, agent) != Some(agent) {
            self.asides.field = TextEdit::default();
        }
    }

    /// Close the side card showing in the open chat. Whether one was.
    pub fn close_shown_aside(&mut self) -> bool {
        let Some(agent) = self.selected.and_then(|c| self.shown_aside(c)) else { return false };
        self.close_aside(agent);
        true
    }

    /// The card's field's own keys: Escape closes the card.
    pub fn aside_key(&mut self, key: &KeyEvent) -> bool {
        if key.key == Key::Escape {
            return self.close_shown_aside();
        }
        false
    }
}
