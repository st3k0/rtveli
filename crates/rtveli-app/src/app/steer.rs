//! Steering: a message added to the work an agent is doing now, without stopping it, from the
//! message box (⌘Return) or from the queue.

use rtveli_core::model::{AgentId, ChannelId, ThreadStatus};
use rtveli_core::{Command, WorkId};
use rtveli_i18n::tr;

use super::{App, Followup, focused};

/// Whether the message being written can steer the work under way.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Steering {
    /// It goes to one agent at work here, which takes it into that work.
    Ready(AgentId),
    /// It would, but it plans first (the message asks to, or the agent always does) or asks for
    /// another model.
    Off(AgentId),
    /// The agent is on a step of this workflow (its name), which can't be steered.
    Step(AgentId, String),
}

impl Steering {
    pub fn agent(&self) -> AgentId {
        match self {
            Steering::Ready(agent) | Steering::Off(agent) | Steering::Step(agent, _) => *agent,
        }
    }
}

impl App {
    /// Whether the message being written can steer: `None` while it goes to several agents or
    /// none, or to one that isn't working in the open chat, when there's nothing to steer.
    pub fn steering(&self) -> Option<Steering> {
        let channel = self.selected?;
        if self.asking_several.is_some() {
            return None;
        }
        let agent = self.chip_agent()?;
        if !self.core.status(agent, channel).is_busy() {
            return None;
        }
        if let Some(workflow) = self.step_of(agent, channel) {
            return Some(Steering::Step(agent, workflow));
        }
        let plans = self.composer_plan || self.core.agent(agent).is_some_and(|a| a.spec.plan_first);
        if plans || self.composer_model.is_some() {
            return Some(Steering::Off(agent));
        }
        Some(Steering::Ready(agent))
    }

    /// The name of the workflow whose step `agent` is on in `channel`, if it's on one.
    pub fn step_of(&self, agent: AgentId, channel: ChannelId) -> Option<String> {
        self.core.workflows().iter().filter(|w| w.spec.channel == channel).find_map(|w| {
            let run = self.core.active_run(w.id)?;
            let on_it = run.live_threads().iter().any(|t| {
                t.status == ThreadStatus::Running
                    && w.spec.thread_step(t).and_then(|i| w.spec.steps.get(i)).and_then(|s| s.agent()) == Some(agent)
            });
            on_it.then(|| w.name().to_string())
        })
    }

    /// ⌘Return, or the message box's Steer: add the message to what its agent is doing now. Where
    /// nothing runs to steer, it's sent as usual.
    pub fn steer(&mut self) {
        let Some(channel) = self.selected else { return };
        let agent = match self.steering() {
            Some(Steering::Ready(agent)) => agent,
            Some(Steering::Step(..)) => {
                self.hint = Some(tr("You can't steer a workflow step. Return puts this in the queue."));
                return;
            }
            Some(Steering::Off(_)) => {
                self.hint = Some(tr("Steering joins the work under way, so it can't plan first or use another model."));
                return;
            }
            None => return self.submit(),
        };
        let text = self.composer.text.trim().to_string();
        if text.is_empty() && self.attaching.is_empty() {
            return;
        }
        let name = self.core.agent(agent).map(|a| a.name().to_string()).unwrap_or_default();
        self.composer = focused("");
        self.hint = None;
        self.error = None;
        let attachments = std::mem::take(&mut self.attaching);
        let ids = attachments.iter().map(|a| a.id).collect();
        let reply_to = self.replying.take().map(|r| r.message);
        self.keep_drafts();
        let command = Command::Steer { channel, text: text.clone(), attachments: ids, reply_to, thread: None };
        self.post(command, Followup::Steer { channel, text, attachments, name });
    }

    /// A waiting message of yours, added to what its agent is doing now instead of waiting.
    pub fn steer_queued(&mut self, channel: ChannelId, item: WorkId) {
        self.post(Command::SteerQueued { channel, item, thread: None }, Followup::Chat);
    }
}
