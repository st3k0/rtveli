//! The work waiting for each agent in each channel, and steering it: cancelling a waiting turn,
//! moving it up or down, running it now, steering it into the running turn, and pausing an agent.

use std::collections::{HashMap, VecDeque};

use rtveli_model::{AgentId, Author, ChannelId, MessageBody, ThreadId};
use serde::{Deserialize, Serialize};

use super::Core;
use super::turns::{Requeue, SessionKey, Steer, Work};
use crate::command::{CoreError, Outcome};

/// A waiting turn's number, for steering it. Numbers count up while the core runs; the queue
/// isn't kept across a restart, and neither are they.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(transparent)]
pub struct WorkId(pub u64);

/// One waiting turn.
#[derive(Clone, Debug)]
pub(crate) struct Queued {
    pub id: WorkId,
    pub work: Work,
}

/// Every agent's waiting work, per channel, first in line first.
#[derive(Default)]
pub(crate) struct Queues {
    next: u64,
    lines: HashMap<SessionKey, VecDeque<Queued>>,
}

impl Queues {
    fn number(&mut self) -> WorkId {
        self.next += 1;
        WorkId(self.next)
    }

    /// Wait at the back of the line.
    pub fn push_back(&mut self, key: SessionKey, work: Work) -> WorkId {
        let id = self.number();
        self.lines.entry(key).or_default().push_back(Queued { id, work });
        id
    }

    /// Go first: work that was interrupted.
    pub fn push_front(&mut self, key: SessionKey, work: Work) {
        let id = self.number();
        self.lines.entry(key).or_default().push_front(Queued { id, work });
    }

    /// Put back work just taken from the front, keeping its number.
    pub fn put_back(&mut self, key: SessionKey, queued: Queued) {
        self.lines.entry(key).or_default().push_front(queued);
    }

    pub fn pop_front(&mut self, key: SessionKey) -> Option<Queued> {
        self.lines.get_mut(&key).and_then(VecDeque::pop_front)
    }

    pub fn get(&self, key: &SessionKey) -> Option<&VecDeque<Queued>> {
        self.lines.get(key)
    }

    pub fn len(&self, key: &SessionKey) -> usize {
        self.lines.get(key).map_or(0, VecDeque::len)
    }

    pub fn has_waiting(&self, key: &SessionKey) -> bool {
        self.len(key) > 0
    }

    pub fn works_mut(&mut self, key: &SessionKey) -> impl Iterator<Item = &mut Work> {
        self.lines.get_mut(key).into_iter().flatten().map(|q| &mut q.work)
    }

    pub fn remove(&mut self, key: &SessionKey) {
        self.lines.remove(key);
    }

    /// Keep only the lines of the sessions `keep` says yes to.
    pub fn retain(&mut self, mut keep: impl FnMut(&SessionKey) -> bool) {
        self.lines.retain(|k, _| keep(k));
    }

    /// Keep only the waiting work `keep` says yes to, in every line.
    pub fn retain_work(&mut self, mut keep: impl FnMut(&Work) -> bool) {
        for line in self.lines.values_mut() {
            line.retain(|q| keep(&q.work));
        }
    }

    /// Every session with work waiting.
    pub fn keys(&self) -> impl Iterator<Item = &SessionKey> {
        self.lines.iter().filter(|(_, line)| !line.is_empty()).map(|(k, _)| k)
    }

    /// Where `item` waits, and its place in that line.
    fn find(&self, item: WorkId) -> Option<(SessionKey, usize)> {
        self.lines.iter().find_map(|(k, line)| line.iter().position(|q| q.id == item).map(|i| (*k, i)))
    }
}

/// What kind of turn waits.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitingKind {
    /// A person's message.
    Message,
    /// A task another agent handed over.
    Handoff,
    /// A workflow's step.
    Workflow,
    /// Work that was interrupted and starts again.
    Resume,
    /// A plan answered: to carry out, or to change.
    Plan,
    /// The agent's threads all reported: it combines what they did.
    Threads,
}

/// A turn waiting for its agent, as clients show it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Waiting {
    pub id: WorkId,
    pub kind: WaitingKind,
    /// Who asked: a person's or an agent's name, or the workflow's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from: Option<String>,
    /// What it asks, cut short to one line.
    pub preview: String,
    /// The message that asked for it, to go to.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message: Option<rtveli_model::MessageId>,
    /// It plans first: it can't be steered in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan: bool,
    /// A model picked for it alone: it can't be steered in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
}

/// How long a waiting turn's preview gets.
const PREVIEW_CHARS: usize = 120;

impl Waiting {
    fn of(queued: &Queued) -> Waiting {
        let (kind, from) = match &queued.work {
            Work::Message { from, .. } => (WaitingKind::Message, from.clone()),
            Work::Handoff { from, .. } => (WaitingKind::Handoff, Some(from.clone())),
            Work::Workflow { workflow, .. } => (WaitingKind::Workflow, Some(workflow.clone())),
            Work::Resume { .. } => (WaitingKind::Resume, None),
            Work::Plan { .. } => (WaitingKind::Plan, None),
            Work::Attempt { from, .. } => (WaitingKind::Message, from.clone()),
            Work::Brief { .. } => (WaitingKind::Handoff, None),
            Work::Combine { .. } => (WaitingKind::Threads, None),
        };
        let text = queued.work.request();
        let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or_default();
        let mut preview: String = line.chars().take(PREVIEW_CHARS).collect();
        if line.chars().count() > PREVIEW_CHARS {
            preview.push('…');
        }
        let (plan, model) = match &queued.work {
            Work::Message { plan, model, .. } => (*plan, model.clone()),
            Work::Plan { plan, .. } => (*plan, None),
            _ => (false, None),
        };
        Waiting { id: queued.id, kind, from, preview, message: queued.work.origin(), plan, model }
    }
}

impl Core {
    /// What waits for `agent` in `channel`'s main chat, first in line first.
    pub fn waiting(&self, agent: AgentId, channel: ChannelId) -> Vec<Waiting> {
        self.waiting_in(SessionKey::main(agent, channel))
    }

    /// What waits for the session, first in line first.
    pub(super) fn waiting_in(&self, key: SessionKey) -> Vec<Waiting> {
        self.queue.get(&key).into_iter().flatten().map(Waiting::of).collect()
    }

    /// Whether `agent` is paused: it finishes the turn it's on and starts nothing new.
    pub fn is_paused(&self, agent: AgentId) -> bool {
        self.paused.contains(&agent)
    }

    pub(super) fn cancel_queued(
        &mut self,
        channel: ChannelId,
        item: WorkId,
        thread: Option<ThreadId>,
    ) -> Result<Outcome, CoreError> {
        let (key, at) = self.queued_in(channel, item, thread)?;
        let Some(gone) = self.queue.lines.get_mut(&key).and_then(|line| line.remove(at)) else {
            return Err(CoreError::NotWaiting);
        };
        if let Some(at) = gone.work.run() {
            self.cancel_run(at, "its step was taken out of the queue");
        }
        // A thread whose only work that was stops there; a batch whose combining turn it was
        // closes.
        if let Some(thread) = key.thread {
            self.settle_dropped(vec![thread]);
        }
        if let super::turns::Work::Combine { batch, .. } = gone.work {
            self.batch_combined(batch);
        }
        let name = self.agent_ref(key.agent).name;
        let text = format!("Took \u{201c}{}\u{201d} out of {name}'s queue.", Waiting::of(&gone).preview);
        self.note_at(key.at(), text);
        Ok(Outcome::Done)
    }

    pub(super) fn move_queued(
        &mut self,
        channel: ChannelId,
        item: WorkId,
        up: bool,
        thread: Option<ThreadId>,
    ) -> Result<Outcome, CoreError> {
        let (key, at) = self.queued_in(channel, item, thread)?;
        let Some(line) = self.queue.lines.get_mut(&key) else { return Err(CoreError::NotWaiting) };
        let to = if up { at.checked_sub(1) } else { Some(at + 1).filter(|&to| to < line.len()) };
        if let Some(to) = to {
            line.swap(at, to);
        }
        Ok(Outcome::Done)
    }

    /// Move `item` to the front and stop the agent's running turn, so it starts next.
    pub(super) fn run_queued_now(
        &mut self,
        channel: ChannelId,
        item: WorkId,
        thread: Option<ThreadId>,
    ) -> Result<Outcome, CoreError> {
        let (key, _) = self.queued_in(channel, item, thread)?;
        self.may_ask(&[key.agent])?;
        if self.live.get(&key).is_some_and(|l| l.is_working() && l.run.is_some()) {
            return Err(CoreError::WorkflowStepRunning);
        }
        // The running task doesn't go on with what steered it ahead of this: words its provider
        // refused wait as messages of their own, after it. Those still unanswered may have gone
        // into the turn already, so they aren't sent again.
        self.drop_steering(key, Requeue::Carry);
        let (key, at) = self.queued_in(channel, item, thread)?;
        if let Some(line) = self.queue.lines.get_mut(&key)
            && let Some(queued) = line.remove(at)
        {
            line.push_front(queued);
        }
        if self.live.get(&key).is_some_and(|l| l.holds_turn()) {
            let name = self.agent_ref(key.agent).name;
            self.note_at(key.at(), format!("Stopped {name}'s turn to start the next one now."));
            self.stop_turns_where(|k| *k == key);
        } else {
            self.start_next(key);
        }
        Ok(Outcome::Done)
    }

    /// Take `item`, a person's message, out of the queue and into the turn its agent is on, as
    /// steering. An agent that isn't working (or is compacting) starts it next instead: there's
    /// nothing to steer.
    pub(super) fn steer_queued(
        &mut self,
        channel: ChannelId,
        item: WorkId,
        thread: Option<ThreadId>,
    ) -> Result<Outcome, CoreError> {
        let (key, at) = self.queued_in(channel, item, thread)?;
        self.may_ask(&[key.agent])?;
        let live = self.live.get(&key);
        // A compaction takes no steering: the message goes first in line, to follow it.
        let working = live.is_some_and(|l| l.is_working() && l.compaction.is_none());
        if working && live.is_some_and(|l| l.run.is_some()) {
            return Err(CoreError::StepNotSteerable { name: self.agent_ref(key.agent).name });
        }
        let Some(line) = self.queue.lines.get_mut(&key) else { return Err(CoreError::NotWaiting) };
        match line.get(at).map(|q| &q.work) {
            Some(Work::Message { plan: false, model: None, .. }) => {}
            Some(Work::Message { .. }) => return Err(CoreError::SteerCantPlan),
            _ => return Err(CoreError::NotSteerable),
        }
        if !working {
            if let Some(queued) = line.remove(at) {
                line.push_front(queued);
            }
            self.start_next(key);
            return Ok(Outcome::Done);
        }
        let Some(Queued { work: Work::Message { id, text, from, .. }, .. }) = line.remove(at) else {
            return Err(CoreError::NotWaiting);
        };
        self.steer_turn(key, Steer { message: id, text, from });
        Ok(Outcome::Done)
    }

    pub(super) fn pause_agent(&mut self, agent: AgentId, paused: bool) -> Result<Outcome, CoreError> {
        let name =
            self.agent(agent).map(|a| a.name().to_string()).ok_or(rtveli_store::StoreError::NoSuchAgent(agent))?;
        let changed = if paused { self.paused.insert(agent) } else { self.paused.remove(&agent) };
        if !changed {
            return Ok(Outcome::Done);
        }
        let mut keys: Vec<SessionKey> = self.queue.keys().filter(|k| k.agent == agent).copied().collect();
        for key in self.compactions_waiting(agent) {
            if !keys.contains(&key) {
                keys.push(key);
            }
        }
        let text = if paused {
            format!("{name} is paused: the turn under way finishes, and nothing new starts until {name} is resumed.")
        } else {
            format!("{name} is back at work.")
        };
        let places: Vec<super::turns::At> = self.live.keys().filter(|k| k.agent == agent).map(|k| k.at()).collect();
        for at in places {
            if let Some(conversation) = self.conversations.get_mut(&at)
                && let Err(e) =
                    conversation.push(&self.store, Author::System, MessageBody::Notice { text: text.clone() })
            {
                tracing::error!("could not store a notice: {e}");
            }
        }
        if !paused {
            for key in keys {
                self.start_next(key);
            }
        }
        Ok(Outcome::Done)
    }

    /// Where `item` waits, if that's in `channel` (and in `thread`, when one is named: the
    /// number alone says where).
    fn queued_in(
        &self,
        channel: ChannelId,
        item: WorkId,
        thread: Option<ThreadId>,
    ) -> Result<(SessionKey, usize), CoreError> {
        self.queue
            .find(item)
            .filter(|(k, _)| k.channel == channel && thread.is_none_or(|t| k.thread == Some(t)))
            .ok_or(CoreError::NotWaiting)
    }
}
