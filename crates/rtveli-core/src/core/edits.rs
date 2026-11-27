//! Changing what you wrote. The message changes in place, marked edited. Work it asked for that
//! hasn't started takes the new words; an agent that already had it hears of the change at its
//! next turn, without being started for it.

use rtveli_model::{Author, ChannelId, MessageBody, MessageId, Timestamp};
use rtveli_store::StoreError;

use super::Core;
use super::turns::Work;
use crate::command::CoreError;

/// How much of the new words an agent is told.
const TOLD_CHARS: usize = 500;

impl Core {
    pub(super) fn edit_message(&mut self, channel: ChannelId, message: MessageId, text: &str) -> Result<(), CoreError> {
        let text = text.trim();
        let mut original = self.original(channel, message)?.ok_or(CoreError::NoSuchMessage)?;
        if !self.wrote(&original.author) {
            return Err(CoreError::NotYours);
        }
        let MessageBody::User { text: words, attachments, reply_to, edited, .. } = &mut original.body else {
            return Err(CoreError::NotYours);
        };
        if text.is_empty() && attachments.is_empty() {
            return Err(CoreError::EmptyMessage);
        }
        if words.trim() == text {
            return Ok(());
        }
        *words = text.to_string();
        *edited = Some(Timestamp::now());
        let (reply, attachments) = (reply_to.clone(), attachments.clone());

        // Work it asked for that hasn't started takes the new words.
        let waiting: Vec<super::turns::SessionKey> = self
            .queue
            .keys()
            .filter(|k| {
                k.channel == channel
                    && self
                        .queue
                        .get(k)
                        .into_iter()
                        .flatten()
                        .any(|q| matches!(&q.work, Work::Message { id, .. } if *id == message))
            })
            .copied()
            .collect();
        for key in &waiting {
            let fresh = self.work_text(key.agent, text, reply.as_ref(), &attachments);
            for work in self.queue.works_mut(key) {
                if let Work::Message { id, text, .. } = work
                    && *id == message
                {
                    text.clone_from(&fresh);
                }
            }
        }
        // Agents that already had it, in the conversation it's in, hear of the change at their
        // next turn.
        let at = self.holding(channel, message).unwrap_or((channel, None));
        let who = original.author.name().to_string();
        let mut told: String = text.chars().take(TOLD_CHARS).collect();
        if text.chars().count() > TOLD_CHARS {
            told.push('…');
        }
        let note = format!("{who} changed an earlier message. It now says: \u{201c}{told}\u{201d}");
        for (_, live) in self.live.iter_mut().filter(|(k, _)| k.at() == at && !waiting.contains(k)) {
            if live.seen.is_some_and(|seen| seen >= message)
                || live.origin == Some(message)
                || live.told.contains(&message)
            {
                live.edits.push(note.clone());
            }
        }

        let body = original.body.clone();
        let held =
            self.conversations.get_mut(&at).ok_or(StoreError::NoSuchChannel(channel))?.edit(message, |b| *b = body);
        if !held {
            self.store.update_messages([&original])?;
        }
        self.flush();
        Ok(())
    }

    /// Whether the one acting now wrote what `author` wrote.
    fn wrote(&self, author: &Author) -> bool {
        match (&self.actor, author) {
            (Author::User, Author::User) => true,
            (Author::Person(me), Author::Person(them)) => me.id == them.id,
            _ => false,
        }
    }
}
