//! A workspace on an Rtveli server, for the desktop app.
//!
//! [`Remote`] implements [`Workspace`], so the window draws a server's workspace exactly as it
//! draws its own [`Core`](rtveli_core::Core). It keeps a copy of the server's [`Snapshot`] and the
//! messages of the channel the window shows. Two threads keep that copy fresh: one listens on the
//! server's events WebSocket, the other fetches the state when told something changed, so a burst
//! of changes costs one fetch, and a channel's messages come as only those that changed.
//!
//! Chat commands ([`Workspace::post`]) go out on a third thread, so the window never waits on the
//! network; a message you send shows at once, until the server's copy replaces it. Commands
//! whose results the window reads straight away (a new agent, say) wait ([`Workspace::execute`]).

mod files;
mod http;
mod link;
mod watch;

use rtveli_core::model::{
    Agent, AgentId, Author, Channel, ChannelId, Message, MessageBody, MessageId, ModelOption, PermissionRequest,
    Person, PersonId, ProviderKind, Run, Timestamp, Workflow, WorkflowId,
};
use rtveli_core::{
    ChannelMessages, ChannelState, Command, CoreError, EarlierMessages, Outcome, Place, Posted, Preview, Seen,
    SessionState, Snapshot, Status, Ticket, TimeZone, Usage, Wake, WorkflowState, Workspace,
};

use crate::files::Files;
use crate::http::Http;
pub use crate::link::Link;
use crate::watch::{News, Watch, messages_path, thread_path};

/// How many of the shown channel's messages are kept, like the server sends.
const KEPT_MESSAGES: usize = 300;

/// Why a server couldn't be used.
#[derive(Debug, thiserror::Error)]
pub enum RemoteError {
    #[error("That isn't an invite link. It looks like https://rtveli.example.com/#token=…")]
    BadLink,
    #[error("Can't reach {server}: {reason}")]
    Unreachable { server: String, reason: String },
    /// The server answered no; the message is its own ("This link no longer works…").
    #[error("{0}")]
    Refused(String),
}

/// A server's workspace, mirrored.
pub struct Remote {
    link: Link,
    /// Who the link signs in.
    me: Person,
    http: Http,
    state: Mirror,
    /// The channel the window shows, its messages as the server sent them, and the revision
    /// they bring us up to.
    shown: Option<ChannelId>,
    held: Vec<Message>,
    seen: Option<Seen>,
    /// Older messages are on the server, before the first held.
    earlier: bool,
    /// How many older messages were loaded in front of the latest. While any are, the held
    /// messages aren't cut to [`KEPT_MESSAGES`], until the channel is fetched whole again.
    loaded_earlier: usize,
    /// Messages sent but not yet back from the server.
    sending: Vec<Sending>,
    /// What the window draws: `held`, then `sending`.
    messages: Vec<Message>,
    watch: Watch,
    next_ticket: u64,
    answers: Vec<(Ticket, Result<Outcome, CoreError>)>,
    /// What this client attached, so a message it sends shows its files at once.
    attached: Vec<rtveli_core::model::Attachment>,
    /// Why the server can't be reached right now.
    problem: Option<String>,
    /// Attachments brought here.
    files: Files,
    /// The thread the window shows, its messages as the server sent them, and the revision they
    /// bring us up to.
    thread_shown: Option<rtveli_core::model::ThreadId>,
    thread_held: Vec<Message>,
    thread_seen: Option<Seen>,
    /// Older messages of the shown thread are on the server, before the first held.
    thread_earlier: bool,
    /// How many of its older messages were loaded: while any are, nothing is cut off the front.
    thread_loaded_earlier: usize,
    /// What the window draws of it: `thread_held`, then what's on its way there.
    thread_view: Vec<Message>,
}

/// A message on its way to the server, shown meanwhile.
struct Sending {
    ticket: Ticket,
    message: Message,
    /// The newest message held when it was sent: the server's copy comes after it.
    after: Option<MessageId>,
    /// The server took it; it goes once the server's copy is held.
    sent: bool,
}

impl Remote {
    /// Sign in to the server with `link` and start following it. Fails if the server can't be
    /// reached or the link doesn't work there.
    pub fn connect(link: Link, wake: Wake) -> Result<Remote, RemoteError> {
        let http = Http::new(link.clone());
        let snapshot: Snapshot = http.get("/api/state")?;
        let me = snapshot.me.clone().ok_or_else(|| {
            RemoteError::Refused("That server didn't say who you are. Is it an Rtveli server?".into())
        })?;
        let files = Files::new(&link, http.clone(), wake.clone());
        let watch = Watch::start(link.clone(), wake);
        tracing::info!(server = %link.server, "connected");
        Ok(Remote {
            link,
            me,
            http,
            state: Mirror::new(snapshot),
            shown: None,
            held: Vec::new(),
            seen: None,
            earlier: false,
            loaded_earlier: 0,
            sending: Vec::new(),
            messages: Vec::new(),
            watch,
            next_ticket: 0,
            answers: Vec::new(),
            attached: Vec::new(),
            problem: None,
            files,
            thread_shown: None,
            thread_held: Vec::new(),
            thread_seen: None,
            thread_earlier: false,
            thread_loaded_earlier: 0,
            thread_view: Vec::new(),
        })
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// Fetch the state, and the shown channel's messages, now.
    fn refresh(&mut self) -> Result<(), RemoteError> {
        let snapshot = self.http.get("/api/state")?;
        let messages = match self.shown {
            Some(channel) => Some(self.http.get(&messages_path(channel, self.seen))?),
            None => None,
        };
        let thread = match self.thread_shown {
            Some(thread) => self.http.get_found(&thread_path(thread, self.thread_seen))?,
            None => None,
        };
        if thread.is_none() && self.thread_shown.is_some() {
            // Deleted on the server.
            self.show_thread(None);
        }
        self.apply(snapshot, messages, thread);
        Ok(())
    }

    /// Take in fetched state; `true` when it differs from what the window drew.
    fn apply(
        &mut self,
        snapshot: Snapshot,
        messages: Option<ChannelMessages>,
        thread: Option<ChannelMessages>,
    ) -> bool {
        let mut changed = self.problem.take().is_some();
        if let Some(me) = &snapshot.me {
            self.me = me.clone();
        }
        if snapshot != self.state.snapshot {
            self.state = Mirror::new(snapshot);
            changed = true;
        }
        if let Some(messages) = messages {
            changed |= self.take_messages(messages);
        }
        if let Some(thread) = thread {
            changed |= self.take_thread_messages(thread);
        }
        changed
    }

    /// Merge the shown thread's messages by id, as the shown channel's are; `true` when that
    /// changed what the window draws.
    fn take_thread_messages(&mut self, messages: ChannelMessages) -> bool {
        if messages.thread.is_none() || messages.thread != self.thread_shown {
            return false;
        }
        let ours = self.thread_seen.is_some_and(|seen| seen.epoch == messages.epoch);
        if !messages.complete && !ours {
            return false;
        }
        let rev = match self.thread_seen {
            Some(seen) if ours && !messages.complete => seen.rev.max(messages.rev),
            _ => messages.rev,
        };
        self.thread_seen = Some(Seen { epoch: messages.epoch, rev });
        self.watch.show_thread(self.thread_shown.map(|t| (t, self.thread_seen)));
        if messages.complete {
            // A whole set replaces what's held, unless older pages were loaded in front of it:
            // then it merges, so they stay.
            if self.thread_loaded_earlier == 0 {
                self.thread_earlier = messages.earlier;
                self.thread_held.clear();
            }
        } else if messages.messages.is_empty() {
            return false;
        }
        let keep = if self.thread_loaded_earlier > 0 { usize::MAX } else { KEPT_MESSAGES };
        ChannelMessages { complete: false, ..messages }.merge_into(&mut self.thread_held, keep);
        self.redraw_messages()
    }

    /// Merge the shown channel's messages; `true` when that changed what the window draws.
    fn take_messages(&mut self, messages: ChannelMessages) -> bool {
        if Some(messages.channel) != self.shown {
            return false;
        }
        // Changes are against what we held; after a switch or a server restart, only a full set will do.
        let ours = self.seen.is_some_and(|seen| seen.epoch == messages.epoch);
        if !messages.complete && !ours {
            return false;
        }
        let rev = match self.seen {
            Some(seen) if ours && !messages.complete => seen.rev.max(messages.rev),
            _ => messages.rev,
        };
        self.seen = Some(Seen { epoch: messages.epoch, rev });
        self.watch.show(self.shown.map(|c| (c, self.seen)));
        if messages.complete {
            self.earlier = messages.earlier;
            self.loaded_earlier = 0;
        }
        if !messages.complete && messages.messages.is_empty() {
            return false;
        }
        // Once older pages are loaded, nothing drops off the front: you went back to read them.
        let keep = if self.loaded_earlier > 0 { usize::MAX } else { KEPT_MESSAGES };
        messages.merge_into(&mut self.held, keep);
        self.redraw_messages()
    }

    /// Rebuild what the window draws: held messages, then those still on their way. Sent ones
    /// go once the server's copy is held. `true` when that changed anything.
    fn redraw_messages(&mut self) -> bool {
        let (held, thread_held, me) = (&self.held, &self.thread_held, self.me.id);
        self.sending.retain(|s| {
            // A thread's message is matched against the thread's copy, the chat's against its own.
            let copies = if s.message.thread.is_some() { thread_held } else { held };
            !s.sent
                || !copies.iter().any(|m| {
                    Some(m.id) > s.after
                        && m.thread == s.message.thread
                        && matches!(&m.author, Author::Person(p) if p.id == me)
                        && m.body == s.message.body
                })
        });
        let shown = self.shown;
        let messages: Vec<Message> = self
            .held
            .iter()
            .cloned()
            .chain(
                self.sending
                    .iter()
                    .filter(|s| Some(s.message.channel) == shown && s.message.thread.is_none())
                    .map(|s| s.message.clone()),
            )
            .collect();
        let thread = self.thread_shown;
        let view: Vec<Message> = self
            .thread_held
            .iter()
            .cloned()
            .chain(
                self.sending
                    .iter()
                    .filter(|s| s.message.thread.is_some() && s.message.thread == thread)
                    .map(|s| s.message.clone()),
            )
            .collect();
        let changed = messages != self.messages || view != self.thread_view;
        self.messages = messages;
        self.thread_view = view;
        changed
    }

    /// A page of the shown channel's older messages in front of those held, reaching back to
    /// `to` if given; how many came.
    fn load_page(&mut self, channel: ChannelId, to: Option<MessageId>) -> Result<usize, CoreError> {
        if Some(channel) != self.shown || !self.earlier {
            return Ok(0);
        }
        let Some(first) = self.held.first().map(|m| m.id) else { return Ok(0) };
        let mut path = format!("/api/channels/{}/earlier?before={}", channel.0, first.0);
        if let Some(to) = to {
            path.push_str(&format!("&to={}", to.0));
        }
        let page: EarlierMessages = self.http.get(&path).map_err(|e| CoreError::Remote(e.to_string()))?;
        let n = page.messages.len();
        self.earlier = page.more;
        self.loaded_earlier += n;
        self.held.splice(0..0, page.messages);
        self.redraw_messages();
        Ok(n)
    }

    fn session(&self, agent: AgentId, channel: ChannelId) -> Option<&SessionState> {
        self.state.channel(channel)?.sessions.iter().find(|s| s.agent == agent)
    }
}

impl Workspace for Remote {
    fn agents(&self) -> &[Agent] {
        &self.state.agents
    }

    fn channels(&self) -> &[Channel] {
        &self.state.channels
    }

    fn workflows(&self) -> &[Workflow] {
        &self.state.workflows
    }

    fn messages(&self, channel: ChannelId) -> &[Message] {
        if Some(channel) == self.shown { &self.messages } else { &[] }
    }

    fn has_earlier(&self, channel: ChannelId) -> bool {
        Some(channel) == self.shown && self.earlier
    }

    fn load_earlier(&mut self, channel: ChannelId) -> Result<usize, CoreError> {
        self.load_page(channel, None)
    }

    /// One request, however far back the message is.
    fn load_earlier_to(&mut self, channel: ChannelId, to: MessageId) -> Result<usize, CoreError> {
        if self.held.first().is_some_and(|m| m.id <= to) {
            return Ok(0);
        }
        self.load_page(channel, Some(to))
    }

    fn preview(&self, channel: ChannelId) -> Option<Preview> {
        self.state.channel(channel)?.preview.clone()
    }

    fn is_streaming(&self, channel: ChannelId, message: MessageId) -> bool {
        self.state.channel(channel).is_some_and(|c| c.streaming.contains(&message))
    }

    fn is_streaming_from(&self, channel: ChannelId, agent: AgentId) -> bool {
        self.session(agent, channel).is_some_and(|s| s.streaming)
    }

    fn status(&self, agent: AgentId, channel: ChannelId) -> Status {
        self.session(agent, channel).map_or(Status::Idle, |s| s.status)
    }

    fn agent_status(&self, agent: AgentId) -> Status {
        self.state.snapshot.agents.iter().find(|a| a.agent.id == agent).map_or(Status::Idle, |a| a.status)
    }

    fn queued(&self, agent: AgentId, channel: ChannelId) -> usize {
        self.session(agent, channel).map_or(0, |s| s.queued)
    }

    fn waiting(&self, agent: AgentId, channel: ChannelId) -> Vec<rtveli_core::Waiting> {
        self.session(agent, channel).map(|s| s.waiting.clone()).unwrap_or_default()
    }

    fn is_paused(&self, agent: AgentId) -> bool {
        self.state.snapshot.agents.iter().any(|a| a.agent.id == agent && a.paused)
    }

    fn permissions(&self, channel: ChannelId) -> Vec<(AgentId, &PermissionRequest)> {
        self.state
            .channel(channel)
            .map(|c| c.permissions.iter().map(|p| (p.agent, &p.request)).collect())
            .unwrap_or_default()
    }

    fn usage(&self, agent: AgentId, channel: ChannelId) -> Option<Usage> {
        self.session(agent, channel).and_then(|s| s.usage)
    }

    fn compacting(&self, agent: AgentId, channel: ChannelId) -> bool {
        self.session(agent, channel).is_some_and(|s| s.compacting)
    }

    fn compacted(&self, agent: AgentId, channel: ChannelId) -> Option<rtveli_core::Compaction> {
        self.session(agent, channel).and_then(|s| s.compacted.clone())
    }

    fn compact_off(&self, agent: AgentId) -> Option<String> {
        self.state.snapshot.agents.iter().find(|a| a.agent.id == agent).and_then(|a| a.compact_off.clone())
    }

    fn any_busy(&self) -> bool {
        self.state.snapshot.busy
    }

    fn on_fallback(&self, agent: AgentId) -> bool {
        self.state.snapshot.agents.iter().any(|a| a.agent.id == agent && a.on_fallback)
    }

    fn models(&self, kind: ProviderKind) -> &[ModelOption] {
        self.state.snapshot.models.iter().find(|m| m.kind == kind).map_or(&[], |m| m.models.as_slice())
    }

    fn plan_usage(&self, kind: ProviderKind) -> &[rtveli_core::model::UsageWindow] {
        self.plan_usage_of(kind, self.account_in_use(kind))
    }

    fn plan_usage_of(
        &self,
        kind: ProviderKind,
        account: Option<rtveli_core::model::AccountId>,
    ) -> &[rtveli_core::model::UsageWindow] {
        let usage = &self.state.snapshot.plan_usage;
        usage.iter().find(|u| u.kind == kind && u.account == account).map_or(&[], |u| u.windows.as_slice())
    }

    fn accounts(&self) -> Vec<rtveli_core::model::Account> {
        self.state.snapshot.accounts.iter().map(|a| a.account.clone()).collect()
    }

    fn account_limit(
        &self,
        kind: ProviderKind,
        account: Option<rtveli_core::model::AccountId>,
    ) -> Option<rtveli_core::model::Timestamp> {
        let snapshot = &self.state.snapshot;
        let until = match account {
            Some(id) => snapshot.accounts.iter().find(|a| a.account.id == id).and_then(|a| a.limited_until),
            None => snapshot.own_sign_ins.iter().find(|o| o.kind == kind).and_then(|o| o.limited_until),
        };
        until.filter(|&at| at > rtveli_core::model::Timestamp::now())
    }

    fn account_in_use(&self, kind: ProviderKind) -> Option<rtveli_core::model::AccountId> {
        let snapshot = &self.state.snapshot;
        snapshot.accounts.iter().find(|a| a.account.kind == kind && a.in_use).map(|a| a.account.id)
    }

    fn loading_models(&self, kind: ProviderKind) -> bool {
        self.state.snapshot.loading_models.contains(&kind)
    }

    fn provider_check(&self, kind: ProviderKind) -> Option<&rtveli_core::model::ProviderCheck> {
        self.state.snapshot.checks.iter().find(|c| c.provider == kind)
    }

    fn checking_provider(&self, kind: ProviderKind) -> bool {
        self.state.snapshot.checking.contains(&kind)
    }

    fn browse_state(&self) -> Option<&rtveli_core::model::BrowseState> {
        self.state.snapshot.browse.as_ref()
    }

    fn changes(&mut self, agent: AgentId) -> Result<Vec<rtveli_core::model::FileEdit>, CoreError> {
        self.http.get(&format!("/api/agents/{}/changes", agent.0)).map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn attach(&mut self, name: &str, bytes: &[u8]) -> Result<rtveli_core::model::Attachment, CoreError> {
        let attachment: rtveli_core::model::Attachment = self
            .http
            .post_bytes("/api/attachments", "name", name, bytes)
            .map_err(|e| CoreError::Remote(e.to_string()))?;
        self.attached.push(attachment.clone());
        Ok(attachment)
    }

    fn attachment_local(&self, attachment: &rtveli_core::model::Attachment) -> Option<std::path::PathBuf> {
        self.files.local(attachment)
    }

    fn fetch_attachment(&self, attachment: &rtveli_core::model::Attachment) {
        self.files.fetch(attachment);
    }

    fn attachment_file(
        &mut self,
        attachment: &rtveli_core::model::Attachment,
    ) -> Result<std::path::PathBuf, CoreError> {
        self.files.get(attachment).map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn files(&mut self, channel: ChannelId) -> Result<Vec<String>, CoreError> {
        self.http.get(&format!("/api/channels/{}/files", channel.0)).map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn search(&mut self, query: &str) -> Result<Vec<rtveli_core::model::SearchHit>, CoreError> {
        self.http.get_with("/api/search", "q", query).map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn usage_report(
        &mut self,
        range: rtveli_core::model::UsageRange,
    ) -> Result<rtveli_core::model::UsageReport, CoreError> {
        self.http
            .get_with("/api/usage", "days", &range.days().to_string())
            .map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn export_chat(&mut self, channel: ChannelId) -> Result<String, CoreError> {
        // A chat's Markdown: a long one is a few megabytes at most.
        let bytes = self
            .http
            .get_bytes(&format!("/api/channels/{}/export", channel.0), 64 * 1024 * 1024)
            .map_err(|e| CoreError::Remote(e.to_string()))?;
        Ok(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn activity(&mut self) -> Result<Vec<rtveli_core::model::Activity>, CoreError> {
        self.http.get("/api/activity").map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn workflow_runs(
        &mut self,
        workflow: rtveli_core::model::WorkflowId,
    ) -> Result<Vec<rtveli_core::model::Run>, CoreError> {
        self.http.get(&format!("/api/workflows/{}/runs", workflow.0)).map_err(|e| CoreError::Remote(e.to_string()))
    }

    fn budget_hold(&self, agent: AgentId) -> Option<&str> {
        self.state.snapshot.agents.iter().find(|a| a.agent.id == agent)?.held.as_deref()
    }

    fn needs(&self) -> Vec<rtveli_core::Need> {
        self.state.snapshot.needs.clone()
    }

    fn side_questions(&self) -> Vec<rtveli_core::SideQuestion> {
        self.state.snapshot.side_questions.clone()
    }

    fn pinned(&self) -> &[ChannelId] {
        &self.state.snapshot.pinned
    }

    fn page_sites(&self, channel: ChannelId) -> Vec<(AgentId, String)> {
        let asked = |n: &rtveli_core::Need| match n {
            rtveli_core::Need::PageSite { channel: c, agent, site } if *c == channel => Some((*agent, site.clone())),
            _ => None,
        };
        self.state.snapshot.needs.iter().filter_map(asked).collect()
    }

    fn team(&self) -> &[Person] {
        &self.state.snapshot.people
    }

    fn server_url(&self) -> Option<&str> {
        Some(&self.link.server)
    }

    fn invite_member(&mut self, name: &str) -> Result<(Person, String), CoreError> {
        #[derive(serde::Deserialize)]
        struct Invited {
            person: Person,
            token: String,
        }
        let invited: Invited = self
            .http
            .post_json("/api/people", &serde_json::json!({ "name": name }))
            .map_err(|e| CoreError::Remote(e.to_string()))?;
        let link = Link { server: self.link.server.clone(), token: invited.token };
        // The list shows them at once, rather than when the watcher next fetches.
        if let Err(e) = self.refresh() {
            self.problem = Some(e.to_string());
        }
        Ok((invited.person, link.to_string()))
    }

    fn remove_member(&mut self, person: PersonId) -> Result<(), CoreError> {
        self.http
            .delete::<serde::de::IgnoredAny>(&format!("/api/people/{}", person.0))
            .map_err(|e| CoreError::Remote(e.to_string()))?;
        if let Err(e) = self.refresh() {
            self.problem = Some(e.to_string());
        }
        Ok(())
    }

    fn unread(&self, channel: ChannelId) -> usize {
        self.state.snapshot.channels.iter().find(|c| c.channel.id == channel).map_or(0, |c| c.unread)
    }

    fn hooks(&self) -> &[rtveli_core::model::Hook] {
        &self.state.snapshot.hooks
    }

    fn secrets(&self) -> Vec<rtveli_core::model::Secret> {
        self.state.snapshot.secrets.clone()
    }

    fn app_secrets(&self) -> Vec<rtveli_core::model::AppSecrets> {
        self.state.snapshot.app_secrets.clone()
    }

    fn secrets_gone(&self) -> Vec<rtveli_core::model::GoneSecret> {
        self.state.snapshot.secrets_gone.clone()
    }

    fn tasks(&self) -> &[rtveli_core::model::Task] {
        &self.state.snapshot.tasks
    }

    fn skills(&self) -> &[rtveli_core::model::Skill] {
        &self.state.snapshot.skills
    }

    fn memories(&self) -> &[rtveli_core::model::Memory] {
        &self.state.snapshot.memories
    }

    fn rules(&self) -> &[rtveli_core::model::PermissionRule] {
        &self.state.snapshot.rules
    }

    fn branch_of(&self, agent: AgentId) -> Option<rtveli_core::BranchState> {
        self.state.snapshot.agents.iter().find(|a| a.agent.id == agent)?.branch.clone()
    }

    fn active_run(&self, workflow: WorkflowId) -> Option<&Run> {
        self.state.workflow(workflow)?.run.as_ref()
    }

    fn last_run(&self, workflow: WorkflowId) -> Option<&Run> {
        self.state.workflow(workflow)?.last_run.as_ref()
    }

    fn next_run_at(&self, workflow: WorkflowId) -> Option<Timestamp> {
        self.state.workflow(workflow)?.next_run_at
    }

    fn deliveries(&self, workflow: WorkflowId) -> &[rtveli_core::model::Delivery] {
        self.state.workflow(workflow).map_or(&[], |w| w.deliveries.as_slice())
    }

    fn github_watch(&self, workflow: WorkflowId) -> Option<&rtveli_core::model::GitHubWatch> {
        self.state.workflow(workflow)?.github.as_ref()
    }

    /// In this computer's time zone.
    fn local_time(&self, at: Timestamp) -> String {
        rtveli_core::time_in(at, &TimeZone::system())
    }

    fn execute(&mut self, command: Command) -> Result<Outcome, CoreError> {
        let outcome = self.http.command(&command).map_err(|e| CoreError::Remote(e.to_string()))?;
        // Answer reads with the command's effect at once (a new agent's channel, say), rather than
        // when the watcher next fetches.
        if let Err(e) = self.refresh() {
            self.problem = Some(e.to_string());
        }
        Ok(outcome)
    }

    /// Chat commands go out at once without waiting; a message shows straight away.
    fn post(&mut self, command: Command) -> Posted {
        self.next_ticket += 1;
        let ticket = Ticket(self.next_ticket);
        let shown_here = |channel: &ChannelId, thread: &Option<rtveli_core::model::ThreadId>| match thread {
            Some(_) => *thread == self.thread_shown,
            None => Some(*channel) == self.shown,
        };
        if let Command::Send { channel, text, attachments, reply_to, thread, .. } = &command
            && shown_here(channel, thread)
        {
            let held = if thread.is_some() { &self.thread_held } else { &self.held };
            // Ids from the top down: never the server's, and after everything it sent.
            let id = MessageId(i64::MAX - i64::try_from(self.next_ticket).unwrap_or(0));
            let message = Message {
                id,
                channel: *channel,
                author: Author::Person(self.me.as_ref()),
                at: Timestamp::now(),
                body: MessageBody::User {
                    text: text.trim().to_string(),
                    attachments: self.attached.iter().filter(|a| attachments.contains(&a.id)).cloned().collect(),
                    // Shown with its quote at once, from what's held; the server keeps its own.
                    reply_to: reply_to
                        .and_then(|id| held.iter().find(|m| m.id == id))
                        .map(rtveli_core::model::Reply::to),
                    edited: None,
                    steered: Vec::new(),
                },
                spent: None,
                model: None,
                thread: *thread,
            };
            let after = held.last().map(|m| m.id);
            self.sending.push(Sending { ticket, message, after, sent: false });
            self.redraw_messages();
        }
        match self.watch.post(ticket, command) {
            Ok(()) => Posted::Pending(ticket),
            Err(e) => {
                self.sending.retain(|s| s.ticket != ticket);
                self.redraw_messages();
                Posted::Answered(Err(CoreError::Remote(e.to_string())))
            }
        }
    }

    fn answers(&mut self) -> Vec<(Ticket, Result<Outcome, CoreError>)> {
        std::mem::take(&mut self.answers)
    }

    fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Some(news) = self.watch.next() {
            changed |= match news {
                News::Fresh { snapshot, messages, thread } => self.apply(*snapshot, messages, thread),
                News::Problem(problem) => self.problem.replace(problem.clone()).as_ref() != Some(&problem),
                // The window sees `thread()` answer `None` and closes the thread.
                News::ThreadGone(thread) if Some(thread) == self.thread_shown => {
                    self.show_thread(None);
                    true
                }
                News::ThreadGone(_) => false,
                News::Answer(ticket, answer) => {
                    match &answer {
                        Ok(_) => self.sending.iter_mut().filter(|s| s.ticket == ticket).for_each(|s| s.sent = true),
                        Err(_) => self.sending.retain(|s| s.ticket != ticket),
                    }
                    self.answers.push((ticket, answer.map_err(|e| CoreError::Remote(e.to_string()))));
                    self.redraw_messages();
                    true
                }
            };
        }
        changed
    }

    fn set_wake(&mut self, wake: Wake) {
        self.files.set_wake(wake.clone());
        self.watch.set_wake(wake);
    }

    fn threads(&self, channel: ChannelId) -> Vec<rtveli_core::ThreadInfo> {
        self.state.snapshot.threads.iter().filter(|t| t.thread.channel == channel).cloned().collect()
    }

    fn thread(&self, thread: rtveli_core::model::ThreadId) -> Option<rtveli_core::ThreadInfo> {
        self.state.snapshot.threads.iter().find(|t| t.thread.id == thread).cloned()
    }

    fn thread_messages(&self, thread: rtveli_core::model::ThreadId) -> &[Message] {
        if Some(thread) == self.thread_shown { &self.thread_view } else { &[] }
    }

    fn thread_has_earlier(&self, thread: rtveli_core::model::ThreadId) -> bool {
        Some(thread) == self.thread_shown && self.thread_earlier
    }

    fn load_earlier_in_thread(&mut self, thread: rtveli_core::model::ThreadId) -> Result<usize, CoreError> {
        if Some(thread) != self.thread_shown || !self.thread_earlier {
            return Ok(0);
        }
        let Some(first) = self.thread_held.first().map(|m| m.id) else { return Ok(0) };
        let path = format!("/api/threads/{}/earlier?before={}", thread.0, first.0);
        let page: EarlierMessages = self.http.get(&path).map_err(|e| CoreError::Remote(e.to_string()))?;
        let n = page.messages.len();
        self.thread_earlier = page.more;
        self.thread_loaded_earlier += n;
        self.thread_held.splice(0..0, page.messages);
        self.redraw_messages();
        Ok(n)
    }

    fn show_thread(&mut self, thread: Option<rtveli_core::model::ThreadId>) {
        if thread == self.thread_shown {
            return;
        }
        self.thread_shown = thread;
        self.thread_held.clear();
        self.thread_seen = None;
        self.thread_earlier = false;
        self.thread_loaded_earlier = 0;
        self.redraw_messages();
        // Its messages come from the fetcher, off the window's thread, with a wake.
        self.watch.show_thread(thread.map(|t| (t, None)));
        self.watch.refresh();
    }

    fn thread_limit(&self, agent: AgentId) -> (u8, bool) {
        self.state
            .snapshot
            .agents
            .iter()
            .find(|a| a.agent.id == agent)
            .map_or((1, true), |a| (a.thread_limit, a.threads_share_folder))
    }

    fn show(&mut self, channel: Option<ChannelId>) {
        if channel == self.shown {
            return;
        }
        self.shown = channel;
        self.held.clear();
        self.seen = None;
        self.earlier = false;
        self.loaded_earlier = 0;
        self.watch.show(channel.map(|c| (c, None)));
        if let Some(channel) = channel {
            match self.http.get::<ChannelMessages>(&messages_path(channel, None)) {
                Ok(messages) => {
                    self.take_messages(messages);
                }
                Err(e) => self.problem = Some(e.to_string()),
            }
        }
        self.redraw_messages();
    }

    fn agents_folder(&self) -> std::path::PathBuf {
        self.state.snapshot.agents_folder.clone()
    }

    fn place(&self) -> Place {
        Place::Server { address: self.link.host().to_string(), me: self.me.clone(), problem: self.problem.clone() }
    }
}

/// The snapshot, with the model's types pulled out so reads can lend them.
struct Mirror {
    snapshot: Snapshot,
    agents: Vec<Agent>,
    channels: Vec<Channel>,
    workflows: Vec<Workflow>,
}

impl Mirror {
    fn new(snapshot: Snapshot) -> Mirror {
        Mirror {
            agents: snapshot.agents.iter().map(|a| a.agent.clone()).collect(),
            channels: snapshot.channels.iter().map(|c| c.channel.clone()).collect(),
            workflows: snapshot.workflows.iter().map(|w| w.workflow.clone()).collect(),
            snapshot,
        }
    }

    fn channel(&self, id: ChannelId) -> Option<&ChannelState> {
        self.snapshot.channels.iter().find(|c| c.channel.id == id)
    }

    fn workflow(&self, id: WorkflowId) -> Option<&WorkflowState> {
        self.snapshot.workflows.iter().find(|w| w.workflow.id == id)
    }
}
