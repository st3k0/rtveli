use std::collections::HashMap;
use std::path::Path;

use rtveli_agents::{Launch, Session, SessionCommand, SessionEvent, Wake};
use rtveli_model::{Agent, AgentId, AgentSpec, Message, MessageBody, MessageId, PermissionRequest};
use rtveli_store::{Store, StoreError};
use serde::Serialize;

use crate::command::{Command, CoreError, Outcome};
use crate::conversation::{Conversation, Stream};
use crate::prompt;

/// Where an agent's session stands, as shown to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub enum Status {
    /// No session yet; the next message starts one.
    Idle,
    /// The agent program is starting (a first `npx` run downloads its adapter).
    Starting,
    Ready,
    /// A turn is running.
    Working,
    /// The agent program exited; the next message starts a new session.
    Stopped,
}

impl Status {
    /// Busy agents take no new message until the turn ends or is stopped.
    pub fn is_busy(self) -> bool {
        matches!(self, Status::Starting | Status::Working)
    }
}

/// Context window use reported by the agent, in tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Usage {
    pub used: u64,
    pub size: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Starting,
    Ready,
    Exited,
}

/// A running (or just exited) agent session.
struct Live {
    /// `None` for a session that exists only through [`Core::apply_event`] (previews, tests).
    session: Option<Session>,
    phase: Phase,
    /// A prompt is out and its turn hasn't ended.
    working: bool,
    permission: Option<PermissionRequest>,
    usage: Option<Usage>,
    /// No prompt sent yet: the next one carries instructions and history.
    fresh: bool,
}

impl Live {
    fn new() -> Live {
        Live { session: None, phase: Phase::Starting, working: false, permission: None, usage: None, fresh: true }
    }

    /// Queue a command for the agent; false once its program has stopped. A preview session
    /// (no program) takes every command and does nothing with it.
    fn send(&self, command: SessionCommand) -> bool {
        self.session.as_ref().is_none_or(|s| s.send(command))
    }
}

/// Rtveli's core: agents, their sessions and their history.
///
/// Clients change things only through [`Core::execute`] and read state through the accessors.
/// Agent events are applied (and stored) by [`Core::poll`], which the client calls whenever
/// `wake` fires.
pub struct Core {
    store: Store,
    agents: Vec<Agent>,
    conversations: HashMap<AgentId, Conversation>,
    live: HashMap<AgentId, Live>,
    wake: Wake,
}

impl Core {
    /// Open the workspace database at `path`. `wake` is called (from any thread) when an agent
    /// has news; the client should then call [`Core::poll`] on its own thread.
    pub fn open(path: &Path, wake: Wake) -> Result<Core, CoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| CoreError::Io(format!("Could not create {}: {e}", dir.display())))?;
        }
        Core::with_store(Store::open(path)?, wake)
    }

    /// A core on a throwaway in-memory database, for tests and previews.
    pub fn in_memory(wake: Wake) -> Result<Core, CoreError> {
        Core::with_store(Store::open_in_memory()?, wake)
    }

    fn with_store(store: Store, wake: Wake) -> Result<Core, CoreError> {
        let agents = store.agents()?;
        let mut conversations = HashMap::new();
        for agent in &agents {
            conversations.insert(agent.id, Conversation::load(&store, agent.id)?);
        }
        Ok(Core { store, agents, conversations, live: HashMap::new(), wake })
    }

    /// Replace the waker: a window only has one once it is open. Sessions started later use it.
    pub fn set_wake(&mut self, wake: Wake) {
        self.wake = wake;
    }

    // Reading

    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    pub fn agent(&self, id: AgentId) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn messages(&self, id: AgentId) -> &[Message] {
        self.conversations.get(&id).map_or(&[], Conversation::messages)
    }

    /// The message that streamed text is currently going into.
    pub fn streaming(&self, id: AgentId) -> Option<MessageId> {
        self.conversations.get(&id).and_then(Conversation::streaming)
    }

    pub fn status(&self, id: AgentId) -> Status {
        match self.live.get(&id) {
            None => Status::Idle,
            Some(live) => match (live.phase, live.working) {
                (Phase::Starting, _) => Status::Starting,
                (Phase::Ready, true) => Status::Working,
                (Phase::Ready, false) => Status::Ready,
                (Phase::Exited, _) => Status::Stopped,
            },
        }
    }

    pub fn permission(&self, id: AgentId) -> Option<&PermissionRequest> {
        self.live.get(&id).and_then(|l| l.permission.as_ref())
    }

    pub fn usage(&self, id: AgentId) -> Option<Usage> {
        self.live.get(&id).and_then(|l| l.usage)
    }

    // Changing

    pub fn execute(&mut self, command: Command) -> Result<Outcome, CoreError> {
        match command {
            Command::CreateAgent { spec } => self.create_agent(&spec).map(Outcome::AgentCreated),
            Command::UpdateAgent { agent, spec } => self.update_agent(agent, &spec).map(|()| Outcome::Done),
            Command::DeleteAgent { agent } => self.delete_agent(agent).map(|()| Outcome::Done),
            Command::Send { agent, text } => self.send(agent, &text).map(|()| Outcome::Done),
            Command::AnswerPermission { agent, option_id } => self.answer(agent, option_id).map(|()| Outcome::Done),
            Command::Cancel { agent } => self.cancel(agent).map(|()| Outcome::Done),
        }
    }

    fn create_agent(&mut self, spec: &AgentSpec) -> Result<AgentId, CoreError> {
        let spec = normalized(spec);
        spec.validate()?;
        ensure_folder(&spec.folder)?;
        let agent = self.store.create_agent(&spec)?;
        tracing::info!(agent = %agent.id, name = agent.name(), "agent created");
        self.conversations.insert(agent.id, Conversation::load(&self.store, agent.id)?);
        let id = agent.id;
        self.agents.push(agent);
        Ok(id)
    }

    fn update_agent(&mut self, id: AgentId, spec: &AgentSpec) -> Result<(), CoreError> {
        let spec = normalized(spec);
        spec.validate()?;
        let name = self.name_of(id)?;
        if self.status(id).is_busy() {
            return Err(CoreError::Busy { name });
        }
        ensure_folder(&spec.folder)?;
        let updated = self.store.update_agent(id, &spec)?;
        // Instructions, provider and folder are fixed for a session's life: start afresh.
        self.end_session(id);
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) {
            *agent = updated;
        }
        Ok(())
    }

    fn delete_agent(&mut self, id: AgentId) -> Result<(), CoreError> {
        self.end_session(id);
        self.store.delete_agent(id)?;
        self.agents.retain(|a| a.id != id);
        self.conversations.remove(&id);
        tracing::info!(agent = %id, "agent deleted");
        Ok(())
    }

    fn send(&mut self, id: AgentId, text: &str) -> Result<(), CoreError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(CoreError::EmptyMessage);
        }
        let agent = self.agent(id).cloned().ok_or(StoreError::NoSuchAgent(id))?;
        if self.status(id).is_busy() {
            return Err(CoreError::Busy { name: agent.spec.name });
        }
        if matches!(self.status(id), Status::Idle | Status::Stopped) {
            self.start_session(&agent)?;
        }
        let conversation = self.conversations.get_mut(&id).ok_or(StoreError::NoSuchAgent(id))?;
        let live = self.live.get_mut(&id).ok_or(StoreError::NoSuchAgent(id))?;
        let prompt =
            if live.fresh { prompt::first_prompt(&agent, conversation.messages(), text) } else { text.to_string() };
        if !live.send(SessionCommand::Prompt(prompt)) {
            return Err(CoreError::Io(format!("{} has stopped.", agent.spec.name)));
        }
        live.fresh = false;
        live.working = true;
        conversation.push(&self.store, MessageBody::User { text: text.to_string() })?;
        Ok(())
    }

    fn start_session(&mut self, agent: &Agent) -> Result<(), CoreError> {
        ensure_folder(&agent.spec.folder)?;
        let launch = Launch::for_provider(&agent.spec.provider, &agent.spec.folder)?;
        let session = rtveli_agents::spawn(&launch, self.wake.clone()).map_err(|e| CoreError::Io(e.to_string()))?;
        tracing::info!(agent = %agent.id, provider = agent.spec.provider.label(), "session starting");
        if let Some(conversation) = self.conversations.get_mut(&agent.id) {
            conversation.new_session();
        }
        let live = Live { session: Some(session), ..Live::new() };
        self.live.insert(agent.id, live);
        Ok(())
    }

    /// Stop the agent program, if one runs. Its history stays.
    fn end_session(&mut self, id: AgentId) {
        if self.live.remove(&id).is_some() {
            tracing::info!(agent = %id, "session ended");
        }
        if let Some(conversation) = self.conversations.get_mut(&id) {
            conversation.end_stream();
        }
    }

    fn answer(&mut self, id: AgentId, option_id: Option<String>) -> Result<(), CoreError> {
        let Some(live) = self.live.get_mut(&id) else { return Ok(()) };
        let Some(request) = live.permission.take() else { return Ok(()) };
        let chosen = option_id.as_ref().and_then(|o| request.options.iter().find(|opt| &opt.id == o));
        let note = match chosen {
            Some(option) => format!("{}: {}", option.name, request.title),
            None => format!("Dismissed: {}", request.title),
        };
        live.send(SessionCommand::Permission { request_id: request.request_id, option_id });
        if let Some(conversation) = self.conversations.get_mut(&id) {
            conversation.push(&self.store, MessageBody::Notice { text: note })?;
        }
        Ok(())
    }

    fn cancel(&mut self, id: AgentId) -> Result<(), CoreError> {
        let Some(live) = self.live.get_mut(&id) else { return Ok(()) };
        if !live.working {
            return Ok(());
        }
        // ACP: a cancelled turn's open permission questions must be answered as cancelled.
        if let Some(request) = live.permission.take() {
            live.send(SessionCommand::Permission { request_id: request.request_id, option_id: None });
        }
        live.send(SessionCommand::Cancel);
        Ok(())
    }

    // Agent events

    /// Apply every queued agent event and store the results. Returns whether anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = false;
        let ids: Vec<AgentId> = self.live.keys().copied().collect();
        for id in ids {
            while let Some(event) = self.live.get(&id).and_then(|l| l.session.as_ref()?.try_event()) {
                changed = true;
                if let Err(e) = self.apply(id, event) {
                    tracing::error!(agent = %id, "could not store an agent event: {e}");
                }
            }
            if let Some(conversation) = self.conversations.get_mut(&id)
                && let Err(e) = conversation.flush(&mut self.store)
            {
                tracing::error!(agent = %id, "could not store the conversation: {e}");
            }
        }
        changed
    }

    /// Apply an agent event as if the agent's session had reported it, and store the result.
    /// For previews and tests: a client normally gets events through [`Core::poll`].
    pub fn apply_event(&mut self, id: AgentId, event: SessionEvent) -> Result<(), CoreError> {
        self.live.entry(id).or_insert_with(Live::new);
        self.apply(id, event)?;
        if let Some(conversation) = self.conversations.get_mut(&id) {
            conversation.flush(&mut self.store)?;
        }
        Ok(())
    }

    fn apply(&mut self, id: AgentId, event: SessionEvent) -> Result<(), StoreError> {
        let name = self.agent(id).map(|a| a.spec.name.clone()).unwrap_or_default();
        let (Some(live), Some(conversation)) = (self.live.get_mut(&id), self.conversations.get_mut(&id)) else {
            return Ok(());
        };
        let store = &self.store;
        match event {
            SessionEvent::Starting => live.phase = Phase::Starting,
            SessionEvent::Ready { .. } => live.phase = Phase::Ready,
            SessionEvent::MessageChunk(text) => conversation.stream(store, Stream::Reply, &text)?,
            SessionEvent::ThoughtChunk(text) => conversation.stream(store, Stream::Thought, &text)?,
            SessionEvent::ToolCall(call) => conversation.tool_call(store, call)?,
            SessionEvent::ToolCallUpdate(update) => conversation.tool_update(&update),
            SessionEvent::Plan(steps) if !steps.is_empty() => {
                conversation.push(store, MessageBody::Notice { text: format!("Plan: {}", steps.join(" → ")) })?;
            }
            SessionEvent::Plan(_) => {}
            SessionEvent::PermissionRequest(request) => live.permission = Some(request),
            SessionEvent::Usage { used, size } => live.usage = Some(Usage { used, size }),
            SessionEvent::TurnEnded { stop_reason } => {
                live.working = false;
                live.permission = None;
                conversation.end_stream();
                if let Some(note) = turn_note(&stop_reason) {
                    conversation.push(store, MessageBody::Notice { text: note.into() })?;
                }
            }
            SessionEvent::Error(text) => conversation.push(store, MessageBody::Error { text })?,
            SessionEvent::Exited(code) => {
                live.phase = Phase::Exited;
                live.working = false;
                live.permission = None;
                let text = match code {
                    Some(0) => format!("{name} stopped."),
                    Some(code) => format!("{name} stopped (exit code {code})."),
                    None => format!("{name} stopped."),
                };
                conversation.push(store, MessageBody::Error { text })?;
            }
        }
        Ok(())
    }

    fn name_of(&self, id: AgentId) -> Result<String, CoreError> {
        Ok(self.agent(id).ok_or(StoreError::NoSuchAgent(id))?.spec.name.clone())
    }
}

/// What to tell the user when a turn ends some other way than finishing.
fn turn_note(stop_reason: &str) -> Option<&'static str> {
    match stop_reason {
        "end_turn" | "error" => None,
        "cancelled" => Some("Stopped."),
        "max_tokens" | "max_turn_requests" => Some("The agent hit its length limit for this turn."),
        "refusal" => Some("The agent declined to continue."),
        _ => Some("The turn ended early."),
    }
}

/// Trim what the user typed; the folder keeps its exact path.
fn normalized(spec: &AgentSpec) -> AgentSpec {
    AgentSpec {
        name: spec.name.trim().to_string(),
        instructions: spec.instructions.trim().to_string(),
        provider: match &spec.provider {
            rtveli_model::Provider::Custom { command } => {
                rtveli_model::Provider::Custom { command: command.trim().into() }
            }
            other => other.clone(),
        },
        folder: spec.folder.clone(),
    }
}

fn ensure_folder(folder: &Path) -> Result<(), CoreError> {
    std::fs::create_dir_all(folder)
        .map_err(|e| CoreError::Io(format!("Could not create the folder {}: {e}", folder.display())))
}
