//! What a client draws, wherever the workspace lives: [`Workspace`] is the read side of [`Core`]
//! plus [`Workspace::execute`], so the window works the same on this computer's `Core` and on a
//! server's (through `rtveli-remote`). [`Snapshot`] is how a server sends that state.

use std::path::PathBuf;

use rtveli_model::{
    Agent, AgentId, Author, Channel, ChannelId, ChannelKind, ChatThread, Message, MessageBody, MessageId, ModelOption,
    PermissionRequest, Person, Provider, ProviderKind, Run, ThreadId, ThreadState, Timestamp, Workflow, WorkflowId,
};
use serde::{Deserialize, Serialize};

use crate::Wake;
use crate::command::{Command, CoreError, Outcome};
use crate::core::{Core, Status, Usage};
use crate::paths;

/// A workspace a client can show and change: the local [`Core`], or a server's.
///
/// Reads are cheap and never block. A remote workspace answers them from its latest copy of the
/// server's state, and only has the messages of the channel it was told to [`show`](Self::show).
pub trait Workspace {
    fn agents(&self) -> &[Agent];
    fn channels(&self) -> &[Channel];
    fn workflows(&self) -> &[Workflow];
    fn messages(&self, channel: ChannelId) -> &[Message];

    /// Whether the channel has older messages than [`messages`](Self::messages) holds.
    fn has_earlier(&self, _channel: ChannelId) -> bool {
        false
    }

    /// Bring a page of the channel's older messages in front of those held; how many came. On
    /// a server this asks it, and waits.
    fn load_earlier(&mut self, _channel: ChannelId) -> Result<usize, CoreError> {
        Ok(0)
    }

    /// Bring older messages in front until message `to` is held (a search hit to show); how
    /// many came. A page at a time, unless the workspace can reach it at once.
    fn load_earlier_to(&mut self, channel: ChannelId, to: MessageId) -> Result<usize, CoreError> {
        let mut loaded = 0;
        while self.messages(channel).first().is_some_and(|m| m.id > to) && self.has_earlier(channel) {
            match self.load_earlier(channel)? {
                0 => break,
                n => loaded += n,
            }
        }
        Ok(loaded)
    }

    fn agent(&self, id: AgentId) -> Option<&Agent> {
        self.agents().iter().find(|a| a.id == id)
    }

    fn channel(&self, id: ChannelId) -> Option<&Channel> {
        self.channels().iter().find(|c| c.id == id)
    }

    fn workflow(&self, id: WorkflowId) -> Option<&Workflow> {
        self.workflows().iter().find(|w| w.id == id)
    }

    fn direct_channel(&self, agent: AgentId) -> Option<ChannelId> {
        self.channels().iter().find(|c| c.kind == ChannelKind::Direct && c.is_member(agent)).map(|c| c.id)
    }

    /// Whether `message` is still receiving streamed text.
    fn is_streaming(&self, channel: ChannelId, message: MessageId) -> bool;
    /// Whether the agent's streamed text is arriving in the channel right now.
    fn is_streaming_from(&self, channel: ChannelId, agent: AgentId) -> bool;
    /// The agent's session in this channel.
    fn status(&self, agent: AgentId, channel: ChannelId) -> Status;
    /// The agent's busiest session anywhere.
    fn agent_status(&self, agent: AgentId) -> Status;
    /// Tasks and messages waiting for the agent in the channel.
    fn queued(&self, agent: AgentId, channel: ChannelId) -> usize;
    /// What waits for the agent in the channel, first in line first.
    fn waiting(&self, agent: AgentId, channel: ChannelId) -> Vec<crate::Waiting>;
    /// Whether the agent is paused: it starts nothing new until resumed.
    fn is_paused(&self, agent: AgentId) -> bool;
    /// The channel's pending permission questions, in member order.
    fn permissions(&self, channel: ChannelId) -> Vec<(AgentId, &PermissionRequest)>;
    fn usage(&self, agent: AgentId, channel: ChannelId) -> Option<Usage>;
    /// Whether the agent is compacting its context in the channel now.
    fn compacting(&self, agent: AgentId, channel: ChannelId) -> bool;
    /// The agent's last compaction in the channel since Rtveli started.
    fn compacted(&self, agent: AgentId, channel: ChannelId) -> Option<crate::Compaction>;
    /// Why Rtveli won't compact the agent's context by itself although its `compact_at` asks.
    fn compact_off(&self, _agent: AgentId) -> Option<String> {
        None
    }
    /// Whether anything runs or waits anywhere.
    fn any_busy(&self) -> bool;

    /// The channel's latest entry, as one line for a list of conversations.
    fn preview(&self, channel: ChannelId) -> Option<Preview> {
        Preview::of(self.messages(channel))
    }

    /// The channel's threads, oldest first, archived ones too, as clients show them.
    fn threads(&self, _channel: ChannelId) -> Vec<ThreadInfo> {
        Vec::new()
    }

    /// One thread, as clients show it.
    fn thread(&self, thread: ThreadId) -> Option<ThreadInfo> {
        self.channels().iter().flat_map(|c| self.threads(c.id)).find(|t| t.thread.id == thread)
    }

    /// The thread's messages held, oldest first. A remote workspace holds only those of the
    /// thread it was told to [`show_thread`](Self::show_thread).
    fn thread_messages(&self, _thread: ThreadId) -> &[Message] {
        &[]
    }

    /// Whether the thread has older messages than [`thread_messages`](Self::thread_messages)
    /// holds.
    fn thread_has_earlier(&self, _thread: ThreadId) -> bool {
        false
    }

    /// Bring a page of the thread's older messages in front of those held; how many came. On a
    /// server this asks it, and waits.
    fn load_earlier_in_thread(&mut self, _thread: ThreadId) -> Result<usize, CoreError> {
        Ok(0)
    }

    /// The thread the client shows. A remote workspace fetches its messages; others ignore it.
    fn show_thread(&mut self, _thread: Option<ThreadId>) {}

    /// How many threads the agent works on at once, and whether that's one at a time because it
    /// has no branch of its own, so its threads would change the same files.
    fn thread_limit(&self, agent: AgentId) -> (u8, bool) {
        match self.agent(agent) {
            Some(a) if a.spec.isolated => (a.spec.threads_at_once, false),
            _ => (1, true),
        }
    }

    /// The agents in the channel that are working or starting, in member order.
    fn busy(&self, channel: ChannelId) -> Vec<(AgentId, Status)> {
        let members = self.channel(channel).map(|c| c.spec.members.clone()).unwrap_or_default();
        members.into_iter().map(|a| (a, self.status(a, channel))).filter(|(_, s)| s.is_busy()).collect()
    }

    /// Whether the agent moved to its fallback because its plan hit a limit.
    fn on_fallback(&self, agent: AgentId) -> bool;

    /// The provider the agent runs on now: its own, or its fallback after a limit.
    fn active_provider(&self, agent: AgentId) -> Option<&Provider> {
        let agent = self.agent(agent)?;
        match &agent.spec.fallback {
            Some(fallback) if self.on_fallback(agent.id) => Some(fallback),
            _ => Some(&agent.spec.provider),
        }
    }

    /// The models a kind of provider offered in its latest session (empty until one has run, or
    /// [`Command::LoadModels`] asked).
    fn models(&self, kind: ProviderKind) -> &[ModelOption];

    /// Whether the provider is being asked for its models.
    fn loading_models(&self, _kind: ProviderKind) -> bool {
        false
    }

    /// How much of the provider's plan is used, window by window, as its sessions last said: on
    /// the account new sessions use now ([`account_in_use`](Self::account_in_use)).
    fn plan_usage(&self, _kind: ProviderKind) -> &[rtveli_model::UsageWindow] {
        &[]
    }

    /// How much of one account's plan is used (`None`: the own sign-in), for Settings.
    fn plan_usage_of(
        &self,
        _kind: ProviderKind,
        _account: Option<rtveli_model::AccountId>,
    ) -> &[rtveli_model::UsageWindow] {
        &[]
    }

    /// The accounts added to providers, each provider's in the order they're used, after the
    /// own sign-in. A server sends members folders' paths empty.
    fn accounts(&self) -> Vec<rtveli_model::Account> {
        Vec::new()
    }

    /// When an account's limit ends (`None`: the own sign-in), while it's at its limit.
    fn account_limit(&self, _kind: ProviderKind, _account: Option<rtveli_model::AccountId>) -> Option<Timestamp> {
        None
    }

    /// The account new sessions on `kind` use now; `None`: the own sign-in.
    fn account_in_use(&self, _kind: ProviderKind) -> Option<rtveli_model::AccountId> {
        None
    }

    /// What the latest check of the provider's program found ([`Command::CheckProvider`]).
    fn provider_check(&self, _kind: ProviderKind) -> Option<&rtveli_model::ProviderCheck> {
        None
    }

    /// Whether the provider's program is being checked.
    fn checking_provider(&self, _kind: ProviderKind) -> bool {
        false
    }

    /// Where Browse, the program agents use the person's browser through, stands where they run;
    /// `None` until someone looked ([`Command::CheckBrowser`], [`Command::SetUpBrowse`]).
    fn browse_state(&self) -> Option<&rtveli_model::BrowseState> {
        None
    }

    /// The branch of its own an isolated agent works on, and what it has changed.
    fn branch_of(&self, _agent: AgentId) -> Option<BranchState> {
        None
    }

    /// Standing answers to permission questions, oldest first.
    fn rules(&self) -> &[rtveli_model::PermissionRule] {
        &[]
    }

    /// What agents remember, oldest first: each agent's notes and (`agent: None`) the team's.
    fn memories(&self) -> &[rtveli_model::Memory] {
        &[]
    }

    /// Skills, by name: instructions used by starting a message with `/name`.
    fn skills(&self) -> &[rtveli_model::Skill] {
        &[]
    }

    /// The task board, oldest first.
    fn tasks(&self) -> &[rtveli_model::Task] {
        &[]
    }

    /// Webhooks that put tasks on the board (their addresses' tokens aren't kept).
    fn hooks(&self) -> &[rtveli_model::Hook] {
        &[]
    }

    /// The vault's secrets, by name, never with their values. A server sends them to owners
    /// only.
    fn secrets(&self) -> Vec<rtveli_model::Secret> {
        Vec::new()
    }

    /// For each Marketplace app that reads variables, which are in the vault, set where the
    /// workspace runs, or missing. A server sends it to owners only.
    fn app_secrets(&self) -> Vec<rtveli_model::AppSecrets> {
        Vec::new()
    }

    /// Secrets deleted while agents ran that keep them until they start again. Owners only.
    fn secrets_gone(&self) -> Vec<rtveli_model::GoneSecret> {
        Vec::new()
    }

    /// The files people can mention with `@` in the channel: those in its agents' folders,
    /// relative to them. On a server this asks it, and waits.
    fn files(&mut self, channel: ChannelId) -> Result<Vec<String>, CoreError>;

    /// A copy of the attachment on this computer, if one is here now: to show a picture.
    fn attachment_local(&self, attachment: &rtveli_model::Attachment) -> Option<PathBuf> {
        attachment.path.is_file().then(|| attachment.path.clone())
    }

    /// Start getting a copy of the attachment here, waking the window when it's in. Nothing to do
    /// for a file kept on this computer.
    fn fetch_attachment(&self, _attachment: &rtveli_model::Attachment) {}

    /// A copy of the attachment here, to open: on a server this downloads it, and waits.
    fn attachment_file(&mut self, attachment: &rtveli_model::Attachment) -> Result<PathBuf, CoreError> {
        self.attachment_local(attachment)
            .ok_or_else(|| CoreError::Io(format!("{} isn't on this computer any more.", attachment.name)))
    }

    /// Keep a copy of a file to attach to a message ([`Command::Send`]'s `attachments`). On a
    /// server this uploads it, and waits.
    fn attach(&mut self, name: &str, bytes: &[u8]) -> Result<rtveli_model::Attachment, CoreError>;

    /// Messages that have every word of `query`, best match first. On a server this asks it,
    /// and waits.
    fn search(&mut self, query: &str) -> Result<Vec<rtveli_model::SearchHit>, CoreError>;

    /// How many news messages the client's person hasn't read in the channel.
    fn unread(&self, _channel: ChannelId) -> usize {
        0
    }

    /// What an isolated agent's branch changed since it forked, file by file. On a server this
    /// asks it, and waits.
    fn changes(&mut self, agent: AgentId) -> Result<Vec<rtveli_model::FileEdit>, CoreError>;

    /// What agents spent over `range` and in the stretch before it, and the models' prices. On
    /// a server this asks it, and waits.
    fn usage_report(&mut self, range: rtveli_model::UsageRange) -> Result<rtveli_model::UsageReport, CoreError>;

    /// The whole chat as Markdown. On a server this asks it, and waits.
    fn export_chat(&mut self, channel: ChannelId) -> Result<String, CoreError>;

    /// The activity log's latest entries, newest first (owners, on a server). On a server this
    /// asks it, and waits.
    fn activity(&mut self) -> Result<Vec<rtveli_model::Activity>, CoreError>;

    /// A workflow's latest runs, newest first. On a server this asks it, and waits.
    fn workflow_runs(&mut self, workflow: rtveli_model::WorkflowId) -> Result<Vec<rtveli_model::Run>, CoreError>;

    /// Why the agent's work waits on a budget, while it does.
    fn budget_hold(&self, _agent: AgentId) -> Option<&str> {
        None
    }

    /// What waits for a person, in every channel: what holds work up first ([`Core::needs`]).
    fn needs(&self) -> Vec<crate::Need> {
        Vec::new()
    }

    /// The side questions this client's person asked and hasn't put away, with their answers
    /// as far as they've come ([`Command::AskSideQuestion`]).
    fn side_questions(&self) -> Vec<crate::SideQuestion> {
        Vec::new()
    }

    /// The chats this client's person pinned, in the order they pinned them
    /// ([`Command::PinChat`]).
    fn pinned(&self) -> &[ChannelId] {
        &[]
    }

    /// Sites agents in `channel` asked to open in the browser panel, waiting for a person:
    /// (agent, site) ([`Command::AllowSite`]).
    fn page_sites(&self, _channel: ChannelId) -> Vec<(AgentId, String)> {
        Vec::new()
    }

    /// The people on a server, as of its latest state. This computer has nobody else.
    fn team(&self) -> &[Person] {
        &[]
    }

    /// The server's address as this client reaches it (`https://rtveli.example.com`), for the
    /// addresses it hands out, like a webhook's. `None` on this computer.
    fn server_url(&self) -> Option<&str> {
        None
    }

    /// Invite someone to a server (owners only): them, and the link that signs them in, which
    /// is never shown again. On a server this asks it, and waits.
    fn invite_member(&mut self, _name: &str) -> Result<(Person, String), CoreError> {
        Err(CoreError::NotOnAServer)
    }

    /// Take someone off a server (owners only): their link stops working.
    fn remove_member(&mut self, _person: rtveli_model::PersonId) -> Result<(), CoreError> {
        Err(CoreError::NotOnAServer)
    }

    /// The workflow's run that is under way or waiting for approval, if any.
    fn active_run(&self, workflow: WorkflowId) -> Option<&Run>;
    /// The workflow's latest run, active or over.
    fn last_run(&self, workflow: WorkflowId) -> Option<&Run>;
    /// When the schedule next starts the workflow (`None`: no schedule, or paused).
    fn next_run_at(&self, workflow: WorkflowId) -> Option<Timestamp>;
    /// The workflow's latest deliveries to its webhook, or items its GitHub trigger saw, newest
    /// first: whether each started a run, or why not.
    fn deliveries(&self, _workflow: WorkflowId) -> &[rtveli_model::Delivery] {
        &[]
    }
    /// How the workflow's GitHub trigger's checks stand: when it last heard, and what went wrong
    /// (`gh` missing or signed out). `None` without a GitHub trigger.
    fn github_watch(&self, _workflow: WorkflowId) -> Option<&rtveli_model::GitHubWatch> {
        None
    }
    /// A time as the user reads it: "Mon 9 Nov 09:00".
    fn local_time(&self, at: Timestamp) -> String;

    /// Change something. On a remote workspace this waits for the server's answer.
    fn execute(&mut self, command: Command) -> Result<Outcome, CoreError>;

    /// Change something without waiting for the answer where that would take a while (on a
    /// server). Locally it runs at once. A pending command's answer comes from
    /// [`answers`](Self::answers) after a later `poll`; commands run in the order posted.
    fn post(&mut self, command: Command) -> Posted {
        Posted::Answered(self.execute(command))
    }

    /// Answers to posted commands that came in with the last `poll`.
    fn answers(&mut self) -> Vec<(Ticket, Result<Outcome, CoreError>)> {
        Vec::new()
    }
    /// Take in what happened since the last call (agents' events, or the server's news). Call it
    /// when woken; `true` when something changed.
    fn poll(&mut self) -> bool;
    /// The function to call when there is news for [`poll`](Self::poll).
    fn set_wake(&mut self, wake: Wake);

    /// The channel the client shows. A remote workspace fetches its messages; others ignore it.
    fn show(&mut self, _channel: Option<ChannelId>) {}

    /// Where new agents' folders go by default, on the machine that runs them.
    fn agents_folder(&self) -> PathBuf {
        paths::agents_folder()
    }

    /// Where this workspace lives, and who the client is there.
    fn place(&self) -> Place {
        Place::Here
    }

    /// This computer's core, when that's what this is. Previews and tests drive it directly.
    fn local(&mut self) -> Option<&mut Core> {
        None
    }
}

/// A posted command, until its answer comes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Ticket(pub u64);

/// What [`Workspace::post`] did with a command.
#[derive(Debug)]
pub enum Posted {
    /// It ran; here is how.
    Answered(Result<Outcome, CoreError>),
    /// It's on its way; its answer comes from [`Workspace::answers`] with this ticket.
    Pending(Ticket),
}

/// Where a workspace lives.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// On this computer, with this computer's agents.
    Here,
    /// On a server. `problem` says why it can't be reached right now.
    Server { address: String, me: Person, problem: Option<String> },
}

impl Place {
    /// Whether the client may make or change agents, channels and workflows: always here, and
    /// for owners on a server.
    pub fn can_manage(&self) -> bool {
        match self {
            Place::Here => true,
            Place::Server { me, .. } => me.role == rtveli_model::Role::Owner,
        }
    }

    pub fn me(&self) -> Option<&Person> {
        match self {
            Place::Here => None,
            Place::Server { me, .. } => Some(me),
        }
    }
}

impl Workspace for Core {
    fn agents(&self) -> &[Agent] {
        Core::agents(self)
    }
    fn channels(&self) -> &[Channel] {
        Core::channels(self)
    }
    fn workflows(&self) -> &[Workflow] {
        Core::workflows(self)
    }
    fn messages(&self, channel: ChannelId) -> &[Message] {
        Core::messages(self, channel)
    }
    fn has_earlier(&self, channel: ChannelId) -> bool {
        Core::has_earlier(self, channel)
    }
    fn usage_report(&mut self, range: rtveli_model::UsageRange) -> Result<rtveli_model::UsageReport, CoreError> {
        Core::usage_report(self, range)
    }
    fn workflow_runs(&mut self, workflow: rtveli_model::WorkflowId) -> Result<Vec<rtveli_model::Run>, CoreError> {
        Core::workflow_runs(self, workflow)
    }
    fn activity(&mut self) -> Result<Vec<rtveli_model::Activity>, CoreError> {
        Core::activity(self)
    }
    fn export_chat(&mut self, channel: ChannelId) -> Result<String, CoreError> {
        Core::export_chat(self, channel)
    }
    fn budget_hold(&self, agent: AgentId) -> Option<&str> {
        Core::budget_hold(self, agent)
    }
    fn needs(&self) -> Vec<crate::Need> {
        Core::needs(self)
    }
    fn preview(&self, channel: ChannelId) -> Option<Preview> {
        Core::preview_for(self, channel)
    }
    fn threads(&self, channel: ChannelId) -> Vec<ThreadInfo> {
        Core::threads_in(self, channel).into_iter().filter_map(|t| self.thread_info(t.id, None)).collect()
    }
    fn thread(&self, thread: ThreadId) -> Option<ThreadInfo> {
        self.thread_info(thread, None)
    }
    fn thread_messages(&self, thread: ThreadId) -> &[Message] {
        Core::thread_messages(self, thread)
    }
    fn thread_has_earlier(&self, thread: ThreadId) -> bool {
        Core::thread_has_earlier(self, thread)
    }
    fn load_earlier_in_thread(&mut self, thread: ThreadId) -> Result<usize, CoreError> {
        Core::load_earlier_in_thread(self, thread)
    }
    fn thread_limit(&self, agent: AgentId) -> (u8, bool) {
        (Core::thread_limit(self, agent), Core::threads_share_folder(self, agent))
    }
    fn side_questions(&self) -> Vec<crate::SideQuestion> {
        Core::side_questions_for(self, None)
    }
    fn pinned(&self) -> &[ChannelId] {
        Core::pinned_for(self, None)
    }
    fn page_sites(&self, channel: ChannelId) -> Vec<(AgentId, String)> {
        Core::page_sites(self, channel)
    }
    fn load_earlier(&mut self, channel: ChannelId) -> Result<usize, CoreError> {
        Core::load_earlier(self, channel)
    }
    fn is_streaming(&self, channel: ChannelId, message: MessageId) -> bool {
        Core::is_streaming(self, channel, message)
    }
    fn is_streaming_from(&self, channel: ChannelId, agent: AgentId) -> bool {
        Core::is_streaming_from(self, channel, agent)
    }
    fn status(&self, agent: AgentId, channel: ChannelId) -> Status {
        Core::status(self, agent, channel)
    }
    fn agent_status(&self, agent: AgentId) -> Status {
        Core::agent_status(self, agent)
    }
    fn queued(&self, agent: AgentId, channel: ChannelId) -> usize {
        Core::queued(self, agent, channel)
    }
    fn waiting(&self, agent: AgentId, channel: ChannelId) -> Vec<crate::Waiting> {
        Core::waiting(self, agent, channel)
    }
    fn is_paused(&self, agent: AgentId) -> bool {
        Core::is_paused(self, agent)
    }
    fn permissions(&self, channel: ChannelId) -> Vec<(AgentId, &PermissionRequest)> {
        Core::permissions(self, channel)
    }
    fn usage(&self, agent: AgentId, channel: ChannelId) -> Option<Usage> {
        Core::usage(self, agent, channel)
    }
    fn compacting(&self, agent: AgentId, channel: ChannelId) -> bool {
        Core::compacting(self, agent, channel)
    }
    fn compacted(&self, agent: AgentId, channel: ChannelId) -> Option<crate::Compaction> {
        Core::compacted(self, agent, channel).cloned()
    }
    fn compact_off(&self, agent: AgentId) -> Option<String> {
        Core::compact_off(self, agent)
    }
    fn any_busy(&self) -> bool {
        Core::any_busy(self)
    }
    fn on_fallback(&self, agent: AgentId) -> bool {
        Core::on_fallback(self, agent)
    }
    fn models(&self, kind: ProviderKind) -> &[ModelOption] {
        Core::models(self, kind)
    }
    fn loading_models(&self, kind: ProviderKind) -> bool {
        Core::loading_models(self, kind)
    }
    fn provider_check(&self, kind: ProviderKind) -> Option<&rtveli_model::ProviderCheck> {
        Core::provider_check(self, kind)
    }
    fn checking_provider(&self, kind: ProviderKind) -> bool {
        Core::checking_provider(self, kind)
    }
    fn browse_state(&self) -> Option<&rtveli_model::BrowseState> {
        Core::browse_state(self)
    }
    fn plan_usage(&self, kind: ProviderKind) -> &[rtveli_model::UsageWindow] {
        Core::plan_usage(self, kind)
    }
    fn plan_usage_of(
        &self,
        kind: ProviderKind,
        account: Option<rtveli_model::AccountId>,
    ) -> &[rtveli_model::UsageWindow] {
        Core::plan_usage_of(self, kind, account)
    }
    fn accounts(&self) -> Vec<rtveli_model::Account> {
        Core::accounts(self).to_vec()
    }
    fn account_limit(&self, kind: ProviderKind, account: Option<rtveli_model::AccountId>) -> Option<Timestamp> {
        Core::account_limit(self, kind, account)
    }
    fn account_in_use(&self, kind: ProviderKind) -> Option<rtveli_model::AccountId> {
        Core::account_in_use(self, kind)
    }
    fn changes(&mut self, agent: AgentId) -> Result<Vec<rtveli_model::FileEdit>, CoreError> {
        Core::changes(self, agent)
    }
    fn rules(&self) -> &[rtveli_model::PermissionRule] {
        Core::rules(self)
    }
    fn memories(&self) -> &[rtveli_model::Memory] {
        Core::memories(self)
    }
    fn skills(&self) -> &[rtveli_model::Skill] {
        Core::skills(self)
    }
    fn tasks(&self) -> &[rtveli_model::Task] {
        Core::tasks(self)
    }
    fn hooks(&self) -> &[rtveli_model::Hook] {
        Core::hooks(self)
    }
    fn secrets(&self) -> Vec<rtveli_model::Secret> {
        Core::secrets(self)
    }
    fn app_secrets(&self) -> Vec<rtveli_model::AppSecrets> {
        Core::app_secrets(self)
    }
    fn secrets_gone(&self) -> Vec<rtveli_model::GoneSecret> {
        Core::secrets_gone(self)
    }
    fn unread(&self, channel: ChannelId) -> usize {
        Core::unread_for(self, None, channel)
    }
    fn search(&mut self, query: &str) -> Result<Vec<rtveli_model::SearchHit>, CoreError> {
        Core::search(self, query)
    }
    fn attach(&mut self, name: &str, bytes: &[u8]) -> Result<rtveli_model::Attachment, CoreError> {
        Core::attach(self, name, bytes)
    }
    fn files(&mut self, channel: ChannelId) -> Result<Vec<String>, CoreError> {
        Core::files(self, channel)
    }
    fn branch_of(&self, agent: AgentId) -> Option<BranchState> {
        let branch = Core::branch(self, agent)?;
        Some(BranchState {
            name: branch.name.clone(),
            base: branch.base_branch.clone(),
            changes: Core::branch_changes(self, agent).unwrap_or_default(),
            needs_review: Core::agent(self, agent).is_some_and(|a| a.spec.needs_review),
            review: Core::review_of(self, agent).cloned(),
            pull_request: Core::pull_request(self, agent).cloned(),
        })
    }
    fn active_run(&self, workflow: WorkflowId) -> Option<&Run> {
        Core::active_run(self, workflow)
    }
    fn last_run(&self, workflow: WorkflowId) -> Option<&Run> {
        Core::last_run(self, workflow)
    }
    fn next_run_at(&self, workflow: WorkflowId) -> Option<Timestamp> {
        Core::next_run_at(self, workflow)
    }
    fn deliveries(&self, workflow: WorkflowId) -> &[rtveli_model::Delivery] {
        Core::deliveries(self, workflow)
    }
    fn github_watch(&self, workflow: WorkflowId) -> Option<&rtveli_model::GitHubWatch> {
        Core::github_watch(self, workflow)
    }
    fn local_time(&self, at: Timestamp) -> String {
        Core::local_time(self, at)
    }
    fn execute(&mut self, command: Command) -> Result<Outcome, CoreError> {
        Core::execute(self, command)
    }
    fn poll(&mut self) -> bool {
        Core::poll(self)
    }
    fn set_wake(&mut self, wake: Wake) {
        Core::set_wake(self, wake);
    }
    fn local(&mut self) -> Option<&mut Core> {
        Some(self)
    }
}

// What a server sends

/// A workspace's state for one person, without messages: everything the sidebar, headers and
/// cards need. Fields beyond the model's (`role`, `runs_on`, `schedule_text`…) are there for thin
/// clients like the web page, which don't share the model's code.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Snapshot {
    /// Who asked; set by the server.
    pub me: Option<Person>,
    pub people: Vec<Person>,
    pub agents: Vec<AgentState>,
    pub channels: Vec<ChannelState>,
    pub workflows: Vec<WorkflowState>,
    /// The models each kind of provider offered.
    pub models: Vec<ProviderModels>,
    /// How much of each account's plan is used, where providers say. Each provider's account in
    /// use comes first among its own, so a client that reads the first for a provider shows that.
    #[serde(default)]
    pub plan_usage: Vec<ProviderUsage>,
    /// The accounts added to providers, each provider's in order, with their state. A server
    /// sends members folders' paths empty, and no sign-in command.
    #[serde(default)]
    pub accounts: Vec<AccountState>,
    /// The own sign-in of each provider that takes accounts, which comes before them.
    #[serde(default)]
    pub own_sign_ins: Vec<OwnSignIn>,
    /// Providers being asked for their models.
    #[serde(default)]
    pub loading_models: Vec<ProviderKind>,
    /// What checking providers' programs found, and which are being checked.
    #[serde(default)]
    pub checks: Vec<rtveli_model::ProviderCheck>,
    #[serde(default)]
    pub checking: Vec<ProviderKind>,
    /// Where Browse stands where agents run, once someone looked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browse: Option<rtveli_model::BrowseState>,
    /// Standing answers to permission questions.
    #[serde(default)]
    pub rules: Vec<rtveli_model::PermissionRule>,
    /// What agents remember.
    #[serde(default)]
    pub memories: Vec<rtveli_model::Memory>,
    #[serde(default)]
    pub skills: Vec<rtveli_model::Skill>,
    #[serde(default)]
    pub tasks: Vec<rtveli_model::Task>,
    #[serde(default)]
    pub hooks: Vec<rtveli_model::Hook>,
    /// The vault's secrets, without their values; changes reach agents at their next start
    /// (each secret's `next_start`). Owners only: a server sends members an empty list here and
    /// in `app_secrets` and `secrets_gone`, since names say which services the workspace uses and
    /// members can't change them. What members do see of the vault is an agent's ask, in its
    /// chat and in `needs`: the name and why, without whether it exists or whom it reaches.
    #[serde(default)]
    pub secrets: Vec<rtveli_model::Secret>,
    /// Secrets deleted while agents ran that keep them until they start again. Owners only.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub secrets_gone: Vec<rtveli_model::GoneSecret>,
    /// The Marketplace's apps: which variables each reads are set and which are missing. Owners
    /// only, as `secrets`.
    #[serde(default)]
    pub app_secrets: Vec<rtveli_model::AppSecrets>,
    /// What waits for a person, in every channel: what holds work up first.
    #[serde(default)]
    pub needs: Vec<crate::Need>,
    /// The side questions the person asking asked and hasn't put away: only theirs.
    #[serde(default)]
    pub side_questions: Vec<crate::SideQuestion>,
    /// The chats the person asking pinned, in the order they pinned them: only theirs.
    #[serde(default)]
    pub pinned: Vec<ChannelId>,
    /// Every chat's threads, oldest first, archived ones too; `unread` is the asker's.
    #[serde(default)]
    pub threads: Vec<ThreadInfo>,
    /// Where new agents' folders go by default, on the server.
    pub agents_folder: PathBuf,
    /// Whether anything runs or waits anywhere.
    pub busy: bool,
    /// Whether this is someone's own computer, sharing its workspace from the desktop app: what
    /// [`Author::User`](rtveli_model::Author::User) wrote was written at that computer. Set by
    /// whoever serves it.
    #[serde(default)]
    pub desktop: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AgentState {
    #[serde(flatten)]
    pub agent: Agent,
    /// The first line of the instructions.
    pub role: String,
    /// The provider it runs on now, as people read it: "Codex (gpt-6-luna)".
    pub runs_on: String,
    pub on_fallback: bool,
    pub status: Status,
    pub direct_channel: Option<ChannelId>,
    /// Its avatar: the one chosen, or the one its id gives, so clients needn't work it out.
    pub face: rtveli_model::Look,
    /// Its branch, when it works on one of its own.
    pub branch: Option<BranchState>,
    /// Why its work waits on a budget, while it does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub held: Option<String>,
    /// It finishes its turn and starts nothing new until resumed.
    #[serde(default)]
    pub paused: bool,
    /// How many threads it works on at once: its `threads_at_once`, or 1 when
    /// `threads_share_folder`.
    #[serde(default = "one")]
    pub thread_limit: u8,
    /// It has no branch of its own, so its threads would change the same files: they run one at
    /// a time.
    #[serde(default)]
    pub threads_share_folder: bool,
    /// The provider it runs on now changes files in its folder, and runs commands sandboxed there,
    /// without asking whatever its access says (Codex): Ask first and Workspace only work the same
    /// for it, and clients can say so.
    #[serde(default)]
    pub edits_without_asking_in_folder: bool,
    /// Why Rtveli won't compact its context by itself although its `compact_at` asks: its
    /// provider doesn't say how big its context window is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compact_off: Option<String>,
}

fn one() -> u8 {
    1
}

/// A thread, as clients show it: the thread, where it stands, and its sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ThreadInfo {
    #[serde(flatten)]
    pub thread: ChatThread,
    pub state: ThreadState,
    /// What people and agents said in it.
    pub replies: usize,
    /// News the person asking hasn't read in it.
    #[serde(default)]
    pub unread: usize,
    /// What its branch changed since it forked, for a thread on a branch of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub changes: Option<crate::git::DiffStat>,
    /// The first line of its last answer, once nothing runs or waits in it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
    /// Each agent's session in it: its own agent first, then any brought in.
    pub sessions: Vec<SessionState>,
    /// Pending permission questions in it.
    #[serde(default)]
    pub permissions: Vec<Asking>,
    /// Its messages still receiving streamed text.
    #[serde(default)]
    pub streaming: Vec<MessageId>,
}

/// An isolated agent's branch, as clients show it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BranchState {
    /// `rtveli/ada`
    pub name: String,
    /// The branch it forked from.
    pub base: String,
    /// What it has changed since, as of its last turn.
    pub changes: crate::git::DiffStat,
    /// Whether it merges only once reviewed, and its review while that holds.
    #[serde(default)]
    pub needs_review: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<rtveli_model::Review>,
    /// Its latest pull request, as last heard from GitHub.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pull_request: Option<rtveli_model::PullRequest>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelState {
    #[serde(flatten)]
    pub channel: Channel,
    /// Each member's session here, in member order.
    pub sessions: Vec<SessionState>,
    /// Pending permission questions, in member order.
    pub permissions: Vec<Asking>,
    /// Messages still receiving streamed text.
    pub streaming: Vec<MessageId>,
    /// Whether someone must answer something here: a permission question or an approval, an
    /// agent waiting for them in their browser, or one asking to open a site.
    pub asking: bool,
    /// The latest entry, as one line.
    pub preview: Option<Preview>,
    /// News the person asking hasn't read here.
    #[serde(default)]
    pub unread: usize,
}

/// A channel's latest entry, as one line: who, what, when.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Preview {
    pub author: Author,
    pub text: String,
    pub at: Timestamp,
}

impl Preview {
    /// The longest preview line, in characters.
    pub const MAX: usize = 90;

    /// The latest entry worth listing: anything but an agent's thinking.
    pub fn of(messages: &[Message]) -> Option<Preview> {
        let message = messages.iter().rev().find(|m| !matches!(m.body, MessageBody::Thought { .. }))?;
        Some(Preview { author: message.author.clone(), text: message.body.summary(Preview::MAX), at: message.at })
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SessionState {
    pub agent: AgentId,
    pub status: Status,
    pub queued: usize,
    /// What waits, first in line first (`queued` counts it, for older clients).
    #[serde(default)]
    pub waiting: Vec<crate::Waiting>,
    pub usage: Option<Usage>,
    /// Whether its streamed text is arriving now.
    pub streaming: bool,
    /// It is compacting its context now, asked to or by itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub compacting: bool,
    /// Its last compaction here since Rtveli started: when, how, and the tokens before and after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacted: Option<crate::Compaction>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Asking {
    pub agent: AgentId,
    pub request: PermissionRequest,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct WorkflowState {
    #[serde(flatten)]
    pub workflow: Workflow,
    /// The run under way or waiting for approval.
    pub run: Option<Run>,
    pub last_run: Option<Run>,
    pub next_run_at: Option<Timestamp>,
    /// "Every Monday at 09:00"
    pub schedule_text: Option<String>,
    /// The next run in the server's time zone: "Mon 9 Nov 09:00".
    pub next_run_text: Option<String>,
    /// Its latest deliveries to its webhook, or items its GitHub trigger saw, newest first.
    #[serde(default)]
    pub deliveries: Vec<rtveli_model::Delivery>,
    /// How its GitHub trigger's checks stand; absent without one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub github: Option<rtveli_model::GitHubWatch>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderModels {
    pub kind: ProviderKind,
    pub models: Vec<ModelOption>,
}

/// How much of a provider's plan is used, on one account.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProviderUsage {
    pub kind: ProviderKind,
    /// `None`: the own sign-in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<rtveli_model::AccountId>,
    pub windows: Vec<rtveli_model::UsageWindow>,
}

/// An account added to a provider, and where it stands.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AccountState {
    pub account: rtveli_model::Account,
    /// While it's at its plan's limit: when that ends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_until: Option<Timestamp>,
    /// New sessions on its provider use it now.
    #[serde(default)]
    pub in_use: bool,
    /// For an account in its own folder: what to run to sign in there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign_in_command: Option<rtveli_model::SignInCommand>,
}

/// A provider's own sign-in (this computer's, or the server's), first in its pool.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct OwnSignIn {
    pub kind: ProviderKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limited_until: Option<Timestamp>,
    #[serde(default)]
    pub in_use: bool,
}

/// One channel's messages, oldest first: its latest, or those that changed since a revision. The
/// main chat's, or one thread's.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChannelMessages {
    pub channel: ChannelId,
    /// The thread they're from; `None`: the main chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<ThreadId>,
    /// Which run of the core this is from. Revisions start again with a new one.
    pub epoch: u64,
    /// The revision these messages bring the client up to.
    pub rev: u64,
    /// `true`: these are the channel's latest messages, replacing what the client has. `false`:
    /// only those added or changed since the client's revision, to merge by id.
    pub complete: bool,
    pub messages: Vec<Message>,
    /// With `complete`: older messages come before these, a page at a time
    /// ([`EarlierMessages`]).
    #[serde(default)]
    pub earlier: bool,
}

/// A page of a channel's messages from before the first a client has: oldest first, and
/// whether there are more before them.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EarlierMessages {
    pub messages: Vec<Message>,
    pub more: bool,
}

impl ChannelMessages {
    /// Bring `held` (a client's copy, oldest first) up to date, keeping at most `limit`.
    pub fn merge_into(self, held: &mut Vec<Message>, limit: usize) {
        if self.complete {
            *held = self.messages;
        } else {
            for message in self.messages {
                match held.binary_search_by_key(&message.id, |m| m.id) {
                    Ok(i) => held[i] = message,
                    Err(i) => held.insert(i, message),
                }
            }
        }
        let extra = held.len().saturating_sub(limit);
        held.drain(..extra);
    }
}

/// What a client has of a channel's messages: the core run and revision it saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seen {
    pub epoch: u64,
    pub rev: u64,
}

impl Core {
    /// The workspace's state, as the person at this computer sees it.
    pub fn snapshot(&self) -> Snapshot {
        self.snapshot_for(None)
    }

    /// The workspace's state, for a server to send to `reader`.
    pub fn snapshot_for(&self, reader: Option<rtveli_model::PersonId>) -> Snapshot {
        let agents = Core::agents(self)
            .iter()
            .map(|agent| AgentState {
                role: agent.role().to_string(),
                runs_on: Workspace::active_provider(self, agent.id).map(Provider::describe).unwrap_or_default(),
                on_fallback: Core::on_fallback(self, agent.id),
                status: Core::agent_status(self, agent.id),
                direct_channel: Workspace::direct_channel(self, agent.id),
                face: agent.look(),
                branch: Workspace::branch_of(self, agent.id),
                held: Core::budget_hold(self, agent.id).map(String::from),
                paused: Core::is_paused(self, agent.id),
                thread_limit: Core::thread_limit(self, agent.id),
                threads_share_folder: Core::threads_share_folder(self, agent.id),
                edits_without_asking_in_folder: Workspace::active_provider(self, agent.id)
                    .is_some_and(|p| p.kind() == ProviderKind::Codex),
                compact_off: Core::compact_off(self, agent.id),
                agent: agent.clone(),
            })
            .collect();
        let channels = Core::channels(self).iter().map(|c| self.channel_state(c, reader)).collect();
        let workflows = Core::workflows(self)
            .iter()
            .map(|workflow| {
                let next_run_at = Core::next_run_at(self, workflow.id);
                WorkflowState {
                    run: Core::active_run(self, workflow.id).cloned(),
                    last_run: Core::last_run(self, workflow.id).cloned(),
                    next_run_at,
                    schedule_text: workflow.spec.schedule().map(|s| s.describe()),
                    deliveries: Core::deliveries(self, workflow.id).to_vec(),
                    github: Core::github_watch(self, workflow.id).cloned(),
                    next_run_text: next_run_at.map(|t| Core::local_time(self, t)),
                    workflow: workflow.clone(),
                }
            })
            .collect();
        let models = ProviderKind::ALL
            .iter()
            .map(|&kind| ProviderModels { kind, models: Core::models(self, kind).to_vec() })
            .filter(|m| !m.models.is_empty())
            .collect();
        let mut plan_usage: Vec<ProviderUsage> = self
            .all_plan_usage()
            .filter(|(_, _, windows)| !windows.is_empty())
            .map(|(kind, account, windows)| ProviderUsage { kind, account, windows: windows.to_vec() })
            .collect();
        // By provider, the account in use first, then the own sign-in, then the others in order.
        let place = |u: &ProviderUsage| {
            let kind = ProviderKind::ALL.iter().position(|&k| k == u.kind).unwrap_or(usize::MAX);
            let in_use = u.account != Core::account_in_use(self, u.kind);
            let order = u.account.map_or(0, |id| 1 + Core::accounts(self).iter().position(|a| a.id == id).unwrap_or(0));
            (kind, in_use, order)
        };
        plan_usage.sort_by_key(place);
        let accounts = Core::accounts(self)
            .iter()
            .map(|account| AccountState {
                limited_until: Core::account_limit(self, account.kind, Some(account.id)),
                in_use: Core::account_in_use(self, account.kind) == Some(account.id),
                sign_in_command: Core::sign_in_command(self, account),
                account: account.clone(),
            })
            .collect();
        let own_sign_ins = ProviderKind::ALL
            .into_iter()
            .filter(|kind| kind.takes_accounts())
            .map(|kind| OwnSignIn {
                kind,
                limited_until: Core::account_limit(self, kind, None),
                in_use: Core::account_in_use(self, kind).is_none(),
            })
            .collect();
        Snapshot {
            me: None,
            plan_usage,
            accounts,
            own_sign_ins,
            people: self.people().unwrap_or_default(),
            agents,
            channels,
            workflows,
            models,
            loading_models: ProviderKind::ALL.into_iter().filter(|&k| Core::loading_models(self, k)).collect(),
            checks: ProviderKind::ALL.into_iter().filter_map(|k| Core::provider_check(self, k).cloned()).collect(),
            checking: ProviderKind::ALL.into_iter().filter(|&k| Core::checking_provider(self, k)).collect(),
            browse: Core::browse_state(self).cloned(),
            rules: Core::rules(self).to_vec(),
            memories: Core::memories(self).to_vec(),
            skills: Core::skills(self).to_vec(),
            tasks: Core::tasks(self).to_vec(),
            hooks: Core::hooks(self).to_vec(),
            secrets: Core::secrets(self),
            app_secrets: Core::app_secrets(self),
            secrets_gone: Core::secrets_gone(self),
            needs: Core::needs(self),
            side_questions: Core::side_questions_for(self, reader),
            pinned: Core::pinned_for(self, reader).to_vec(),
            threads: Core::all_threads(self).filter_map(|t| self.thread_info(t.id, reader)).collect(),
            agents_folder: paths::agents_folder(),
            // Someone else's side question is theirs alone: it doesn't make this reader busy.
            busy: self.work_busy() || self.side_questions_running_for(reader),
            desktop: false,
        }
    }

    fn channel_state(&self, channel: &Channel, reader: Option<rtveli_model::PersonId>) -> ChannelState {
        let id = channel.id;
        let sessions = channel
            .spec
            .members
            .iter()
            .map(|&agent| SessionState {
                agent,
                status: Core::status(self, agent, id),
                queued: Core::queued(self, agent, id),
                waiting: Core::waiting(self, agent, id),
                usage: Core::usage(self, agent, id),
                streaming: Core::is_streaming_from(self, id, agent),
                compacting: Core::compacting(self, agent, id),
                compacted: Core::compacted(self, agent, id).cloned(),
            })
            .collect();
        let permissions: Vec<Asking> = Core::permissions(self, id)
            .into_iter()
            .map(|(agent, request)| Asking { agent, request: request.clone() })
            .collect();
        let streaming =
            Core::messages(self, id).iter().map(|m| m.id).filter(|&m| Core::is_streaming(self, id, m)).collect();
        let approval_waits = Core::workflows(self)
            .iter()
            .any(|w| w.spec.channel == id && Core::active_run(self, w.id).is_some_and(Run::awaits_approval));
        let plan_waits = Core::messages(self, id)
            .iter()
            .any(|m| matches!(m.body, MessageBody::Plan { state: rtveli_model::PlanState::Proposed, .. }));
        ChannelState {
            asking: !permissions.is_empty()
                || approval_waits
                || plan_waits
                || !self.browser_waits(id).is_empty()
                || !self.page_sites(id).is_empty(),
            preview: self.preview_for(id),
            unread: self.unread_for(reader, id),
            channel: channel.clone(),
            sessions,
            permissions,
            streaming,
        }
    }

    /// A channel's messages for a server to send: what changed since `seen`, when the client saw
    /// this run of the core; otherwise the latest `limit`.
    pub fn channel_messages(&self, channel: ChannelId, seen: Option<Seen>, limit: usize) -> Option<ChannelMessages> {
        Core::channel(self, channel)?;
        self.messages_of((channel, None), seen, limit)
    }

    /// A thread's messages for a server to send, as [`Core::channel_messages`] does a channel's.
    pub fn thread_messages_since(&self, thread: ThreadId, seen: Option<Seen>, limit: usize) -> Option<ChannelMessages> {
        let channel = Core::thread(self, thread)?.channel;
        self.messages_of((channel, Some(thread)), seen, limit)
    }

    fn messages_of(
        &self,
        (channel, thread): (ChannelId, Option<ThreadId>),
        seen: Option<Seen>,
        limit: usize,
    ) -> Option<ChannelMessages> {
        let conversation = self.conversation_at((channel, thread))?;
        let (epoch, rev) = (self.epoch(), conversation.rev());
        let messages = match seen.filter(|s| s.epoch == epoch && s.rev <= rev) {
            Some(seen) => {
                let changed: Vec<Message> = conversation.changed_since(seen.rev).cloned().collect();
                return Some(ChannelMessages {
                    channel,
                    thread,
                    epoch,
                    rev,
                    complete: false,
                    messages: changed,
                    earlier: false,
                });
            }
            None => conversation.messages(),
        };
        let start = messages.len().saturating_sub(limit);
        let earlier = start > 0 || conversation.has_earlier();
        let latest = messages[start..].to_vec();
        Some(ChannelMessages { channel, thread, epoch, rev, complete: true, messages: latest, earlier })
    }

    /// The channel's latest entry worth listing, in its main chat or a thread that isn't
    /// archived, as one line.
    pub fn preview_for(&self, channel: ChannelId) -> Option<Preview> {
        let threads = Core::threads_in(self, channel);
        let latest = std::iter::once(Core::messages(self, channel))
            .chain(threads.iter().filter(|t| !t.archived).map(|t| Core::thread_messages(self, t.id)))
            .filter_map(|messages| messages.iter().rev().find(|m| !matches!(m.body, MessageBody::Thought { .. })))
            .max_by_key(|m| m.id)?;
        Preview::of(std::slice::from_ref(latest))
    }

    /// A thread as `reader` sees it.
    pub fn thread_info(&self, thread: ThreadId, reader: Option<rtveli_model::PersonId>) -> Option<ThreadInfo> {
        let t = Core::thread(self, thread)?;
        let at = (t.channel, Some(thread));
        let sessions = Core::thread_agents(self, thread)
            .into_iter()
            .map(|agent| SessionState {
                agent,
                status: Core::thread_status(self, agent, thread),
                queued: Core::thread_waiting(self, agent, thread).len(),
                waiting: Core::thread_waiting(self, agent, thread),
                usage: self.thread_usage(agent, thread),
                streaming: self.conversation_at(at).is_some_and(|c| c.is_streaming_from(agent)),
                compacting: self.thread_compacting(agent, thread),
                compacted: self.thread_compacted(agent, thread).cloned(),
            })
            .collect();
        let streaming = self
            .conversation_at(at)
            .map(|c| c.messages().iter().map(|m| m.id).filter(|&m| c.is_streaming(m)).collect())
            .unwrap_or_default();
        Some(ThreadInfo {
            state: Core::thread_state(self, thread),
            replies: Core::thread_replies(self, thread),
            unread: Core::thread_unread_for(self, reader, thread),
            changes: Core::thread_changes(self, thread),
            summary: Core::thread_summary(self, thread),
            sessions,
            permissions: Core::thread_permissions(self, thread)
                .into_iter()
                .map(|(agent, request)| Asking { agent, request: request.clone() })
                .collect(),
            streaming,
            thread: t.clone(),
        })
    }
}

/// A time as people read it in a time zone: "Mon 9 Nov 09:00".
pub fn time_in(at: Timestamp, tz: &jiff::tz::TimeZone) -> String {
    jiff::Timestamp::from_millisecond(at.0)
        .map(|t| t.to_zoned_datetime(tz.clone()).strftime("%a %-d %b %H:%M").to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::Path;
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_snapshot_survives_the_wire_and_answers_like_the_core() {
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let dir = tempfile::tempdir().unwrap();
        crate::demo::seed(&mut core, Path::new("/bin/true"), dir.path(), None).unwrap();
        let snapshot = core.snapshot();
        let wire: Snapshot = serde_json::from_str(&serde_json::to_string(&snapshot).unwrap()).unwrap();
        assert_eq!(wire, snapshot);

        let nino = &wire.agents[0];
        assert_eq!(
            (nino.agent.name(), nino.status, nino.direct_channel),
            ("Nino", Status::Idle, core.direct_channel(nino.agent.id))
        );
        let names: Vec<&str> = wire.channels.iter().map(|c| c.channel.name()).collect();
        assert_eq!(names, core.channels().iter().map(Channel::name).collect::<Vec<_>>());
        let release = wire.workflows.iter().find(|w| w.workflow.name() == "Release").unwrap();
        assert_eq!((release.run.as_ref(), release.schedule_text.as_deref()), (None, None));
        let report = wire.workflows.iter().find(|w| w.workflow.name() == "Weekly notes").unwrap();
        assert!(report.schedule_text.is_some() && report.next_run_text.is_some());
    }

    #[test]
    fn clients_get_only_what_changed_since_they_looked() {
        let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
        let dir = tempfile::tempdir().unwrap();
        crate::demo::seed(&mut core, Path::new("/bin/true"), dir.path(), None).unwrap();
        let ada = core.agents()[0].id;
        let channel = core.direct_channel(ada).unwrap();
        core.post_as(channel, ada, MessageBody::Agent { text: "One.".into() }).unwrap();
        core.post_as(channel, ada, MessageBody::Agent { text: "Two.".into() }).unwrap();

        let first = core.channel_messages(channel, None, 1).unwrap();
        assert!(first.complete);
        assert_eq!(first.messages.len(), 1, "the latest `limit` only");
        let mut held = Vec::new();
        let seen = Seen { epoch: first.epoch, rev: first.rev };
        first.merge_into(&mut held, 10);

        // An agent streams into a new entry, then into the same one: one entry changes.
        core.apply_event(ada, channel, rtveli_agents::SessionEvent::MessageChunk("Three".into())).unwrap();
        let next = core.channel_messages(channel, Some(seen), 1).unwrap();
        assert!(!next.complete);
        assert_eq!(next.messages.len(), 1);
        let seen = Seen { epoch: next.epoch, rev: next.rev };
        next.merge_into(&mut held, 10);
        core.apply_event(ada, channel, rtveli_agents::SessionEvent::MessageChunk(", four.".into())).unwrap();
        let next = core.channel_messages(channel, Some(seen), 1).unwrap();
        assert_eq!(next.messages.len(), 1, "the same entry, changed");
        next.merge_into(&mut held, 10);
        let texts: Vec<_> = held.iter().filter_map(|m| m.body.text()).collect();
        assert_eq!(texts, ["Two.", "Three, four."]);

        // Another run of the core (a restart): start over with the latest.
        let stale = core.channel_messages(channel, Some(Seen { epoch: seen.epoch ^ 1, rev: 0 }), 10).unwrap();
        assert!(stale.complete);
        assert_eq!(core.preview(channel).unwrap().text, "Three, four.");
    }
}
