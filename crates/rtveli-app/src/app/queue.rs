//! Steering what waits for an agent: take a turn out, move it, run it now, pause the agent.

use rtveli_core::Command;
use rtveli_core::WorkId;
use rtveli_core::model::{AgentId, ChannelId};

use super::{App, Followup};

impl App {
    pub fn cancel_queued(&mut self, channel: ChannelId, item: WorkId) {
        self.post(Command::CancelQueued { channel, item }, Followup::Chat);
    }

    pub fn move_queued(&mut self, channel: ChannelId, item: WorkId, up: bool) {
        self.post(Command::MoveQueued { channel, item, up }, Followup::Chat);
    }

    pub fn run_queued_now(&mut self, channel: ChannelId, item: WorkId) {
        self.post(Command::RunQueuedNow { channel, item }, Followup::Chat);
    }

    pub fn pause_agent(&mut self, agent: AgentId, paused: bool) {
        self.post(Command::PauseAgent { agent, paused }, Followup::Chat);
    }
}
