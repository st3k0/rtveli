//! Forking a chat: a new channel with the same agents and the history up to one message, where
//! the conversation goes another way while the original stays as it was.

use rtveli_model::{ChannelId, ChannelSpec, MAX_CHANNEL_NAME_LEN, Message, MessageBody, MessageId};
use rtveli_store::StoreError;

use super::Core;
use crate::command::{CoreError, Outcome};
use crate::prompt::HISTORY_MESSAGES;

impl Core {
    pub(super) fn fork_channel(
        &mut self,
        channel: ChannelId,
        message: MessageId,
        name: Option<String>,
    ) -> Result<Outcome, CoreError> {
        let source = self.channel(channel).cloned().ok_or(StoreError::NoSuchChannel(channel))?;
        // What's streaming in is stored first, so the copy has it as it is now.
        self.flush();
        let history = self.store.messages_through(channel, message)?;
        let Some(last) = history.last().filter(|m| m.id == message) else {
            return Err(CoreError::NoSuchMessage);
        };
        let at = last.author.name().to_string();
        let name = match name.map(|n| n.trim().trim_start_matches('#').to_string()).filter(|n| !n.is_empty()) {
            Some(name) => name,
            None => self.fork_name(source.name()),
        };
        let spec = ChannelSpec {
            name,
            topic: source.spec.topic.clone(),
            members: source.spec.members.clone(),
            lead: source.spec.lead,
        };
        let id = self.create_channel(&spec)?;
        let copied: Vec<Message> = history.into_iter().map(frozen).collect();
        self.store.copy_messages(id, &copied)?;
        // Read again with its history, as any channel is.
        self.conversations.remove(&(id, None));
        self.reload_channels()?;
        let text = format!(
            "Forked from #{} at {at}'s message. What came after stays there. The agents here start afresh \
             with the conversation so far (its last {HISTORY_MESSAGES} messages). Their files aren't forked: \
             they work in the same folders and on the same branches as in #{}.",
            source.name(),
            source.name()
        );
        self.note(id, text);
        if let Some(latest) = self.conversations.get(&(id, None)).and_then(crate::conversation::Conversation::last_id) {
            self.mark_read(id, latest)?;
        }
        tracing::info!(from = %channel, to = %id, "channel forked");
        Ok(Outcome::ChannelCreated(id))
    }

    /// "launch-fork", or "launch-fork-2" and on when that's taken, short enough to be a name.
    fn fork_name(&self, base: &str) -> String {
        let taken = |name: &str| self.channels.iter().any(|c| c.name().eq_ignore_ascii_case(name));
        let base: String = base
            .chars()
            .map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' })
            .take(MAX_CHANNEL_NAME_LEN - 8)
            .collect();
        let mut name = format!("{base}-fork");
        let mut n = 2;
        while taken(&name) {
            name = format!("{base}-fork-{n}");
            n += 1;
        }
        name
    }
}

/// A message as the fork keeps it. What still waits for an answer becomes a note of what it
/// asked, so answering it in the fork can't act on the original.
fn frozen(message: Message) -> Message {
    let body = match message.body {
        MessageBody::Approval { workflow, text, approved: None, .. } => {
            MessageBody::Notice { text: format!("{workflow} asked: {text} (left unanswered where this was forked)") }
        }
        MessageBody::Question { text, answer: None, .. } => {
            MessageBody::Notice { text: format!("Asked: {text} (left unanswered where this was forked)") }
        }
        MessageBody::SecretAsk { name, answer: None, .. } => {
            MessageBody::Notice { text: format!("Asked for the secret {name} (left unanswered where this was forked)") }
        }
        // Threads aren't forked: their reports stay as lines.
        MessageBody::ThreadReport { title, summary, outcome, .. } => {
            MessageBody::Notice { text: outcome.line(message.author.name(), &title, &summary) }
        }
        body => body,
    };
    Message { body, ..message }
}
