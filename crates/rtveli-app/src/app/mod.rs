//! The window's state and the actions its controls trigger. Everything that changes agents,
//! channels or history goes through [`Workspace::execute`], on this computer's core or a
//! server's; this module only holds what the window itself needs (selection, form fields, the
//! composer, a message to show).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use rtveli_core::model::{
    Agent, AgentId, AgentSpec, Channel, ChannelId, ChannelKind, ChannelSpec, MessageId, Provider, ProviderKind,
};
use rtveli_core::{Command, Outcome, Place, Posted, Ticket, Wake, Workspace, paths};
use rune::TextEdit;

use crate::ui::diff::DiffLines;

mod places;
mod workflow;

pub use places::{MCP_FLAG, Places};
pub use workflow::{StepKind, WorkflowEditor};

/// What the main pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Chat,
    AgentEditor,
    ChannelEditor,
    WorkflowEditor,
    /// Connecting to a server.
    Connect,
}

pub struct App {
    /// The workspace shown: this computer's, or a server's.
    pub core: Box<dyn Workspace>,
    /// Where workspaces come from; `None` in previews and tests that don't connect.
    pub places: Option<Places>,
    /// What wakes the window; workspaces opened later get it too.
    wake: Wake,
    pub connect: ConnectForm,
    /// The open channel (a group channel, or an agent's direct channel).
    pub selected: Option<ChannelId>,
    pub pane: Pane,
    pub agent_editor: AgentEditor,
    pub channel_editor: ChannelEditor,
    pub workflow_editor: WorkflowEditor,
    pub composer: TextEdit,
    /// The sidebar's search: it lists only what matches.
    pub search: TextEdit,
    /// Step groups (by their first message) the person opened or closed, against the default.
    pub toggled: HashSet<MessageId>,
    /// The last command error, shown until dismissed or replaced.
    pub error: Option<String>,
    /// A hint about the last message ("nobody was mentioned"), shown until the next one.
    pub hint: Option<String>,
    /// Diffs are computed once per edit, not every frame.
    pub diffs: RefCell<HashMap<DiffKey, Rc<DiffLines>>>,
    /// Posted commands waiting for their answer, and what to do with it.
    pending: HashMap<Ticket, Followup>,
}

/// What a posted command's answer means for the window.
enum Followup {
    /// A message: if it fails, its text comes back to the composer.
    Send { channel: ChannelId, text: String },
    /// Anything else: only a failure shows.
    Chat,
}

/// One file edit inside one tool call message. The text lengths catch an edit that changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct DiffKey {
    pub message: MessageId,
    pub edit: usize,
    pub old_len: usize,
    pub new_len: usize,
}

impl App {
    pub fn new(core: impl Workspace + 'static) -> App {
        App::with(Box::new(core), None)
    }

    pub fn with(core: Box<dyn Workspace>, places: Option<Places>) -> App {
        let mut app = App {
            core,
            places,
            wake: Arc::new(|| {}),
            connect: ConnectForm::default(),
            selected: None,
            pane: Pane::Chat,
            agent_editor: AgentEditor::default(),
            channel_editor: ChannelEditor::default(),
            workflow_editor: WorkflowEditor::default(),
            composer: focused(""),
            search: TextEdit::default(),
            toggled: HashSet::new(),
            error: None,
            hint: None,
            diffs: RefCell::default(),
            pending: HashMap::new(),
        };
        app.start();
        app
    }

    /// Open the workspace's first channel, or the agent form when it has none.
    fn start(&mut self) {
        self.diffs.borrow_mut().clear();
        self.select(self.core.channels().first().map(|c| c.id));
        self.pane = Pane::Chat;
        if self.core.agents().is_empty() && self.core.place().can_manage() {
            self.new_agent();
        }
    }

    /// Show `channel`, and tell the workspace (a server's fetches its messages).
    fn select(&mut self, channel: Option<ChannelId>) {
        self.selected = channel;
        self.core.show(channel);
    }

    pub fn set_wake(&mut self, wake: Wake) {
        self.core.set_wake(wake.clone());
        self.wake = wake;
    }

    /// Take in the workspace's news and posted commands' answers. A channel someone else
    /// deleted closes.
    pub fn poll(&mut self) -> bool {
        let mut changed = self.core.poll();
        for (ticket, answer) in self.core.answers() {
            if let Some(followup) = self.pending.remove(&ticket) {
                self.answered(followup, answer);
                changed = true;
            }
        }
        if changed && self.selected.is_some() && self.selected_channel().is_none() {
            self.select(self.core.channels().first().map(|c| c.id));
        }
        changed
    }

    /// Send a chat command without waiting for it (on a server, it takes a moment).
    fn post(&mut self, command: Command, followup: Followup) {
        match self.core.post(command) {
            Posted::Answered(answer) => self.answered(followup, answer),
            Posted::Pending(ticket) => {
                self.pending.insert(ticket, followup);
            }
        }
    }

    fn answered(&mut self, followup: Followup, answer: Result<Outcome, rtveli_core::CoreError>) {
        match (followup, answer) {
            (Followup::Send { channel, text }, Err(e)) => {
                if self.selected == Some(channel) && self.composer.text.trim().is_empty() {
                    self.composer = focused(&text);
                }
                self.error = Some(e.to_string());
            }
            (Followup::Chat, Err(e)) => self.error = Some(e.to_string()),
            (Followup::Send { channel, .. }, Ok(Outcome::Sent { to })) => {
                let group = self.core.channel(channel).is_some_and(|c| c.kind == ChannelKind::Group);
                if to.is_empty() && group && self.selected == Some(channel) {
                    self.hint =
                        Some("No agent was mentioned, so nobody will answer. Type @ and a name, or @all.".into());
                }
            }
            (_, Ok(_)) => {}
        }
    }

    pub fn selected_channel(&self) -> Option<&Channel> {
        self.selected.and_then(|id| self.core.channel(id))
    }

    pub fn open_channel(&mut self, id: ChannelId) {
        if self.selected != Some(id) {
            self.composer = focused("");
            self.hint = None;
        }
        self.select(Some(id));
        self.pane = Pane::Chat;
        self.error = None;
    }

    /// Open the agent's direct channel.
    pub fn open_agent(&mut self, agent: AgentId) {
        if let Some(channel) = self.core.direct_channel(agent) {
            self.open_channel(channel);
        }
    }

    /// Open or close a group of an agent's steps.
    pub fn toggle_steps(&mut self, first: MessageId) {
        if !self.toggled.remove(&first) {
            self.toggled.insert(first);
        }
    }

    /// Start a message to an agent: `@Name ` in the composer.
    pub fn mention(&mut self, agent: AgentId) {
        let Some(name) = self.core.agent(agent).map(|a| a.name().to_string()) else { return };
        let text = self.composer.text.trim_end();
        let text = if text.is_empty() { format!("@{name} ") } else { format!("{text} @{name} ") };
        self.composer = focused(&text);
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    // Chat

    pub fn submit(&mut self) {
        let Some(channel) = self.selected else { return };
        let text = self.composer.text.trim().to_string();
        if text.is_empty() {
            return;
        }
        self.composer = focused("");
        self.hint = None;
        self.error = None;
        self.post(Command::Send { channel, text: text.clone() }, Followup::Send { channel, text });
    }

    pub fn answer(&mut self, agent: AgentId, option_id: Option<String>) {
        if let Some(channel) = self.selected {
            self.post(Command::AnswerPermission { channel, agent, option_id }, Followup::Chat);
        }
    }

    pub fn stop(&mut self) {
        if let Some(channel) = self.selected {
            self.post(Command::Cancel { channel }, Followup::Chat);
        }
    }

    pub fn stop_all(&mut self) {
        self.post(Command::StopAll, Followup::Chat);
    }

    pub fn answer_approval(&mut self, run: rtveli_core::model::RunId, approve: bool) {
        self.post(Command::AnswerApproval { run, approve }, Followup::Chat);
    }

    // Agents

    pub fn new_agent(&mut self) {
        self.agent_editor = AgentEditor::for_new(self.core.agents_folder());
        self.pane = Pane::AgentEditor;
        self.error = None;
    }

    pub fn edit_agent(&mut self, agent: AgentId) {
        let base = self.core.agents_folder();
        if let Some(agent) = self.core.agent(agent) {
            self.agent_editor = AgentEditor::for_agent(agent, base);
            self.pane = Pane::AgentEditor;
            self.error = None;
        }
    }

    /// Back to the open channel, or the first there is.
    pub fn close_editor(&mut self) {
        if self.selected_channel().is_none() {
            self.select(self.core.channels().first().map(|c| c.id));
        }
        if self.selected.is_some() {
            self.pane = Pane::Chat;
        }
        self.agent_editor.error = None;
        self.channel_editor.error = None;
        self.workflow_editor.error = None;
    }

    pub fn save_agent(&mut self) {
        let spec = self.agent_editor.spec(self.core.place() == Place::Here);
        let command = match self.agent_editor.agent {
            Some(agent) => Command::UpdateAgent { agent, spec },
            None => Command::CreateAgent { spec },
        };
        match self.core.execute(command) {
            Ok(Outcome::AgentCreated(id)) => self.open_agent(id),
            Ok(_) => self.close_editor(),
            Err(e) => self.agent_editor.error = Some(e.to_string()),
        }
    }

    pub fn delete_agent(&mut self) {
        let Some(agent) = self.agent_editor.agent else { return };
        if !self.agent_editor.confirm_delete {
            self.agent_editor.confirm_delete = true;
            return;
        }
        if let Err(e) = self.core.execute(Command::DeleteAgent { agent }) {
            self.agent_editor.error = Some(e.to_string());
            return;
        }
        self.after_delete();
    }

    pub fn set_folder(&mut self, folder: PathBuf) {
        self.agent_editor.folder = TextEdit::new(folder.to_string_lossy());
        self.agent_editor.folder_edited = true;
    }

    // Channels

    pub fn new_channel(&mut self) {
        self.channel_editor = ChannelEditor::for_new();
        self.pane = Pane::ChannelEditor;
        self.error = None;
    }

    pub fn edit_channel(&mut self) {
        if let Some(channel) = self.selected_channel().filter(|c| c.kind == ChannelKind::Group) {
            self.channel_editor = ChannelEditor::for_channel(channel);
            self.pane = Pane::ChannelEditor;
            self.error = None;
        }
    }

    pub fn toggle_member(&mut self, agent: AgentId) {
        let members = &mut self.channel_editor.members;
        match members.iter().position(|&m| m == agent) {
            Some(i) => {
                members.remove(i);
            }
            None => members.push(agent),
        }
    }

    pub fn save_channel(&mut self) {
        let spec = self.channel_editor.spec();
        let command = match self.channel_editor.channel {
            Some(channel) => Command::UpdateChannel { channel, spec },
            None => Command::CreateChannel { spec },
        };
        match self.core.execute(command) {
            Ok(Outcome::ChannelCreated(id)) => self.open_channel(id),
            Ok(_) => self.close_editor(),
            Err(e) => self.channel_editor.error = Some(e.to_string()),
        }
    }

    pub fn delete_channel(&mut self) {
        let Some(channel) = self.channel_editor.channel else { return };
        if !self.channel_editor.confirm_delete {
            self.channel_editor.confirm_delete = true;
            return;
        }
        if let Err(e) = self.core.execute(Command::DeleteChannel { channel }) {
            self.channel_editor.error = Some(e.to_string());
            return;
        }
        self.after_delete();
    }

    fn after_delete(&mut self) {
        self.select(self.core.channels().first().map(|c| c.id));
        match self.selected {
            Some(id) => self.open_channel(id),
            None => self.new_agent(),
        }
    }
}

/// The form that connects the window to a server.
#[derive(Default)]
pub struct ConnectForm {
    pub link: TextEdit,
    pub error: Option<String>,
}

impl App {
    pub fn open_connect(&mut self) {
        let saved = self.places.as_ref().and_then(Places::saved_link).map(|l| l.to_string()).unwrap_or_default();
        self.connect = ConnectForm { link: focused(&saved), error: None };
        self.pane = Pane::Connect;
        self.error = None;
    }

    /// Connect to the server in the form's link. This computer's agents stop.
    pub fn connect(&mut self) {
        let Some(places) = self.places.clone() else {
            self.connect.error = Some("Connecting isn't available here.".into());
            return;
        };
        let link = match rtveli_remote::Link::parse(&self.connect.link.text) {
            Ok(link) => link,
            Err(e) => {
                self.connect.error = Some(e.to_string());
                return;
            }
        };
        match places.open_server(link.clone(), self.wake.clone()) {
            Ok(remote) => {
                if let Err(e) = places.save_link(&link) {
                    tracing::warn!("could not remember the server: {e}");
                }
                self.core = remote;
                self.connect = ConnectForm::default();
                self.error = None;
                self.start();
            }
            Err(e) => self.connect.error = Some(e),
        }
    }

    /// Back to this computer's workspace, and forget the server.
    pub fn disconnect(&mut self) {
        let Some(places) = self.places.clone() else { return };
        places.forget_link();
        match places.open_here(self.wake.clone()) {
            Ok((core, problem)) => {
                self.core = Box::new(core);
                self.start();
                self.error = problem;
            }
            Err(e) => self.error = Some(e),
        }
    }
}

/// The agent form's fields.
#[derive(Default)]
pub struct AgentEditor {
    /// The agent being edited; `None` for a new one.
    pub agent: Option<AgentId>,
    pub name: TextEdit,
    pub instructions: TextEdit,
    pub provider: ProviderFields,
    /// Whether the agent has a fallback provider, and which.
    pub has_fallback: bool,
    pub fallback: ProviderFields,
    pub folder: TextEdit,
    /// Until the user types a folder, a new agent's folder follows its name, in this folder.
    pub folder_edited: bool,
    folder_base: PathBuf,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

impl AgentEditor {
    fn for_new(folder_base: PathBuf) -> AgentEditor {
        AgentEditor {
            name: focused(""),
            folder: TextEdit::new(paths::agent_folder_in(&folder_base, "").to_string_lossy()),
            folder_base,
            fallback: ProviderFields { kind: ProviderKind::Codex, ..ProviderFields::default() },
            ..AgentEditor::default()
        }
    }

    fn for_agent(agent: &Agent, folder_base: PathBuf) -> AgentEditor {
        let spec = &agent.spec;
        AgentEditor {
            agent: Some(agent.id),
            name: focused(&spec.name),
            instructions: TextEdit::new(&spec.instructions),
            provider: ProviderFields::of(&spec.provider),
            has_fallback: spec.fallback.is_some(),
            fallback: spec.fallback.as_ref().map_or_else(
                || ProviderFields { kind: ProviderKind::Codex, ..ProviderFields::default() },
                ProviderFields::of,
            ),
            folder: TextEdit::new(spec.folder.to_string_lossy()),
            folder_edited: true,
            folder_base,
            ..AgentEditor::default()
        }
    }

    /// The name changed: a new agent's suggested folder follows it.
    pub fn name_changed(&mut self) {
        if !self.folder_edited {
            self.folder =
                TextEdit::new(paths::agent_folder_in(&self.folder_base, self.name.text.trim()).to_string_lossy());
        }
    }

    /// The agent as typed. `~/` means this computer's home folder only when the agent runs here.
    pub fn spec(&self, here: bool) -> AgentSpec {
        let folder = self.folder.text.trim();
        AgentSpec {
            name: self.name.text.clone(),
            instructions: self.instructions.text.clone(),
            provider: self.provider.provider(),
            folder: PathBuf::from(if here { expand_home(folder) } else { folder.to_string() }),
            fallback: self.has_fallback.then(|| self.fallback.provider()),
            effort: None,
            look: None,
        }
    }
}

/// Which provider fields of the agent form: the main provider or the fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Main,
    Fallback,
}

impl App {
    pub fn provider_fields(&mut self, which: Which) -> &mut ProviderFields {
        match which {
            Which::Main => &mut self.agent_editor.provider,
            Which::Fallback => &mut self.agent_editor.fallback,
        }
    }
}

/// The fields that pick a provider. Only those its kind uses count.
#[derive(Default)]
pub struct ProviderFields {
    pub kind: ProviderKind,
    /// Optional for Claude Code, Codex and Gemini (the provider's default); needed for chat models.
    pub model: TextEdit,
    pub command: TextEdit,
    pub base_url: TextEdit,
    pub api_key_env: TextEdit,
}

impl ProviderFields {
    fn of(provider: &Provider) -> ProviderFields {
        let mut fields = ProviderFields { kind: provider.kind(), ..ProviderFields::default() };
        fields.model = TextEdit::new(provider.model().unwrap_or_default());
        match provider {
            Provider::Custom { command } => fields.command = TextEdit::new(command.as_str()),
            Provider::OpenAi { base_url, api_key_env, .. } => {
                fields.base_url = TextEdit::new(base_url.as_str());
                fields.api_key_env = TextEdit::new(api_key_env.as_deref().unwrap_or_default());
            }
            _ => {}
        }
        fields
    }

    pub fn provider(&self) -> Provider {
        let text = |edit: &TextEdit| edit.text.trim().to_string();
        let optional = |edit: &TextEdit| Some(text(edit)).filter(|t| !t.is_empty());
        match self.kind {
            ProviderKind::ClaudeCode => Provider::ClaudeCode { model: optional(&self.model) },
            ProviderKind::Codex => Provider::Codex { model: optional(&self.model) },
            ProviderKind::Gemini => Provider::Gemini { model: optional(&self.model) },
            ProviderKind::Ollama => Provider::Ollama { model: text(&self.model) },
            ProviderKind::OpenAi => Provider::OpenAi {
                base_url: text(&self.base_url),
                model: text(&self.model),
                api_key_env: optional(&self.api_key_env),
            },
            ProviderKind::Custom => Provider::Custom { command: text(&self.command) },
        }
    }
}

/// The provider picker's short labels.
pub fn short_label(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::OpenAi => "OpenAI API",
        ProviderKind::Custom => "Custom",
        other => other.label(),
    }
}

/// A line about what a provider needs and can do.
pub fn hint(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::ClaudeCode => "Runs on your own Claude plan. Sign in once with `claude` in a terminal.",
        ProviderKind::Codex => "Runs your installed `codex` on its own login and settings. Sign in once with `codex`.",
        ProviderKind::Gemini => {
            "Runs the Gemini CLI on your Google login or API key. The first start asks you to sign in."
        }
        ProviderKind::Ollama => {
            "A local model, free and private. Chat only: it can't read files, run commands or hand off work."
        }
        ProviderKind::OpenAi => {
            "Any OpenAI-compatible API: OpenAI, OpenRouter, LM Studio, vLLM. Chat only, like Ollama."
        }
        ProviderKind::Custom => "Any program that speaks the Agent Client Protocol (ACP) on stdin and stdout.",
    }
}

/// The channel form's fields.
#[derive(Default)]
pub struct ChannelEditor {
    /// The channel being edited; `None` for a new one.
    pub channel: Option<ChannelId>,
    pub name: TextEdit,
    pub topic: TextEdit,
    pub members: Vec<AgentId>,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

impl ChannelEditor {
    fn for_new() -> ChannelEditor {
        ChannelEditor { name: focused(""), ..ChannelEditor::default() }
    }

    fn for_channel(channel: &Channel) -> ChannelEditor {
        ChannelEditor {
            channel: Some(channel.id),
            name: focused(channel.name()),
            topic: TextEdit::new(&channel.spec.topic),
            members: channel.spec.members.clone(),
            ..ChannelEditor::default()
        }
    }

    pub fn spec(&self) -> ChannelSpec {
        ChannelSpec { name: self.name.text.clone(), topic: self.topic.text.clone(), members: self.members.clone() }
    }
}

fn focused(text: &str) -> TextEdit {
    let mut edit = TextEdit::new(text);
    edit.focused = true;
    edit
}

/// `~/x` → the home folder's `x`, as people type folders.
fn expand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest).to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}
