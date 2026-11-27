//! The page of what waits for you, from every chat at once: agents' permission questions and
//! their own, workflows at an approval step, agents held by a budget, failing checks nobody is
//! fixing, and tasks ready to be checked. Each is answered there, without opening its chat.

use rtveli_core::Command;
use rtveli_core::model::{AgentId, ChannelId};

use super::{App, Followup, Pane, Section};

impl App {
    /// Show what waits for you (⌘0).
    pub fn open_needs(&mut self) {
        if !self.may_leave() {
            return;
        }
        self.pane = Pane::Needs;
        self.error = None;
        self.confirming = None;
    }

    /// Answer an agent's permission question in `channel`, which needn't be the open one.
    pub fn answer_in(&mut self, channel: ChannelId, agent: AgentId, option_id: Option<String>) {
        self.answer_at(channel, agent, option_id, None);
    }

    /// Answer a permission question asked in `channel`'s main chat, or in one of its threads.
    pub fn answer_at(
        &mut self,
        channel: ChannelId,
        agent: AgentId,
        option_id: Option<String>,
        thread: Option<rtveli_core::model::ThreadId>,
    ) {
        self.post(Command::AnswerPermission { channel, agent, option_id, thread }, Followup::Chat);
    }

    /// Answer an agent's ask to open pages on `site` in the browser panel.
    pub fn allow_site(&mut self, channel: ChannelId, agent: AgentId, site: String, allow: bool, always: bool) {
        self.post(Command::AllowSite { channel, agent, site, allow, always }, Followup::Chat);
    }

    /// Go where something that waits is talked about: its channel, or its agent's direct one.
    pub fn open_need_chat(&mut self, channel: Option<ChannelId>, agent: Option<AgentId>) {
        let channel = channel.or_else(|| agent.and_then(|a| self.core.direct_channel(a)));
        if let Some(channel) = channel {
            self.section = Section::Chats;
            self.open_channel(channel);
        }
    }
}
