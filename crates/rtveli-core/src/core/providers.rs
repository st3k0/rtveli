//! Which provider each agent runs on, and moving agents between providers: by hand, even in the
//! middle of a task, or automatically to the agent's fallback when its plan hits a limit.
//!
//! Moving ends the agent's sessions. Work it was doing goes back to the front of its queue as a
//! [`Work::Resume`], and the new session's first prompt carries the stored history, so the agent
//! carries on where it stopped.

use rtveli_model::{Agent, AgentId, Author, MessageBody, ModelOption, Provider, ProviderKind};

use super::Core;
use super::turns::{SessionKey, Work};
use super::workflow_runs::RunAt;

impl Core {
    /// The provider the agent runs on now: its own, or its fallback after a limit.
    pub fn active_provider(&self, agent: AgentId) -> Option<&Provider> {
        self.agent(agent).map(|a| self.provider_of(a))
    }

    /// Whether the agent moved to its fallback because its plan hit a limit.
    pub fn on_fallback(&self, agent: AgentId) -> bool {
        self.on_fallback.contains(&agent)
    }

    /// The models a kind of provider offered in its latest session (empty until one has run).
    pub fn models(&self, kind: ProviderKind) -> &[ModelOption] {
        self.models.get(&kind).map_or(&[], Vec::as_slice)
    }

    pub(super) fn provider_of<'a>(&self, agent: &'a Agent) -> &'a Provider {
        match &agent.spec.fallback {
            Some(fallback) if self.on_fallback.contains(&agent.id) => fallback,
            _ => &agent.spec.provider,
        }
    }

    /// The agent's provider changed (from `from`): stop its sessions and carry on with what it
    /// was doing on the new one.
    pub(super) fn provider_changed(&mut self, agent: AgentId, from: &Provider) {
        self.on_fallback.remove(&agent);
        let Some(to) = self.active_provider(agent).map(Provider::describe) else { return };
        let name = self.agent_ref(agent).name;
        let reason = format!("Rtveli moved you from {} to {to} in the middle of this task.", from.describe());
        let note = format!("{name} moved from {} to {to}.", from.describe());
        self.restart(agent, &reason, &note, None);
    }

    /// A turn in `key` hit the provider's plan limit: carry on with another account of the
    /// provider, else with the agent's fallback, or say how to set one up.
    pub(super) fn fall_back(&mut self, key: SessionKey, limit: &str, run: Option<RunAt>) {
        if self.next_account(key, limit, Some(run)) {
            return;
        }
        let Some(agent) = self.agent(key.agent).cloned() else { return };
        let name = agent.name().to_string();
        let current = self.provider_of(&agent).describe();
        tracing::info!(agent = %agent.id, provider = %current, limit, "plan limit reached");
        match &agent.spec.fallback {
            Some(fallback) if !self.on_fallback.contains(&agent.id) => {
                self.on_fallback.insert(agent.id);
                let reason = format!(
                    "Your {current} plan hit its limit, so Rtveli moved you to {} to carry on.",
                    fallback.describe()
                );
                let note = format!(
                    "{name}'s {current} plan hit its limit, so {name} carries on with {}.",
                    fallback.describe()
                );
                self.restart(agent.id, &reason, &note, Some((key, run)));
            }
            _ => {
                self.queue.remove(&key);
                let text = format!(
                    "{name}'s {current} plan hit its limit, so {name} stopped. Give {name} a fallback provider in \
                     the agent's settings, and Rtveli will carry on there next time."
                );
                self.note_at(key.at(), text);
                if let Some(run) = run {
                    self.step_done(run, false, "the plan hit its limit", None);
                }
            }
        }
    }

    /// A compaction in `key` hit the provider's plan limit: as [`Core::fall_back`], but there's no
    /// work of its own to carry on with on the fallback.
    pub(super) fn fall_back_between_turns(&mut self, key: SessionKey, limit: &str) {
        if self.next_account(key, limit, None) {
            return;
        }
        let Some(agent) = self.agent(key.agent).cloned() else { return };
        let name = agent.name().to_string();
        let current = self.provider_of(&agent).describe();
        tracing::info!(agent = %agent.id, provider = %current, limit, "plan limit reached while compacting");
        match &agent.spec.fallback {
            Some(fallback) if !self.on_fallback.contains(&agent.id) => {
                self.on_fallback.insert(agent.id);
                let reason = format!(
                    "Your {current} plan hit its limit, so Rtveli moved you to {} to carry on.",
                    fallback.describe()
                );
                let note = format!(
                    "{name}'s {current} plan hit its limit, so {name} carries on with {}.",
                    fallback.describe()
                );
                self.note_at(key.at(), note.clone());
                self.restart(agent.id, &reason, &note, None);
                self.start_next(key);
            }
            _ => self.fall_back(key, limit, None),
        }
    }

    /// End the agent's sessions and start its interrupted work again, first in line, with
    /// `reason` for the agent and `note` for the channel. `ended` is a turn that already ended
    /// but should run again (the one that hit a limit).
    pub(super) fn restart(
        &mut self,
        agent: AgentId,
        reason: &str,
        note: &str,
        ended: Option<(SessionKey, Option<RunAt>)>,
    ) {
        let mut again: Vec<(SessionKey, u8, Option<RunAt>, Option<rtveli_model::MessageId>)> = Vec::new();
        for (key, live) in self.live.iter_mut().filter(|(k, l)| k.agent == agent && l.is_working()) {
            // The run (and the task, by its message) goes with the work: ending the session must
            // not fail it.
            again.push((*key, live.depth, live.run.take(), live.origin.take()));
        }
        if let Some((key, run)) = ended {
            let (depth, origin) = self.live.get_mut(&key).map_or((0, None), |l| (l.depth, l.origin.take()));
            again.push((key, depth, run, origin));
        }
        self.end_sessions_where(|k| k.agent == agent);
        for &(key, depth, run, origin) in &again {
            self.note_at(key.at(), note.to_string());
            let work = Work::Resume { reason: reason.to_string(), depth, run, origin };
            self.queue.push_front(key, work);
        }
        for (key, ..) in again {
            self.start_next(key);
        }
    }

    pub(super) fn note(&mut self, channel: rtveli_model::ChannelId, text: String) {
        self.note_at((channel, None), text);
    }

    /// A note from Rtveli in a chat or one of its threads.
    pub(super) fn note_at(&mut self, at: super::turns::At, text: String) {
        if let Some(conversation) = self.conversations.get_mut(&at)
            && let Err(e) = conversation.push(&self.store, Author::System, MessageBody::Notice { text })
        {
            tracing::error!("could not store a notice: {e}");
        }
    }
}
