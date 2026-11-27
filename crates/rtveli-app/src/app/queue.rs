//! Steering what waits for an agent: take a turn out, move it, run it now, pause the agent.

use rtveli_core::Command;
use rtveli_core::WorkId;
use rtveli_core::model::{AgentId, ChannelId};

use super::{App, Followup};

impl App {
    pub fn cancel_queued(&mut self, channel: ChannelId, item: WorkId) {
        self.post(Command::CancelQueued { channel, item, thread: None }, Followup::Chat);
    }

    pub fn move_queued(&mut self, channel: ChannelId, item: WorkId, up: bool) {
        self.post(Command::MoveQueued { channel, item, up, thread: None }, Followup::Chat);
    }

    pub fn run_queued_now(&mut self, channel: ChannelId, item: WorkId) {
        self.post(Command::RunQueuedNow { channel, item, thread: None }, Followup::Chat);
    }

    /// Open or close a waiting turn's menu (its row's buttons, in a narrow window).
    pub fn toggle_queue_menu(&mut self, channel: ChannelId, item: WorkId) {
        self.queue_menu = if self.queue_menu == Some((channel, item)) { None } else { Some((channel, item)) };
    }

    pub fn close_queue_menu(&mut self) {
        self.queue_menu = None;
    }

    pub fn pause_agent(&mut self, agent: AgentId, paused: bool) {
        self.post(Command::PauseAgent { agent, paused }, Followup::Chat);
    }
}
