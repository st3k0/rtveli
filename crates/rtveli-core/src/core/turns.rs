//! Agent turns: routing the user's messages, each agent's queue of work per channel, starting and
//! ending sessions, and applying what agents report.

use rtveli_agents::{Launch, Session, SessionCommand, SessionEvent};
use rtveli_hub::SERVER_NAME;
use rtveli_model::{
    Agent, AgentId, AgentRef, Author, Channel, ChannelId, ChannelKind, MENTION_ALL, Message, MessageBody, MessageId,
    PermissionKind, PermissionRequest, ThreadId, mentions,
};
use rtveli_store::{SavedSession, StoreError};
use serde::{Deserialize, Serialize};

use super::workflow_runs::RunAt;
use super::{Core, ensure_folder};
use crate::command::{CoreError, Outcome};
use crate::conversation::{Conversation, Stream};
use crate::prompt::{Branched, Prompt, Trigger};

/// Where an agent's session in a channel stands, as shown to the user. Ordered from least to
/// most busy.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Status {
    /// No session yet; the next message starts one.
    Idle,
    /// The agent program exited; the next message starts a new session.
    Stopped,
    Ready,
    /// The agent program is starting (a first `npx` run downloads its adapter).
    Starting,
    /// A turn is running.
    Working,
}

impl Status {
    /// Busy agents take new work after the current turn.
    pub fn is_busy(self) -> bool {
        matches!(self, Status::Starting | Status::Working)
    }
}

/// Context window use reported by the agent, in tokens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    pub used: u64,
    pub size: u64,
}

/// One agent working in one channel's main chat, or in one of its threads. Each has its own
/// session, so each chat and each thread is its own context.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct SessionKey {
    pub agent: AgentId,
    pub channel: ChannelId,
    pub thread: Option<ThreadId>,
}

/// A conversation: a channel's main chat (`None`), or one of its threads.
pub(crate) type At = (ChannelId, Option<ThreadId>);

impl SessionKey {
    /// The agent in the channel's main chat.
    pub fn main(agent: AgentId, channel: ChannelId) -> SessionKey {
        SessionKey { agent, channel, thread: None }
    }

    /// The conversation it works in.
    pub fn at(&self) -> At {
        (self.channel, self.thread)
    }
}

/// How a person's message is posted: with a model for it alone, planning first, or as steering
/// for the turns its agents are on.
#[derive(Default)]
pub(super) struct Posting {
    pub model: Option<String>,
    pub plan: bool,
    pub steer: bool,
    /// The thread it's posted in; `None`: the main chat.
    pub thread: Option<ThreadId>,
}

/// A turn waiting to run.
#[derive(Clone, Debug)]
pub(crate) enum Work {
    /// A person's message (`id`) addressed the agent; `from` names them on a shared workspace.
    /// `model` is one picked for this message alone, instead of the agent's own.
    /// `plan`: it proposes a plan and waits for approval before doing it.
    Message { id: MessageId, text: String, from: Option<String>, model: Option<String>, plan: bool },
    /// Someone answered the agent's plan, card `card`: carry it out (`plan: false`), or plan
    /// again with their changes (`plan: true`).
    Plan { card: MessageId, text: String, plan: bool },
    /// One of several agents' goes at a person's message `id`, shown side by side on `card`.
    Attempt { id: MessageId, card: MessageId, text: String, from: Option<String> },
    /// Another agent handed over a task, in message `id`. `depth` counts handoffs in the chain.
    Handoff { id: MessageId, from: String, task: String, depth: u8 },
    /// A workflow's step for the agent, posted as message `id`; its turn ending moves the run's
    /// thread on that step (`at`) on. `branched` says why, when a branch led to the step;
    /// `decide` when it asks yes or no.
    Workflow { id: MessageId, at: RunAt, workflow: String, text: String, branched: Option<Branched>, decide: bool },
    /// Interrupted work starts again on another provider; `reason` tells the agent why. `origin`
    /// is the message the interrupted work answered.
    Resume { reason: String, depth: u8, run: Option<RunAt>, origin: Option<MessageId> },
    /// The agent split its work with `start_threads`: this thread's piece, posted in the thread
    /// as message `id`. `depth` counts it as a handoff.
    Brief { id: MessageId, text: String, depth: u8 },
    /// Every thread of one `start_threads` call (`batch`) ended its first run: the agent
    /// combines their reports (`reports`, a line each) in the main chat. `id` is the message the
    /// threads started from; `depth` is theirs, so splitting again counts on from it.
    Combine { id: MessageId, reports: String, depth: u8, batch: u64 },
}

impl Work {
    /// What the work asks, in full.
    pub(super) fn request(&self) -> &str {
        match self {
            Work::Message { text, .. }
            | Work::Workflow { text, .. }
            | Work::Plan { text, .. }
            | Work::Attempt { text, .. }
            | Work::Brief { text, .. } => text.as_str(),
            Work::Combine { reports, .. } => reports.as_str(),
            Work::Handoff { task, .. } => task.as_str(),
            Work::Resume { reason, .. } => reason.as_str(),
        }
    }

    /// What the work asks, in one line: a checkpoint commit's message.
    pub(super) fn summary(&self) -> String {
        let text = self.request();
        let line = text.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("a turn");
        let mut short: String = line.chars().take(72).collect();
        if line.chars().count() > 72 {
            short.push('…');
        }
        short
    }

    /// The message that asked for this work, which the prompt shows as its trigger.
    fn message(&self) -> Option<MessageId> {
        match self {
            Work::Message { id, .. }
            | Work::Handoff { id, .. }
            | Work::Workflow { id, .. }
            | Work::Attempt { id, .. }
            | Work::Brief { id, .. }
            | Work::Combine { id, .. } => Some(*id),
            Work::Plan { card, .. } => Some(*card),
            Work::Resume { .. } => None,
        }
    }

    /// The message this work answers, even when it runs again after an interruption: a task's
    /// turn ending is found by it.
    pub(super) fn origin(&self) -> Option<MessageId> {
        match self {
            Work::Resume { origin, .. } => *origin,
            other => other.message(),
        }
    }

    /// The workflow run, and its step, this work is.
    pub(super) fn run(&self) -> Option<RunAt> {
        match self {
            Work::Workflow { at, .. } => Some(*at),
            Work::Resume { run, .. } => *run,
            Work::Message { .. }
            | Work::Handoff { .. }
            | Work::Plan { .. }
            | Work::Attempt { .. }
            | Work::Brief { .. }
            | Work::Combine { .. } => None,
        }
    }

    /// Whether its turn plans first instead of acting.
    pub(super) fn plans(&self) -> bool {
        matches!(self, Work::Message { plan: true, .. } | Work::Plan { plan: true, .. })
    }

    /// The model picked for this work alone, if one was.
    fn model(&self) -> Option<&str> {
        match self {
            Work::Message { model, .. } => model.as_deref(),
            _ => None,
        }
    }

    fn depth(&self) -> u8 {
        match self {
            Work::Message { .. } | Work::Workflow { .. } | Work::Plan { .. } | Work::Attempt { .. } => 0,
            Work::Handoff { depth, .. }
            | Work::Resume { depth, .. }
            | Work::Brief { depth, .. }
            | Work::Combine { depth, .. } => *depth,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Starting,
    Ready,
    Exited,
}

/// A running (or just exited) agent session.
pub(crate) struct Live {
    /// `None` for a session that exists only through [`Core::apply_event`] (previews, tests).
    pub(super) session: Option<Session>,
    phase: Phase,
    /// A prompt is out and its turn hasn't ended.
    pub(super) working: bool,
    pub(super) permission: Option<PermissionRequest>,
    pub(super) usage: Option<Usage>,
    /// No prompt sent yet: the next one carries instructions and history.
    pub(super) fresh: bool,
    /// The last channel message the agent has been shown.
    pub(super) seen: Option<MessageId>,
    /// The running turn's handoff depth (0 when the user started it).
    pub(super) depth: u8,
    /// This session's team tools token.
    token: Option<String>,
    /// The session was given Browse, the person's web browser.
    browser: bool,
    /// The session was given the browser panel's tools.
    pages: bool,
    /// The provider's limit message, when this turn hit the plan's limit.
    pub(super) limit: Option<String>,
    /// The provider account it signed in with; `None`: the computer's own sign-in.
    pub(super) account: Option<rtveli_model::AccountId>,
    /// The workflow run, and its step, this turn is.
    pub(super) run: Option<RunAt>,
    /// How the last turn ended.
    pub(super) last_stop: Option<String>,
    /// What the running turn was asked, in one line.
    pub(super) task: Option<String>,
    /// The message the running work answers ([`Work::origin`]).
    pub(super) origin: Option<MessageId>,
    /// Messages it already had that their writers changed since, said at its next turn.
    pub(super) edits: Vec<String>,
    /// Picking up the agent's last session: the first prompt waits until the agent says whether
    /// it could (then it's told only what's new) or opened a new one.
    resuming: bool,
    /// The program stopped mid-work: what it was doing, to carry on with ([`Core::after_exit`]),
    /// and its exit code.
    crashed: Option<(Option<Work>, Option<i32>)>,
    /// What the running turn has spent so far.
    pub(super) tokens: rtveli_model::Tokens,
    /// The model the session was last told to use for a turn of its own; `None`: the agent's.
    pub(super) model: Option<String>,
    /// The model picked for the running turn alone, if one was.
    pub(super) turn_model: Option<String>,
    /// The session was last told to only look (a turn that plans).
    read_only: bool,
    /// The access Rtveli answers the running turn's permission questions by: the agent's, as it
    /// was when the turn started.
    pub(super) access: rtveli_model::Access,
    /// The access the session was last told, for its provider's modes ([`Core::native_access`]).
    pub(super) native: rtveli_model::Access,
    /// Where it works: its folder, or its worktree. Workspace only lets files in here through.
    pub(super) place: std::path::PathBuf,
    /// The running turn plans first: it proposes, and changes nothing.
    pub(super) planning: bool,
    /// The running planning turn posted its plan through `propose_plan`.
    pub(super) proposed: bool,
    /// The running planning turn tried to change something and was stopped.
    pub(super) tripped: bool,
    /// The approved plan the running turn carries out.
    pub(super) plan_card: Option<MessageId>,
    /// The card of the attempts the running turn is one of.
    pub(super) attempt_card: Option<MessageId>,
    /// What people steered the running turn with.
    steering: Steering,
    /// Messages after `seen` the session already has, steered into a turn as it ran: the next
    /// prompt doesn't bring them again.
    pub(super) told: Vec<MessageId>,
    /// When it was made: a secret changed after its program started reaches it next time.
    pub(super) started_at: rtveli_model::Timestamp,
    /// Streamed text held back while it could be the start of a secret's value.
    held: super::secrets::Held,
    /// Its provider compacts the context itself when asked ([`SessionEvent::CanCompact`]).
    pub(super) native_compact: bool,
    /// The compaction it's running instead of a turn.
    pub(super) compaction: Option<super::compaction::Running>,
    /// Its provider is compacting the context by itself, unasked.
    pub(super) provider_compacting: bool,
    /// Its provider compacted the context by itself during the running (or last) turn, so Rtveli
    /// doesn't again at its end.
    pub(super) provider_compacted: bool,
    /// Notes it wrote before Rtveli started it afresh, for its first prompt.
    pub(super) notes: Option<String>,
    /// How its last turn ended, for a compaction after it: a thread's run settles as it did.
    pub(super) turn_ended_with: Option<String>,
    /// Its first prompt carried notes, kept until that turn ends as turns do, in case it doesn't.
    notes_unconfirmed: bool,
}

/// What people steered an agent's running turn with: words sent into it that the provider hasn't
/// answered for yet, and words it couldn't take, which the agent carries on with once the turn has
/// stopped.
#[derive(Default)]
struct Steering {
    /// The next [`SessionCommand::Steer`] id.
    next: u64,
    /// Sent into the turn, waiting for [`SessionEvent::Steered`].
    asked: Vec<(u64, Steer)>,
    /// Not taken: the turn stops for them, and the agent carries on with them as its next prompt.
    carry: Vec<Steer>,
    /// The turn ended while a steer was unanswered: what follows waits for the answer, since the
    /// agent may still have to carry on with it.
    turn_over: bool,
}

/// One person's steering of a running turn.
#[derive(Clone, Debug)]
pub(super) struct Steer {
    /// The message it is, in the channel.
    pub message: MessageId,
    /// What it says to the agent.
    pub text: String,
    /// Who steered, on a shared workspace.
    pub from: Option<String>,
}

impl Live {
    fn new() -> Live {
        Live {
            session: None,
            phase: Phase::Starting,
            working: false,
            permission: None,
            usage: None,
            fresh: true,
            seen: None,
            depth: 0,
            token: None,
            browser: false,
            pages: false,
            limit: None,
            account: None,
            run: None,
            last_stop: None,
            resuming: false,
            origin: None,
            edits: Vec::new(),
            task: None,
            crashed: None,
            tokens: rtveli_model::Tokens::default(),
            model: None,
            turn_model: None,
            read_only: false,
            access: rtveli_model::Access::AskFirst,
            native: rtveli_model::Access::AskFirst,
            place: std::path::PathBuf::new(),
            planning: false,
            proposed: false,
            tripped: false,
            plan_card: None,
            attempt_card: None,
            steering: Steering::default(),
            told: Vec::new(),
            started_at: rtveli_model::Timestamp::now(),
            held: super::secrets::Held::default(),
            native_compact: false,
            compaction: None,
            provider_compacting: false,
            provider_compacted: false,
            notes: None,
            turn_ended_with: None,
            notes_unconfirmed: false,
        }
    }

    /// It has a conversation to compact: it has been prompted, and is there to ask.
    pub(super) fn has_context(&self) -> bool {
        self.phase == Phase::Ready && !self.fresh && !self.resuming
    }

    pub(super) fn is_working(&self) -> bool {
        self.working
    }

    /// A turn is running, or has ended and waits on a steer's answer to know whether it goes on.
    pub(super) fn holds_turn(&self) -> bool {
        self.working || self.steering.turn_over
    }

    /// It has work in hand, or is being picked up again to do it: a place among the threads its
    /// agent works on at once.
    pub(super) fn takes_a_place(&self) -> bool {
        self.holds_turn() || self.resuming
    }

    pub(super) fn status(&self) -> Status {
        // A turn whose end waits on a steer's answer may yet carry on.
        match (self.phase, self.working || self.steering.turn_over) {
            (Phase::Starting, _) => Status::Starting,
            (Phase::Ready, true) => Status::Working,
            (Phase::Ready, false) => Status::Ready,
            (Phase::Exited, _) => Status::Stopped,
        }
    }

    /// Queue a command for the agent; false once its program has stopped. A preview session
    /// (no program) takes every command and does nothing with it.
    pub(super) fn send(&self, command: SessionCommand) -> bool {
        self.session.as_ref().is_none_or(|s| s.send(command))
    }

    /// Stop the running turn. Its open permission question is answered as cancelled first, as
    /// ACP asks of a cancelled turn.
    fn stop_turn(&mut self) {
        if let Some(request) = self.permission.take() {
            self.send(SessionCommand::Permission { request_id: request.request_id, option_id: None });
        }
        self.send(SessionCommand::Cancel);
    }
}

impl Core {
    pub(super) fn send(
        &mut self,
        channel_id: ChannelId,
        text: &str,
        attachments: &[rtveli_model::AttachmentId],
        reply_to: Option<MessageId>,
        how: Posting,
    ) -> Result<Outcome, CoreError> {
        let model = how.model.filter(|m| !m.trim().is_empty());
        if let Some(model) = &model {
            self.check_model_for(channel_id, how.thread, text, reply_to, model)?;
        }
        let how = Posting { model, steer: false, ..how };
        let (_, to) = self.post_with_model(channel_id, text, attachments, reply_to, how)?;
        Ok(Outcome::Sent { to })
    }

    /// Post the person's message as steering: the agents it's for that are working take it into
    /// the turn they're on; the others get it as an ordinary message.
    pub(super) fn steer(
        &mut self,
        channel_id: ChannelId,
        text: &str,
        attachments: &[rtveli_model::AttachmentId],
        reply_to: Option<MessageId>,
        thread: Option<ThreadId>,
    ) -> Result<Outcome, CoreError> {
        let how = Posting { steer: true, thread, ..Posting::default() };
        let (_, to) = self.post_with_model(channel_id, text, attachments, reply_to, how)?;
        Ok(Outcome::Sent { to })
    }

    /// A model picked for one message goes to one agent, and one its provider offers.
    fn check_model_for(
        &self,
        channel_id: ChannelId,
        thread: Option<ThreadId>,
        text: &str,
        reply_to: Option<MessageId>,
        model: &str,
    ) -> Result<(), CoreError> {
        let channel = self.channel(channel_id).cloned().ok_or(StoreError::NoSuchChannel(channel_id))?;
        let (targets, _) = self.targets_for(&channel, thread, text.trim(), reply_to);
        let [agent] = targets[..] else { return Err(CoreError::ModelForOne) };
        let agent = self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?;
        let offered = self.models(self.provider_of(agent).kind());
        if !offered.is_empty() && !offered.iter().any(|m| m.id == model) {
            return Err(CoreError::NoSuchModel { name: agent.name().to_string(), model: model.to_string() });
        }
        Ok(())
    }

    /// A message in the channel, its main chat or a thread: held, or read from the store.
    pub(super) fn original(&self, channel: ChannelId, message: MessageId) -> Result<Option<Message>, CoreError> {
        let held = self
            .holding(channel, message)
            .and_then(|at| self.conversations.get(&at))
            .and_then(|c| c.messages().iter().find(|m| m.id == message));
        match held {
            Some(m) => Ok(Some(m.clone())),
            None => Ok(self.store.message(channel, message)?),
        }
    }

    /// What `message` in the channel is, for a reply to it.
    fn reply_to(&self, channel: ChannelId, message: MessageId) -> Result<rtveli_model::Reply, CoreError> {
        self.original(channel, message)?.map(|m| rtveli_model::Reply::to(&m)).ok_or(CoreError::ReplyGone)
    }

    /// The agent who wrote `message`, if an agent did.
    pub(super) fn author_agent(&self, channel: ChannelId, message: MessageId) -> Option<AgentId> {
        self.original(channel, message).ok().flatten().and_then(|m| m.author.agent())
    }

    /// Post what the person the command is for wrote, and give it to the agents it's for. Returns
    /// the message and those agents.
    pub(super) fn post_from_actor(
        &mut self,
        channel_id: ChannelId,
        text: &str,
        attachments: &[rtveli_model::AttachmentId],
        reply_to: Option<MessageId>,
    ) -> Result<(MessageId, Vec<AgentId>), CoreError> {
        self.post_with_model(channel_id, text, attachments, reply_to, Posting::default())
    }

    /// Who a person's message is for: in a thread, its agent unless it mentions others; in the
    /// main chat, as [`Core::route`] says. A reply that names no one goes to the agent it
    /// answers, if that agent is here. Also returns mentioned agents who aren't members.
    pub(super) fn targets_for(
        &self,
        channel: &Channel,
        thread: Option<ThreadId>,
        text: &str,
        reply_to: Option<MessageId>,
    ) -> (Vec<AgentId>, Vec<String>) {
        let (mut targets, outsiders) = match thread.and_then(|t| self.thread(t)) {
            Some(thread) if mentions(text).is_empty() || channel.kind == ChannelKind::Direct => {
                (vec![thread.agent].into_iter().filter(|a| channel.spec.members.contains(a)).collect(), Vec::new())
            }
            _ => self.route(channel, text),
        };
        if targets.is_empty()
            && mentions(text).is_empty()
            && let Some(answered) = reply_to.and_then(|m| self.author_agent(channel.id, m))
            && channel.spec.members.contains(&answered)
        {
            targets.push(answered);
        }
        (targets, outsiders)
    }

    /// [`Core::post_from_actor`], with a model picked for the work it asks for, as steering, or in
    /// a thread.
    pub(super) fn post_with_model(
        &mut self,
        channel_id: ChannelId,
        text: &str,
        attachments: &[rtveli_model::AttachmentId],
        reply_to: Option<MessageId>,
        how: Posting,
    ) -> Result<(MessageId, Vec<AgentId>), CoreError> {
        let Posting { model, plan, steer, thread } = how;
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err(CoreError::EmptyMessage);
        }
        let attachments = self.attachments_of(attachments)?;
        let channel = self.channel(channel_id).cloned().ok_or(StoreError::NoSuchChannel(channel_id))?;
        if let Some(thread) = thread {
            self.writable_thread(channel_id, thread)?;
        }
        let reply = reply_to.map(|m| self.reply_to(channel_id, m)).transpose()?;
        let (targets, outsiders) = self.targets_for(&channel, thread, text, reply_to);
        // Refused before anything is posted: a member's words for an agent only owners may ask
        // go nowhere.
        self.may_ask(&targets)?;
        // Who takes it into the turn they're on; a workflow's step can't be steered.
        let mut steered = Vec::new();
        if steer {
            for &agent in &targets {
                let key = SessionKey { agent, channel: channel_id, thread };
                match self.live.get(&key) {
                    Some(live) if live.working && live.run.is_some() => {
                        return Err(CoreError::StepNotSteerable { name: self.agent_ref(agent).name });
                    }
                    // An agent that plans first takes it as an ordinary message: steering can't plan.
                    // Nor can compacting: the message waits for it.
                    Some(live)
                        if live.working
                            && live.compaction.is_none()
                            && !self.agent(agent).is_some_and(|a| a.spec.plan_first) =>
                    {
                        steered.push(agent);
                    }
                    _ => {}
                }
            }
        }
        let texts: Vec<(AgentId, String)> =
            targets.iter().map(|&a| (a, self.work_text(a, text, reply.as_ref(), &attachments))).collect();
        let conversation = self.conversations.get_mut(&(channel_id, thread)).ok_or(CoreError::NoSuchThread)?;
        let author = self.actor.clone();
        let from = match &author {
            Author::Person(person) => Some(person.name.clone()),
            _ => None,
        };
        let body = MessageBody::User {
            text: text.to_string(),
            attachments,
            reply_to: reply,
            edited: None,
            // Marked agent by agent, as the words reach each.
            steered: Vec::new(),
        };
        let id = conversation.push(&self.store, author, body)?.id;
        for name in outsiders {
            let text =
                format!("{name} isn't in #{}. Add them in the channel's settings to ask them here.", channel.name());
            conversation.push(&self.store, Author::System, MessageBody::Notice { text })?;
        }
        for (agent, text) in texts {
            let key = SessionKey { agent, channel: channel_id, thread };
            if steered.contains(&agent) {
                self.steer_turn(key, Steer { message: id, text, from: from.clone() });
                continue;
            }
            let plan = plan || self.agent(agent).is_some_and(|a| a.spec.plan_first);
            self.queue.push_back(key, Work::Message { id, text, from: from.clone(), model: model.clone(), plan });
            self.start_next(key);
        }
        Ok((id, targets))
    }

    /// What a person's message says to an agent: what it answers first, so the agent knows what
    /// "this" is; then the words (a skill's, after a slash), the files attached, and the files it
    /// names in the agent's folder.
    pub(super) fn work_text(
        &self,
        agent: AgentId,
        text: &str,
        reply: Option<&rtveli_model::Reply>,
        attachments: &[rtveli_model::Attachment],
    ) -> String {
        let context =
            reply.map(|r| format!("In reply to {}: \u{201c}{}\u{201d}\n\n", r.author, r.text)).unwrap_or_default();
        let note = super::attachments::attachment_note(attachments);
        let files = self.agent(agent).map(|a| self.file_note(a, text)).unwrap_or_default();
        format!("{context}{}{note}{files}", self.with_skill(text))
    }

    /// Who a message is for: in a direct channel its agent; in a group channel the members it
    /// mentions (`@all` is everyone), or the only member. Also returns mentioned agents who
    /// aren't members.
    fn route(&self, channel: &Channel, text: &str) -> (Vec<AgentId>, Vec<String>) {
        let members = &channel.spec.members;
        if channel.kind == ChannelKind::Direct {
            return (members.clone(), Vec::new());
        }
        let mentioned = mentions(text);
        if mentioned.is_empty() {
            // Mentioning nobody: the lead's, if the channel has one; the only member's, if there's one.
            let to = match channel.spec.lead.filter(|l| members.contains(l)) {
                Some(lead) => vec![lead],
                None if members.len() == 1 => members.clone(),
                None => Vec::new(),
            };
            return (to, Vec::new());
        }
        let by_name = |name: &str| self.agents.iter().find(|a| a.name().to_lowercase() == name.to_lowercase());
        let mut targets = Vec::new();
        let mut outsiders = Vec::new();
        for name in mentioned {
            match by_name(&name) {
                Some(agent) if members.contains(&agent.id) => targets.push(agent.id),
                Some(agent) => outsiders.push(agent.name().to_string()),
                None if name.eq_ignore_ascii_case(MENTION_ALL) => targets.extend(members.iter().copied()),
                None => {}
            }
        }
        let mut unique = Vec::new();
        for agent in targets {
            if !unique.contains(&agent) {
                unique.push(agent);
            }
        }
        (unique, outsiders)
    }

    /// Start the agent's next waiting turn in the channel, if it is free. A failure to start is
    /// recorded in the channel, and the work still waiting there is dropped: it would fail too.
    pub(super) fn start_next(&mut self, key: SessionKey) {
        if let Err(e) = self.try_start_next(key) {
            tracing::warn!(agent = %key.agent, channel = %key.channel, "could not start a turn: {e}");
            self.queue.remove(&key);
            let author = Author::Agent(self.agent_ref(key.agent));
            if let Some(conversation) = self.conversations.get_mut(&key.at())
                && let Err(e) = conversation.push(&self.store, author, MessageBody::Error { text: e.to_string() })
            {
                tracing::error!("could not store an error: {e}");
            }
            // Its work is dropped: a thread whose run that was ends there.
            if let Some(thread) = key.thread {
                self.thread_turn_ended(thread, Some("error"));
            }
        }
    }

    fn try_start_next(&mut self, key: SessionKey) -> Result<(), CoreError> {
        if self.live.get(&key).is_some_and(|l| l.working || l.steering.turn_over) {
            return Ok(());
        }
        // A compaction it waits for goes before its next work.
        if self.try_compacting(key)? {
            return Ok(());
        }
        if !self.queue.has_waiting(&key)
            || self.paused.contains(&key.agent)
            || self.plan_waiting(key)
            || !self.thread_may_start(key)
            || !self.tree_free(key)
            || !self.budget_allows(key)
        {
            return Ok(());
        }
        let Some(queued) = self.queue.pop_front(key) else { return Ok(()) };
        if matches!(self.session_status(key), Status::Idle | Status::Stopped) {
            self.start_session(key)?;
        }
        // A session being picked up again gets its prompt once the agent says whether it could.
        if self.live.get(&key).is_some_and(|l| l.resuming) {
            self.queue.put_back(key, queued);
            return Ok(());
        }
        let work = queued.work;
        let planning = work.plans();
        let has_tools = self.agent(key.agent).is_some_and(|a| self.provider_of(a).has_tools()) && self.team.is_some();
        let mut prompt = self.prompt_for(key, &work)?;
        if planning {
            prompt = format!("{prompt}\n\n{}", crate::prompt::plan_first(has_tools));
        }
        let seen = self.conversations.get(&key.at()).and_then(Conversation::last_id);
        let name = self.agent_ref(key.agent).name;
        let (access, native) = match self.agent(key.agent) {
            Some(agent) => (agent.spec.access, self.native_access(agent)),
            None => (rtveli_model::Access::AskFirst, rtveli_model::Access::AskFirst),
        };
        let live = self.live.get_mut(&key).ok_or(StoreError::NoSuchAgent(key.agent))?;
        // What was changed under it since its last turn, said first.
        let edits = std::mem::take(&mut live.edits);
        let prompt = if edits.is_empty() { prompt } else { format!("{}\n\n{prompt}", edits.join("\n")) };
        // A model picked for this message alone, or the agent's own again after one.
        let wanted = work.model().map(String::from);
        if live.model != wanted {
            live.send(SessionCommand::UseModel(wanted.clone()));
            live.model.clone_from(&wanted);
        }
        live.turn_model = wanted;
        // A turn that plans only looks: agents with a read-only mode switch to it.
        if live.read_only != planning {
            live.send(SessionCommand::ReadOnly(planning));
            live.read_only = planning;
        }
        // Its access as it is now, for this turn: set where the provider can, answered here otherwise.
        live.access = access;
        if live.native != native {
            live.send(SessionCommand::Access(native));
            live.native = native;
        }
        live.planning = planning;
        live.proposed = false;
        live.tripped = false;
        live.provider_compacted = false;
        live.plan_card = match &work {
            Work::Plan { card, plan: false, .. } => Some(*card),
            _ => None,
        };
        live.attempt_card = match &work {
            Work::Attempt { card, .. } => Some(*card),
            _ => None,
        };
        if !live.send(SessionCommand::Prompt(prompt)) {
            return Err(CoreError::Io(format!("{name} has stopped.")));
        }
        live.fresh = false;
        live.working = true;
        // Its notes are in this first prompt. They stay, here and in the store (its id may be
        // saved after this), until its turn ends as turns do.
        live.notes_unconfirmed |= live.notes.is_some();
        live.depth = work.depth();
        live.run = work.run();
        live.task = Some(work.summary());
        live.origin = work.origin();
        live.seen = seen;
        live.told.clear();
        self.session_seen(key, seen)?;
        if let Work::Attempt { card, .. } = work {
            self.attempt_started(key, card);
        }
        if let Work::Combine { batch, .. } = work {
            self.batch_combined(batch);
        }
        Ok(())
    }

    fn prompt_for(&self, key: SessionKey, work: &Work) -> Result<String, CoreError> {
        let trigger = match work {
            Work::Message { text, from, .. } => Trigger::Message { text, from: from.as_deref() },
            Work::Handoff { from, task, .. } => Trigger::Handoff { from, task },
            Work::Resume { reason, run, .. } => {
                Trigger::Resume { reason, decide: run.is_some_and(|run| self.on_decide_step(run)) }
            }
            Work::Workflow { workflow, text, branched, decide, .. } => {
                Trigger::Workflow { workflow, text, branched: branched.as_ref(), decide: *decide }
            }
            Work::Plan { text, .. } => Trigger::Plan(text),
            Work::Attempt { text, from, .. } => Trigger::Message { text, from: from.as_deref() },
            Work::Brief { text, .. } => Trigger::Brief(text),
            Work::Combine { reports, .. } => Trigger::ThreadsDone(reports),
        };
        self.prompt_with(key, trigger, work.message().as_slice())
    }

    /// The prompt for a turn `trigger` starts, leaving the messages that are its trigger out of
    /// the history it carries.
    fn prompt_with(&self, key: SessionKey, trigger: Trigger<'_>, triggers: &[MessageId]) -> Result<String, CoreError> {
        self.build_prompt(key, trigger, triggers, false)
    }

    /// What the session stands on, as its first prompt says it: instructions, where it is, its
    /// memory and tools, without history or a trigger.
    pub(super) fn standing_prompt(&self, key: SessionKey) -> Result<String, CoreError> {
        self.build_prompt(key, Trigger::Plan(""), &[], true)
    }

    /// [`Core::prompt_with`]; `standing`: only what a first prompt stands on.
    fn build_prompt(
        &self,
        key: SessionKey,
        trigger: Trigger<'_>,
        triggers: &[MessageId],
        standing: bool,
    ) -> Result<String, CoreError> {
        let agent = self.agent(key.agent).ok_or(StoreError::NoSuchAgent(key.agent))?;
        let channel = self.channel(key.channel).ok_or(StoreError::NoSuchChannel(key.channel))?;
        let live = self.live.get(&key).ok_or(StoreError::NoSuchAgent(key.agent))?;
        let others: Vec<&Agent> =
            channel.spec.members.iter().filter(|&&m| m != key.agent).filter_map(|&m| self.agent(m)).collect();
        let unseen = |m: &&Message| live.seen.is_none_or(|seen| m.id > seen) && m.author.agent() != Some(key.agent);
        let history: Vec<Message> = self
            .conversations
            .get(&key.at())
            .map_or(&[][..], Conversation::messages)
            .iter()
            .filter(|m| !triggers.contains(&m.id))
            .filter(|m| live.fresh || (unseen(m) && !live.told.contains(&m.id)))
            .cloned()
            .collect();
        let memory = self.memory_of(agent.id);
        let has_tools = self.provider_of(agent).has_tools();
        let folder = has_tools.then(|| self.place_for(key, agent));
        // A thread's session starts from the chat as it was up to the message the thread started
        // from, and works on the thread's branch, forked from the agent's.
        let thread = key.thread.and_then(|t| self.thread(t));
        let before: Vec<Message> = match thread.filter(|_| live.fresh) {
            Some(thread) => {
                // The message it started from is its trigger when the thread was started with it.
                let chat: Vec<&Message> = self
                    .messages(key.channel)
                    .iter()
                    .filter(|m| m.id <= thread.parent && !triggers.contains(&m.id))
                    .collect();
                let skip = chat.len().saturating_sub(crate::prompt::HISTORY_MESSAGES);
                chat[skip..].iter().map(|m| (*m).clone()).collect()
            }
            None => Vec::new(),
        };
        let thread_branch = key.thread.and_then(|t| self.thread_branch(t, agent.id));
        let branch = thread_branch.as_ref().or_else(|| self.branches.get(&agent.id).map(|(branch, _)| branch));
        let in_thread = thread.map(|t| crate::prompt::InThread { title: &t.title, before: &before });
        let prompt = Prompt {
            agent,
            channel,
            others: &others,
            memory: &memory,
            team_tools: live.token.is_some(),
            browser: live.browser,
            pages: live.pages,
            branch,
            fresh: live.fresh,
            history: &history,
            trigger,
            folder: folder.as_deref(),
            thread: in_thread,
            notes: live.notes.as_deref().filter(|_| live.fresh),
        };
        if standing {
            return Ok(Prompt { fresh: true, notes: None, thread: None, ..prompt }.standing());
        }
        Ok(prompt.render())
    }

    fn start_session(&mut self, key: SessionKey) -> Result<(), CoreError> {
        let agent = self.agent(key.agent).cloned().ok_or(StoreError::NoSuchAgent(key.agent))?;
        let provider = self.provider_of(&agent).clone();
        ensure_folder(&agent.spec.folder)?;
        let place = match key.thread {
            Some(thread) => self.thread_workplace(&agent, key.channel, thread),
            None => self.workplace(&agent, key.channel),
        };
        ensure_folder(&place)?;
        // The account the provider's pool gives now, signed in over the agent's secrets.
        let (launch_env, account) = self.session_env(agent.id, provider.kind());
        // The agent's last session here, on this kind of provider and account, to pick up again:
        // a session lives in its account's settings, where another can't find it.
        let saved = match key.thread {
            Some(thread) => self.store.saved_thread_session(key.agent, thread)?,
            None => self.store.saved_session(key.agent, key.channel)?,
        };
        // Notes it wrote before being started afresh hold on any provider; such a session has no id
        // to pick up.
        let notes = saved.as_ref().and_then(|s| s.notes.clone());
        let saved =
            saved.filter(|s| s.provider == provider.kind().id() && s.account == account && !s.session_id.is_empty());
        // The secrets it may have, in its program's environment and its own MCP servers'; a chat
        // API looks its key up there first. Only its program gets the account's sign-in: its own
        // servers get those names set empty, since the program would pass its environment on.
        let env = self.env_for(agent.id);
        let sign_in_only = rtveli_agents::Env::new(
            launch_env.iter().filter(|(name, _)| env.get(name).is_none()).map(|(n, v)| (n.to_string(), v.to_string())),
        );
        let native = self.native_access(&agent);
        let mut launch = Launch::for_provider(&provider, &place)?
            .with_access(native)
            .with_effort(agent.spec.effort)
            .with_resume(saved.as_ref().map(|s| s.session_id.clone()))
            .with_env(launch_env.clone());
        // Its own MCP servers, read before the team's token is handed out so a bad one fails
        // first, and given after Rtveli's. Chat-only providers take none.
        let own: Vec<rtveli_agents::McpServer> = if provider.has_tools() {
            agent.spec.mcp_servers.iter().map(rtveli_agents::McpServer::from_spec).collect::<Result<_, _>>()?
        } else {
            Vec::new()
        };
        let mut token = None;
        let pages = self.has_pages(&agent, provider.has_tools()) && self.team.is_some();
        if let Some(team) = &mut self.team
            && provider.has_tools()
        {
            let new = rtveli_hub::new_token().map_err(|e| CoreError::Io(e.to_string()))?;
            launch = launch
                .with_mcp_server(Core::without_secrets(team.server(&new, pages, key.thread.is_some()), &launch_env));
            team.tokens.insert(new.clone(), key);
            token = Some(new);
        }
        let mut browser = false;
        if agent.spec.uses_browse() && provider.has_tools() {
            match self.browse_program() {
                Some(program) => {
                    launch = launch
                        .with_mcp_server(Core::without_secrets(rtveli_agents::browse::server(program), &launch_env));
                    browser = true;
                }
                None => {
                    let text = format!(
                        "{} can't use your Chrome: Browse isn't installed on this computer. Set it up in \
                         Settings \u{2192} Providers.",
                        agent.name()
                    );
                    if let Some(conversation) = self.conversations.get_mut(&key.at()) {
                        conversation.push(&self.store, Author::System, MessageBody::Notice { text })?;
                    }
                }
            }
        }
        for server in own {
            if let Some(server) = self.ready_server(key, server, &env) {
                launch = launch.with_mcp_server(Core::without_secrets(server, &sign_in_only));
            }
        }
        let session = match rtveli_agents::spawn(&launch, self.waker()) {
            Ok(session) => session,
            Err(e) => {
                if let (Some(team), Some(token)) = (&mut self.team, &token) {
                    team.tokens.remove(token);
                }
                return Err(super::start_error(provider.kind(), &e));
            }
        };
        tracing::info!(agent = %key.agent, channel = %key.channel, thread = ?key.thread, provider = %provider.describe(), ?account, "session starting");
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            conversation.end_session(key.agent);
        }
        let resuming = saved.is_some() && provider.has_tools();
        let seen = saved.and_then(|s| s.seen).filter(|_| resuming);
        let access = agent.spec.access;
        self.live.insert(
            key,
            Live {
                session: Some(session),
                token,
                browser,
                pages,
                resuming,
                seen,
                notes,
                access,
                native,
                place,
                account,
                ..Live::new()
            },
        );
        Ok(())
    }

    /// Stop the agent program for each session matching `which`. History stays.
    pub(super) fn end_sessions_where(&mut self, which: impl Fn(&SessionKey) -> bool) {
        let keys: Vec<SessionKey> = self.live.keys().filter(|k| which(k)).copied().collect();
        for key in keys {
            if let Some(live) = self.live.remove(&key) {
                tracing::info!(agent = %key.agent, channel = %key.channel, thread = ?key.thread, "session ended");
                if let (Some(team), Some(token)) = (&mut self.team, &live.token) {
                    team.tokens.remove(token);
                }
                if let Some(run) = live.run.filter(|_| live.working) {
                    self.step_done(run, false, "the agent stopped", None);
                }
            }
            if let Some(conversation) = self.conversations.get_mut(&key.at()) {
                conversation.end_session(key.agent);
            }
            self.compactions.drop_wish(key);
        }
    }

    /// Stop the running turns matching `which` and drop the work waiting for them. Threads
    /// whose work only waited settle as stopped now; those running, when their turns end.
    pub(super) fn cancel_where(&mut self, which: impl Fn(&SessionKey) -> bool) {
        let dropped = self.threads_only_waiting(&which);
        self.queue.retain(|k| !which(k));
        self.compactions.drop_wishes_where(&which);
        self.stop_turns_where(which);
        self.settle_dropped(dropped);
    }

    /// Stop the running turns matching `which`, leaving the work waiting for them.
    pub(super) fn stop_turns_where(&mut self, which: impl Fn(&SessionKey) -> bool) {
        let keys: Vec<SessionKey> = self.live.keys().filter(|k| which(k)).copied().collect();
        let mut ended = Vec::new();
        for key in keys {
            // Stopped for good: what steered it doesn't carry on either, and a turn that ended
            // waiting for a steer's answer waits no longer.
            if self.live.get_mut(&key).is_some_and(|l| std::mem::take(&mut l.steering.turn_over)) {
                ended.push(key);
            }
            self.drop_steering(key, Requeue::Nothing);
            let Some(live) = self.live.get_mut(&key).filter(|l| l.working) else { continue };
            live.stop_turn();
            tracing::info!(agent = %key.agent, channel = %key.channel, "turn cancelled");
        }
        for key in ended {
            self.after_turn(key);
        }
    }

    /// Give up on what people steered the agent's turn with: it won't carry on with it. A turn
    /// that ended for it says it stopped, as it would have unsteered. The words `requeue` says
    /// wait first in line as an ordinary message, so they still reach the agent.
    pub(super) fn drop_steering(&mut self, key: SessionKey, requeue: Requeue) {
        let author = Author::Agent(self.agent_ref(key.agent));
        let Some(live) = self.live.get_mut(&key) else { return };
        let asked: Vec<Steer> = live.steering.asked.drain(..).map(|(_, steer)| steer).collect();
        let carried = !live.steering.carry.is_empty();
        let mut steers = if requeue == Requeue::All { asked } else { Vec::new() };
        steers.append(&mut live.steering.carry);
        // Its end left "Stopped." out, for carrying on.
        let note = if carried && !live.working { live.last_stop.as_deref().and_then(turn_note) } else { None };
        if let Some(note) = note
            && let Some(conversation) = self.conversations.get_mut(&key.at())
            && let Err(e) = conversation.push(&self.store, author, MessageBody::Notice { text: note.into() })
        {
            tracing::error!("could not store a notice: {e}");
        }
        if requeue != Requeue::Nothing {
            for steer in steers.into_iter().rev() {
                let work =
                    Work::Message { id: steer.message, text: steer.text, from: steer.from, model: None, plan: false };
                self.queue.push_front(key, work);
            }
        }
    }

    /// Send `steer` into the turn the agent is on. Its provider answers whether it went in
    /// ([`SessionEvent::Steered`]); if it didn't, the turn stops and the agent carries on with it
    /// as its next prompt, in the same session.
    pub(super) fn steer_turn(&mut self, key: SessionKey, steer: Steer) {
        let Some(live) = self.live.get_mut(&key) else { return };
        let id = live.steering.next;
        live.steering.next += 1;
        let words = crate::prompt::steer_now(&steer.text, steer.from.as_deref());
        live.steering.asked.push((id, steer));
        live.send(SessionCommand::Steer { id, text: words });
        // What the agent says from now on shows after the steering.
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            conversation.end_stream(key.agent);
        }
        tracing::info!(agent = %key.agent, channel = %key.channel, "turn steered");
    }

    /// Whether the session's turn ended and only waited for its last steer's answer, which just
    /// came: what follows a turn can happen now.
    fn steer_answered(&self, key: SessionKey) -> bool {
        self.live.get(&key).is_some_and(|l| l.steering.turn_over && l.steering.asked.is_empty())
    }

    /// The turn ended with steering to see to. `true` when it isn't over after all: a steer's
    /// answer is still to come, or the agent carries on with words the turn couldn't take.
    fn steered_on(&mut self, key: SessionKey) -> bool {
        let Some(live) = self.live.get_mut(&key) else { return false };
        if live.working {
            return true;
        }
        if !live.steering.asked.is_empty() {
            live.steering.turn_over = true;
            return true;
        }
        live.steering.turn_over = false;
        if live.steering.carry.is_empty() {
            return false;
        }
        let blocked = live.limit.is_some() || live.tripped || live.phase == Phase::Exited;
        let carry = live.steering.carry.clone();
        let interrupted = live.last_stop.as_deref() == Some("cancelled");
        if !blocked {
            match self.carry_on(key, &carry, interrupted) {
                Ok(()) => {
                    if let Some(live) = self.live.get_mut(&key) {
                        live.steering.carry.clear();
                    }
                    return true;
                }
                Err(e) => {
                    tracing::warn!(agent = %key.agent, channel = %key.channel, "could not carry on after steering: {e}");
                }
            }
        }
        // It can't carry on here: the words wait as a message of their own.
        self.drop_steering(key, Requeue::All);
        false
    }

    /// The agent carries on with its task in the same session, told what the steering said. What
    /// its turn did so far stays where it is: in the session, and in the history replayed to
    /// providers that keep none.
    fn carry_on(&mut self, key: SessionKey, carry: &[Steer], interrupted: bool) -> Result<(), CoreError> {
        // The part before it stopped spent what it spent.
        self.record_spend(key);
        let text = carry.iter().map(|s| s.text.as_str()).collect::<Vec<_>>().join("\n\n");
        let from = carry.iter().find_map(|s| s.from.as_deref());
        let messages: Vec<MessageId> = carry.iter().map(|s| s.message).collect();
        let prompt = self.prompt_with(key, Trigger::Steer { text: &text, from, interrupted }, &messages)?;
        let seen = self.conversations.get(&key.at()).and_then(Conversation::last_id);
        let name = self.agent_ref(key.agent).name;
        let live = self.live.get_mut(&key).ok_or(StoreError::NoSuchAgent(key.agent))?;
        let edits = std::mem::take(&mut live.edits);
        let prompt = if edits.is_empty() { prompt } else { format!("{}\n\n{prompt}", edits.join("\n")) };
        if !live.send(SessionCommand::Prompt(prompt)) {
            return Err(CoreError::Io(format!("{name} has stopped.")));
        }
        live.working = true;
        live.last_stop = None;
        live.seen = seen;
        live.told.clear();
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            for message in messages {
                mark_steered(conversation, message, key.agent);
            }
        }
        self.session_seen(key, seen)?;
        tracing::info!(agent = %key.agent, channel = %key.channel, interrupted, "carrying on after steering");
        Ok(())
    }

    /// Stop the running turns doing a step of workflow run `run`, as Stop does: the run ended,
    /// so their agents shouldn't carry on with its other lines.
    pub(super) fn stop_run_turns(&mut self, run: rtveli_model::RunId) {
        let keys: Vec<SessionKey> = self
            .live
            .iter()
            .filter(|(_, l)| l.working && l.run.is_some_and(|at| at.run == run))
            .map(|(k, _)| *k)
            .collect();
        if !keys.is_empty() {
            self.stop_turns_where(|k| keys.contains(k));
        }
    }

    pub(super) fn answer(&mut self, key: SessionKey, option_id: Option<String>) -> Result<(), CoreError> {
        let place = self.place_label(key);
        let Some(live) = self.live.get_mut(&key) else { return Ok(()) };
        let Some(request) = live.permission.take() else { return Ok(()) };
        let chosen = option_id.as_ref().and_then(|o| request.options.iter().find(|opt| &opt.id == o));
        let note = match chosen {
            Some(option) => format!("{}: {}", option.name, request.title),
            None => format!("Dismissed: {}", request.title),
        };
        self.log(rtveli_model::ActivityKind::Permission, format!("{note} ({place})"));
        let Some(live) = self.live.get_mut(&key) else { return Ok(()) };
        live.send(SessionCommand::Permission { request_id: request.request_id, option_id });
        if let Some(conversation) = self.conversations.get_mut(&key.at()) {
            conversation.push(&self.store, self.actor.clone(), MessageBody::Notice { text: note })?;
        }
        Ok(())
    }

    // Agent events

    /// Apply every queued agent event and store the results, answer team tool calls, and start
    /// waiting turns whose agent came free. Returns whether anything changed.
    pub fn poll(&mut self) -> bool {
        let mut changed = self.serve_team_calls();
        changed |= self.poll_probes();
        changed |= self.poll_asides();
        changed |= self.poll_checks();
        changed |= self.poll_browse();
        changed |= self.follow_pulls();
        changed |= self.watch_github();
        changed |= self.run_due_workflows(rtveli_model::Timestamp::now());
        changed |= self.resume_waiting_runs(rtveli_model::Timestamp::now());
        changed |= self.recheck_budgets();
        let keys: Vec<SessionKey> = self.live.keys().copied().collect();
        let mut finished = Vec::new();
        for key in keys {
            while let Some(event) = self.live.get(&key).and_then(|l| l.session.as_ref()?.try_event()) {
                changed = true;
                let ends_turn = matches!(event, SessionEvent::TurnEnded { .. });
                let steered = matches!(event, SessionEvent::Steered { .. });
                let exits = matches!(event, SessionEvent::Exited(_));
                let over = exits && self.before_exit(key);
                if let Err(e) = self.apply(key, event) {
                    tracing::error!(agent = %key.agent, channel = %key.channel, "could not store an agent event: {e}");
                }
                if (ends_turn || (steered && self.steer_answered(key))) && !finished.contains(&key) {
                    finished.push(key);
                }
                if exits {
                    if over {
                        // Its end is seen to here, once: not again with the turns that finished.
                        finished.retain(|k| *k != key);
                        self.end_turn(key, false);
                    }
                    self.after_exit(key);
                    break;
                }
            }
        }
        for key in finished {
            self.after_turn(key);
        }
        // Sessions picked up again (or not) take their waiting prompts now.
        for key in std::mem::take(&mut self.waking) {
            self.start_next(key);
        }
        self.flush();
        changed
    }

    /// The program is about to be reported gone: steering it had won't be answered, so its words
    /// wait as messages of their own. `true` when its turn had ended and waited on a steer's
    /// answer: that turn's end still has to be seen to.
    fn before_exit(&mut self, key: SessionKey) -> bool {
        let over = self.live.get_mut(&key).is_some_and(|l| std::mem::take(&mut l.steering.turn_over));
        self.drop_steering(key, Requeue::All);
        over
    }

    /// A turn ended: fall back if it hit the plan's limit; else move its workflow run on, if it
    /// was a step, and start the next waiting turn.
    fn after_turn(&mut self, key: SessionKey) {
        self.end_turn(key, true);
    }

    /// [`Core::after_turn`]; `next: false` starts nothing after it (its program has gone).
    fn end_turn(&mut self, key: SessionKey, next: bool) {
        if self.live.get(&key).is_some_and(|l| l.compaction.is_some()) {
            return self.compaction_ended(key, next);
        }
        if self.steered_on(key) {
            return;
        }
        // A turn that ends as turns do: the program is well again.
        self.crashes.remove(&key);
        self.record_spend(key);
        // A turn that planned and changed files anyway leaves nothing behind where it can't.
        if self.live.get(&key).is_some_and(|l| l.planning && l.tripped) {
            self.undo_planning(key);
        } else {
            self.checkpoint(key);
        }
        self.refresh_branch(key.agent);
        if let Some(thread) = key.thread {
            self.refresh_thread(thread);
        }
        let Some(live) = self.live.get_mut(&key) else { return };
        let (limit, run, stop) = (live.limit.take(), live.run.take(), live.last_stop.take());
        live.turn_ended_with.clone_from(&stop);
        // Its notes reached a session that got through a turn: they've done their job.
        let notes_done = stop.as_deref() == Some("end_turn") && std::mem::take(&mut live.notes_unconfirmed);
        if notes_done {
            live.notes = None;
        }
        let turn = super::workflow_runs::StepTurn { agent: key.agent, after: live.seen };
        let planned = std::mem::take(&mut live.planning).then_some((live.proposed, live.tripped, live.seen));
        let carried = live.plan_card.take();
        let attempted = live.attempt_card.take().map(|card| (card, live.seen));
        if notes_done {
            let cleared = match key.thread {
                Some(thread) => self.store.clear_thread_session_notes(key.agent, thread),
                None => self.store.clear_session_notes(key.agent, key.channel),
            };
            if let Err(e) = cleared {
                tracing::error!("could not let go of an agent's notes: {e}");
            }
        }
        if let Some(limit) = limit {
            self.fall_back(key, &limit, run);
            // A thread that stopped there (no fallback to carry on on) ends its run, and leaves
            // its place to one waiting.
            if let Some(thread) = key.thread {
                self.thread_turn_ended(thread, Some("error"));
                self.start_waiting_threads(key.agent);
            }
            return;
        }
        if let Some((proposed, tripped, seen)) = planned {
            self.planning_ended(key, proposed, tripped, seen);
        }
        if let Some(card) = carried {
            self.plan_carried_out(key.at(), card, stop.as_deref() == Some("end_turn"));
        }
        if let Some((card, seen)) = attempted {
            self.attempt_ended(key, card, seen, stop.as_deref() == Some("end_turn"));
        }
        if let Some(origin) = self.live.get_mut(&key).and_then(|l| l.origin.take()) {
            self.task_turn_ended(origin, stop.as_deref().unwrap_or_default());
        }
        if let Some(run) = run {
            let stop = stop.clone().unwrap_or_default();
            let why =
                if stop == "cancelled" { "it was stopped".to_string() } else { format!("the turn ended with {stop}") };
            self.step_done(run, stop == "end_turn", &why, Some(turn));
        }
        if next && stop.as_deref() == Some("end_turn") {
            self.consider_compacting(key);
        }
        if next {
            // Work that waited for this worktree goes first; then this session's own.
            self.start_blocked_by(key);
            self.start_next(key);
        }
        if let Some(thread) = key.thread {
            self.thread_turn_ended(thread, stop.as_deref());
            // A thread's turn ending makes room for another of the agent's.
            self.start_waiting_threads(key.agent);
        }
    }

    /// The program stopped mid-work. Its work goes back first in line, and it's started again
    /// once; stopping again right after, it stays stopped with its work kept, for a person to
    /// restart ([`Command::RestartAgent`](crate::Command::RestartAgent)) or to send it something.
    fn after_exit(&mut self, key: SessionKey) {
        self.compaction_cut_short(key);
        let Some((interrupted, code)) = self.live.get_mut(&key).and_then(|l| l.crashed.take()) else { return };
        let name = self.agent_ref(key.agent).name;
        if let Some(work) = interrupted {
            self.queue.push_front(key, work);
        }
        let crashes = self.crashes.entry(key).or_insert(0);
        *crashes += 1;
        let again = *crashes <= MAX_RESTARTS;
        let text = if again {
            format!("{name} stopped{}. Rtveli is starting it again to carry on.", exit_note(code))
        } else {
            format!(
                "{name} stopped again{}, so Rtveli left it stopped. What it was doing is kept: restart it to try again.",
                exit_note(code)
            )
        };
        tracing::warn!(agent = %key.agent, channel = %key.channel, ?code, again, "agent stopped mid-work");
        let author = Author::Agent(self.agent_ref(key.agent));
        if let Some(conversation) = self.conversations.get_mut(&key.at())
            && let Err(e) = conversation.push(&self.store, author, MessageBody::Error { text })
        {
            tracing::error!("could not store an error: {e}");
        }
        if again {
            self.end_sessions_where(|k| *k == key);
            self.start_next(key);
        } else {
            if let Some(token) = self.live.get_mut(&key).and_then(|l| l.token.take())
                && let Some(team) = &mut self.team
            {
                // It stays, stopped, so clients see its work waiting; its tools' token goes.
                team.tokens.remove(&token);
            }
            // A thread stopped for good ends its run there, and leaves its place to one waiting.
            if let Some(thread) = key.thread {
                self.thread_gave_up(thread);
                self.start_waiting_threads(key.agent);
            }
            self.start_blocked_by(key);
        }
    }

    /// Apply an agent event as if the agent's session in `channel` had reported it, and store
    /// the result. For previews and tests: a client normally gets events through [`Core::poll`].
    pub fn apply_event(&mut self, agent: AgentId, channel: ChannelId, event: SessionEvent) -> Result<(), CoreError> {
        self.apply_event_at(SessionKey::main(agent, channel), event)
    }

    /// [`Core::apply_event`], for the agent's session in a thread. For previews and tests.
    pub fn apply_thread_event(
        &mut self,
        agent: AgentId,
        thread: ThreadId,
        event: SessionEvent,
    ) -> Result<(), CoreError> {
        let channel = self.thread(thread).ok_or(CoreError::NoSuchThread)?.channel;
        self.apply_event_at(SessionKey { agent, channel, thread: Some(thread) }, event)
    }

    /// Start a thread from `parent` as [`Command::StartThread`](crate::Command::StartThread) does,
    /// on a preview session, so no agent program starts: its events come through
    /// [`Core::apply_thread_event`]. For previews.
    pub fn start_preview_thread(
        &mut self,
        channel: ChannelId,
        parent: MessageId,
        agent: AgentId,
        text: &str,
    ) -> Result<ThreadId, CoreError> {
        // Held while it's made, so nothing launches before the preview session is there.
        let held = self.paused.insert(agent);
        let thread = self.start_thread(channel, Some(parent), Some(agent), text, &[]);
        if held {
            self.paused.remove(&agent);
        }
        let thread = thread?;
        let key = SessionKey { agent, channel, thread: Some(thread) };
        self.apply_event_at(key, SessionEvent::Ready { session_id: "preview".into(), resumed: false })?;
        self.start_next(key);
        self.flush();
        Ok(thread)
    }

    fn apply_event_at(&mut self, key: SessionKey, event: SessionEvent) -> Result<(), CoreError> {
        let ends_turn = matches!(event, SessionEvent::TurnEnded { .. });
        let steered = matches!(event, SessionEvent::Steered { .. });
        let exits = matches!(event, SessionEvent::Exited(_));
        self.live.entry(key).or_insert_with(Live::new);
        let over = exits && self.before_exit(key);
        self.apply(key, event)?;
        if ends_turn || (steered && self.steer_answered(key)) {
            self.after_turn(key);
        }
        if exits {
            if over {
                self.end_turn(key, false);
            }
            self.after_exit(key);
        }
        self.flush();
        Ok(())
    }

    /// Post a message as the agent, as its team tools would, without starting anyone's turn.
    /// For previews and tests.
    pub fn post_as(&mut self, channel: ChannelId, agent: AgentId, body: MessageBody) -> Result<(), CoreError> {
        let author = Author::Agent(self.agent_ref(agent));
        let conversation = self.conversations.get_mut(&(channel, None)).ok_or(StoreError::NoSuchChannel(channel))?;
        conversation.push(&self.store, author, body)?;
        Ok(())
    }

    pub(super) fn flush(&mut self) {
        self.mark_unsettled_threads();
        self.close_orphaned_batches();
        for ((channel, thread), conversation) in &mut self.conversations {
            if let Err(e) = conversation.flush(&mut self.store) {
                tracing::error!(%channel, ?thread, "could not store the conversation: {e}");
            }
        }
    }

    fn apply(&mut self, key: SessionKey, event: SessionEvent) -> Result<(), StoreError> {
        // Secrets' values never go further than here, whatever the agent sent.
        let event = super::secrets::redact_event(&self.secrets.redactor, event);
        // A card's answers that would let it do more unasked than its access allows aren't offered.
        let event = match event {
            SessionEvent::PermissionRequest(mut request) => {
                let access = self.live.get(&key).map_or(rtveli_model::Access::AskFirst, |l| l.access);
                super::access::offer_within(access, &mut request);
                SessionEvent::PermissionRequest(request)
            }
            other => other,
        };
        let agent = self.agent_ref(key.agent);
        let team_tools = self.team.is_some();
        let ruling = match &event {
            SessionEvent::PermissionRequest(request) => self.ruling(key.agent, request),
            _ => None,
        };
        let ruled_where = ruling.as_ref().map(|_| self.place_label(key));
        // What the agent's access answers, when no rule does.
        let by_access = match &event {
            SessionEvent::PermissionRequest(request) => {
                self.live.get(&key).and_then(|live| super::access::allowed_by_access(live.access, &live.place, request))
            }
            _ => None,
        };
        let kind = self.agent(key.agent).map(|a| self.provider_of(a).kind());
        let (Some(live), Some(conversation)) = (self.live.get_mut(&key), self.conversations.get_mut(&key.at())) else {
            return Ok(());
        };
        let store = &self.store;
        let redactor = &self.secrets.redactor;
        let by_agent = || Author::Agent(agent.clone());
        if live.held.kind().is_some_and(|kind| super::secrets::ends_text(&event, kind))
            && let Some((kind, text)) = live.held.release()
        {
            match live.compaction.as_mut() {
                // What a compaction says isn't a reply: notes are kept for its end.
                Some(running) if kind == Stream::Reply => running.text.push_str(&text),
                Some(_) => {}
                None => conversation.stream(store, &agent, kind, &text)?,
            }
        }
        match event {
            SessionEvent::Starting => live.phase = Phase::Starting,
            SessionEvent::Ready { session_id, resumed } => {
                live.phase = Phase::Ready;
                if live.resuming {
                    live.resuming = false;
                    // Picked up: it remembers the conversation up to `seen`. Else it starts afresh.
                    if resumed {
                        live.fresh = false;
                    } else {
                        live.seen = None;
                    }
                    self.waking.push(key);
                }
                if let Some(kind) = kind {
                    // Notes it hasn't been prompted with yet stay until it has.
                    let saved = SavedSession {
                        provider: kind.id().to_string(),
                        session_id,
                        seen: live.seen,
                        notes: live.notes.clone(),
                        account: live.account,
                    };
                    match key.thread {
                        Some(thread) => store.save_thread_session(key.agent, thread, &saved)?,
                        None => store.save_session(key.agent, key.channel, &saved)?,
                    }
                }
            }
            SessionEvent::MessageChunk(text) => {
                let shown = live.held.take(redactor, Stream::Reply, &text);
                if let Some(running) = live.compaction.as_mut() {
                    running.text.push_str(&shown);
                } else if !shown.is_empty() {
                    conversation.stream(store, &agent, Stream::Reply, &shown)?;
                }
            }
            SessionEvent::ThoughtChunk(_) if live.compaction.is_some() => {}
            SessionEvent::ThoughtChunk(text) => {
                let shown = live.held.take(redactor, Stream::Thought, &text);
                if !shown.is_empty() {
                    conversation.stream(store, &agent, Stream::Thought, &shown)?;
                }
            }
            // A turn that plans changes nothing: an edit stops it.
            SessionEvent::ToolCall(call) if live.planning && super::plans::changes_files(&call) && !live.tripped => {
                live.tripped = true;
                let name = agent.name.clone();
                conversation.tool_call(store, &agent, call)?;
                let text = format!(
                    "{name} started changing files while planning, so Rtveli stopped the turn. Nothing should \
                     change until the plan is approved."
                );
                conversation.push(store, Author::System, MessageBody::Notice { text })?;
                if let Some(request) = live.permission.take() {
                    live.send(SessionCommand::Permission { request_id: request.request_id, option_id: None });
                }
                live.send(SessionCommand::Cancel);
            }
            SessionEvent::ToolCall(call) => conversation.tool_call(store, &agent, call)?,
            SessionEvent::ToolCallUpdate(update) => conversation.tool_update(key.agent, &update),
            // Carrying out an approved plan, its steps move on its card.
            SessionEvent::Plan(steps) if !steps.is_empty() && live.plan_card.is_some() => {
                if let Some(card) = live.plan_card {
                    conversation.edit(card, |body| {
                        if let MessageBody::Plan { steps: shown, .. } = body {
                            super::plans::follow(shown, steps);
                        }
                    });
                }
            }
            SessionEvent::Plan(steps) if !steps.is_empty() => {
                let steps: Vec<&str> = steps.iter().map(|s| s.text.as_str()).collect();
                conversation.push(
                    store,
                    by_agent(),
                    MessageBody::Notice { text: format!("Plan: {}", steps.join(" → ")) },
                )?;
            }
            SessionEvent::Plan(_) => {}
            SessionEvent::PermissionRequest(request) => {
                // Rtveli's own team tools are limited by the core, so they need no human approval.
                let ours = team_tools && request.mcp_server.as_deref() == Some(SERVER_NAME);
                let allow = request
                    .options
                    .iter()
                    .find(|o| o.kind == PermissionKind::AllowOnce)
                    .or_else(|| request.options.iter().find(|o| o.kind.allows()))
                    .map(|o| o.id.clone());
                let refuse = request.options.iter().find(|o| !o.kind.allows()).map(|o| o.id.clone());
                match (allow, ruling) {
                    (Some(option_id), _) if ours => {
                        live.send(SessionCommand::Permission {
                            request_id: request.request_id,
                            option_id: Some(option_id),
                        });
                    }
                    // A turn that plans only looks: whatever it asks to do, Rtveli says no.
                    _ if live.planning => {
                        let title = request.title.clone();
                        live.send(SessionCommand::Permission { request_id: request.request_id, option_id: refuse });
                        let text = format!(
                            "{} asked to {title} while planning. Rtveli said no: nothing changes until the plan \
                             is approved.",
                            agent.name
                        );
                        conversation.push(store, Author::System, MessageBody::Notice { text })?;
                    }
                    // The user answered this kind of question for good.
                    (_, Some(ruling)) => {
                        live.send(SessionCommand::Permission {
                            request_id: request.request_id,
                            option_id: Some(ruling.option_id),
                        });
                        if let Err(e) = store.log_activity(
                            "A rule",
                            rtveli_model::ActivityKind::Permission,
                            &format!("{} ({})", ruling.note, ruled_where.unwrap_or_default()),
                        ) {
                            tracing::warn!("could not log a rule's answer: {e}");
                        }
                        conversation.push(store, by_agent(), MessageBody::Notice { text: ruling.note })?;
                    }
                    // Its access lets it through: nobody is asked, and its tool call shows what it did.
                    _ => match by_access {
                        Some(option_id) => {
                            tracing::info!(agent = %key.agent, title = %request.title, "allowed by the agent's access");
                            live.send(SessionCommand::Permission {
                                request_id: request.request_id,
                                option_id: Some(option_id),
                            });
                        }
                        None => live.permission = Some(request),
                    },
                }
            }
            SessionEvent::Usage { used, size } => {
                live.usage = Some(Usage { used, size });
                // The size a compaction left it at, when the provider says it next.
                if let Some(running) = live.compaction.as_mut().filter(|r| r.done && r.after.is_none()) {
                    running.after = Some(used);
                }
                if live.compaction.is_none() {
                    self.compactions.usage_said(key, used);
                }
            }
            SessionEvent::Tokens(tokens) => live.tokens.add(tokens),
            SessionEvent::TurnEnded { stop_reason } => {
                live.last_stop = Some(stop_reason.clone());
                live.working = false;
                live.permission = None;
                live.provider_compacting = false;
                conversation.end_stream(key.agent);
                // Stopped to carry on with someone's steering: not stopped, as far as people go.
                // A compaction says how it went when it ends.
                if let Some(note) =
                    turn_note(&stop_reason).filter(|_| live.steering.carry.is_empty() && live.compaction.is_none())
                {
                    conversation.push(store, by_agent(), MessageBody::Notice { text: note.into() })?;
                }
            }
            SessionEvent::Steered { id, injected } => {
                if let Some(at) = live.steering.asked.iter().position(|(asked, _)| *asked == id) {
                    let (_, steer) = live.steering.asked.remove(at);
                    if injected {
                        // It has the words now: they're steering, and not news at its next turn.
                        live.told.push(steer.message);
                        mark_steered(conversation, steer.message, key.agent);
                    } else {
                        // The turn couldn't take it as it ran: it stops, and the agent carries on.
                        live.steering.carry.push(steer);
                        if live.working {
                            live.stop_turn();
                        }
                    }
                }
            }
            SessionEvent::Models(models) => {
                if let Some(kind) = kind {
                    self.models.insert(kind, models);
                }
            }
            SessionEvent::PlanUsage(windows) => {
                if let Some(kind) = kind {
                    let at = (kind, live.account);
                    rtveli_model::UsageWindow::merge(self.plan_usage.entry(at).or_default(), windows);
                }
            }
            SessionEvent::Notice(text) => {
                conversation.push(store, by_agent(), MessageBody::Notice { text })?;
            }
            SessionEvent::CanCompact => live.native_compact = true,
            SessionEvent::Compacting => {
                if live.compaction.is_none() {
                    live.provider_compacting = true;
                }
            }
            SessionEvent::Compacted { before, after } => match live.compaction.as_mut() {
                Some(running) => {
                    running.done = true;
                    running.before = before.or(running.before);
                    running.after = after.or(running.after);
                }
                // The provider did it by itself: said here, and not done again at the turn's end.
                None => {
                    live.provider_compacting = false;
                    live.provider_compacted = true;
                    let compaction = super::compaction::Compaction {
                        at: rtveli_model::Timestamp::now(),
                        how: super::compaction::CompactHow::Provider,
                        before: before.or(live.usage.map(|u| u.used)),
                        after,
                        automatic: false,
                    };
                    let text = compaction.describe(&agent.name);
                    conversation.push(store, Author::System, MessageBody::Notice { text })?;
                    self.compactions.done(key, compaction);
                }
            },
            SessionEvent::NothingToCompact => {
                if let Some(running) = live.compaction.as_mut() {
                    running.nothing = true;
                }
            }
            SessionEvent::CompactFailed(why) => match live.compaction.as_mut() {
                Some(running) => running.failed = Some(why),
                None => {
                    live.provider_compacting = false;
                    let text = format!("{} couldn't compact its context: {why}", agent.name);
                    conversation.push(store, Author::System, MessageBody::Error { text })?;
                }
            },
            SessionEvent::LimitReached(text) => {
                live.limit = Some(text.clone());
                conversation.push(store, by_agent(), MessageBody::Error { text })?;
            }
            SessionEvent::Error(text) => {
                conversation.push(store, by_agent(), MessageBody::Error { text })?;
            }
            SessionEvent::Exited(code) => {
                live.phase = Phase::Exited;
                // A compaction cut short leaves nothing to carry on with: [`Core::after_exit`]
                // says so.
                let compacting = live.compaction.is_some();
                let working = std::mem::replace(&mut live.working, false) && !compacting;
                live.permission = None;
                let waiting = self.queue.has_waiting(&key);
                if working || waiting {
                    // Mid-work: what it was doing carries on once it's started again.
                    let interrupted = working.then(|| Work::Resume {
                        reason: CRASH_REASON.into(),
                        depth: live.depth,
                        run: live.run.take(),
                        origin: live.origin.take(),
                    });
                    live.crashed = Some((interrupted, code));
                } else if !compacting {
                    let text = format!("{} stopped{}.", agent.name, exit_note(code));
                    conversation.push(store, by_agent(), MessageBody::Error { text })?;
                }
            }
        }
        Ok(())
    }

    /// Whether the session's program stopped mid-work twice in a row and was left stopped, its
    /// work kept for a person to restart. (One that exited while idle just starts again.)
    pub(super) fn gave_up(&self, key: SessionKey) -> bool {
        self.crashes.get(&key).is_some_and(|&n| n > MAX_RESTARTS)
    }

    /// The agent as messages name it (still named after it is deleted).
    pub(super) fn agent_ref(&self, id: AgentId) -> AgentRef {
        let name = self.agent(id).map_or_else(|| "A deleted agent".to_string(), |a| a.name().to_string());
        AgentRef { id, name }
    }
}

/// Which of the words people steered a turn with wait as messages of their own when the turn
/// won't carry on with them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Requeue {
    /// None: the turn was stopped for good.
    Nothing,
    /// Those the provider refused. Those still unanswered may yet have gone in.
    Carry,
    /// All of them: the provider won't answer any more.
    All,
}

/// Name `agent` on message `message` as one whose running turn took it.
fn mark_steered(conversation: &mut Conversation, message: MessageId, agent: AgentId) {
    conversation.edit(message, |body| {
        if let MessageBody::User { steered, .. } = body
            && !steered.contains(&agent)
        {
            steered.push(agent);
        }
    });
}

/// How many times in a row an agent that stops mid-work is started again without asking.
const MAX_RESTARTS: u8 = 1;

/// What an agent started again after its program stopped is told.
const CRASH_REASON: &str = "Your program stopped unexpectedly in the middle of this, and Rtveli started it again. \
     Check where things stand, then carry on.";

/// " (exit code 3)", or nothing for a clean exit.
fn exit_note(code: Option<i32>) -> String {
    match code {
        Some(code) if code != 0 => format!(" (exit code {code})"),
        _ => String::new(),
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
