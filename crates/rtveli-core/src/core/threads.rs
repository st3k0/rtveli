//! Threads: side conversations with one agent, started from a message in a chat. Each runs in
//! sessions of its own (`SessionKey::thread`), with its own queue, Stop, steering and plans, beside
//! the main chat, which stays free. An agent works on a few at once (`AgentSpec::threads_at_once`;
//! one at a time without a branch of its own, since they'd change the same files), and the rest
//! wait their turn. An isolated agent's thread gets a branch and a worktree of its own, forked
//! from the agent's branch and merged back into it. When a thread's first run ends, a one-line
//! report goes to the main chat; when every thread of one `start_threads` call has reported, the
//! agent that split the work gets a turn there to combine them.

use std::path::PathBuf;

use rtveli_model::{
    Agent, AgentId, Author, Branch, ChannelId, ChannelKind, ChatThread, Message, MessageBody, MessageId,
    PermissionRequest, PersonId, ThreadId, ThreadOutcome, ThreadState,
};
use rtveli_store::{BatchState, NewThread, SavedBatch, SavedThread, StoreError};

use super::Core;
use super::branches::{inside, repo_folder};
use super::turns::{At, Posting, SessionKey, Status, Work};
use crate::command::CoreError;
use crate::conversation::Conversation;
use crate::git::{self, GitError, Repo};

/// How many threads one `start_threads` call may start.
pub const MAX_THREADS_PER_CALL: usize = 8;
/// How long a thread's branch name may get after its agent's part.
const SLUG_CHARS: usize = 40;

impl Core {
    /// Read the threads, their conversations, how far each reader read them, and what their
    /// branches changed, as of the last run.
    pub(super) fn load_threads(&mut self) -> Result<(), StoreError> {
        self.threads = self.store.threads()?;
        self.batches = self.store.thread_batches()?.into_iter().map(|b| (b.id, b)).collect();
        let batches = self.batches.keys().copied().chain(self.threads.iter().filter_map(|t| t.thread.batch));
        self.last_batch = batches.max().unwrap_or(0);
        self.thread_reads = self
            .store
            .thread_reads()?
            .into_iter()
            .map(|(reader, thread, message)| ((reader, thread), message))
            .collect();
        for saved in &self.threads {
            let thread = &saved.thread;
            let conversation = Conversation::load(&self.store, thread.channel, Some(thread.id))?;
            self.conversations.insert((thread.channel, Some(thread.id)), conversation);
            if let (Some(tree), Some(base)) = (&saved.worktree, &saved.base_commit)
                && let Ok(stat) = git::changes_since(tree, base)
            {
                self.thread_changes.insert(thread.id, stat);
            }
        }
        Ok(())
    }

    /// After a restart: threads whose run was cut short (they hadn't settled) are settled as
    /// stopped, with their report the first time, so a batch can still combine; a batch whose
    /// combining turn was waiting gets it again, started once the client polls. Their sessions
    /// are picked up again with the next message, as any session's are.
    pub(super) fn recover_threads(&mut self) {
        let waiting: Vec<u64> =
            self.batches.values().filter(|b| b.state == BatchState::Combine).map(|b| b.id).collect();
        for batch in waiting {
            self.queue_combine(batch);
            if let Some(b) = self.batches.get(&batch) {
                self.waking.push(SessionKey::main(b.agent, b.channel));
            }
        }
        // One waiting on an answer (a question, a plan) wasn't cut short: it still waits.
        let cut_short: Vec<ThreadId> = self
            .threads
            .iter()
            .filter(|t| t.outcome.is_none())
            .map(|t| t.thread.id)
            .filter(|&t| !self.thread_asks(t))
            .collect();
        for thread in cut_short {
            tracing::info!(%thread, "thread cut short by a restart");
            // Nothing starts while the workspace opens: the client's first poll starts it, with
            // the team tools on.
            self.settle(thread, ThreadOutcome::Stopped, false);
        }
    }

    // Reading

    /// Every thread, in every chat, oldest first.
    pub fn all_threads(&self) -> impl Iterator<Item = &ChatThread> {
        self.threads.iter().map(|t| &t.thread)
    }

    pub fn thread(&self, id: ThreadId) -> Option<&ChatThread> {
        self.saved_thread(id).map(|t| &t.thread)
    }

    fn saved_thread(&self, id: ThreadId) -> Option<&SavedThread> {
        self.threads.iter().find(|t| t.thread.id == id)
    }

    fn saved_thread_mut(&mut self, id: ThreadId) -> Option<&mut SavedThread> {
        self.threads.iter_mut().find(|t| t.thread.id == id)
    }

    /// The channel's threads, oldest first, archived ones too.
    pub fn threads_in(&self, channel: ChannelId) -> Vec<&ChatThread> {
        self.all_threads().filter(|t| t.channel == channel).collect()
    }

    /// The thread's messages held in memory (its latest), oldest first.
    pub fn thread_messages(&self, thread: ThreadId) -> &[Message] {
        self.thread_conversation(thread).map_or(&[], Conversation::messages)
    }

    fn thread_conversation(&self, thread: ThreadId) -> Option<&Conversation> {
        let channel = self.thread(thread)?.channel;
        self.conversations.get(&(channel, Some(thread)))
    }

    /// Whether the thread has older messages than those held.
    pub fn thread_has_earlier(&self, thread: ThreadId) -> bool {
        self.thread_conversation(thread).is_some_and(Conversation::has_earlier)
    }

    /// Load a page of the thread's older messages in front of those held; how many came.
    pub fn load_earlier_in_thread(&mut self, thread: ThreadId) -> Result<usize, CoreError> {
        let channel = self.thread(thread).ok_or(CoreError::NoSuchThread)?.channel;
        let Some(conversation) = self.conversations.get_mut(&(channel, Some(thread))) else { return Ok(0) };
        Ok(conversation.load_earlier(&self.store)?)
    }

    /// Up to `limit` of the thread's messages from before `before`, oldest first, and whether
    /// there are more: a page back for a client (the server's API).
    pub fn thread_messages_before(
        &self,
        thread: ThreadId,
        before: MessageId,
        limit: usize,
    ) -> Result<(Vec<Message>, bool), CoreError> {
        let channel = self.thread(thread).ok_or(CoreError::NoSuchThread)?.channel;
        let mut page = self.store.messages_before(channel, Some(thread), before, limit + 1)?;
        let more = page.len() > limit;
        if more {
            page.remove(0);
        }
        Ok((page, more))
    }

    /// Which conversation of the channel holds `message`: its main chat, or one of its threads.
    pub(super) fn holding(&self, channel: ChannelId, message: MessageId) -> Option<At> {
        let holds = |at: &At| self.conversations.get(at).is_some_and(|c| c.messages().iter().any(|m| m.id == message));
        std::iter::once((channel, None))
            .chain(self.threads_in(channel).into_iter().map(|t| (channel, Some(t.id))))
            .find(holds)
    }

    /// A session's status: its agent in the main chat or in a thread.
    pub(super) fn session_status(&self, key: SessionKey) -> Status {
        self.live.get(&key).map_or(Status::Idle, super::turns::Live::status)
    }

    /// The agent's session in the thread.
    pub fn thread_status(&self, agent: AgentId, thread: ThreadId) -> Status {
        self.thread(thread).map_or(Status::Idle, |t| self.session_status(thread_key(agent, t)))
    }

    /// What waits for the agent in the thread, first in line first.
    pub fn thread_waiting(&self, agent: AgentId, thread: ThreadId) -> Vec<crate::Waiting> {
        self.thread(thread).map(|t| self.waiting_in(thread_key(agent, t))).unwrap_or_default()
    }

    /// The agents at work in the thread or waited for there: its own first, then any brought in
    /// by a handoff or a mention.
    pub fn thread_agents(&self, thread: ThreadId) -> Vec<AgentId> {
        let Some(owner) = self.thread(thread).map(|t| t.agent) else { return Vec::new() };
        let mut agents = vec![owner];
        let mut others: Vec<AgentId> = self
            .live
            .keys()
            .chain(self.queue.keys())
            .filter(|k| k.thread == Some(thread) && k.agent != owner)
            .map(|k| k.agent)
            .collect();
        others.sort();
        others.dedup();
        agents.extend(others);
        agents
    }

    /// The thread's pending permission questions, its agents in order.
    pub fn thread_permissions(&self, thread: ThreadId) -> Vec<(AgentId, &PermissionRequest)> {
        let Some(t) = self.thread(thread) else { return Vec::new() };
        self.thread_agents(thread)
            .into_iter()
            .filter_map(|agent| Some((agent, self.live.get(&thread_key(agent, t))?.permission.as_ref()?)))
            .collect()
    }

    /// Whether something runs in the thread, or waits there to run: work kept for an agent whose
    /// program stopped twice waits for a person instead.
    fn thread_active(&self, thread: ThreadId) -> bool {
        self.live.iter().any(|(k, l)| k.thread == Some(thread) && l.holds_turn())
            || self.queue.keys().any(|k| k.thread == Some(thread) && !self.gave_up(*k))
    }

    /// Threads at work again lose how their last run ended, and keep that, so a restart knows
    /// which were cut short ([`Core::recover_threads`]).
    pub(super) fn mark_unsettled_threads(&mut self) {
        let active: Vec<ThreadId> = self
            .threads
            .iter()
            .filter(|t| t.outcome.is_some())
            .map(|t| t.thread.id)
            .filter(|&t| self.thread_active(t))
            .collect();
        for thread in active {
            if let Some(saved) = self.saved_thread_mut(thread) {
                saved.outcome = None;
            }
            self.save_thread(thread);
        }
    }

    /// Whether anything runs or waits in the thread.
    fn thread_busy(&self, thread: ThreadId) -> bool {
        self.live.iter().any(|(k, l)| k.thread == Some(thread) && l.holds_turn())
            || self.queue.keys().any(|k| k.thread == Some(thread))
    }

    /// Whether someone in the thread waits for a person: a permission question, a question or
    /// a plan.
    fn thread_asks(&self, thread: ThreadId) -> bool {
        !self.thread_permissions(thread).is_empty()
            || self.thread_messages(thread).iter().any(|m| {
                matches!(
                    m.body,
                    MessageBody::Question { answer: None, .. }
                        | MessageBody::Plan { state: rtveli_model::PlanState::Proposed, .. }
                )
            })
    }

    /// Where the thread stands, from its sessions and how its last run ended.
    pub fn thread_state(&self, thread: ThreadId) -> ThreadState {
        let Some(saved) = self.saved_thread(thread) else { return ThreadState::Done };
        let sessions: Vec<_> = self.live.iter().filter(|(k, _)| k.thread == Some(thread)).map(|(_, l)| l).collect();
        if self.thread_asks(thread) {
            return ThreadState::Asking;
        }
        if sessions.iter().any(|l| l.status().is_busy()) {
            return ThreadState::Working;
        }
        if self.queue.keys().any(|k| k.thread == Some(thread)) {
            // Work kept for an agent whose program stopped twice waits for a person, not a turn.
            let stuck = self.queue.keys().filter(|k| k.thread == Some(thread)).any(|k| self.gave_up(*k));
            return if stuck { ThreadState::Failed } else { ThreadState::Waiting };
        }
        saved.outcome.map_or(ThreadState::Done, ThreadOutcome::state)
    }

    /// How many replies the thread has: what people and agents said in it.
    pub fn thread_replies(&self, thread: ThreadId) -> usize {
        self.thread_messages(thread).iter().filter(|m| is_reply(m)).count()
    }

    /// How many news messages `reader` hasn't read in the thread.
    pub fn thread_unread_for(&self, reader: Option<PersonId>, thread: ThreadId) -> usize {
        let read = self.thread_reads.get(&(reader, thread)).copied();
        self.thread_messages(thread)
            .iter()
            .filter(|m| read.is_none_or(|read| m.id > read))
            .filter(|m| m.is_news_for(reader))
            .count()
    }

    /// The first line of the thread's last answer, once nothing runs or waits in it.
    pub fn thread_summary(&self, thread: ThreadId) -> Option<String> {
        if self.thread_busy(thread) {
            return None;
        }
        let answer = self.thread_messages(thread).iter().rev().find_map(|m| match &m.body {
            MessageBody::Agent { text } => Some(text.as_str()),
            _ => None,
        })?;
        Some(ChatThread::summary_from(answer)).filter(|s| !s.is_empty())
    }

    /// What the thread's branch changed since it forked, as of its last turn.
    pub fn thread_changes(&self, thread: ThreadId) -> Option<crate::git::DiffStat> {
        self.thread_changes.get(&thread).copied()
    }

    /// How many threads the agent works on at once: its own choice, or one at a time without a
    /// branch of its own.
    pub fn thread_limit(&self, agent: AgentId) -> u8 {
        match self.agent(agent) {
            Some(a) if !self.threads_share_folder(agent) => {
                a.spec.threads_at_once.clamp(1, rtveli_model::AgentSpec::MAX_THREADS_AT_ONCE)
            }
            _ => 1,
        }
    }

    /// Whether the agent's threads work in one folder (it has no branch of its own), so they run
    /// one at a time.
    pub fn threads_share_folder(&self, agent: AgentId) -> bool {
        let Some(a) = self.agent(agent) else { return true };
        !(a.spec.isolated && (self.branches.contains_key(&agent) || self.in_repo.contains(&agent)))
    }

    /// Note which isolated agents' folders are in a git repository with a commit to branch from,
    /// so their threads can have branches of their own.
    pub(super) fn find_repos(&mut self) {
        self.in_repo = self
            .agents
            .iter()
            .filter(|a| a.spec.isolated && Repo::of(&a.spec.folder).is_some_and(|r| r.head().is_ok()))
            .map(|a| a.id)
            .collect();
    }

    /// The worktree a session's turns change, as an identity: its own thread's, for an isolated
    /// agent's own thread; else its agent's branch's. `None` for an agent without a branch of
    /// its own, whose sessions share its folder as they always have.
    fn tree_id(&self, key: SessionKey) -> Option<TreeId> {
        if self.threads_share_folder(key.agent) {
            return None;
        }
        match key.thread.and_then(|t| self.thread(t)) {
            Some(thread) if thread.agent == key.agent => Some(TreeId::Thread(thread.id)),
            _ => Some(TreeId::Agent(key.agent)),
        }
    }

    /// Whether two of an agent's sessions must take turns in one worktree: they share it, and
    /// one is in a thread. Its chats share it as they always have (each its own conversation).
    fn take_turns(&self, a: SessionKey, b: SessionKey) -> bool {
        a.agent == b.agent
            && a != b
            && (a.thread.is_some() || b.thread.is_some())
            && self.tree_id(a).is_some()
            && self.tree_id(a) == self.tree_id(b)
    }

    /// Whether a turn may start in the session's worktree: no session it takes turns with is at
    /// work there. An isolated agent brought into another agent's thread works there in its own
    /// worktree, one turn at a time with its chats.
    pub(super) fn tree_free(&self, key: SessionKey) -> bool {
        !self.live.iter().any(|(k, l)| l.takes_a_place() && self.take_turns(key, *k))
    }

    /// The session's turn ended: start the work that waited for its worktree, before its own
    /// next, so the two take turns. Work kept for a program that stopped twice waits for a person.
    pub(super) fn start_blocked_by(&mut self, key: SessionKey) {
        let mut keys: Vec<SessionKey> =
            self.queue.keys().filter(|k| self.take_turns(key, **k) && !self.gave_up(**k)).copied().collect();
        keys.sort_by_key(|k| (k.thread, k.channel));
        for other in keys {
            self.start_next(other);
        }
    }

    /// Batches whose combining turn was taken out of the queue (by hand, or because its agent
    /// left the chat or went) close: nothing more comes of them, after a restart either.
    pub(super) fn close_orphaned_batches(&mut self) {
        let queued = |b: &SavedBatch| {
            self.queue
                .get(&SessionKey::main(b.agent, b.channel))
                .is_some_and(|line| line.iter().any(|q| matches!(q.work, Work::Combine { batch, .. } if batch == b.id)))
        };
        let orphaned: Vec<u64> =
            self.batches.values().filter(|b| b.state == BatchState::Combine && !queued(b)).map(|b| b.id).collect();
        for batch in orphaned {
            self.set_batch(batch, BatchState::Closed);
        }
    }

    /// Forget batches whose agent or chat is gone (their rows went with them).
    pub(super) fn prune_batches(&mut self) {
        let (agents, channels) = (&self.agents, &self.channels);
        self.batches
            .retain(|_, b| agents.iter().any(|a| a.id == b.agent) && channels.iter().any(|c| c.id == b.channel));
    }

    // Starting turns

    /// Whether a turn may start in a thread: the agent works on fewer threads than it may at
    /// once. The main chat doesn't count.
    pub(super) fn thread_may_start(&self, key: SessionKey) -> bool {
        if key.thread.is_none() {
            return true;
        }
        let running = self
            .live
            .iter()
            .filter(|(k, l)| k.agent == key.agent && k.thread.is_some() && **k != key && l.takes_a_place())
            .count();
        running < usize::from(self.thread_limit(key.agent))
    }

    /// Start the agent's threads that wait their turn, oldest first, as far as its limit lets.
    pub(super) fn start_waiting_threads(&mut self, agent: AgentId) {
        // Work kept for a program that stopped twice waits for a person to restart it.
        let mut keys: Vec<SessionKey> = self
            .queue
            .keys()
            .filter(|k| k.agent == agent && k.thread.is_some() && !self.gave_up(**k))
            .copied()
            .collect();
        keys.sort_by_key(|k| k.thread);
        for key in keys {
            self.start_next(key);
        }
    }

    /// The session has been shown its conversation up to `seen`.
    pub(super) fn session_seen(&self, key: SessionKey, seen: Option<MessageId>) -> Result<(), StoreError> {
        match key.thread {
            Some(thread) => self.store.thread_session_seen(key.agent, thread, seen),
            None => self.store.session_seen(key.agent, key.channel, seen),
        }
    }

    // Branches

    /// Where the agent works in the thread: the thread's worktree, made the first time, for the
    /// thread's own isolated agent; else where it always works. A worktree that can't be made is
    /// said in the thread, and the agent works where it always does.
    pub(super) fn thread_workplace(&mut self, agent: &Agent, channel: ChannelId, thread: ThreadId) -> PathBuf {
        let own = self.thread(thread).is_some_and(|t| t.agent == agent.id);
        if !own || !agent.spec.isolated {
            return self.workplace(agent, channel);
        }
        let folder = agent.spec.folder.clone();
        let Some(repo) = Repo::of(&folder) else { return folder };
        match self.thread_worktree(agent, &repo, thread) {
            Ok(tree) => inside(&tree, &repo, &folder),
            Err(e) => {
                tracing::warn!(agent = %agent.id, %thread, "no branch for the thread: {e}");
                let text = format!("{} works on its own branch here, not one for this thread: {e}", agent.name());
                self.note_at((channel, Some(thread)), text);
                self.workplace(agent, channel)
            }
        }
    }

    /// The thread's worktree: the one it has, or a new one on a new branch from the agent's
    /// branch as it is now.
    fn thread_worktree(&mut self, agent: &Agent, repo: &Repo, thread: ThreadId) -> Result<PathBuf, GitError> {
        let saved = self
            .saved_thread(thread)
            .cloned()
            .ok_or(GitError::Failed { command: "worktree add".into(), message: "the thread is gone".into() })?;
        if let (Some(tree), Some(branch)) = (&saved.worktree, &saved.thread.branch) {
            if !tree.exists() {
                repo.add_worktree(tree, branch, saved.base_commit.as_deref().unwrap_or("HEAD"))?;
            }
            return Ok(tree.clone());
        }
        let agent_tree = self.worktree_for(agent, repo)?;
        let base = git::head_of(&agent_tree)?;
        let who = agent.name().to_lowercase();
        let mut slug = slug(&saved.thread.title);
        let taken =
            |name: &str| repo.branch_exists(name) || self.all_threads().any(|t| t.branch.as_deref() == Some(name));
        if taken(&format!("{THREAD_BRANCHES}/{who}/{slug}")) {
            slug = format!("{slug}-{}", thread.0);
        }
        let name = format!("{THREAD_BRANCHES}/{who}/{slug}");
        let tree = self.worktrees.join(repo_folder(&repo.root)).join(".threads").join(&who).join(&slug);
        repo.add_worktree(&tree, &name, &base)?;
        tracing::info!(agent = %agent.id, %thread, branch = name, "thread worktree made");
        if let Some(saved) = self.saved_thread_mut(thread) {
            saved.thread.branch = Some(name);
            saved.worktree = Some(tree.clone());
            saved.base_commit = Some(base);
        }
        self.save_thread(thread);
        self.thread_changes.insert(thread, crate::git::DiffStat::default());
        Ok(tree)
    }

    /// The worktree a session's turns change: its thread's, for the thread's own agent once it
    /// has one, else its agent's branch's.
    pub(super) fn tree_of(&self, key: SessionKey) -> Option<PathBuf> {
        if let Some(saved) = key.thread.and_then(|t| self.saved_thread(t))
            && saved.thread.agent == key.agent
            && let Some(tree) = &saved.worktree
        {
            return Some(tree.clone());
        }
        self.branches.get(&key.agent).map(|(branch, _)| branch.worktree.clone())
    }

    /// Where a session works, making nothing: in its thread's worktree, or where its agent does.
    pub(super) fn place_for(&self, key: SessionKey, agent: &Agent) -> PathBuf {
        let tree = key.thread.and_then(|t| self.saved_thread(t)).filter(|s| s.thread.agent == agent.id);
        match (tree.and_then(|s| s.worktree.as_ref()), self.branches.get(&agent.id)) {
            (Some(tree), Some((branch, _))) if tree.exists() => {
                inside(tree, &Repo { root: branch.repo.clone() }, &agent.spec.folder)
            }
            _ => self.place_of(agent),
        }
    }

    /// The thread's branch as its agent's prompt names it: forked from the agent's branch.
    pub(super) fn thread_branch(&self, thread: ThreadId, agent: AgentId) -> Option<Branch> {
        let saved = self.saved_thread(thread).filter(|s| s.thread.agent == agent)?;
        let (own, _) = self.branches.get(&agent)?;
        Some(Branch {
            agent,
            repo: own.repo.clone(),
            name: saved.thread.branch.clone()?,
            base_branch: own.name.clone(),
            base_commit: saved.base_commit.clone()?,
            worktree: saved.worktree.clone()?,
        })
    }

    /// Recount what the thread's branch changed (after a turn).
    pub(super) fn refresh_thread(&mut self, thread: ThreadId) {
        let Some(saved) = self.saved_thread(thread) else { return };
        let (Some(tree), Some(base)) = (&saved.worktree, &saved.base_commit) else { return };
        match git::changes_since(tree, base) {
            Ok(stat) => {
                self.thread_changes.insert(thread, stat);
            }
            Err(e) => tracing::warn!(%thread, "could not count the thread's changes: {e}"),
        }
    }

    /// The agent is going: remove its threads' worktrees. Their branches stay.
    pub(super) fn drop_thread_worktrees(&mut self, agent: AgentId) {
        for saved in self.threads.iter().filter(|t| t.thread.agent == agent) {
            self.remove_thread_worktree(saved);
        }
    }

    /// The channel is going: remove its threads' worktrees. Their branches stay.
    pub(super) fn drop_channel_worktrees(&mut self, channel: ChannelId) {
        for saved in self.threads.iter().filter(|t| t.thread.channel == channel) {
            self.remove_thread_worktree(saved);
        }
    }

    /// The channel is going, but its threads' worktrees stay on disk: the log says where.
    pub(super) fn leave_channel_worktrees(&self, channel: ChannelId) {
        for saved in self.threads.iter().filter(|t| t.thread.channel == channel) {
            if let Some(tree) = &saved.worktree {
                tracing::warn!(%channel, worktree = %tree.display(), "left a thread's worktree in place");
            }
        }
    }

    /// Remove a thread's worktree, if it has one; its branch stays in the repository.
    fn remove_thread_worktree(&self, saved: &SavedThread) {
        let Some(tree) = &saved.worktree else { return };
        let Some((branch, _)) = self.branches.get(&saved.thread.agent) else { return };
        if let Err(e) = (Repo { root: branch.repo.clone() }).remove_worktree(tree) {
            tracing::warn!(thread = %saved.thread.id, "could not remove the thread's worktree: {e}");
        }
    }

    /// Store what changed about a thread.
    fn save_thread(&self, thread: ThreadId) {
        if let Some(saved) = self.saved_thread(thread)
            && let Err(e) = self.store.save_thread(saved)
        {
            tracing::error!(%thread, "could not store the thread: {e}");
        }
    }

    // Changing

    /// The thread, when someone may write in it now.
    pub(super) fn writable_thread(&self, channel: ChannelId, thread: ThreadId) -> Result<(), CoreError> {
        let t = self.thread(thread).filter(|t| t.channel == channel).ok_or(CoreError::NoSuchThread)?;
        if t.archived {
            return Err(CoreError::ThreadArchived { title: t.title.clone() });
        }
        Ok(())
    }

    /// Start a thread: from a message in the main chat, with `text` as the first message in the
    /// thread; or, without one, from `text` posted in the main chat. Its agent gets the words in
    /// a session of its own there, and the main chat stays free.
    pub(super) fn start_thread(
        &mut self,
        channel_id: ChannelId,
        parent: Option<MessageId>,
        agent: Option<AgentId>,
        text: &str,
        attachments: &[rtveli_model::AttachmentId],
    ) -> Result<ThreadId, CoreError> {
        let channel = self.channel(channel_id).cloned().ok_or(StoreError::NoSuchChannel(channel_id))?;
        let text = text.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err(CoreError::EmptyMessage);
        }
        let started_by = self.actor.clone();
        let title = ChatThread::title_from(&without_leading_mentions(text));
        let Some(parent) = parent else {
            // From the composer: the words go in the main chat, as the message the thread starts
            // from, and to the agent in the thread only.
            let agent = match agent {
                Some(agent) => self.member_for_thread(&channel, agent)?,
                None => one_agent(self.targets_for(&channel, None, text, None).0)?,
            };
            self.may_ask(&[agent])?;
            let files = self.attachments_of(attachments)?;
            let body = MessageBody::User {
                text: text.to_string(),
                attachments: files.clone(),
                reply_to: None,
                edited: None,
                steered: Vec::new(),
            };
            let conversation = self.conversations.get_mut(&(channel_id, None)).ok_or(CoreError::NoSuchThread)?;
            let parent = conversation.push(&self.store, started_by.clone(), body)?.id;
            let title = if title.is_empty() { ChatThread::title_from(&self.agent_name(agent)) } else { title };
            let thread = self.new_thread(channel_id, parent, agent, &title, &started_by, None)?;
            let key = SessionKey { agent, channel: channel_id, thread: Some(thread) };
            let from = match &started_by {
                Author::Person(person) => Some(person.name.clone()),
                _ => None,
            };
            let work = self.work_text(agent, text, None, &files);
            let plan = self.agent(agent).is_some_and(|a| a.spec.plan_first);
            self.queue.push_back(key, Work::Message { id: parent, text: work, from, model: None, plan });
            self.start_next(key);
            return Ok(thread);
        };
        let original = self.original(channel_id, parent)?.ok_or(CoreError::NoSuchMessage)?;
        if original.thread.is_some() {
            return Err(CoreError::ThreadInThread);
        }
        // With the agent named, or the one who wrote it, or the one it went to.
        let agent = match agent.or_else(|| original.author.agent().filter(|a| channel.spec.members.contains(a))) {
            Some(agent) => self.member_for_thread(&channel, agent)?,
            None => {
                let words = original.body.text().unwrap_or_default();
                one_agent(self.targets_for(&channel, None, words, None).0)?
            }
        };
        self.may_ask(&[agent])?;
        let title = if title.is_empty() { ChatThread::title_from(&self.agent_name(agent)) } else { title };
        let thread = self.new_thread(channel_id, parent, agent, &title, &started_by, None)?;
        self.post_with_model(
            channel_id,
            text,
            attachments,
            None,
            Posting { thread: Some(thread), ..Posting::default() },
        )?;
        Ok(thread)
    }

    /// `agent`, when it's in the channel to have a thread there.
    fn member_for_thread(&self, channel: &rtveli_model::Channel, agent: AgentId) -> Result<AgentId, CoreError> {
        let a = self.agent(agent).ok_or(StoreError::NoSuchAgent(agent))?;
        if !channel.spec.members.contains(&agent) {
            return Err(CoreError::NotInChannel { agent: a.name().to_string(), channel: channel.name().to_string() });
        }
        Ok(agent)
    }

    fn new_thread(
        &mut self,
        channel: ChannelId,
        parent: MessageId,
        agent: AgentId,
        title: &str,
        started_by: &Author,
        batch: Option<u64>,
    ) -> Result<ThreadId, CoreError> {
        let saved = self.store.create_thread(&NewThread { channel, parent, agent, title, started_by, batch })?;
        let id = saved.thread.id;
        self.conversations.insert((channel, Some(id)), Conversation::load(&self.store, channel, Some(id))?);
        self.threads.push(saved);
        tracing::info!(%channel, thread = %id, agent = %agent, "thread started");
        Ok(id)
    }

    /// A thread put in as it was, for the demo workspace: no session, nothing queued. With an
    /// outcome, its run is over and it has reported (its report is the caller's to put in); without
    /// one, it should hold a question still waiting, so a restart leaves it as it is.
    pub(crate) fn seed_thread(
        &mut self,
        channel: ChannelId,
        parent: MessageId,
        agent: AgentId,
        title: &str,
        outcome: Option<ThreadOutcome>,
    ) -> Result<ThreadId, CoreError> {
        let started_by = self.actor.clone();
        let thread = self.new_thread(channel, parent, agent, title, &started_by, None)?;
        if let Some(saved) = self.saved_thread_mut(thread) {
            saved.outcome = outcome;
            saved.reported = outcome.is_some();
        }
        self.save_thread(thread);
        Ok(thread)
    }

    /// Stop what runs in the thread and drop what waits there; the rest of the chat goes on.
    pub(super) fn stop_thread(&mut self, thread: ThreadId) -> Result<(), CoreError> {
        self.thread(thread).ok_or(CoreError::NoSuchThread)?;
        self.cancel_where(|k| k.thread == Some(thread));
        Ok(())
    }

    /// Work is about to be stopped or dropped for the sessions `which` says: the threads whose
    /// only work waited (nothing ran), which settle as stopped once it's gone. A running turn's
    /// end settles its thread when it comes.
    pub(super) fn threads_only_waiting(&self, which: &impl Fn(&SessionKey) -> bool) -> Vec<ThreadId> {
        let mut threads: Vec<ThreadId> = self.queue.keys().filter(|k| which(k)).filter_map(|k| k.thread).collect();
        threads.sort();
        threads.dedup();
        threads.retain(|&t| !self.live.iter().any(|(k, l)| k.thread == Some(t) && l.holds_turn()));
        threads
    }

    /// The threads whose waiting work was dropped settle as stopped (if nothing else waits
    /// there now), and their agents' places go to threads waiting their turn.
    pub(super) fn settle_dropped(&mut self, threads: Vec<ThreadId>) {
        let mut agents = Vec::new();
        for thread in threads {
            let Some(owner) = self.thread(thread).map(|t| t.agent) else { continue };
            if !self.thread_busy(thread) {
                self.thread_settled(thread, ThreadOutcome::Stopped);
            }
            agents.push(owner);
        }
        agents.dedup();
        for agent in agents {
            self.start_waiting_threads(agent);
        }
    }

    /// Stop or Stop all: the batches whose threads are stopped, or whose combining turn is
    /// dropped, close without combining. The person asked for everything to stop.
    pub(super) fn close_batches_where(&mut self, which: &impl Fn(&SessionKey) -> bool) {
        let mut stopped: Vec<u64> = self
            .live
            .iter()
            .filter(|(k, l)| which(k) && l.holds_turn())
            .map(|(k, _)| *k)
            .chain(self.queue.keys().filter(|k| which(k)).copied())
            .filter_map(|k| k.thread.and_then(|t| self.thread(t)).and_then(|t| t.batch))
            .collect();
        stopped.extend(
            self.batches
                .values()
                .filter(|b| b.state == BatchState::Combine && which(&SessionKey::main(b.agent, b.channel)))
                .map(|b| b.id),
        );
        for batch in stopped {
            self.set_batch(batch, BatchState::Closed);
        }
    }

    fn set_batch(&mut self, batch: u64, state: BatchState) {
        let Some(saved) = self.batches.get_mut(&batch) else { return };
        if saved.state == state || saved.state == BatchState::Closed {
            return;
        }
        saved.state = state;
        if let Err(e) = self.store.save_batch(saved) {
            tracing::error!(batch, "could not store a batch: {e}");
        }
    }

    /// A thread's program stopped twice in a row and was left stopped, its work kept for a
    /// person: its run ends there, failed.
    pub(super) fn thread_gave_up(&mut self, thread: ThreadId) {
        self.thread_settled(thread, ThreadOutcome::Failed);
    }

    /// The batch's combining turn started: nothing more comes of it.
    pub(super) fn batch_combined(&mut self, batch: u64) {
        self.set_batch(batch, BatchState::Closed);
    }

    pub(super) fn rename_thread(&mut self, thread: ThreadId, title: &str) -> Result<(), CoreError> {
        let title = ChatThread::title_from(title);
        if title.is_empty() {
            return Err(CoreError::ThreadTitleEmpty);
        }
        let saved = self.saved_thread_mut(thread).ok_or(CoreError::NoSuchThread)?;
        saved.thread.title = title;
        self.save_thread(thread);
        Ok(())
    }

    pub(super) fn archive_thread(&mut self, thread: ThreadId, archived: bool) -> Result<(), CoreError> {
        let title = self.thread(thread).ok_or(CoreError::NoSuchThread)?.title.clone();
        if archived && self.thread_busy(thread) {
            return Err(CoreError::ThreadBusy { title });
        }
        if let Some(saved) = self.saved_thread_mut(thread) {
            saved.thread.archived = archived;
        }
        self.save_thread(thread);
        Ok(())
    }

    /// Delete the thread, its messages and its worktree. Its branch stays in the repository, and
    /// its report in the chat stays as a line.
    pub(super) fn delete_thread(&mut self, thread: ThreadId) -> Result<(), CoreError> {
        let saved = self.saved_thread(thread).cloned().ok_or(CoreError::NoSuchThread)?;
        if self.thread_busy(thread) {
            return Err(CoreError::ThreadBusy { title: saved.thread.title });
        }
        self.end_sessions_where(|k| k.thread == Some(thread));
        self.queue.retain(|k| k.thread != Some(thread));
        self.drop_thread_side_questions(thread);
        self.remove_thread_worktree(&saved);
        self.store.delete_thread(thread)?;
        self.conversations.remove(&(saved.thread.channel, Some(thread)));
        self.threads.retain(|t| t.thread.id != thread);
        self.thread_changes.remove(&thread);
        self.thread_reads.retain(|(_, t), _| *t != thread);
        tracing::info!(%thread, "thread deleted");
        // It may have been the one its batch waited for (asking, say, when it was deleted).
        if let Some(batch) = saved.thread.batch {
            self.check_batch(batch, true);
        }
        self.start_waiting_threads(saved.thread.agent);
        Ok(())
    }

    /// Merge the thread's branch into its agent's branch, which it forked from, in the agent's
    /// worktree. Neither may be at work. Afterwards the thread's branch starts again from there.
    pub(super) fn merge_thread(&mut self, thread: ThreadId) -> Result<(), CoreError> {
        let saved = self.saved_thread(thread).cloned().ok_or(CoreError::NoSuchThread)?;
        let title = saved.thread.title.clone();
        let (Some(name), Some(tree)) = (saved.thread.branch.clone(), saved.worktree.clone()) else {
            return Err(CoreError::NoThreadBranch { title });
        };
        if self.thread_busy(thread) {
            return Err(CoreError::ThreadBusy { title });
        }
        let agent = saved.thread.agent;
        let who = self.agent_name(agent);
        let own = self.branch(agent).cloned().ok_or_else(|| CoreError::NoBranch { name: who.clone() })?;
        // The agent's worktree mustn't change under any turn working in it: its main chat's, or
        // one in another agent's thread.
        let in_target = |k: &SessionKey| self.tree_id(*k) == Some(TreeId::Agent(agent));
        if self.live.iter().any(|(k, l)| k.agent == agent && in_target(k) && l.takes_a_place()) {
            return Err(CoreError::Busy { name: who });
        }
        git::commit_all(&tree, &format!("{who}'s work on \u{201c}{title}\u{201d}"))?;
        let target = Repo { root: own.worktree.clone() };
        let at = (saved.thread.channel, Some(thread));
        if target.ahead(&own.name, &name)? == 0 {
            self.note_at(at, format!("Nothing to merge: \u{201c}{title}\u{201d} has no changes."));
            return Ok(());
        }
        git::commit_all(&own.worktree, "checkpoint: before merging a thread")?;
        target.merge(&name, &format!("Merge \u{201c}{title}\u{201d} ({name})"))?;
        let head = git::head_of(&own.worktree)?;
        git::reset_to(&tree, &head)?;
        if let Some(saved) = self.saved_thread_mut(thread) {
            saved.base_commit = Some(head);
        }
        self.save_thread(thread);
        self.refresh_branch(agent);
        self.refresh_thread(thread);
        self.log(rtveli_model::ActivityKind::Merge, format!("Merged {who}'s thread {name} into {}", own.name));
        self.note_at(at, format!("Merged \u{201c}{title}\u{201d} into {}.", own.name));
        Ok(())
    }

    pub(super) fn mark_thread_read(&mut self, thread: ThreadId, message: MessageId) -> Result<(), CoreError> {
        self.thread(thread).ok_or(CoreError::NoSuchThread)?;
        let reader = self.reader();
        let place = self.thread_reads.entry((reader, thread)).or_insert(message);
        if *place > message {
            return Ok(());
        }
        *place = message;
        self.store.mark_thread_read(reader, thread, message)?;
        Ok(())
    }

    // Runs ending

    /// A turn in the thread ended. Once nothing runs or waits there, and nobody is asked
    /// anything, its run is over: see [`Core::thread_settled`].
    pub(super) fn thread_turn_ended(&mut self, thread: ThreadId, stop: Option<&str>) {
        if self.thread_busy(thread) || self.thread_asks(thread) {
            return;
        }
        let outcome = match stop {
            Some("cancelled") => ThreadOutcome::Stopped,
            Some("error") | None => ThreadOutcome::Failed,
            Some(_) => ThreadOutcome::Done,
        };
        self.thread_settled(thread, outcome);
    }

    /// The thread's run is over. The first time, its report goes to the main chat; later runs
    /// only make it unread. When every thread of one `start_threads` call has reported, the agent
    /// that split the work gets a turn in the main chat to combine them.
    fn thread_settled(&mut self, thread: ThreadId, outcome: ThreadOutcome) {
        self.settle(thread, outcome, true);
    }

    /// [`Core::thread_settled`]; `start: false` only queues a combining turn, starting nothing.
    fn settle(&mut self, thread: ThreadId, outcome: ThreadOutcome, start: bool) {
        let summary = self.thread_summary(thread).filter(|_| outcome == ThreadOutcome::Done).unwrap_or_default();
        let Some(saved) = self.saved_thread_mut(thread) else { return };
        saved.outcome = Some(outcome);
        let first = !std::mem::replace(&mut saved.reported, true);
        let t = saved.thread.clone();
        self.save_thread(thread);
        if !first {
            return;
        }
        let body = MessageBody::ThreadReport { thread, title: t.title.clone(), summary, outcome };
        let author = Author::Agent(self.agent_ref(t.agent));
        let report = match self.conversations.get_mut(&(t.channel, None)).map(|c| c.push(&self.store, author, body)) {
            Some(Ok(message)) => message.id,
            Some(Err(e)) => return tracing::error!("could not store a thread's report: {e}"),
            None => return,
        };
        tracing::info!(%thread, ?outcome, report = %report.0, "thread reported");
        if let Some(batch) = t.batch {
            self.check_batch(batch, start);
        }
    }

    /// Once every thread of an open batch has reported, its agent gets a turn in the main chat
    /// to combine them; a batch whose threads are all gone closes.
    fn check_batch(&mut self, batch: u64, start: bool) {
        if self.batches.get(&batch).is_none_or(|b| b.state != BatchState::Open) {
            return;
        }
        let siblings: Vec<&SavedThread> = self.threads.iter().filter(|s| s.thread.batch == Some(batch)).collect();
        if siblings.iter().any(|s| !s.reported) {
            return;
        }
        // Its agent left the chat: nothing to combine there.
        let here =
            self.batches.get(&batch).is_some_and(|b| self.channel(b.channel).is_some_and(|c| c.is_member(b.agent)));
        if siblings.is_empty() || !here {
            return self.set_batch(batch, BatchState::Closed);
        }
        self.set_batch(batch, BatchState::Combine);
        self.queue_combine(batch);
        if let Some(b) = self.batches.get(&batch).copied() {
            let key = SessionKey::main(b.agent, b.channel);
            // While the workspace opens, it starts on the client's first poll.
            if start {
                self.start_next(key);
            } else {
                self.waking.push(key);
            }
        }
    }

    /// Queue the batch's combining turn, with its threads' reports, under the message they
    /// started from, as deep in its chain of handoffs as the threads were.
    fn queue_combine(&mut self, batch: u64) {
        let Some(b) = self.batches.get(&batch).copied() else { return };
        let siblings: Vec<SavedThread> =
            self.threads.iter().filter(|s| s.thread.batch == Some(batch)).cloned().collect();
        let Some(parent) = siblings.first().map(|s| s.thread.parent) else {
            return self.set_batch(batch, BatchState::Closed);
        };
        let reports: Vec<String> = siblings.iter().map(|s| self.report_line(s)).collect();
        let work = Work::Combine { id: parent, reports: reports.join("\n"), depth: b.depth, batch };
        self.queue.push_back(SessionKey::main(b.agent, b.channel), work);
    }

    /// One thread's line in what its agent combines: its title, how it ended, what it said, and
    /// where its changes are.
    fn report_line(&self, saved: &SavedThread) -> String {
        let t = &saved.thread;
        let said = match saved.outcome {
            Some(ThreadOutcome::Stopped) => " (stopped)".to_string(),
            Some(ThreadOutcome::Failed) => " (ran into a problem)".to_string(),
            _ => self.thread_summary(t.id).map(|s| format!(": {s}")).unwrap_or_default(),
        };
        let branch = t.branch.as_ref().map(|b| format!(" Its changes are on {b}.")).unwrap_or_default();
        format!("- \u{201c}{}\u{201d}{said}{branch}", t.title)
    }

    // The team tools

    /// `start_threads`: start a thread for each piece of work, for the calling agent, under its
    /// message from this turn. They return at once; the limit decides how many run now.
    pub(super) fn start_threads_by_agent(
        &mut self,
        key: SessionKey,
        pieces: Vec<(String, String)>,
    ) -> Result<String, String> {
        if key.thread.is_some() {
            return Err("Threads are one level deep, and you're in one: do this work here.".into());
        }
        if pieces.is_empty() || pieces.len() > MAX_THREADS_PER_CALL {
            return Err(format!("Give 1 to {MAX_THREADS_PER_CALL} threads, each with a title and a brief."));
        }
        if pieces.iter().any(|(title, brief)| title.trim().is_empty() || brief.trim().is_empty()) {
            return Err("Give each thread a title and a brief.".into());
        }
        let depth = self.live.get(&key).map_or(0, |l| l.depth) + 1;
        self.allow_handoffs(key.channel, depth, pieces.len())?;
        let parent = self.turn_message(key).map_err(|e| e.to_string())?;
        self.last_batch += 1;
        let batch = self.last_batch;
        let record = SavedBatch { id: batch, agent: key.agent, channel: key.channel, depth, state: BatchState::Open };
        self.store.save_batch(&record).map_err(|e| e.to_string())?;
        self.batches.insert(batch, record);
        let author = Author::Agent(self.agent_ref(key.agent));
        let mut started = Vec::new();
        for (title, brief) in &pieces {
            let title = ChatThread::title_from(title);
            let thread = self
                .new_thread(key.channel, parent, key.agent, &title, &author, Some(batch))
                .map_err(|e| e.to_string())?;
            let conversation =
                self.conversations.get_mut(&(key.channel, Some(thread))).ok_or("This channel no longer exists.")?;
            let body = MessageBody::Agent { text: brief.trim().to_string() };
            let id = conversation.push(&self.store, author.clone(), body).map_err(|e| e.to_string())?.id;
            let thread_key = SessionKey { thread: Some(thread), ..key };
            self.queue.push_back(thread_key, Work::Brief { id, text: brief.trim().to_string(), depth });
            started.push((thread_key, title));
        }
        for (thread_key, _) in &started {
            self.start_next(*thread_key);
        }
        let running = started.iter().filter(|(k, _)| self.live.get(k).is_some_and(|l| l.takes_a_place())).count();
        let titles: Vec<String> = started.into_iter().map(|(_, title)| title).collect();
        Ok(threads_started(&titles, running, self.thread_limit(key.agent)))
    }

    /// The message a thread an agent starts hangs under: what it said this turn, else anything
    /// it posted this turn, else a note that it split its work.
    fn turn_message(&mut self, key: SessionKey) -> Result<MessageId, CoreError> {
        let seen = self.live.get(&key).and_then(|l| l.seen);
        let mine: Vec<&Message> = self
            .messages(key.channel)
            .iter()
            .filter(|m| seen.is_none_or(|s| m.id > s) && m.author.agent() == Some(key.agent))
            .collect();
        let said = mine.iter().rev().find(|m| matches!(m.body, MessageBody::Agent { .. })).or(mine.last());
        if let Some(message) = said {
            return Ok(message.id);
        }
        let text = format!("{} split the work into threads.", self.agent_name(key.agent));
        let conversation = self.conversations.get_mut(&(key.channel, None)).ok_or(CoreError::NoSuchThread)?;
        Ok(conversation.push(&self.store, Author::System, MessageBody::Notice { text })?.id)
    }

    /// `list_threads`: the channel's threads, each with its number, title, state and, once done,
    /// what it said.
    pub(super) fn list_threads(&self, key: SessionKey) -> String {
        let here = match self.channel(key.channel) {
            Some(c) if c.kind == ChannelKind::Group => format!("#{}", c.name()),
            _ => "this chat".to_string(),
        };
        let threads = self.threads_in(key.channel);
        if threads.is_empty() {
            return format!("There are no threads in {here} yet.");
        }
        let mut lines = vec![format!("Threads in {here}:")];
        for t in threads {
            let state = match self.thread_state(t.id) {
                ThreadState::Waiting => "waiting its turn",
                ThreadState::Working => "working",
                ThreadState::Asking => "asking someone something",
                ThreadState::Done => "done",
                ThreadState::Stopped => "stopped",
                ThreadState::Failed => "ran into a problem",
            };
            let whose = if t.agent == key.agent { String::new() } else { format!(", {}'s", self.agent_name(t.agent)) };
            let archived = if t.archived { ", archived" } else { "" };
            let said = self.thread_summary(t.id).map(|s| format!(" {s}")).unwrap_or_default();
            lines.push(format!("- {} \u{201c}{}\u{201d}{whose}{archived}: {state}.{said}", t.id.0, t.title));
        }
        lines.join("\n")
    }
}

/// The prefix of threads' branches: `rtveli-threads/rusa/fix-csv-export`. Not under `rtveli/`,
/// where `rtveli/rusa` is the agent's own branch and git can't have a branch inside another.
pub const THREAD_BRANCHES: &str = "rtveli-threads";

/// A worktree, as sessions share one: an agent's own branch's, or one of its threads'.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TreeId {
    Agent(AgentId),
    Thread(ThreadId),
}

/// The agent's session in the thread.
fn thread_key(agent: AgentId, thread: &ChatThread) -> SessionKey {
    SessionKey { agent, channel: thread.channel, thread: Some(thread.id) }
}

/// What people and agents said, as a thread counts replies.
fn is_reply(message: &Message) -> bool {
    matches!(
        message.body,
        MessageBody::User { .. }
            | MessageBody::Agent { .. }
            | MessageBody::Handoff { .. }
            | MessageBody::Question { .. }
            | MessageBody::Plan { .. }
    )
}

/// The one agent a message goes to, for a thread with it.
fn one_agent(targets: Vec<AgentId>) -> Result<AgentId, CoreError> {
    match targets[..] {
        [agent] => Ok(agent),
        [] => Err(CoreError::ThreadWithNobody),
        _ => Err(CoreError::ThreadForOne),
    }
}

/// The words without the mentions they start with: "@Rusa fix the export" → "fix the export".
fn without_leading_mentions(text: &str) -> String {
    let mut rest = text.trim_start();
    while let Some(after) = rest.strip_prefix('@') {
        rest = after.trim_start_matches(|c: char| c.is_alphanumeric() || c == '-' || c == '_').trim_start();
        rest = rest.strip_prefix([',', ':']).unwrap_or(rest).trim_start();
    }
    let mut words = rest.to_string();
    if let Some(first) = words.chars().next() {
        let upper: String = first.to_uppercase().collect();
        words.replace_range(..first.len_utf8(), &upper);
    }
    words
}

/// A branch name's last part from a title: lowercase letters and digits joined by `-`.
fn slug(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
        if out.len() >= SLUG_CHARS {
            break;
        }
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "thread".to_string() } else { out }
}

/// What `start_threads` answers: which threads started, how many run now and how many wait.
pub(crate) fn threads_started(titles: &[String], running: usize, limit: u8) -> String {
    let n = titles.len();
    let running = running.min(n);
    let waiting = n - running;
    let list = titles.iter().map(|t| format!("\u{201c}{t}\u{201d}")).collect::<Vec<_>>().join(", ");
    let head = if n == 1 { format!("Started 1 thread: {list}.") } else { format!("Started {n} threads: {list}.") };
    let pace =
        if limit == 1 { "you work on one at a time".to_string() } else { format!("you work on {limit} at once") };
    let now = match (running, waiting) {
        (_, 0) if n == 1 => "It runs now.".to_string(),
        (_, 0) if n == 2 => "Both run now.".to_string(),
        (_, 0) => format!("All {} run now.", number(n)),
        (0, _) if n == 1 => format!("It waits its turn ({pace})."),
        (0, _) if n == 2 => format!("Both wait their turn ({pace})."),
        (0, _) => format!("All {} wait their turn ({pace}).", number(n)),
        (r, w) => {
            let runs = if r == 1 { "runs" } else { "run" };
            let waits = if w == 1 { "waits its turn" } else { "wait their turn" };
            format!("{} {runs} now; {} {waits} ({pace}).", capitalized(&number(r)), number(w))
        }
    };
    let tail = if n == 1 {
        "You'll get its report here when it's done."
    } else {
        "You'll get their reports here when all are done."
    };
    format!("{head} {now} {tail}")
}

/// A small count as a word: "three".
fn number(n: usize) -> String {
    const WORDS: [&str; 9] = ["no", "one", "two", "three", "four", "five", "six", "seven", "eight"];
    WORDS.get(n).map_or_else(|| n.to_string(), |w| (*w).to_string())
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn start_threads_says_what_runs_and_what_waits() {
        let titles = |names: &[&str]| names.iter().map(|s| (*s).to_string()).collect::<Vec<_>>();
        assert_eq!(
            threads_started(&titles(&["Fix CSV export", "Update the docs", "Add a test"]), 2, 2),
            "Started 3 threads: “Fix CSV export”, “Update the docs”, “Add a test”. Two run now; one waits its \
             turn (you work on 2 at once). You'll get their reports here when all are done."
        );
        assert_eq!(
            threads_started(&titles(&["A", "B"]), 2, 3),
            "Started 2 threads: “A”, “B”. Both run now. You'll get their reports here when all are done."
        );
        assert_eq!(
            threads_started(&titles(&["A"]), 1, 3),
            "Started 1 thread: “A”. It runs now. You'll get its report here when it's done."
        );
        assert_eq!(
            threads_started(&titles(&["A", "B", "C"]), 1, 1),
            "Started 3 threads: “A”, “B”, “C”. One runs now; two wait their turn (you work on one at a time). \
             You'll get their reports here when all are done."
        );
    }

    #[test]
    fn branch_names_come_from_titles() {
        assert_eq!(slug("Fix CSV export!"), "fix-csv-export");
        assert_eq!(slug("¿Qué?"), "qu");
        assert_eq!(slug("…"), "thread");
    }

    #[test]
    fn titles_leave_out_the_mentions_they_start_with() {
        assert_eq!(without_leading_mentions("@Rusa fix the export"), "Fix the export");
        assert_eq!(without_leading_mentions("@Rusa, @Dato: look"), "Look");
        assert_eq!(without_leading_mentions("Ask @Rusa"), "Ask @Rusa");
    }
}
