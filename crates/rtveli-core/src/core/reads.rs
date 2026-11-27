//! Reading: what each reader hasn't read yet (the news, [`Message::is_news_for`], after their
//! place in each channel; the reader is a person on a server, or `None`: the person at this
//! computer), and searching what was said.

use rtveli_model::{Author, ChannelId, Message, MessageId, PersonId};

use super::Core;
use crate::CoreError;

/// The most search results a search gives.
pub const SEARCH_LIMIT: usize = 50;

impl Core {
    /// How many news messages `reader` hasn't read in `channel`, among those held in memory: in
    /// its main chat, and in its threads that aren't archived.
    pub fn unread_for(&self, reader: Option<PersonId>, channel: ChannelId) -> usize {
        let read = self.reads.get(&(reader, channel)).copied();
        let main = self
            .messages(channel)
            .iter()
            .filter(|m| read.is_none_or(|read| m.id > read))
            .filter(|m: &&Message| m.is_news_for(reader))
            .count();
        let threads: usize = self
            .threads_in(channel)
            .into_iter()
            .filter(|t| !t.archived)
            .map(|t| self.thread_unread_for(reader, t.id))
            .sum();
        main + threads
    }

    /// Messages that have every word of `query`, best match first (at most [`SEARCH_LIMIT`]).
    pub fn search(&self, query: &str) -> Result<Vec<rtveli_model::SearchHit>, CoreError> {
        Ok(self.store.search(query, SEARCH_LIMIT)?)
    }

    /// Who the command being run is for, as a reader.
    pub(super) fn reader(&self) -> Option<PersonId> {
        match &self.actor {
            Author::Person(person) => Some(person.id),
            _ => None,
        }
    }

    pub(super) fn mark_read(&mut self, channel: ChannelId, message: MessageId) -> Result<(), CoreError> {
        self.channel(channel).ok_or(rtveli_store::StoreError::NoSuchChannel(channel))?;
        let reader = self.reader();
        let place = self.reads.entry((reader, channel)).or_insert(message);
        if *place > message {
            return Ok(());
        }
        *place = message;
        self.store.mark_read(reader, channel, message)?;
        Ok(())
    }

    /// A newcomer starts with everything read.
    pub(super) fn mark_all_read(&mut self, reader: Option<PersonId>) -> Result<(), CoreError> {
        self.store.mark_all_read(reader)?;
        self.reads = self.store.reads()?.into_iter().map(|(r, channel, message)| ((r, channel), message)).collect();
        Ok(())
    }
}
