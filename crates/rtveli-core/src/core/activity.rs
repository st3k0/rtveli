//! The activity log: each decision a person (or a rule, or a webhook) makes, with who made it.
//! The parts that decide call [`Core::log`]; the log never fails what it records.

use rtveli_model::{Activity, ActivityKind, Author, ChannelKind};

use super::Core;
use super::turns::SessionKey;
use crate::command::CoreError;

/// How many entries Settings → Activity lists, newest first.
pub const ACTIVITY_SHOWN: usize = 500;

impl Core {
    /// Who's acting now, as the log names them: a person, "You" at this computer.
    pub(super) fn actor_name(&self) -> String {
        match &self.actor {
            Author::Person(person) => person.name.clone(),
            Author::Agent(agent) => agent.name.clone(),
            Author::User => "You".into(),
            Author::System => "Rtveli".into(),
        }
    }

    /// Note what the one acting now did.
    pub(super) fn log(&self, kind: ActivityKind, text: String) {
        self.log_as(&self.actor_name(), kind, text);
    }

    pub(super) fn log_as(&self, who: &str, kind: ActivityKind, text: String) {
        if let Err(e) = self.store.log_activity(who, kind, &text) {
            tracing::warn!("could not log {}: {e}", kind.id());
        }
    }

    /// "Ada in #launch", "Ada's chat".
    pub(super) fn place_label(&self, key: SessionKey) -> String {
        let name = self.agent_name(key.agent);
        match self.channel(key.channel) {
            Some(channel) if channel.kind == ChannelKind::Group => format!("{name} in #{}", channel.name()),
            _ => format!("{name}'s chat"),
        }
    }

    /// The latest entries, newest first.
    pub fn activity(&self) -> Result<Vec<Activity>, CoreError> {
        Ok(self.store.activity(ACTIVITY_SHOWN)?)
    }

    /// Run `f` as `actor`: what it logs is theirs. For what isn't a [`crate::Command`], like
    /// inviting someone.
    pub fn acting_as<T>(&mut self, actor: Author, f: impl FnOnce(&mut Core) -> T) -> T {
        let previous = std::mem::replace(&mut self.actor, actor);
        let out = f(self);
        self.actor = previous;
        out
    }
}
