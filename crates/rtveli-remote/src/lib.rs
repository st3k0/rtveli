//! A workspace on an Rtveli server, for the desktop app.
//!
//! [`Remote`] implements [`Workspace`], so the window draws a server's workspace exactly as it
//! draws its own [`Core`](rtveli_core::Core). It keeps a copy of the server's [`Snapshot`] and the
//! messages of the channel the window shows. Two threads keep that copy fresh: one listens on the
//! server's events WebSocket, the other fetches the state when told something changed, so a burst
//! of changes costs one fetch. Commands go to the server and wait for its answer.

mod http;
mod link;
mod watch;

use rtveli_core::model::{
    Agent, AgentId, Channel, ChannelId, Message, MessageId, ModelOption, PermissionRequest, Person, ProviderKind, Run,
    Timestamp, Workflow, WorkflowId,
};
use rtveli_core::{
    ChannelMessages, ChannelState, Command, CoreError, Outcome, Place, SessionState, Snapshot, Status, TimeZone, Usage,
    Wake, WorkflowState, Workspace,
};

use crate::http::Http;
pub use crate::link::Link;
use crate::watch::{News, Watch};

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
    /// The channel the window shows, and its messages.
    shown: Option<ChannelId>,
    messages: Vec<Message>,
    watch: Watch,
    /// Why the server can't be reached right now.
    problem: Option<String>,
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
        let watch = Watch::start(link.clone(), wake);
        tracing::info!(server = %link.server, "connected");
        Ok(Remote {
            link,
            me,
            http,
            state: Mirror::new(snapshot),
            shown: None,
            messages: Vec::new(),
            watch,
            problem: None,
        })
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// Fetch the state, and the shown channel's messages, now.
    fn refresh(&mut self) -> Result<(), RemoteError> {
        let snapshot = self.http.get("/api/state")?;
        let messages = match self.shown {
            Some(channel) => Some(self.http.get(&format!("/api/channels/{}", channel.0))?),
            None => None,
        };
        self.apply(snapshot, messages);
        Ok(())
    }

    /// Take in fetched state; `true` when it differs from what the window drew.
    fn apply(&mut self, snapshot: Snapshot, messages: Option<ChannelMessages>) -> bool {
        let mut changed = self.problem.take().is_some();
        if let Some(me) = &snapshot.me {
            self.me = me.clone();
        }
        if snapshot != self.state.snapshot {
            self.state = Mirror::new(snapshot);
            changed = true;
        }
        if let Some(messages) = messages.filter(|m| Some(m.channel) == self.shown)
            && messages.messages != self.messages
        {
            self.messages = messages.messages;
            changed = true;
        }
        changed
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

    fn permissions(&self, channel: ChannelId) -> Vec<(AgentId, &PermissionRequest)> {
        self.state
            .channel(channel)
            .map(|c| c.permissions.iter().map(|p| (p.agent, &p.request)).collect())
            .unwrap_or_default()
    }

    fn usage(&self, agent: AgentId, channel: ChannelId) -> Option<Usage> {
        self.session(agent, channel).and_then(|s| s.usage)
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

    fn active_run(&self, workflow: WorkflowId) -> Option<&Run> {
        self.state.workflow(workflow)?.run.as_ref()
    }

    fn last_run(&self, workflow: WorkflowId) -> Option<&Run> {
        self.state.workflow(workflow)?.last_run.as_ref()
    }

    fn next_run_at(&self, workflow: WorkflowId) -> Option<Timestamp> {
        self.state.workflow(workflow)?.next_run_at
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

    fn poll(&mut self) -> bool {
        let mut changed = false;
        while let Some(news) = self.watch.next() {
            changed |= match news {
                News::Fresh { snapshot, messages } => self.apply(snapshot, messages),
                News::Problem(problem) => self.problem.replace(problem.clone()).as_ref() != Some(&problem),
            };
        }
        changed
    }

    fn set_wake(&mut self, wake: Wake) {
        self.watch.set_wake(wake);
    }

    fn show(&mut self, channel: Option<ChannelId>) {
        if channel == self.shown {
            return;
        }
        self.shown = channel;
        self.messages.clear();
        self.watch.show(channel);
        let Some(channel) = channel else { return };
        match self.http.get::<ChannelMessages>(&format!("/api/channels/{}", channel.0)) {
            Ok(messages) => self.messages = messages.messages,
            Err(e) => self.problem = Some(e.to_string()),
        }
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
