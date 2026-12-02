use rtveli_agents::LaunchError;
use rtveli_model::{
    AccountError, AccountId, AgentId, AgentSpec, AttachmentId, ChannelError, ChannelId, ChannelSpec, HookId, HookSpec,
    MemoryError, MemoryId, MessageId, PersonError, Provider, ProviderKind, RuleId, RunId, SecretError, SecretId,
    SecretScope, SecretValue, SignIn, SkillId, SkillSpec, SpecError, StepId, TaskError, TaskId, TaskSpec, TaskStatus,
    ThreadId, WorkflowError, WorkflowId, WorkflowSpec,
};
use rtveli_store::StoreError;

use crate::WorkId;
use serde::{Deserialize, Serialize};

/// Everything a client can ask the core to do. Typed and serializable, so a remote client (web,
/// phone) can send the same commands the desktop window does.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Command {
    /// Create an agent, with its direct channel.
    CreateAgent {
        spec: AgentSpec,
    },
    /// Change an agent. A new provider takes over at once, even mid-task; other changes wait
    /// until the agent isn't busy, and its next message starts new sessions.
    UpdateAgent {
        agent: AgentId,
        spec: AgentSpec,
    },
    /// Move an agent to another provider now. Work it is doing carries on there.
    SwitchProvider {
        agent: AgentId,
        provider: Provider,
    },
    /// Delete an agent and its direct channel. What it said in group channels stays.
    DeleteAgent {
        agent: AgentId,
    },
    CreateChannel {
        spec: ChannelSpec,
    },
    /// Rename a group channel, change its topic or members. Removed members' sessions end.
    UpdateChannel {
        channel: ChannelId,
        spec: ChannelSpec,
    },
    /// A new channel with the same agents and the history up to and including `message`, where
    /// the conversation can go another way. The agents start afresh there; their files are
    /// shared with the original's. Named `<channel>-fork` unless `name` says otherwise.
    ForkChannel {
        channel: ChannelId,
        message: MessageId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
    /// Delete a group channel and its history.
    DeleteChannel {
        channel: ChannelId,
    },
    /// Merge an isolated agent's branch into the branch it forked from, in your checkout. Its
    /// uncommitted work is committed first; afterwards its branch starts again from the merge.
    MergeBranch {
        agent: AgentId,
    },
    /// Review an isolated agent's branch as it is now: approve it, or ask for changes (the agent
    /// hears the note). For anyone signed in; an agent does it with `review_branch`.
    ReviewBranch {
        agent: AgentId,
        approve: bool,
        note: String,
    },
    /// Throw an isolated agent's changes away: its branch goes back to where it forked.
    DiscardBranch {
        agent: AgentId,
    },
    /// Take an isolated agent's branch back to a checkpoint. What came after it goes.
    RestoreCheckpoint {
        agent: AgentId,
        commit: String,
    },
    /// Push an isolated agent's branch and open a pull request for it with the GitHub CLI.
    OpenPullRequest {
        agent: AgentId,
    },
    /// A task on the board, in To do.
    CreateTask {
        spec: TaskSpec,
    },
    UpdateTask {
        task: TaskId,
        spec: TaskSpec,
    },
    /// Move a task to another column.
    MoveTask {
        task: TaskId,
        status: TaskStatus,
    },
    /// Post the task for its agent and move it to Doing; its turn ending moves it on.
    StartTask {
        task: TaskId,
    },
    DeleteTask {
        task: TaskId,
    },
    /// A webhook that puts tasks on the board; its token comes back once.
    CreateHook {
        spec: HookSpec,
    },
    DeleteHook {
        hook: HookId,
    },
    /// Put the open GitHub issues of the agent's repository on the board, for the agent.
    ImportIssues {
        agent: AgentId,
    },
    /// A skill: instructions used by starting a message with `/name`.
    CreateSkill {
        spec: SkillSpec,
    },
    UpdateSkill {
        skill: SkillId,
        spec: SkillSpec,
    },
    DeleteSkill {
        skill: SkillId,
    },
    /// Keep a secret in the vault (owners): create it, or give the one by that name a new value
    /// and scope. Agents in its scope get it as an environment variable from their next start;
    /// nothing running restarts. The value travels only here: no snapshot, log, activity entry or
    /// error ever holds it.
    SetSecret {
        name: String,
        value: SecretValue,
        scope: SecretScope,
    },
    /// Change which agents get a secret, from their next start (owners).
    ScopeSecret {
        secret: SecretId,
        scope: SecretScope,
    },
    RenameSecret {
        secret: SecretId,
        name: String,
    },
    DeleteSecret {
        secret: SecretId,
    },
    /// Add an account to a provider (`id: None`), or change one (owners). Agents on that
    /// provider use this computer's own sign-in first, then its accounts in order, moving to the
    /// next when one hits its plan's limit. A folder left empty is made in Rtveli's own
    /// (`<data>/accounts/<provider>-<name>`); `~/` is the home folder. Saving clears the
    /// account's limit, so it's tried again.
    SaveAccount {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        id: Option<AccountId>,
        kind: ProviderKind,
        name: String,
        sign_in: SignIn,
    },
    /// Remove an account (owners). Agents working on it carry on with the next.
    RemoveAccount {
        id: AccountId,
    },
    /// Move an account to place `to` in its provider's list, from 0 (owners). The computer's own
    /// sign-in stays first.
    MoveAccount {
        id: AccountId,
        to: usize,
    },
    /// Answer an agent's ask for a secret (`ask_for_secret`; owners). The agent hears whether it
    /// has it now, never the value.
    AnswerSecretAsk {
        channel: ChannelId,
        message: MessageId,
        answer: SecretReply,
    },
    /// Add a Marketplace app (its id in the catalog) to agents, skipping those that have a
    /// server by its name (owners). `secrets` sets variables the app reads that aren't set yet,
    /// for those agents, in the same step.
    AddApp {
        app: String,
        agents: Vec<AgentId>,
        #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
        secrets: std::collections::BTreeMap<String, SecretValue>,
    },
    /// Keep a note for an agent, or the whole team (`agent: None`), for its sessions from now on.
    Remember {
        agent: Option<AgentId>,
        text: String,
    },
    Forget {
        memory: MemoryId,
    },
    /// The one who asks has read the channel up to `message`. Never moves back.
    MarkRead {
        channel: ChannelId,
        message: MessageId,
        /// Read in a thread rather than the main chat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Pin a chat for the one who asks (`pinned: false` unpins it), after their other pins.
    /// Pinning a pinned chat, or unpinning one that isn't, changes nothing.
    PinChat {
        channel: ChannelId,
        pinned: bool,
    },
    /// Answer agents' permission questions whose title matches `pattern` (`*` matches anything)
    /// without asking: for one agent, or every agent (`agent: None`). Questions waiting now that
    /// match are answered at once. A rule for the same agent and pattern is replaced.
    AddPermissionRule {
        agent: Option<AgentId>,
        pattern: String,
        allow: bool,
    },
    RemovePermissionRule {
        rule: RuleId,
    },
    /// Ask a provider which models it offers, before any agent has run on it. The answer shows
    /// in `models` once it comes.
    LoadModels {
        provider: ProviderKind,
    },
    /// Check whether a provider's program is installed and signed in (owners). The answer shows
    /// in `provider_check` once it comes.
    CheckProvider {
        provider: ProviderKind,
    },
    /// Look at where Browse stands, the program agents use the person's browser through (owners).
    /// The answer shows in `browse_state`.
    CheckBrowser,
    /// Set Browse up where agents run (owners): download it if it's missing, open the person's
    /// browser at its extension, and wait for it to connect. Each step shows in `browse_state`.
    SetUpBrowse,
    /// Answer an agent's ask to open pages on `site` in the browser panel: allow it or not, this
    /// once or always (a permission rule; owners). The agent hears the answer.
    AllowSite {
        channel: ChannelId,
        agent: AgentId,
        site: String,
        allow: bool,
        always: bool,
    },
    /// Post the user's message. In a direct channel it goes to the agent; in a group channel to
    /// the agents it mentions (`@Ada`, `@all`), or to the only agent there is.
    Send {
        channel: ChannelId,
        text: String,
        /// Files given to [`Workspace::attach`](crate::Workspace::attach) first.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentId>,
        /// The message in the channel it answers.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<MessageId>,
        /// A model for this message alone, instead of the agent's own. It must go to one agent.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
        /// The agents it goes to propose a plan and wait for approval before they act.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        plan: bool,
        /// The thread it's in; `None` in the main chat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Post the person's message as steering, to the agents `Send` would give it to: an agent at
    /// work takes it into the turn it's on and carries on with that work, taking it into account;
    /// an agent that isn't working gets it as an ordinary message. Refused while the turn is a
    /// workflow's step.
    Steer {
        channel: ChannelId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reply_to: Option<MessageId>,
        /// The thread it's in; `None` in the main chat.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Ask an agent something about the channel's conversation without adding to it. A fresh
    /// session of the agent, that only looks, answers from the conversation so far; the answer
    /// shows only to the one who asked (`side_questions` in their snapshot) and isn't kept in the
    /// channel. One at a time per agent for each person; it doesn't wait for the agent's turn.
    AskSideQuestion {
        channel: ChannelId,
        agent: AgentId,
        text: String,
        /// Asked about a thread: it reads the thread and the message it started from.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Stop the asker's side question to the agent while it's answered: it stays, `stopped`,
    /// with the answer as far as it came. One that isn't running is left as it is.
    StopSideQuestion {
        agent: AgentId,
    },
    /// Put the asker's side question to the agent away, stopping it first if it's running.
    DismissSideQuestion {
        agent: AgentId,
    },
    /// Ask two or three of the channel's agents the same thing at once, each on its own, and
    /// compare what they do side by side. Each must be free, and no two may work in one folder.
    SendAttempts {
        channel: ChannelId,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentId>,
        agents: Vec<AgentId>,
    },
    /// Keep one agent's attempt: the others' branches go back to where they started, and they
    /// hear theirs wasn't kept. `merge` merges the kept one's branch too.
    KeepAttempt {
        channel: ChannelId,
        message: MessageId,
        agent: AgentId,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        merge: bool,
    },
    /// Answer an agent's proposed plan: carry it out, change it, or drop it.
    AnswerPlan {
        channel: ChannelId,
        message: MessageId,
        answer: PlanAnswer,
    },
    /// Change the words of a message you wrote. Work it asked for that hasn't started takes them;
    /// agents that already had it are told at their next turn.
    EditMessage {
        channel: ChannelId,
        message: MessageId,
        text: String,
    },
    /// Answer an agent's pending permission question: `Some(option id)`, or `None` to dismiss.
    AnswerPermission {
        channel: ChannelId,
        agent: AgentId,
        option_id: Option<String>,
        /// The thread the question was asked in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    CreateWorkflow {
        spec: WorkflowSpec,
    },
    UpdateWorkflow {
        workflow: WorkflowId,
        spec: WorkflowSpec,
    },
    /// Delete a workflow and its runs (stopping one under way).
    DeleteWorkflow {
        workflow: WorkflowId,
    },
    /// A new address for a workflow's webhook trigger; the old one stops working at once. Its
    /// token comes back once ([`Outcome::WorkflowHook`]).
    RenewWorkflowHook {
        workflow: WorkflowId,
    },
    /// Check a workflow's GitHub trigger now rather than within the minute.
    CheckGitHub {
        workflow: WorkflowId,
    },
    /// Start a workflow now: at its first step, or at `from_step` (not a Wait for all). From a
    /// step on one line of a Run at once, only that line runs, and its Wait for all goes on once
    /// the line arrives. Trigger fields are empty in such a run, as in any run by hand.
    RunWorkflow {
        workflow: WorkflowId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        from_step: Option<StepId>,
    },
    /// Approve (go on to the next step) or reject (to the step's `on_reject`, or stop the run) a
    /// waiting approval step. `note` says why; it shows on the approval, and the step a rejection
    /// leads to hears it. `step` names the approval step answered, so an answer to one the run
    /// has moved past is refused rather than taken for the step it waits on now; without it (older
    /// clients), the answer is for the one approval the run waits on, and refused when lines
    /// running at once wait on more than one.
    AnswerApproval {
        run: RunId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<StepId>,
        approve: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        note: Option<String>,
    },
    /// Answer an agent's question (`ask_person`); the agent hears the answer as a new message.
    AnswerQuestion {
        channel: ChannelId,
        message: MessageId,
        answer: String,
    },
    /// Stop every turn and workflow run in the channel, and drop the work waiting there.
    Cancel {
        channel: ChannelId,
    },
    /// Take one waiting turn out of an agent's queue in the channel.
    CancelQueued {
        channel: ChannelId,
        item: WorkId,
        /// The thread it waits in (optional: the number says).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Move a waiting turn one place up (sooner) or down (later) in its agent's queue.
    MoveQueued {
        channel: ChannelId,
        item: WorkId,
        up: bool,
        /// The thread it waits in (optional: the number says).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Run a waiting turn next, stopping the agent's running turn for it. Not while a workflow's
    /// step runs.
    RunQueuedNow {
        channel: ChannelId,
        item: WorkId,
        /// The thread it waits in (optional: the number says).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Take a waiting message out of its agent's queue and into the turn the agent is on, as
    /// steering: the agent carries on with that work, taking it into account. An agent that isn't
    /// working starts it next. Not while a workflow's step runs.
    SteerQueued {
        channel: ChannelId,
        item: WorkId,
        /// The thread it waits in (optional: the number says).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Pause an agent (it finishes its turn and starts nothing new), or let it carry on.
    PauseAgent {
        agent: AgentId,
        paused: bool,
    },
    /// Compact an agent's context in a chat or thread, once its turn there is over and before
    /// anything waiting (owners, as pausing is).
    CompactAgent {
        channel: ChannelId,
        agent: AgentId,
        /// The thread whose session it is; `None`: the main chat's.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Cap spending: an agent's in a day, or the workspace's in a month (owners).
    SetBudget {
        budget: rtveli_model::Budget,
    },
    /// Take a cap away: an agent's, or (`None`) the workspace's.
    RemoveBudget {
        agent: Option<AgentId>,
    },
    /// Let an agent held by a budget start one more turn.
    ContinueOnce {
        agent: AgentId,
    },
    /// Price a model's tokens, in dollars per million: its turns from now on, and its earlier
    /// ones that had no cost (owners).
    SetPrice {
        price: rtveli_model::ModelPrice,
    },
    RemovePrice {
        model: String,
    },
    /// Start an agent that stopped again, with the work it kept: after it crashed twice in a row.
    RestartAgent {
        agent: AgentId,
        channel: ChannelId,
        /// The thread it stopped in.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        thread: Option<ThreadId>,
    },
    /// Stop everything, everywhere, workflow runs included.
    StopAll,
    /// Start a thread with one agent: a side conversation, in a session of its own beside the
    /// main chat, that reports back to it when its first run ends. From a message in the main
    /// chat (`parent`), with `text` as the first message in the thread; or from the composer
    /// (`parent: None`), where `text` is posted in the main chat as the message it starts from.
    /// The agent is `agent`, or the one the message goes to (from a parent: the one it went to,
    /// or its author).
    StartThread {
        channel: ChannelId,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        parent: Option<MessageId>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        agent: Option<AgentId>,
        text: String,
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        attachments: Vec<AttachmentId>,
    },
    /// Stop the turns in a thread and drop the work waiting there. The rest of the chat goes on.
    StopThread {
        thread: ThreadId,
    },
    RenameThread {
        thread: ThreadId,
        title: String,
    },
    /// Put a thread away: it shows only in the chat's details. Not while it works.
    ArchiveThread {
        thread: ThreadId,
    },
    RestoreThread {
        thread: ThreadId,
    },
    /// Delete a thread, its messages and its worktree (owners). Its branch stays, and its report
    /// in the chat stays as a line. Not while it works.
    DeleteThread {
        thread: ThreadId,
    },
    /// Merge a thread's branch into its agent's branch, which it forked from (owners). Its work
    /// is committed first; afterwards its branch starts again from the merge.
    MergeThread {
        thread: ThreadId,
    },
}

impl Command {
    /// A message with nothing attached.
    pub fn send(channel: ChannelId, text: impl Into<String>) -> Command {
        Command::Send {
            channel,
            text: text.into(),
            attachments: Vec::new(),
            reply_to: None,
            model: None,
            plan: false,
            thread: None,
        }
    }
}

/// An answer to an agent's ask for a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SecretReply {
    /// Set it to `value`: for that agent (added to the scope of one already there), or with
    /// `every`, for every agent. One by that name is replaced only with `replace`.
    Set {
        value: SecretValue,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        every: bool,
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        replace: bool,
    },
    /// Let the agent use the readable secret by that name as it is, adding it to the scope if
    /// it's left out.
    Keep,
    /// Don't give it.
    No,
}

/// An answer to a proposed plan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanAnswer {
    /// Carry it out.
    Approve,
    /// Plan again, with these changes.
    Edit { note: String },
    /// Don't do it.
    Discard,
}

/// What a command produced, beyond the state change.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Outcome {
    Done,
    AgentCreated(AgentId),
    ChannelCreated(ChannelId),
    WorkflowCreated(WorkflowId),
    /// A workflow's webhook address was made: when one is created or changed to start from its
    /// webhook, and on [`Command::RenewWorkflowHook`]. The token, in the address
    /// `/api/workflows/{workflow}/hook/{token}`, is shown once.
    WorkflowHook {
        workflow: WorkflowId,
        token: String,
    },
    RunStarted(RunId),
    TaskCreated(TaskId),
    /// A webhook, and the token in its address (shown once).
    HookCreated {
        hook: HookId,
        token: String,
    },
    /// How many issues an import added.
    Imported {
        count: usize,
    },
    /// The message was posted and went to these agents (none: it only sits in the channel).
    Sent {
        to: Vec<AgentId>,
    },
    ThreadStarted(ThreadId),
    /// An account was added or changed ([`Command::SaveAccount`]).
    AccountSaved(AccountId),
}

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error(transparent)]
    Spec(#[from] SpecError),
    #[error(transparent)]
    Channel(#[from] ChannelError),
    #[error(transparent)]
    Workflow(#[from] WorkflowError),
    #[error(transparent)]
    Person(#[from] PersonError),
    #[error(transparent)]
    Memory(#[from] MemoryError),
    #[error(transparent)]
    Task(#[from] TaskError),
    #[error(transparent)]
    Secret(#[from] SecretError),
    #[error(transparent)]
    Account(#[from] AccountError),
    #[error("A secret named \u{201c}{name}\u{201d} already exists. Choose Replace to change it.")]
    SecretExists { name: String },
    #[error(
        "There's no secret named \u{201c}{name}\u{201d} that can be read, so there's nothing to keep. Set it instead."
    )]
    NothingToKeep { name: String },
    #[error("That ask is gone, or someone answered it already.")]
    NoSuchSecretAsk,
    #[error("That app isn't in the Marketplace.")]
    NoSuchApp,
    #[error("Choose the agents to add it to.")]
    AddAppToNobody,
    #[error("{app} doesn't read {name}, so it can't be set here.")]
    NotNeeded { app: String, name: String },
    #[error("That task is gone.")]
    NoSuchTask,
    #[error("Name the webhook (up to 60 characters), like GitHub issues.")]
    BadHook,
    #[error("No webhook has that address.")]
    NoSuchHook,
    #[error("No workflow has that address.")]
    NoSuchWorkflowHook,
    #[error("\u{201c}{name}\u{201d} doesn't start from a webhook. Choose When its webhook is called, and save.")]
    NotAWebhook { name: String },
    #[error("\u{201c}{name}\u{201d} doesn't start from GitHub.")]
    NotOnGitHub { name: String },
    #[error("Give the model's name and prices of 0 or more dollars per million tokens.")]
    BadPrice,
    #[error("Set a budget above zero, or remove it.")]
    BadBudget,
    #[error("The message you're answering isn't in this channel any more.")]
    ReplyGone,
    #[error("That message isn't in this channel any more.")]
    NoSuchMessage,
    #[error("You can only change what you wrote.")]
    NotYours,
    #[error("That question is gone, or someone answered it already.")]
    NoSuchQuestion,
    #[error("Type an answer first.")]
    EmptyAnswer,
    #[error("Only a server has people to invite. Connect to one in Settings.")]
    NotOnAServer,
    #[error(transparent)]
    Store(#[from] StoreError),
    #[error("Could not read the agent's command: {0}")]
    Launch(#[from] LaunchError),
    #[error("{0}")]
    Io(String),
    #[error("{name} is busy. Wait for the reply, or press Stop.")]
    Busy { name: String },
    #[error("Only owners may ask {name}.")]
    OwnersOnly { name: String },
    #[error("Rtveli couldn't read that command: {0}")]
    BadCommand(String),
    #[error("Type a message first.")]
    EmptyMessage,
    #[error("{name} is too big to attach: files can be up to {max} MB.", max = rtveli_model::Attachment::MAX_SIZE / (1024 * 1024))]
    AttachmentTooBig { name: String },
    #[error("That attachment is gone. Attach the file again.")]
    NoSuchAttachment,
    #[error("{agent} isn't in #{channel}. Add {agent} to the channel, or pick an agent who is.")]
    NotInChannel { agent: String, channel: String },
    #[error("\u{201c}{name}\u{201d} is already running. Wait for it to finish, or stop it.")]
    WorkflowBusy { name: String },
    #[error("That step isn't in the workflow any more.")]
    NoSuchStep,
    #[error("A run can't start at a Wait for all. Start it at a step on one of the lines before it, or after it.")]
    StartAtJoin,
    #[error("Nothing leads to step {number}, so a run can't start there. Connect it first.")]
    StartUnconnected { number: usize },
    #[error("That run isn't waiting for an answer any more.")]
    NoSuchRun,
    #[error("That approval was already answered.")]
    ApprovalAnswered,
    #[error("Say which approval: this run waits at more than one.")]
    ApprovalAmbiguous,
    #[error(transparent)]
    Git(#[from] crate::git::GitError),
    #[error("Write what the rule answers, like Run `cargo test*. It can be up to {max} characters.", max = rtveli_model::PermissionRule::MAX_PATTERN)]
    BadRule,
    #[error("{name} doesn't work on a branch of its own.")]
    NoBranch { name: String },
    #[error("{name}'s branch merges only once a review approves it as it is now. Review it here, or ask an agent to.")]
    NeedsReview { name: String },
    #[error("Say what to change.")]
    ChangesWithoutNote,
    #[error("That's no longer waiting.")]
    NotWaiting,
    #[error("That plan isn't waiting for an answer any more.")]
    NoSuchPlan,
    #[error("Pick two or three of the agents here to ask.")]
    AttemptsNeedTwo,
    #[error("{name} is busy. Ask several only when each one is free.")]
    AttemptBusy { name: String },
    #[error("{a} and {b} work in the same folder, so their attempts would overwrite each other.")]
    SharedFolder { a: String, b: String },
    #[error("Those attempts aren't waiting for a choice any more.")]
    NoSuchAttempts,
    #[error("Wait until every attempt has finished, then keep one.")]
    AttemptsRunning,
    #[error("Pick a model for a message to one agent: mention just one.")]
    ModelForOne,
    #[error("{name}'s provider has no model called {model}.")]
    NoSuchModel { name: String, model: String },
    #[error("A workflow's step is running. Wait for it to finish, or stop the run.")]
    WorkflowStepRunning,
    #[error("{name} is doing a workflow's step, which can't be steered. Wait for it to finish, or stop the run.")]
    StepNotSteerable { name: String },
    #[error("Only a message someone wrote can be steered in.")]
    NotSteerable,
    #[error("Steering joins the work under way, so it can't plan first or use another model.")]
    SteerCantPlan,
    #[error("Type a question first.")]
    EmptyQuestion,
    #[error("You're already asking {name} something on the side. Wait for the answer, or stop it.")]
    SideQuestionRunning { name: String },
    #[error("{reason} Raise the budget in Usage, on the rail, to ask it something on the side.")]
    SideQuestionHeld { reason: String },
    #[error("That thread is gone.")]
    NoSuchThread,
    #[error("{name} has no conversation to compact here yet.")]
    NothingToCompact { name: String },
    #[error("{name} is already compacting its context.")]
    AlreadyCompacting { name: String },
    #[error("A thread is with one agent. Mention just one.")]
    ThreadForOne,
    #[error("Mention an agent to start a thread.")]
    ThreadWithNobody,
    #[error("Threads are one level deep: start one from a message in the main chat.")]
    ThreadInThread,
    #[error("\u{201c}{title}\u{201d} is under way. Stop it first.")]
    ThreadBusy { title: String },
    #[error("\u{201c}{title}\u{201d} is archived. Restore it to write in it.")]
    ThreadArchived { title: String },
    #[error("Give the thread a title.")]
    ThreadTitleEmpty,
    #[error("\u{201c}{title}\u{201d} doesn't have a branch of its own: its changes are on its agent's.")]
    NoThreadBranch { title: String },
    /// A remote workspace's server refused the command, or couldn't be reached; the message is
    /// its own.
    #[error("{0}")]
    Remote(String),
}
