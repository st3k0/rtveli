//! [`Core`]: agents, channels, their sessions and history. This file holds the state, reading,
//! and agent and channel changes; `turns` runs agent sessions; `team` serves the team tools.

mod access;
mod accounts;
mod activity;
mod asides;
mod attachments;
mod attempts;
mod branches;
mod browse;
mod budgets;
mod checks;
mod compaction;
mod edits;
mod export;
mod files;
mod forks;
mod hooks;
mod memory;
mod models;
mod pages;
mod people;
mod pins;
mod plans;
mod providers;
mod pulls;
mod queue;
mod reads;
mod rules;
mod secrets;
mod seeding;
mod skills;
mod spend;
mod tasks;
mod team;
mod threads;
mod triggers;
mod turns;
mod workflow_runs;
mod workflows;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use rtveli_agents::Wake;
use rtveli_model::{
    Agent, AgentId, AgentSpec, Channel, ChannelId, ChannelKind, ChannelSpec, Message, MessageId, ModelOption,
    PermissionRequest, Provider, ProviderKind, Run, RunTrigger, Workflow, WorkflowId,
};
use rtveli_store::{Store, StoreError};

pub use self::asides::{SideQuestion, SideState};
pub use self::browse::BrowseWork;
pub use self::compaction::{CompactHow, Compaction};
pub use self::pages::{PageCall, site_of, site_rule};
pub use self::queue::{Waiting, WaitingKind, WorkId};
use self::team::Team;
pub use self::team::{MAX_HANDOFF_DEPTH, MAX_HANDOFFS_PER_HOUR};
pub use self::triggers::{GitHubItem, GitHubLister, GitHubQuery, HookPost};
use self::turns::{At, Live, SessionKey};
pub use self::turns::{Status, Usage};
use crate::command::{Command, CoreError, Outcome};
use crate::conversation::Conversation;

/// Rtveli's core.
///
/// Clients change things only through [`Core::execute`] and read state through the accessors.
/// Agents report from their own threads and call `wake`; the client then calls [`Core::poll`]
/// on its own thread, which applies and stores what they reported and answers team tool calls.
pub struct Core {
    store: Store,
    agents: Vec<Agent>,
    channels: Vec<Channel>,
    /// Each channel's main chat and each thread's conversation.
    conversations: HashMap<At, Conversation>,
    /// Every thread, oldest first, with what only the core keeps of it.
    threads: Vec<rtveli_store::SavedThread>,
    /// The latest `start_threads` call's number; calls count up from it.
    last_batch: u64,
    /// Each `start_threads` call's threads, as a whole: open, waiting to combine, or closed.
    batches: HashMap<u64, rtveli_store::SavedBatch>,
    /// How far each reader (`None`: the person at this computer) has read each thread.
    thread_reads: HashMap<(Option<rtveli_model::PersonId>, rtveli_model::ThreadId), MessageId>,
    /// What each thread's branch has changed, as of its last turn.
    thread_changes: HashMap<rtveli_model::ThreadId, crate::git::DiffStat>,
    /// Isolated agents whose folders are in a git repository: their threads get branches.
    in_repo: HashSet<AgentId>,
    live: HashMap<SessionKey, Live>,
    queue: self::queue::Queues,
    /// Agents that finish their turn and start nothing new until resumed.
    paused: HashSet<AgentId>,
    team: Option<Team>,
    /// Agents running on their fallback provider, after their plan hit a limit.
    on_fallback: HashSet<AgentId>,
    /// How much of each account's plan is used (`None`: the computer's own sign-in), as its
    /// sessions last said.
    plan_usage: HashMap<(ProviderKind, Option<rtveli_model::AccountId>), Vec<rtveli_model::UsageWindow>>,
    /// Accounts added to providers, each provider's in order.
    accounts: Vec<rtveli_model::Account>,
    /// Accounts at their plan's limit, until when. In memory only, as plan usage is.
    limited: HashMap<(ProviderKind, Option<rtveli_model::AccountId>), rtveli_model::Timestamp>,
    /// Where accounts' own folders go by default.
    accounts_folder: PathBuf,
    /// The models each kind of provider offered in its latest session.
    models: HashMap<ProviderKind, Vec<ModelOption>>,
    /// Where isolated agents' worktrees go.
    worktrees: PathBuf,
    /// Where attached files are kept.
    attachments: PathBuf,
    /// Isolated agents' branches, with what each has changed as of its last turn.
    branches: HashMap<AgentId, (rtveli_model::Branch, crate::git::DiffStat)>,
    /// Each branch's commit as of its last turn, and its latest review: one that holds while
    /// the branch stays at the commit it was given on.
    heads: HashMap<AgentId, String>,
    reviews: HashMap<AgentId, rtveli_model::Review>,
    /// Agents whose work waits on a budget, and why; those let through for one more turn; when
    /// held work last looked again.
    held: HashMap<AgentId, String>,
    continue_once: HashSet<AgentId>,
    last_budget_check: Option<std::time::Instant>,
    /// Standing answers to permission questions, oldest first.
    rules: Vec<rtveli_model::PermissionRule>,
    /// Skills, by name.
    skills: Vec<rtveli_model::Skill>,
    /// The Marketplace's catalog: the one shipped, unless a test gives another.
    catalog: &'static rtveli_model::Catalog,
    /// The vault's key, and its secrets with the values that opened.
    vault: crate::vault::Vault,
    secrets: secrets::Secrets,
    /// The task board, oldest first.
    tasks: Vec<rtveli_model::Task>,
    /// Webhooks that put tasks on it.
    hooks: Vec<rtveli_model::Hook>,
    /// What agents remember, oldest first.
    memories: Vec<rtveli_model::Memory>,
    /// How far each reader (`None`: the person at this computer) has read each channel.
    reads: HashMap<(Option<rtveli_model::PersonId>, ChannelId), rtveli_model::MessageId>,
    /// The chats each reader (`None`: the person at this computer) pinned, in the order pinned.
    pins: HashMap<Option<rtveli_model::PersonId>, Vec<ChannelId>>,
    /// Sessions that just said whether they picked up their last session, to prompt now.
    waking: Vec<SessionKey>,
    /// Sessions whose program stopped mid-work, and how many times in a row: one restart is
    /// automatic, then a person decides.
    crashes: HashMap<SessionKey, u8>,
    /// Compactions waiting to run, each session's last, and agents whose window is unknown.
    compactions: compaction::Compactions,
    /// Sessions asking a provider for its models ([`Core::load_models`]).
    probes: HashMap<ProviderKind, rtveli_agents::Session>,
    /// Side questions people asked agents, with their sessions while they answer.
    asides: asides::Asides,
    /// Providers' programs checked for being installed and signed in.
    checks: checks::Checks,
    /// Browse, the person's own browser for agents: where it stands, and setting it up.
    browse: browse::Browse,
    /// The browser panel's tool calls, held for the app, and sites agents asked to open.
    pages: pages::Pages,
    /// Pull requests opened for agents' branches, followed for their checks.
    pulls: pulls::Pulls,
    workflows: Vec<Workflow>,
    /// Workflow runs under way or waiting for approval.
    runs: Vec<Run>,
    /// Each workflow's latest finished run.
    last_runs: HashMap<WorkflowId, Run>,
    /// GitHub triggers' checks.
    watches: triggers::Watches,
    /// Each workflow's latest deliveries to its webhook, or items its GitHub trigger saw, newest
    /// first.
    deliveries: HashMap<WorkflowId, Vec<rtveli_model::Delivery>>,
    /// How many times each step of an active run has run, to stop a run going round for ever.
    /// Kept in memory only: it starts again after a restart.
    step_counts: HashMap<(rtveli_model::RunId, rtveli_model::StepId), u32>,
    /// Schedules are in the computer's time zone.
    tz: jiff::tz::TimeZone,
    /// Set on drop, to stop the clock thread.
    clock_stop: Arc<AtomicBool>,
    /// This run of the core, so clients holding message revisions notice a restart.
    epoch: u64,
    /// Who the command being run is for ([`Core::execute_as`]); the local user otherwise.
    actor: rtveli_model::Author,
    /// How many commands have run and succeeded ([`Core::commands_run`]).
    commands_run: u64,
    wake: Arc<Mutex<Wake>>,
}

/// What deleting an agent or a channel does with the worktrees on disk it leaves behind.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Worktrees {
    /// Remove them, uncommitted changes and all: what a person deleting it asked for.
    Remove,
    /// Leave them where they are, saying so in the log: a reset that shouldn't lose work.
    Keep,
}

/// How often the clock wakes the client, so schedules are checked while nothing else happens.
const CLOCK_TICK: Duration = Duration::from_secs(20);

impl Drop for Core {
    fn drop(&mut self) {
        self.clock_stop.store(true, Ordering::Relaxed);
    }
}

impl Core {
    /// Open the workspace database at `path`. `wake` is called (from any thread) when an agent
    /// has news; the client should then call [`Core::poll`] on its own thread.
    pub fn open(path: &Path, wake: Wake) -> Result<Core, CoreError> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)
                .map_err(|e| CoreError::Io(format!("Could not create {}: {e}", dir.display())))?;
        }
        let files = path.parent().map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        Core::with_store(Store::open(path)?, wake, &files)
    }

    /// A core on a throwaway in-memory database, for tests and previews. Isolated agents' worktrees
    /// and attachments go in a folder of its own under the system's temporary folder.
    pub fn in_memory(wake: Wake) -> Result<Core, CoreError> {
        let files = std::env::temp_dir().join(format!("rtveli-{:x}", new_epoch()));
        Core::with_store(Store::open_in_memory()?, wake, &files)
    }

    /// `files` is the folder beside the database: worktrees and attachments go there.
    fn with_store(store: Store, wake: Wake, files: &Path) -> Result<Core, CoreError> {
        let mut core = Core {
            worktrees: files.join("worktrees"),
            attachments: files.join(crate::paths::ATTACHMENTS_FOLDER),
            branches: HashMap::new(),
            heads: HashMap::new(),
            reviews: HashMap::new(),
            held: HashMap::new(),
            continue_once: HashSet::new(),
            last_budget_check: None,
            rules: store.rules()?,
            memories: store.memories()?,
            skills: store.skills()?,
            catalog: crate::catalog(),
            vault: crate::vault::Vault::open(files),
            secrets: secrets::Secrets::default(),
            tasks: store.tasks()?,
            hooks: store.hooks()?,
            reads: store.reads()?.into_iter().map(|(reader, channel, message)| ((reader, channel), message)).collect(),
            pins: self::pins::load(&store)?,
            agents: store.agents()?,
            accounts: store.accounts()?,
            store,
            channels: Vec::new(),
            conversations: HashMap::new(),
            last_batch: 0,
            batches: HashMap::new(),
            threads: Vec::new(),
            thread_reads: HashMap::new(),
            thread_changes: HashMap::new(),
            in_repo: HashSet::new(),
            live: HashMap::new(),
            queue: self::queue::Queues::default(),
            paused: HashSet::new(),
            team: None,
            on_fallback: HashSet::new(),
            models: HashMap::new(),
            plan_usage: HashMap::new(),
            limited: HashMap::new(),
            // Absolute, as programs run in their agents' folders (a server's `--data` may be relative).
            accounts_folder: std::path::absolute(files.join("accounts")).unwrap_or_else(|_| files.join("accounts")),
            waking: Vec::new(),
            crashes: HashMap::new(),
            compactions: compaction::Compactions::default(),
            probes: HashMap::new(),
            asides: HashMap::new(),
            checks: checks::Checks::default(),
            pages: pages::Pages::default(),
            browse: browse::Browse::default(),
            pulls: pulls::Pulls::default(),
            workflows: Vec::new(),
            runs: Vec::new(),
            last_runs: HashMap::new(),
            watches: triggers::Watches::default(),
            deliveries: HashMap::new(),
            step_counts: HashMap::new(),
            tz: jiff::tz::TimeZone::system(),
            clock_stop: Arc::new(AtomicBool::new(false)),
            epoch: new_epoch(),
            actor: rtveli_model::Author::User,
            commands_run: 0,
            wake: Arc::new(Mutex::new(wake)),
        };
        core.load_secrets()?;
        core.reload_channels()?;
        core.load_threads()?;
        core.load_branches();
        core.find_repos();
        core.load_pulls();
        core.load_workflows()?;
        core.load_deliveries()?;
        core.restore_runs()?;
        core.recover_threads();
        core.flush();
        core.start_clock();
        Ok(core)
    }

    /// Back the workspace up into `folder` (new, or empty): the database, copied consistently while
    /// it's open, and the attached files.
    pub fn backup(&self, folder: &Path) -> Result<crate::backup::BackupMade, CoreError> {
        crate::backup::backup_store(&self.store, &self.attachments, folder)
    }

    /// Replace the waker: a window only has one once it is open. Running sessions use it too.
    pub fn set_wake(&mut self, wake: Wake) {
        *lock(&self.wake) = wake;
    }

    /// Give ACP agents Rtveli's team tools. Agents start `program args…` as an MCP server over
    /// stdio: `rtveli-mcp`, or the app itself with `--mcp`. Sessions started from now on get them.
    pub fn enable_team_tools(&mut self, program: PathBuf, args: Vec<String>) -> Result<(), CoreError> {
        let team = Team::start(program, args, self.waker())
            .map_err(|e| CoreError::Io(format!("Could not start the team tools: {e}")))?;
        self.team = Some(team);
        Ok(())
    }

    /// Wake the client every [`CLOCK_TICK`] until the core is dropped.
    fn start_clock(&self) {
        let (stop, wake) = (self.clock_stop.clone(), self.waker());
        let spawned = thread::Builder::new().name("rtveli-clock".into()).spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(CLOCK_TICK);
                if !stop.load(Ordering::Relaxed) {
                    wake();
                }
            }
        });
        if let Err(e) = spawned {
            tracing::error!("no clock, so schedules only run when something else happens: {e}");
        }
    }

    /// Use a Marketplace catalog other than the one shipped (tests).
    pub fn set_catalog(&mut self, catalog: &'static rtveli_model::Catalog) {
        self.catalog = catalog;
    }

    /// Use a time zone other than the computer's, for schedules (tests).
    pub fn set_time_zone(&mut self, tz: jiff::tz::TimeZone) {
        self.tz = tz;
    }

    /// A waker that always calls the current one.
    fn waker(&self) -> Wake {
        let shared = self.wake.clone();
        Arc::new(move || {
            let wake = lock(&shared).clone();
            wake();
        })
    }

    // Reading

    pub fn agents(&self) -> &[Agent] {
        &self.agents
    }

    pub fn agent(&self, id: AgentId) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    /// Group channels by name, then direct channels in agent order.
    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    pub fn channel(&self, id: ChannelId) -> Option<&Channel> {
        self.channels.iter().find(|c| c.id == id)
    }

    pub fn direct_channel(&self, agent: AgentId) -> Option<ChannelId> {
        self.channels.iter().find(|c| c.kind == ChannelKind::Direct && c.is_member(agent)).map(|c| c.id)
    }

    /// Which run of the core this is: a random number, new every time a core opens.
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    /// A channel's main chat (`None`) or one of its threads.
    pub(crate) fn conversation_at(&self, at: At) -> Option<&Conversation> {
        self.conversations.get(&at)
    }

    pub fn messages(&self, channel: ChannelId) -> &[Message] {
        self.conversations.get(&(channel, None)).map_or(&[], Conversation::messages)
    }

    /// Whether the channel has older messages than those loaded.
    pub fn has_earlier(&self, channel: ChannelId) -> bool {
        self.conversations.get(&(channel, None)).is_some_and(Conversation::has_earlier)
    }

    /// Load a page of the channel's older messages in front of those loaded; how many came.
    pub fn load_earlier(&mut self, channel: ChannelId) -> Result<usize, CoreError> {
        let Some(conversation) = self.conversations.get_mut(&(channel, None)) else { return Ok(0) };
        Ok(conversation.load_earlier(&self.store)?)
    }

    /// How many of the channel's messages are from `from` on and before `before`: how far back a
    /// page must reach to show `from`.
    pub fn count_messages_between(
        &self,
        channel: ChannelId,
        from: MessageId,
        before: MessageId,
    ) -> Result<usize, CoreError> {
        Ok(self.store.count_messages_between(channel, None, from, before)?)
    }

    /// Up to `limit` of the channel's messages from before `before`, oldest first, and whether
    /// there are more: a page back for a client (the server's API).
    pub fn messages_before(
        &self,
        channel: ChannelId,
        before: MessageId,
        limit: usize,
    ) -> Result<(Vec<Message>, bool), CoreError> {
        let mut page = self.store.messages_before(channel, None, before, limit + 1)?;
        let more = page.len() > limit;
        if more {
            page.remove(0);
        }
        Ok((page, more))
    }

    /// Whether `message` is still receiving streamed text.
    pub fn is_streaming(&self, channel: ChannelId, message: MessageId) -> bool {
        self.conversations.get(&(channel, None)).is_some_and(|c| c.is_streaming(message))
    }

    /// Whether the agent's streamed text is arriving in the channel right now.
    pub fn is_streaming_from(&self, channel: ChannelId, agent: AgentId) -> bool {
        self.conversations.get(&(channel, None)).is_some_and(|c| c.is_streaming_from(agent))
    }

    /// The agent's session in this channel.
    pub fn status(&self, agent: AgentId, channel: ChannelId) -> Status {
        self.live.get(&SessionKey::main(agent, channel)).map_or(Status::Idle, Live::status)
    }

    /// The agent's busiest session anywhere, for an overview.
    pub fn agent_status(&self, agent: AgentId) -> Status {
        self.live.iter().filter(|(k, _)| k.agent == agent).map(|(_, l)| l.status()).max().unwrap_or(Status::Idle)
    }

    /// The agents in the channel that are working or starting, in member order.
    pub fn busy(&self, channel: ChannelId) -> Vec<(AgentId, Status)> {
        let members = self.channel(channel).map(|c| c.spec.members.as_slice()).unwrap_or_default();
        members.iter().map(|&a| (a, self.status(a, channel))).filter(|(_, s)| s.is_busy()).collect()
    }

    /// Tasks and messages waiting for the agent in the channel.
    pub fn queued(&self, agent: AgentId, channel: ChannelId) -> usize {
        self.queue.len(&SessionKey::main(agent, channel))
    }

    /// The channel's pending permission questions, in member order.
    pub fn permissions(&self, channel: ChannelId) -> Vec<(AgentId, &PermissionRequest)> {
        let members = self.channel(channel).map(|c| c.spec.members.as_slice()).unwrap_or_default();
        members
            .iter()
            .filter_map(|&agent| {
                let request = self.live.get(&SessionKey::main(agent, channel))?.permission.as_ref()?;
                Some((agent, request))
            })
            .collect()
    }

    pub fn usage(&self, agent: AgentId, channel: ChannelId) -> Option<Usage> {
        self.live.get(&SessionKey::main(agent, channel)).and_then(|l| l.usage)
    }

    /// The agent's context window use in a thread.
    pub fn thread_usage(&self, agent: AgentId, thread: rtveli_model::ThreadId) -> Option<Usage> {
        let channel = self.thread(thread)?.channel;
        self.live.get(&SessionKey { agent, channel, thread: Some(thread) }).and_then(|l| l.usage)
    }

    /// Whether anything runs or waits anywhere.
    pub fn any_busy(&self) -> bool {
        self.work_busy() || self.side_questions_running()
    }

    /// Whether agents' turns run or wait anywhere, side questions aside.
    pub(super) fn work_busy(&self) -> bool {
        // Waiting work counts when it's about to run: not held by a budget, nor kept for an
        // agent that stopped and waits to be restarted.
        let about_to_run = |key: &SessionKey| {
            !self.held.contains_key(&key.agent)
                && !self.paused.contains(&key.agent)
                && !self.plan_waiting(*key)
                && self.live.get(key).is_none_or(|l| l.status() != Status::Stopped)
        };
        self.live.values().any(|l| l.status().is_busy())
            || self.queue.keys().any(about_to_run)
            || self.compactions.wanted().any(about_to_run)
    }

    // Changing

    pub fn execute(&mut self, command: Command) -> Result<Outcome, CoreError> {
        let outcome = self.run_command(command)?;
        self.commands_run += 1;
        Ok(outcome)
    }

    /// How many commands have run and succeeded since the core opened. Whoever shares this core
    /// with other clients (the desktop app, with phones) compares it to know when to tell them.
    pub fn commands_run(&self) -> u64 {
        self.commands_run
    }

    fn run_command(&mut self, command: Command) -> Result<Outcome, CoreError> {
        self.may_answer(&command)?;
        let done = |()| Outcome::Done;
        match command {
            Command::CreateAgent { spec } => self.create_agent(&spec).map(Outcome::AgentCreated),
            Command::UpdateAgent { agent, spec } => self.update_agent(agent, &spec).map(done),
            Command::SwitchProvider { agent, provider } => {
                let mut spec = self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?.spec.clone();
                if spec.fallback.as_ref() == Some(&provider) {
                    // The old fallback is now the provider; there is nothing left to fall back to.
                    spec.fallback = None;
                }
                spec.provider = provider;
                self.update_agent(agent, &spec).map(done)
            }
            Command::DeleteAgent { agent } => self.delete_agent(agent, Worktrees::Remove).map(done),
            Command::CreateChannel { spec } => self.create_channel(&spec).map(Outcome::ChannelCreated),
            Command::UpdateChannel { channel, spec } => self.update_channel(channel, &spec).map(done),
            Command::DeleteChannel { channel } => self.delete_channel(channel, Worktrees::Remove).map(done),
            Command::Send { channel, text, attachments, reply_to, model, plan, thread } => {
                let how = self::turns::Posting { model, plan, thread, steer: false };
                self.send(channel, &text, &attachments, reply_to, how)
            }
            Command::Steer { channel, text, attachments, reply_to, thread } => {
                let outcome = self.steer(channel, &text, &attachments, reply_to, thread)?;
                self.flush();
                Ok(outcome)
            }
            Command::SteerQueued { channel, item, thread } => {
                let outcome = self.steer_queued(channel, item, thread)?;
                self.flush();
                Ok(outcome)
            }
            Command::AskSideQuestion { channel, agent, text, thread } => {
                self.ask_side_question(channel, agent, &text, thread)
            }
            Command::StopSideQuestion { agent } => {
                self.stop_side_question(agent);
                Ok(Outcome::Done)
            }
            Command::DismissSideQuestion { agent } => {
                self.dismiss_side_question(agent);
                Ok(Outcome::Done)
            }
            Command::SendAttempts { channel, text, attachments, agents } => {
                self.send_attempts(channel, &text, &attachments, &agents)
            }
            Command::KeepAttempt { channel, message, agent, merge } => {
                self.keep_attempt(channel, message, agent, merge)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::AnswerPlan { channel, message, answer } => {
                self.answer_plan(channel, message, answer)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::EditMessage { channel, message, text } => self.edit_message(channel, message, &text).map(done),
            Command::AnswerPermission { channel, agent, option_id, thread } => {
                self.answer(SessionKey { agent, channel, thread }, option_id).map(done)
            }
            Command::Cancel { channel } => {
                self.cancel_runs(Some(channel));
                // Stop means its threads too: their batches close without combining.
                self.close_batches_where(&|k: &SessionKey| k.channel == channel);
                self.cancel_where(|k| k.channel == channel);
                self.flush();
                Ok(Outcome::Done)
            }
            Command::CancelQueued { channel, item, thread } => self.cancel_queued(channel, item, thread),
            Command::MoveQueued { channel, item, up, thread } => self.move_queued(channel, item, up, thread),
            Command::RunQueuedNow { channel, item, thread } => {
                let outcome = self.run_queued_now(channel, item, thread)?;
                self.flush();
                Ok(outcome)
            }
            Command::PauseAgent { agent, paused } => self.pause_agent(agent, paused),
            Command::CompactAgent { channel, agent, thread } => self.compact_now(SessionKey { agent, channel, thread }),
            Command::ForkChannel { channel, message, name } => self.fork_channel(channel, message, name),
            Command::SetBudget { budget } => {
                self.set_budget(budget)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::RemoveBudget { agent } => {
                self.remove_budget(agent)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::ContinueOnce { agent } => {
                self.continue_once(agent)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::SetPrice { price } => {
                self.set_price(&price)?;
                Ok(Outcome::Done)
            }
            Command::RemovePrice { model } => {
                self.remove_price(&model)?;
                Ok(Outcome::Done)
            }
            Command::RestartAgent { agent, channel, thread } => {
                self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?;
                self.may_ask(&[agent])?;
                let key = SessionKey { agent, channel, thread };
                self.crashes.remove(&key);
                self.start_next(key);
                self.flush();
                Ok(Outcome::Done)
            }
            Command::StopAll => {
                self.cancel_runs(None);
                self.close_batches_where(&|_: &SessionKey| true);
                self.cancel_where(|_| true);
                self.stop_all_side_questions();
                self.flush();
                Ok(Outcome::Done)
            }
            Command::CreateWorkflow { spec } => self.create_workflow(&spec).map(|(workflow, token)| match token {
                Some(token) => Outcome::WorkflowHook { workflow, token },
                None => Outcome::WorkflowCreated(workflow),
            }),
            Command::UpdateWorkflow { workflow, spec } => {
                self.update_workflow(workflow, &spec).map(|token| match token {
                    Some(token) => Outcome::WorkflowHook { workflow, token },
                    None => Outcome::Done,
                })
            }
            Command::DeleteWorkflow { workflow } => self.delete_workflow(workflow).map(done),
            Command::RenewWorkflowHook { workflow } => {
                self.renew_workflow_hook(workflow).map(|token| Outcome::WorkflowHook { workflow, token })
            }
            Command::CheckGitHub { workflow } => self.check_github_now(workflow).map(done),
            Command::RunWorkflow { workflow, from_step } => {
                // Workflows are the owners'; one asks agents only owners may ask only when they run it.
                let flow = self.workflow(workflow).ok_or(StoreError::NoSuchWorkflow(workflow))?;
                let agents: Vec<AgentId> = flow.spec.steps.iter().filter_map(rtveli_model::Step::agent).collect();
                self.may_ask(&agents)?;
                let run = self.start_run(workflow, RunTrigger::Manual, None, from_step);
                self.flush();
                run.map(Outcome::RunStarted)
            }
            Command::AnswerApproval { run, step, approve, note } => {
                self.answer_approval(run, step, approve, note).map(done)
            }
            Command::AnswerQuestion { channel, message, answer } => {
                self.answer_question(channel, message, &answer)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::LoadModels { provider } => self.load_models(provider),
            Command::CheckProvider { provider } => self.check_provider(provider),
            Command::CheckBrowser => self.check_browser(),
            Command::SetUpBrowse => self.set_up_browse(),
            Command::AllowSite { channel, agent, site, allow, always } => {
                self.allow_site(channel, agent, &site, allow, always)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::MergeBranch { agent } => self.merge_branch(agent).map(done),
            Command::ReviewBranch { agent, approve, note } => {
                let by = match &self.actor {
                    rtveli_model::Author::Person(person) => person.name.clone(),
                    _ => "You".to_string(),
                };
                self.review_branch(agent, approve, &note, &by, None).map(done)
            }
            Command::DiscardBranch { agent } => self.discard_branch(agent).map(done),
            Command::RestoreCheckpoint { agent, commit } => self.restore_checkpoint(agent, &commit).map(done),
            Command::OpenPullRequest { agent } => self.open_pull_request(agent).map(done),
            Command::AddPermissionRule { agent, pattern, allow } => self.add_rule(agent, &pattern, allow).map(done),
            Command::RemovePermissionRule { rule } => self.remove_rule(rule).map(done),
            Command::MarkRead { channel, message, thread } => match thread {
                Some(thread) => self.mark_thread_read(thread, message).map(done),
                None => self.mark_read(channel, message).map(done),
            },
            Command::PinChat { channel, pinned } => self.pin_chat(channel, pinned).map(done),
            Command::SetSecret { name, value, scope } => self.set_secret(&name, &value, &scope).map(done),
            Command::ScopeSecret { secret, scope } => self.scope_secret(secret, &scope).map(done),
            Command::RenameSecret { secret, name } => self.rename_secret(secret, &name).map(done),
            Command::DeleteSecret { secret } => self.delete_secret(secret).map(done),
            Command::SaveAccount { id, kind, name, sign_in } => self.save_account(id, kind, &name, sign_in),
            Command::RemoveAccount { id } => {
                let removed = self.remove_account(id);
                self.flush();
                removed
            }
            Command::MoveAccount { id, to } => self.move_account(id, to),
            Command::AnswerSecretAsk { channel, message, answer } => {
                self.answer_secret_ask(channel, message, &answer)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::AddApp { app, agents, secrets } => self.add_app(&app, &agents, &secrets),
            Command::Remember { agent, text } => self.remember(agent, &text).map(|_| Outcome::Done),
            Command::Forget { memory } => self.forget(memory).map(done),
            Command::CreateSkill { spec } => self.create_skill(&spec).map(|_| Outcome::Done),
            Command::UpdateSkill { skill, spec } => self.update_skill(skill, &spec).map(done),
            Command::DeleteSkill { skill } => self.delete_skill(skill).map(done),
            Command::CreateTask { spec } => self.create_task(&spec).map(Outcome::TaskCreated),
            Command::UpdateTask { task, spec } => self.update_task(task, &spec).map(done),
            Command::MoveTask { task, status } => self.move_task(task, status).map(done),
            Command::StartTask { task } => {
                let started = self.start_task(task);
                self.flush();
                started.map(done)
            }
            Command::DeleteTask { task } => self.delete_task(task).map(done),
            Command::CreateHook { spec } => {
                self.create_hook(&spec).map(|(hook, token)| Outcome::HookCreated { hook, token })
            }
            Command::DeleteHook { hook } => self.delete_hook(hook).map(done),
            Command::ImportIssues { agent } => self.import_issues(agent).map(|count| Outcome::Imported { count }),
            Command::StartThread { channel, parent, agent, text, attachments } => {
                let thread = self.start_thread(channel, parent, agent, &text, &attachments)?;
                self.flush();
                Ok(Outcome::ThreadStarted(thread))
            }
            Command::StopThread { thread } => {
                self.stop_thread(thread)?;
                self.flush();
                Ok(Outcome::Done)
            }
            Command::RenameThread { thread, title } => self.rename_thread(thread, &title).map(done),
            Command::ArchiveThread { thread } => self.archive_thread(thread, true).map(done),
            Command::RestoreThread { thread } => self.archive_thread(thread, false).map(done),
            Command::DeleteThread { thread } => self.delete_thread(thread).map(done),
            Command::MergeThread { thread } => {
                self.merge_thread(thread)?;
                self.flush();
                Ok(Outcome::Done)
            }
        }
    }

    fn create_agent(&mut self, spec: &AgentSpec) -> Result<AgentId, CoreError> {
        let spec = normalized_agent(spec);
        spec.validate()?;
        ensure_folder(&spec.folder)?;
        let agent = self.store.create_agent(&spec)?;
        tracing::info!(agent = %agent.id, name = agent.name(), "agent created");
        let id = agent.id;
        self.agents.push(agent);
        self.reload_channels()?;
        self.find_repos();
        Ok(id)
    }

    /// Change an agent. A new provider takes over at once, even mid-task: the agent carries on
    /// there. Other changes (name, instructions, folder) wait until the agent isn't busy.
    fn update_agent(&mut self, id: AgentId, spec: &AgentSpec) -> Result<(), CoreError> {
        let spec = normalized_agent(spec);
        spec.validate()?;
        let current = self.agent(id).ok_or(StoreError::NoSuchAgent(id))?.spec.clone();
        let busy = self.agent_status(id).is_busy();
        let same_but_providers =
            current.name == spec.name && current.instructions == spec.instructions && current.folder == spec.folder;
        if busy && !same_but_providers {
            return Err(CoreError::Busy { name: current.name });
        }
        ensure_folder(&spec.folder)?;
        let updated = self.store.update_agent(id, &spec)?;
        // A running session takes more access at its next turn (`try_start_next`), and less at once.
        self.log_access(&spec.name, (current.access, current.asked_by), (spec.access, spec.asked_by));
        if let Some(agent) = self.agents.iter_mut().find(|a| a.id == id) {
            *agent = updated;
        }
        self.lower_running(Some(id));
        self.reload_channels()?;
        self.find_repos();
        if current.provider != spec.provider {
            self.provider_changed(id, &current.provider);
        } else if !busy {
            // Instructions and folder are fixed for a session's life: start afresh.
            self.end_sessions_where(|k| k.agent == id);
        }
        if current.instructions != spec.instructions
            || current.folder != spec.folder
            || current.isolated != spec.isolated
        {
            // Its saved sessions know the old ones: never pick them up again.
            self.store.forget_sessions(id)?;
        }
        if current.fallback != spec.fallback && !busy {
            self.on_fallback.remove(&id);
        }
        // More threads at once (or a branch of its own): those waiting may start.
        self.start_waiting_threads(id);
        Ok(())
    }

    pub(super) fn delete_agent(&mut self, id: AgentId, worktrees: Worktrees) -> Result<(), CoreError> {
        self.end_sessions_where(|k| k.agent == id);
        self.drop_side_questions_where(|_, agent, _| agent == id);
        self.queue.retain(|k| k.agent != id);
        self.paused.remove(&id);
        match worktrees {
            Worktrees::Remove => self.drop_worktree(id),
            Worktrees::Keep => self.leave_worktrees(id),
        }
        self.store.delete_agent(id)?;
        self.agents.retain(|a| a.id != id);
        // Its threads went with it in the store, and it left its secrets' scopes.
        self.threads.retain(|t| t.thread.agent != id);
        self.load_secrets()?;
        self.reload_channels()?;
        self.prune_batches();
        tracing::info!(agent = %id, "agent deleted");
        Ok(())
    }

    fn create_channel(&mut self, spec: &ChannelSpec) -> Result<ChannelId, CoreError> {
        let spec = self.normalized_channel(spec)?;
        let channel = self.store.create_channel(&spec)?;
        tracing::info!(channel = %channel.id, name = channel.name(), "channel created");
        self.reload_channels()?;
        Ok(channel.id)
    }

    fn update_channel(&mut self, id: ChannelId, spec: &ChannelSpec) -> Result<(), CoreError> {
        let spec = self.normalized_channel(spec)?;
        self.store.update_channel(id, &spec)?;
        // Agents who left stop working here; those who stay keep their sessions.
        self.end_sessions_where(|k| k.channel == id && !spec.members.contains(&k.agent));
        self.drop_side_questions_where(|_, agent, channel| channel == id && !spec.members.contains(&agent));
        self.queue.retain(|k| k.channel != id || spec.members.contains(&k.agent));
        self.reload_channels()?;
        // A combining turn of one who left went with its queue.
        self.close_orphaned_batches();
        Ok(())
    }

    pub(super) fn delete_channel(&mut self, id: ChannelId, worktrees: Worktrees) -> Result<(), CoreError> {
        self.cancel_runs(Some(id));
        match worktrees {
            Worktrees::Remove => self.drop_channel_worktrees(id),
            Worktrees::Keep => self.leave_channel_worktrees(id),
        }
        self.store.delete_channel(id)?;
        // Its workflows went with it.
        self.workflows.retain(|w| w.spec.channel != id);
        self.end_sessions_where(|k| k.channel == id);
        self.queue.retain(|k| k.channel != id);
        self.drop_side_questions_where(|_, _, channel| channel == id);
        self.reload_channels()?;
        self.prune_batches();
        Ok(())
    }

    /// Re-read the channel list (names, members) and load conversations for new channels.
    fn reload_channels(&mut self) -> Result<(), StoreError> {
        self.channels = self.store.channels()?;
        // A deleted channel's threads went with it in the store.
        self.threads.retain(|t| self.channels.iter().any(|c| c.id == t.thread.channel));
        self.conversations.retain(|(id, thread), _| {
            self.channels.iter().any(|c| c.id == *id)
                && thread.is_none_or(|t| self.threads.iter().any(|s| s.thread.id == t))
        });
        // A deleted channel's pins went with it in the store.
        for pins in self.pins.values_mut() {
            pins.retain(|id| self.channels.iter().any(|c| c.id == *id));
        }
        for channel in &self.channels {
            if !self.conversations.contains_key(&(channel.id, None)) {
                self.conversations.insert((channel.id, None), Conversation::load(&self.store, channel.id, None)?);
            }
        }
        Ok(())
    }

    /// Trim what the user typed (and a leading `#`), drop repeated members, and check the rest.
    fn normalized_channel(&self, spec: &ChannelSpec) -> Result<ChannelSpec, CoreError> {
        let mut members: Vec<AgentId> = Vec::new();
        for &member in &spec.members {
            if self.agent(member).is_none() {
                return Err(StoreError::NoSuchAgent(member).into());
            }
            if !members.contains(&member) {
                members.push(member);
            }
        }
        let spec = ChannelSpec {
            name: spec.name.trim().trim_start_matches('#').to_string(),
            topic: spec.topic.trim().to_string(),
            members,
            lead: spec.lead,
        };
        spec.validate()?;
        Ok(spec)
    }
}

/// Trim what the user typed; the folder keeps its exact path.
fn normalized_agent(spec: &AgentSpec) -> AgentSpec {
    AgentSpec {
        name: spec.name.trim().to_string(),
        instructions: spec.instructions.trim().to_string(),
        provider: normalized_provider(&spec.provider),
        folder: spec.folder.clone(),
        fallback: spec.fallback.as_ref().map(normalized_provider),
        effort: spec.effort,
        look: spec.look,
        isolated: spec.isolated,
        mcp_servers: spec
            .mcp_servers
            .iter()
            .map(|s| rtveli_model::McpServerSpec {
                name: s.name.trim().to_string(),
                source: s.source.trim().to_string(),
                headers: s
                    .headers
                    .iter()
                    .map(|h| rtveli_model::McpHeader {
                        name: h.name.trim().to_string(),
                        value: h.value.trim().to_string(),
                    })
                    .collect(),
            })
            .collect(),
        needs_review: spec.needs_review,
        plan_first: spec.plan_first,
        browser: spec.browser,
        browse: spec.browse,
        threads_at_once: spec.threads_at_once,
        compact_at: spec.compact_at,
        access: spec.access,
        asked_by: spec.asked_by,
    }
}

/// Trim a provider's text fields; an empty model means the provider's default.
fn normalized_provider(provider: &Provider) -> Provider {
    let trim = |s: &str| s.trim().to_string();
    let optional = |m: &Option<String>| m.as_deref().map(str::trim).filter(|m| !m.is_empty()).map(String::from);
    if let Some(program) = Provider::program(provider.kind(), optional(&provider.model().map(String::from))) {
        return program;
    }
    match provider {
        Provider::Custom { command } => Provider::Custom { command: trim(command) },
        Provider::Ollama { model } => Provider::Ollama { model: trim(model) },
        Provider::OpenAi { base_url, model, api_key_env } => {
            Provider::OpenAi { base_url: trim(base_url), model: trim(model), api_key_env: optional(api_key_env) }
        }
        program => program.clone(),
    }
}

/// Why an agent program didn't start, saying how to install it when it isn't there.
fn start_error(kind: rtveli_model::ProviderKind, e: &std::io::Error) -> CoreError {
    match kind.install_hint() {
        Some(hint) if e.kind() == std::io::ErrorKind::NotFound => {
            CoreError::Io(format!("{} isn't installed on this computer. {hint}", kind.label()))
        }
        _ => CoreError::Io(format!("Could not start {}: {e}", kind.label())),
    }
}

fn ensure_folder(folder: &Path) -> Result<(), CoreError> {
    std::fs::create_dir_all(folder)
        .map_err(|e| CoreError::Io(format!("Could not create the folder {}: {e}", folder.display())))
}

/// Lock a mutex even if a thread panicked while holding it: the data here stays consistent.
fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A random epoch; the time if the system has no randomness to give.
fn new_epoch() -> u64 {
    let mut bytes = [0u8; 8];
    match getrandom::fill(&mut bytes) {
        Ok(()) => u64::from_le_bytes(bytes),
        Err(_) => u64::try_from(rtveli_model::Timestamp::now().0).unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use rtveli_model::ProviderKind;

    use super::start_error;

    #[test]
    fn a_missing_program_says_how_to_install_it() {
        let missing = std::io::Error::from(std::io::ErrorKind::NotFound);
        assert_eq!(
            start_error(ProviderKind::Cursor, &missing).to_string(),
            "Cursor isn't installed on this computer. Install it with `curl https://cursor.com/install -fsS | bash`, \
             then run `cursor-agent login`."
        );
        let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(start_error(ProviderKind::Grok, &denied).to_string().starts_with("Could not start Grok: "));
        let custom = start_error(ProviderKind::Custom, &missing).to_string();
        assert!(custom.starts_with("Could not start Custom command"), "{custom}");
    }
}
