//! Compacting an agent's context by hand: the session Compact now acts on, why it can't yet, and
//! the command it posts.

use rtveli_core::model::{AgentId, ChannelId, ThreadId};
use rtveli_core::{Command, Compaction, Status, Usage};
use rtveli_i18n::{tr, trf};

use super::{App, Followup};

/// One of an agent's sessions, as Compact now and the About card see it.
#[derive(Clone, Debug)]
pub struct Session {
    pub channel: ChannelId,
    /// The thread it's in; `None`: the chat's own.
    pub thread: Option<ThreadId>,
    pub status: Status,
    pub compacting: bool,
    pub compacted: Option<Compaction>,
    pub usage: Option<Usage>,
}

impl App {
    /// The session Compact now acts on for `agent`: the open thread's, when the thread pane shows
    /// one it works in; else the open chat's, when it's a member there; else its direct chat's.
    pub fn compact_session(&self, agent: AgentId) -> Option<Session> {
        if let Some(info) = self.thread_info()
            && let Some(s) = info.sessions.iter().find(|s| s.agent == agent)
        {
            return Some(Session {
                channel: info.thread.channel,
                thread: Some(info.thread.id),
                status: s.status,
                compacting: s.compacting,
                compacted: s.compacted.clone(),
                usage: s.usage,
            });
        }
        let channel = self
            .selected_channel()
            .filter(|c| c.is_member(agent))
            .map(|c| c.id)
            .or_else(|| self.core.direct_channel(agent))?;
        Some(self.chat_session(agent, channel))
    }

    /// The agent's session in the chat itself, outside its threads.
    pub fn chat_session(&self, agent: AgentId, channel: ChannelId) -> Session {
        Session {
            channel,
            thread: None,
            status: self.core.status(agent, channel),
            compacting: self.core.compacting(agent, channel),
            compacted: self.core.compacted(agent, channel),
            usage: self.core.usage(agent, channel),
        }
    }

    /// Why Compact now can't act on the session yet, in words for its help; `None` when it can.
    /// The core checks again, and says so if it still can't.
    pub fn compact_blocked(&self, agent: AgentId, session: &Session) -> Option<String> {
        let name = self.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
        let name = [("name", name.as_str())];
        if session.compacting {
            Some(trf("{name} is already compacting its context.", &name))
        } else if session.status.is_busy() {
            Some(trf("{name} is working. It can compact once its turn is over.", &name))
        } else if matches!(session.status, Status::Idle | Status::Stopped) {
            Some(trf("{name} has no conversation to compact here yet.", &name))
        } else {
            None
        }
    }

    /// The same, in the few words a menu item has room for under it.
    pub fn compact_blocked_briefly(&self, session: &Session) -> Option<String> {
        if session.compacting {
            Some(tr("Already compacting"))
        } else if session.status.is_busy() {
            Some(tr("Once its turn is over"))
        } else if matches!(session.status, Status::Idle | Status::Stopped) {
            Some(tr("Nothing to compact yet"))
        } else {
            None
        }
    }

    /// Compact now: shorten the agent's context in the session, without waiting for it.
    pub fn compact_now(&mut self, agent: AgentId, channel: ChannelId, thread: Option<ThreadId>) {
        self.menu = None;
        self.post(Command::CompactAgent { channel, agent, thread }, Followup::Chat);
    }
}
