//! Side questions: a person asks an agent something about a chat without adding to it. A fresh
//! session of the agent, on its provider and in its folder, that only looks, answers once from
//! the conversation so far; the answer goes to the one who asked, in their snapshot, and the
//! session closes. Nothing is stored in the channel, no other agent hears of it, and the agent's
//! own session there never sees it. It runs beside the agent's turn, not in its queue.

use std::collections::HashMap;

use rtveli_agents::{Launch, Session, SessionCommand, SessionEvent};
use rtveli_model::{Agent, AgentId, Author, ChannelId, Message, PersonId, ThreadId, Tokens};
use rtveli_store::StoreError;
use serde::{Deserialize, Serialize};

use super::Core;
use crate::command::{CoreError, Outcome};
use crate::prompt::{Prompt, Trigger};

/// Where a side question stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SideState {
    /// The agent is answering; the answer streams in.
    Asking,
    Answered,
    /// Stopped before it finished: the agent tried to change something, or its turn was cut off.
    Stopped,
    /// It couldn't answer; `error` says why.
    Failed,
}

/// A side question and its answer, as the person who asked sees it. Only they get it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SideQuestion {
    pub agent: AgentId,
    /// The channel whose conversation it's about.
    pub channel: ChannelId,
    /// The thread it's about, when it was asked in one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    pub question: String,
    /// The answer so far.
    pub answer: String,
    pub state: SideState,
    /// What went wrong, for the person.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// Who asks: a person on a shared workspace, or (`None`) the person at this computer.
pub(super) type Asker = Option<PersonId>;

/// A side question under way, or answered and still shown.
pub(crate) struct Aside {
    shown: SideQuestion,
    /// The session answering it; gone once it's done.
    session: Option<Session>,
    /// The session said it's ready: an error before that means it never got going.
    ready: bool,
    /// It tried to change something and was stopped.
    tripped: bool,
    tokens: Tokens,
    /// Answer text held back while it could be the start of a secret's value.
    held: super::secrets::Held,
}

impl Core {
    /// The side questions `asker` has asked and not put away, by agent.
    pub fn side_questions_for(&self, asker: Asker) -> Vec<SideQuestion> {
        let mut mine: Vec<SideQuestion> =
            self.asides.iter().filter(|((who, _), _)| *who == asker).map(|(_, a)| a.shown.clone()).collect();
        mine.sort_by_key(|q| q.agent);
        mine
    }

    /// Who the command being run is for, as side questions are kept.
    fn asker(&self) -> Asker {
        match &self.actor {
            Author::Person(person) => Some(person.id),
            _ => None,
        }
    }

    pub(super) fn ask_side_question(
        &mut self,
        channel_id: ChannelId,
        agent_id: AgentId,
        text: &str,
        thread: Option<ThreadId>,
    ) -> Result<Outcome, CoreError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(CoreError::EmptyQuestion);
        }
        let channel = self.channel(channel_id).cloned().ok_or(StoreError::NoSuchChannel(channel_id))?;
        if let Some(thread) = thread
            && self.thread(thread).is_none_or(|t| t.channel != channel_id)
        {
            return Err(CoreError::NoSuchThread);
        }
        let agent = self.agent(agent_id).cloned().ok_or(StoreError::NoSuchAgent(agent_id))?;
        self.may_ask(&[agent_id])?;
        if !channel.spec.members.contains(&agent_id) {
            return Err(CoreError::NotInChannel {
                agent: agent.name().to_string(),
                channel: channel.name().to_string(),
            });
        }
        let asker = self.asker();
        if self.asides.get(&(asker, agent_id)).is_some_and(|a| a.shown.state == SideState::Asking) {
            return Err(CoreError::SideQuestionRunning { name: agent.name().to_string() });
        }
        // It spends like any turn, so a budget that holds the agent's work holds this too. A
        // paused agent may be asked: it only looks, and its queue isn't touched.
        if let Some(reason) = self.budget_reached(agent_id) {
            return Err(CoreError::SideQuestionHeld { reason });
        }
        let provider = self.provider_of(&agent).clone();
        // Where the agent works, making nothing: a side question doesn't make a worktree.
        let place = self.place_for(super::turns::SessionKey { agent: agent_id, channel: channel_id, thread }, &agent);
        super::ensure_folder(&place)?;
        let from = match &self.actor {
            Author::Person(person) => Some(person.name.clone()),
            _ => None,
        };
        let prompt = self.side_prompt(&agent, (channel_id, thread), text, from.as_deref(), provider.has_tools());
        // No team tools, Browse or MCP servers of its own: it only reads, and posts nothing.
        // Its secrets, as its own sessions have them: a chat API's key among them.
        // Signed in to the account the provider's pool gives now, as a new session would be.
        let (env, _) = self.session_env(agent_id, provider.kind());
        let launch = Launch::for_provider(&provider, &place)?.with_effort(agent.spec.effort).with_env(env);
        let session =
            rtveli_agents::spawn(&launch, self.waker()).map_err(|e| super::start_error(provider.kind(), &e))?;
        session.send(SessionCommand::ReadOnly(true));
        session.send(SessionCommand::Prompt(prompt));
        tracing::info!(agent = %agent_id, channel = %channel_id, "side question asked");
        let shown = SideQuestion {
            agent: agent_id,
            channel: channel_id,
            thread,
            question: text.to_string(),
            answer: String::new(),
            state: SideState::Asking,
            error: None,
        };
        let aside = Aside {
            shown,
            session: Some(session),
            ready: false,
            tripped: false,
            tokens: Tokens::default(),
            held: super::secrets::Held::default(),
        };
        // A finished one to the same agent makes way.
        if let Some(old) = self.asides.insert((asker, agent_id), aside) {
            self.record_side_spend(old.shown.agent, old.shown.channel, old.tokens);
        }
        Ok(Outcome::Done)
    }

    /// Stop the asker's side question to `agent` if it's running, keeping it, and the answer as
    /// far as it came, for them to read.
    pub(super) fn stop_side_question(&mut self, agent: AgentId) {
        let asker = self.asker();
        self.stop_aside((asker, agent));
    }

    fn stop_aside(&mut self, key: (Asker, AgentId)) {
        let agent = key.1;
        let Some(aside) = self.asides.get_mut(&key) else { return };
        if aside.shown.state != SideState::Asking {
            return;
        }
        // Dropping its session stops the program.
        aside.session = None;
        aside.shown.state = SideState::Stopped;
        let tokens = std::mem::take(&mut aside.tokens);
        let channel = aside.shown.channel;
        tracing::info!(%agent, "side question stopped");
        self.record_side_spend(agent, channel, tokens);
    }

    /// Whether any side question is being answered.
    pub(super) fn side_questions_running(&self) -> bool {
        self.asides.values().any(|a| a.shown.state == SideState::Asking)
    }

    /// Whether a side question `asker` asked is being answered: only theirs show as busy to them.
    pub(crate) fn side_questions_running_for(&self, asker: Asker) -> bool {
        self.asides.iter().any(|((who, _), a)| *who == asker && a.shown.state == SideState::Asking)
    }

    /// Stop every side question being answered, for everyone (Stop all): each stays, stopped.
    pub(super) fn stop_all_side_questions(&mut self) {
        let running: Vec<(Asker, AgentId)> =
            self.asides.iter().filter(|(_, a)| a.shown.state == SideState::Asking).map(|(k, _)| *k).collect();
        for key in running {
            self.stop_aside(key);
        }
    }

    /// Stop and put away the side questions `which` says to: ones to an agent that's gone, or
    /// that left the channel, or asked by someone who was removed.
    pub(super) fn drop_side_questions_where(&mut self, which: impl Fn(Asker, AgentId, ChannelId) -> bool) {
        let gone: Vec<(Asker, AgentId)> = self
            .asides
            .iter()
            .filter(|((asker, agent), a)| which(*asker, *agent, a.shown.channel))
            .map(|(k, _)| *k)
            .collect();
        for key in gone {
            if let Some(aside) = self.asides.remove(&key) {
                self.record_side_spend(aside.shown.agent, aside.shown.channel, aside.tokens);
            }
        }
    }

    /// Put away every side question about a thread that's going.
    pub(super) fn drop_thread_side_questions(&mut self, thread: ThreadId) {
        let gone: Vec<(Asker, AgentId)> =
            self.asides.iter().filter(|(_, a)| a.shown.thread == Some(thread)).map(|(k, _)| *k).collect();
        for key in gone {
            if let Some(aside) = self.asides.remove(&key) {
                self.record_side_spend(aside.shown.agent, aside.shown.channel, aside.tokens);
            }
        }
    }

    /// Put the asker's side question to `agent` away, stopping it first if it's running.
    pub(super) fn dismiss_side_question(&mut self, agent: AgentId) {
        let asker = self.asker();
        // Dropping its session stops the program.
        if let Some(aside) = self.asides.remove(&(asker, agent)) {
            self.record_side_spend(aside.shown.agent, aside.shown.channel, aside.tokens);
        }
    }

    /// A fresh session's first prompt, as a fork's agents get it: the agent, the channel and its
    /// conversation so far, then the question. About a thread: the message it started from, and
    /// the thread's latest.
    fn side_prompt(&self, agent: &Agent, at: super::turns::At, text: &str, from: Option<&str>, tools: bool) -> String {
        let (channel_id, thread) = at;
        let Some(channel) = self.channel(channel_id) else { return text.to_string() };
        let parent: Vec<Message> = thread
            .and_then(|t| self.thread(t))
            .and_then(|t| self.original(channel_id, t.parent).ok().flatten())
            .into_iter()
            .collect();
        let in_thread =
            thread.and_then(|t| self.thread(t)).map(|t| crate::prompt::InThread { title: &t.title, before: &parent });
        let history = match thread {
            Some(t) => self.thread_messages(t),
            None => self.messages(channel_id),
        };
        let others: Vec<&Agent> =
            channel.spec.members.iter().filter(|&&m| m != agent.id).filter_map(|&m| self.agent(m)).collect();
        let memory = self.memory_of(agent.id);
        let folder = tools
            .then(|| self.place_for(super::turns::SessionKey { agent: agent.id, channel: channel_id, thread }, agent));
        Prompt {
            agent,
            channel,
            others: &others,
            memory: &memory,
            team_tools: false,
            browser: false,
            pages: false,
            branch: self.branches.get(&agent.id).map(|(branch, _)| branch),
            fresh: true,
            history,
            trigger: Trigger::Aside { text, from },
            folder: folder.as_deref(),
            thread: in_thread,
            notes: None,
        }
        .render()
    }

    /// Take in what side sessions said; a session ends once its turn has. `true` when something
    /// changed.
    pub(super) fn poll_asides(&mut self) -> bool {
        let keys: Vec<(Asker, AgentId)> = self.asides.keys().copied().collect();
        let mut changed = false;
        for key in keys {
            while let Some(event) = self.asides.get(&key).and_then(|a| a.session.as_ref()?.try_event()) {
                changed = true;
                if self.apply_side_event(key, event) {
                    if let Some(aside) = self.asides.get_mut(&key) {
                        // Dropping the session stops the program; the answer stays until put away.
                        aside.session = None;
                        tracing::info!(agent = %key.1, state = ?aside.shown.state, "side question done");
                        let tokens = std::mem::take(&mut aside.tokens);
                        let (agent, channel) = (aside.shown.agent, aside.shown.channel);
                        self.record_side_spend(agent, channel, tokens);
                    }
                    break;
                }
            }
        }
        changed
    }

    /// Apply one event of a side session. `true` once it's done.
    fn apply_side_event(&mut self, key: (Asker, AgentId), event: SessionEvent) -> bool {
        let name = self.agent_ref(key.1).name;
        let event = super::secrets::redact_event(&self.secrets.redactor, event);
        let redactor = &self.secrets.redactor;
        let Some(aside) = self.asides.get_mut(&key) else { return true };
        if aside.held.kind().is_some_and(|kind| super::secrets::ends_text(&event, kind))
            && let Some((_, text)) = aside.held.release()
        {
            aside.shown.answer.push_str(&text);
        }
        let send = |aside: &Aside, command| {
            if let Some(session) = &aside.session {
                session.send(command);
            }
        };
        match event {
            SessionEvent::Ready { .. } => aside.ready = true,
            SessionEvent::MessageChunk(text) => {
                let shown = aside.held.take(redactor, crate::conversation::Stream::Reply, &text);
                aside.shown.answer.push_str(&shown);
            }
            SessionEvent::Tokens(tokens) => aside.tokens.add(tokens),
            // It only looks: whatever it asks to do, the answer is no, and an edit stops it.
            SessionEvent::PermissionRequest(request) => {
                let refuse = request.options.iter().find(|o| !o.kind.allows()).map(|o| o.id.clone());
                send(aside, SessionCommand::Permission { request_id: request.request_id, option_id: refuse });
            }
            SessionEvent::ToolCall(call) if super::plans::changes_files(&call) && !aside.tripped => {
                aside.tripped = true;
                aside.shown.error = Some(format!(
                    "{name} started changing files, so Rtveli stopped the side question: it may only look."
                ));
                send(aside, SessionCommand::Cancel);
            }
            SessionEvent::Error(text) | SessionEvent::LimitReached(text) => {
                aside.shown.error.get_or_insert(text);
                if !aside.ready {
                    aside.shown.state = SideState::Failed;
                    return true;
                }
            }
            SessionEvent::TurnEnded { stop_reason } => {
                aside.shown.state = match stop_reason.as_str() {
                    _ if aside.tripped => SideState::Stopped,
                    "end_turn" => SideState::Answered,
                    "error" => SideState::Failed,
                    _ => SideState::Stopped,
                };
                return true;
            }
            SessionEvent::Exited(_) => {
                if aside.shown.state == SideState::Asking {
                    aside.shown.state = SideState::Failed;
                    aside.shown.error.get_or_insert_with(|| format!("{name} stopped before answering."));
                }
                return true;
            }
            _ => {}
        }
        false
    }

    /// Record what a side question spent, as any turn's spending is, for no message.
    fn record_side_spend(&self, agent: AgentId, channel: ChannelId, tokens: Tokens) {
        if tokens.is_empty() {
            return;
        }
        let Some(record) = self.priced(agent, channel, tokens, None) else { return };
        if let Err(e) = self.store.record_usage(&record) {
            tracing::error!("could not record a side question's spending: {e}");
        }
    }
}

/// Every side question, by who asked and which agent.
pub(super) type Asides = HashMap<(Asker, AgentId), Aside>;
