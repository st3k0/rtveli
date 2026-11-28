//! One channel's conversation: stored messages, kept in step with its agents' live events.
//!
//! Several agents can stream into a channel at once, so streaming and tool calls are tracked per
//! agent. New entries are written to the store at once (so they have ids); entries that keep
//! changing (streamed text, tool status) are marked dirty and written in one batch by [`flush`].
//!
//!
//! Every new or changed entry gets the conversation's next revision, so a client that has seen
//! revision `r` can ask for what changed since ([`Conversation::changed_since`]).
//!
//! [`flush`]: Conversation::flush

use std::collections::{BTreeSet, HashMap};

use rtveli_agents::ToolCallUpdate;
use rtveli_model::{
    AgentId, AgentRef, Author, ChannelId, Message, MessageBody, MessageId, ThreadId, Timestamp, ToolCall,
};
use rtveli_store::{Store, StoreError};

/// How much history is loaded for display.
const LOADED_MESSAGES: usize = 1_000;
/// How many older messages one page back brings.
pub(crate) const EARLIER_PAGE: usize = 100;

/// Which kind of streamed text a chunk belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stream {
    Reply,
    Thought,
}

pub(crate) struct Conversation {
    channel: ChannelId,
    /// The thread it is, or `None`: the channel's main chat.
    thread: Option<ThreadId>,
    messages: Vec<Message>,
    /// Per agent, the entry receiving its streamed text, while the last thing it sent was text.
    streaming: HashMap<AgentId, usize>,
    /// (agent, tool call id) → its entry, for the agents' current sessions.
    tools: HashMap<(AgentId, String), usize>,
    /// Entries changed since the last flush.
    dirty: BTreeSet<usize>,
    /// Each entry's revision: when it was added or last changed. Loaded entries are 0.
    revs: Vec<u64>,
    /// The latest revision.
    rev: u64,
    /// Older messages are still in the store, not loaded.
    earlier: bool,
}

impl Conversation {
    /// The channel's main chat (`thread: None`), or one of its threads.
    pub(crate) fn load(
        store: &Store,
        channel: ChannelId,
        thread: Option<ThreadId>,
    ) -> Result<Conversation, StoreError> {
        let messages = store.recent_messages(channel, thread, LOADED_MESSAGES)?;
        Ok(Conversation {
            channel,
            thread,
            earlier: messages.len() == LOADED_MESSAGES,
            revs: vec![0; messages.len()],
            messages,
            streaming: HashMap::new(),
            tools: HashMap::new(),
            dirty: BTreeSet::new(),
            rev: 0,
        })
    }

    pub(crate) fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// Whether older messages are in the store, past the first one loaded.
    pub(crate) fn has_earlier(&self) -> bool {
        self.earlier
    }

    /// Load a page of older messages in front of those loaded; how many came. Loaded entries
    /// move along, so the indexes kept for streaming and tool calls move with them.
    pub(crate) fn load_earlier(&mut self, store: &Store) -> Result<usize, StoreError> {
        let Some(first) = self.messages.first().map(|m| m.id) else {
            self.earlier = false;
            return Ok(0);
        };
        let older = store.messages_before(self.channel, self.thread, first, EARLIER_PAGE)?;
        let n = older.len();
        self.earlier = n == EARLIER_PAGE;
        if n == 0 {
            return Ok(0);
        }
        self.messages.splice(0..0, older);
        self.revs.splice(0..0, std::iter::repeat_n(0, n));
        self.streaming.values_mut().for_each(|i| *i += n);
        self.tools.values_mut().for_each(|i| *i += n);
        self.dirty = self.dirty.iter().map(|i| i + n).collect();
        Ok(n)
    }

    /// The latest revision: what a client has seen once it has every entry.
    pub(crate) fn rev(&self) -> u64 {
        self.rev
    }

    /// Entries added or changed after revision `since`, oldest first.
    pub(crate) fn changed_since(&self, since: u64) -> impl Iterator<Item = &Message> {
        self.messages.iter().zip(&self.revs).filter(move |&(_, &rev)| rev > since).map(|(m, _)| m)
    }

    pub(crate) fn last_id(&self) -> Option<MessageId> {
        self.messages.last().map(|m| m.id)
    }

    /// Whether `message` is still receiving streamed text.
    pub(crate) fn is_streaming(&self, message: MessageId) -> bool {
        self.streaming.values().any(|&i| self.messages[i].id == message)
    }

    pub(crate) fn is_streaming_from(&self, agent: AgentId) -> bool {
        self.streaming.contains_key(&agent)
    }

    /// Add an entry. If it is an agent's, that agent's streamed text ends here.
    pub(crate) fn push(&mut self, store: &Store, author: Author, body: MessageBody) -> Result<&Message, StoreError> {
        if let Some(agent) = author.agent() {
            self.end_stream(agent);
        }
        let i = self.append(store, author, body)?;
        Ok(&self.messages[i])
    }

    /// [`Conversation::push`], said at `at` rather than now: history put in as it was.
    pub(crate) fn push_at(
        &mut self,
        store: &Store,
        author: Author,
        body: MessageBody,
        at: Timestamp,
    ) -> Result<MessageId, StoreError> {
        if let Some(agent) = author.agent() {
            self.end_stream(agent);
        }
        let message = store.append_message_at(self.channel, self.thread, author, body, at)?;
        let id = message.id;
        self.messages.push(message);
        self.rev += 1;
        self.revs.push(self.rev);
        Ok(id)
    }

    /// Change entry `message`, if it's held, and store it with the next flush. `false`: it isn't.
    pub(crate) fn edit(&mut self, message: MessageId, change: impl FnOnce(&mut MessageBody)) -> bool {
        let Some(i) = self.messages.iter().position(|m| m.id == message) else { return false };
        change(&mut self.messages[i].body);
        self.touch(i);
        true
    }

    /// Change the latest entry whose body matches `which`, and store it with the next flush.
    pub(crate) fn edit_last(&mut self, which: impl Fn(&MessageBody) -> bool, change: impl FnOnce(&mut MessageBody)) {
        if let Some(i) = self.messages.iter().rposition(|m| which(&m.body)) {
            change(&mut self.messages[i].body);
            self.touch(i);
        }
    }

    /// Streamed text goes on the end of the agent's current entry of the same kind, or starts one.
    pub(crate) fn stream(
        &mut self,
        store: &Store,
        agent: &AgentRef,
        kind: Stream,
        chunk: &str,
    ) -> Result<(), StoreError> {
        if let Some(&i) = self.streaming.get(&agent.id) {
            match (&mut self.messages[i].body, kind) {
                (MessageBody::Agent { text }, Stream::Reply) | (MessageBody::Thought { text }, Stream::Thought) => {
                    text.push_str(chunk);
                    self.touch(i);
                    return Ok(());
                }
                _ => {}
            }
        }
        let text = chunk.to_string();
        let body = match kind {
            Stream::Reply => MessageBody::Agent { text },
            Stream::Thought => MessageBody::Thought { text },
        };
        let i = self.append(store, Author::Agent(agent.clone()), body)?;
        self.streaming.insert(agent.id, i);
        Ok(())
    }

    pub(crate) fn tool_call(&mut self, store: &Store, agent: &AgentRef, call: ToolCall) -> Result<(), StoreError> {
        self.end_stream(agent.id);
        let key = (agent.id, call.call_id.clone());
        // Some agents repeat `tool_call` for a call they already announced: update it in place.
        if let Some(&i) = self.tools.get(&key) {
            self.messages[i].body = MessageBody::Tool(call);
            self.touch(i);
            return Ok(());
        }
        let i = self.append(store, Author::Agent(agent.clone()), MessageBody::Tool(call))?;
        self.tools.insert(key, i);
        Ok(())
    }

    pub(crate) fn tool_update(&mut self, agent: AgentId, update: &ToolCallUpdate) {
        let Some(&i) = self.tools.get(&(agent, update.call_id.clone())) else { return };
        if let MessageBody::Tool(call) = &mut self.messages[i].body {
            update.apply_to(call);
            self.touch(i);
        }
    }

    /// The agent's turn is over: its next text starts a new entry.
    pub(crate) fn end_stream(&mut self, agent: AgentId) {
        self.streaming.remove(&agent);
    }

    /// The agent's session ended: its tool call ids won't come again.
    pub(crate) fn end_session(&mut self, agent: AgentId) {
        self.end_stream(agent);
        self.tools.retain(|(a, _), _| *a != agent);
    }

    /// Write every changed entry.
    pub(crate) fn flush(&mut self, store: &mut Store) -> Result<(), StoreError> {
        if self.dirty.is_empty() {
            return Ok(());
        }
        store.update_messages(self.dirty.iter().map(|&i| &self.messages[i]))?;
        self.dirty.clear();
        Ok(())
    }

    fn append(&mut self, store: &Store, author: Author, body: MessageBody) -> Result<usize, StoreError> {
        let message = store.append_message(self.channel, self.thread, author, body)?;
        self.messages.push(message);
        self.rev += 1;
        self.revs.push(self.rev);
        Ok(self.messages.len() - 1)
    }

    /// Answer the question in entry `message`, if it's one still waiting: who asked, and what.
    pub(crate) fn answer_question(
        &mut self,
        message: MessageId,
        answer: rtveli_model::Answer,
    ) -> Option<(AgentId, String)> {
        let i = self.messages.iter().position(|m| m.id == message)?;
        let asker = self.messages[i].author.agent()?;
        let MessageBody::Question { text, answer: slot @ None, .. } = &mut self.messages[i].body else { return None };
        *slot = Some(answer);
        let question = text.clone();
        self.touch(i);
        Some((asker, question))
    }

    /// Mark the agent's last entry after `after` with what its turn spent; that entry, if it
    /// said or did anything.
    pub(crate) fn mark_spent(
        &mut self,
        agent: AgentId,
        after: Option<MessageId>,
        spend: rtveli_model::Spend,
        model: Option<String>,
    ) -> Option<MessageId> {
        let i =
            self.messages.iter().rposition(|m| after.is_none_or(|a| m.id > a) && m.author.agent() == Some(agent))?;
        self.messages[i].spent = Some(spend);
        self.messages[i].model = model;
        self.touch(i);
        Some(self.messages[i].id)
    }

    /// Entry `i` changed: store it with the next flush, and give it a new revision.
    fn touch(&mut self, i: usize) {
        self.dirty.insert(i);
        self.rev += 1;
        self.revs[i] = self.rev;
    }
}
