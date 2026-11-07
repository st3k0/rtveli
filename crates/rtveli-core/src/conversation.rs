//! One agent's conversation: stored messages, kept in step with the agent's live events.
//!
//! New entries are written to the store at once (so they have ids). Entries that keep changing
//! (streamed text, tool status) are marked dirty and written in one batch by [`flush`].
//!
//! [`flush`]: Conversation::flush

use std::collections::{BTreeSet, HashMap};

use rtveli_agents::ToolCallUpdate;
use rtveli_model::{AgentId, Message, MessageBody, MessageId, ToolCall};
use rtveli_store::{Store, StoreError};

/// How much history is loaded for display.
const LOADED_MESSAGES: usize = 1_000;

/// Which kind of streamed text a chunk belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stream {
    Reply,
    Thought,
}

pub(crate) struct Conversation {
    agent: AgentId,
    messages: Vec<Message>,
    /// The entry receiving streamed text, while the last thing that arrived was text.
    streaming: Option<usize>,
    /// Tool call id → its entry, for the current session.
    tools: HashMap<String, usize>,
    /// Entries changed since the last flush.
    dirty: BTreeSet<usize>,
}

impl Conversation {
    pub(crate) fn load(store: &Store, agent: AgentId) -> Result<Conversation, StoreError> {
        Ok(Conversation {
            agent,
            messages: store.recent_messages(agent, LOADED_MESSAGES)?,
            streaming: None,
            tools: HashMap::new(),
            dirty: BTreeSet::new(),
        })
    }

    pub(crate) fn messages(&self) -> &[Message] {
        &self.messages
    }

    /// The entry that streamed text is going into, if any.
    pub(crate) fn streaming(&self) -> Option<MessageId> {
        self.streaming.map(|i| self.messages[i].id)
    }

    pub(crate) fn push(&mut self, store: &Store, body: MessageBody) -> Result<(), StoreError> {
        self.end_stream();
        self.append(store, body).map(|_| ())
    }

    /// Streamed text goes on the end of the current entry of the same kind, or starts one.
    pub(crate) fn stream(&mut self, store: &Store, kind: Stream, chunk: &str) -> Result<(), StoreError> {
        if let Some(i) = self.streaming {
            match (&mut self.messages[i].body, kind) {
                (MessageBody::Agent { text }, Stream::Reply) | (MessageBody::Thought { text }, Stream::Thought) => {
                    text.push_str(chunk);
                    self.dirty.insert(i);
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
        self.streaming = Some(self.append(store, body)?);
        Ok(())
    }

    pub(crate) fn tool_call(&mut self, store: &Store, call: ToolCall) -> Result<(), StoreError> {
        self.end_stream();
        let call_id = call.call_id.clone();
        // Some agents repeat `tool_call` for a call they already announced: update it in place.
        if let Some(&i) = self.tools.get(&call_id) {
            self.messages[i].body = MessageBody::Tool(call);
            self.dirty.insert(i);
            return Ok(());
        }
        let i = self.append(store, MessageBody::Tool(call))?;
        self.tools.insert(call_id, i);
        Ok(())
    }

    pub(crate) fn tool_update(&mut self, update: &ToolCallUpdate) {
        let Some(&i) = self.tools.get(&update.call_id) else { return };
        if let MessageBody::Tool(call) = &mut self.messages[i].body {
            update.apply_to(call);
            self.dirty.insert(i);
        }
    }

    /// The turn is over: the next text starts a new entry.
    pub(crate) fn end_stream(&mut self) {
        self.streaming = None;
    }

    /// A new session starts: its tool call ids are new too.
    pub(crate) fn new_session(&mut self) {
        self.end_stream();
        self.tools.clear();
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

    fn append(&mut self, store: &Store, body: MessageBody) -> Result<usize, StoreError> {
        let message = store.append_message(self.agent, body)?;
        self.messages.push(message);
        Ok(self.messages.len() - 1)
    }
}
