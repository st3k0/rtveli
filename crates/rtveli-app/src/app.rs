//! The window's state and the actions its controls trigger. Everything that changes agents,
//! channels or history goes through [`Core::execute`]; this module only holds what the window
//! itself needs (selection, form fields, the composer, a message to show).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use rtveli_core::model::{
    Agent, AgentId, AgentSpec, Channel, ChannelId, ChannelKind, ChannelSpec, MessageId, Provider,
};
use rtveli_core::{Command, Core, Outcome, paths};
use rune::TextEdit;

use crate::ui::diff::DiffLines;

/// What the main pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Chat,
    AgentEditor,
    ChannelEditor,
}

pub struct App {
    pub core: Core,
    /// The open channel (a group channel, or an agent's direct channel).
    pub selected: Option<ChannelId>,
    pub pane: Pane,
    pub agent_editor: AgentEditor,
    pub channel_editor: ChannelEditor,
    pub composer: TextEdit,
    /// The last command error, shown until dismissed or replaced.
    pub error: Option<String>,
    /// A hint about the last message ("nobody was mentioned"), shown until the next one.
    pub hint: Option<String>,
    /// Diffs are computed once per edit, not every frame.
    pub diffs: RefCell<HashMap<DiffKey, Rc<DiffLines>>>,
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
    pub fn new(core: Core) -> App {
        let selected = core.channels().first().map(|c| c.id);
        let mut app = App {
            core,
            selected,
            pane: Pane::Chat,
            agent_editor: AgentEditor::default(),
            channel_editor: ChannelEditor::default(),
            composer: focused(""),
            error: None,
            hint: None,
            diffs: RefCell::default(),
        };
        if app.core.agents().is_empty() {
            app.new_agent();
        }
        app
    }

    pub fn selected_channel(&self) -> Option<&Channel> {
        self.selected.and_then(|id| self.core.channel(id))
    }

    /// Run a command; on failure keep its message for the window to show.
    fn run(&mut self, command: Command) -> Option<Outcome> {
        match self.core.execute(command) {
            Ok(outcome) => {
                self.error = None;
                Some(outcome)
            }
            Err(e) => {
                self.error = Some(e.to_string());
                None
            }
        }
    }

    pub fn open_channel(&mut self, id: ChannelId) {
        if self.selected != Some(id) {
            self.composer = focused("");
            self.hint = None;
        }
        self.selected = Some(id);
        self.pane = Pane::Chat;
        self.error = None;
    }

    /// Open the agent's direct channel.
    pub fn open_agent(&mut self, agent: AgentId) {
        if let Some(channel) = self.core.direct_channel(agent) {
            self.open_channel(channel);
        }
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
        let Some(outcome) = self.run(Command::Send { channel, text }) else { return };
        self.composer = focused("");
        let group = self.selected_channel().is_some_and(|c| c.kind == ChannelKind::Group);
        self.hint = match outcome {
            Outcome::Sent { to } if to.is_empty() && group => {
                Some("No agent was mentioned, so nobody will answer. Type @ and a name, or @all.".into())
            }
            _ => None,
        };
    }

    pub fn answer(&mut self, agent: AgentId, option_id: Option<String>) {
        if let Some(channel) = self.selected {
            self.run(Command::AnswerPermission { channel, agent, option_id });
        }
    }

    pub fn stop(&mut self) {
        if let Some(channel) = self.selected {
            self.run(Command::Cancel { channel });
        }
    }

    pub fn stop_all(&mut self) {
        self.run(Command::StopAll);
    }

    // Agents

    pub fn new_agent(&mut self) {
        self.agent_editor = AgentEditor::for_new();
        self.pane = Pane::AgentEditor;
        self.error = None;
    }

    pub fn edit_agent(&mut self, agent: AgentId) {
        if let Some(agent) = self.core.agent(agent) {
            self.agent_editor = AgentEditor::for_agent(agent);
            self.pane = Pane::AgentEditor;
            self.error = None;
        }
    }

    /// Back to the open channel, or the first there is.
    pub fn close_editor(&mut self) {
        if self.selected_channel().is_none() {
            self.selected = self.core.channels().first().map(|c| c.id);
        }
        if self.selected.is_some() {
            self.pane = Pane::Chat;
        }
        self.agent_editor.error = None;
        self.channel_editor.error = None;
    }

    pub fn save_agent(&mut self) {
        let spec = self.agent_editor.spec();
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
        self.selected = self.core.channels().first().map(|c| c.id);
        match self.selected {
            Some(id) => self.open_channel(id),
            None => self.new_agent(),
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
    pub provider: ProviderChoice,
    pub command: TextEdit,
    pub model: TextEdit,
    pub folder: TextEdit,
    /// Until the user types a folder, a new agent's folder follows its name.
    pub folder_edited: bool,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

impl AgentEditor {
    fn for_new() -> AgentEditor {
        AgentEditor {
            name: focused(""),
            folder: TextEdit::new(paths::default_agent_folder("").to_string_lossy()),
            ..AgentEditor::default()
        }
    }

    fn for_agent(agent: &Agent) -> AgentEditor {
        let spec = &agent.spec;
        let (command, model) = match &spec.provider {
            Provider::Custom { command } => (command.as_str(), ""),
            Provider::Ollama { model } => ("", model.as_str()),
            _ => ("", ""),
        };
        AgentEditor {
            agent: Some(agent.id),
            name: focused(&spec.name),
            instructions: TextEdit::new(&spec.instructions),
            provider: ProviderChoice::of(&spec.provider),
            command: TextEdit::new(command),
            model: TextEdit::new(model),
            folder: TextEdit::new(spec.folder.to_string_lossy()),
            folder_edited: true,
            ..AgentEditor::default()
        }
    }

    /// The name changed: a new agent's suggested folder follows it.
    pub fn name_changed(&mut self) {
        if !self.folder_edited {
            self.folder = TextEdit::new(paths::default_agent_folder(self.name.text.trim()).to_string_lossy());
        }
    }

    pub fn spec(&self) -> AgentSpec {
        AgentSpec {
            name: self.name.text.clone(),
            instructions: self.instructions.text.clone(),
            provider: self.provider.provider(&self.command.text, &self.model.text),
            folder: PathBuf::from(expand_home(self.folder.text.trim())),
        }
    }
}

/// The provider picker's choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProviderChoice {
    #[default]
    ClaudeCode,
    Codex,
    Ollama,
    Custom,
}

impl ProviderChoice {
    pub const ALL: [ProviderChoice; 4] =
        [ProviderChoice::ClaudeCode, ProviderChoice::Codex, ProviderChoice::Ollama, ProviderChoice::Custom];

    pub fn label(self) -> &'static str {
        match self {
            ProviderChoice::ClaudeCode => "Claude Code",
            ProviderChoice::Codex => "Codex",
            ProviderChoice::Ollama => "Ollama",
            ProviderChoice::Custom => "Custom",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            ProviderChoice::ClaudeCode => "Runs on your own Claude plan. Sign in once with `claude` in a terminal.",
            ProviderChoice::Codex => "Runs on your own ChatGPT plan or OpenAI key. Sign in once with `codex`.",
            ProviderChoice::Ollama => {
                "A local model, free and private. Chat only: it can't read files, run commands or hand off work."
            }
            ProviderChoice::Custom => "Any program that speaks the Agent Client Protocol (ACP) on stdin and stdout.",
        }
    }

    fn of(provider: &Provider) -> ProviderChoice {
        match provider {
            Provider::ClaudeCode => ProviderChoice::ClaudeCode,
            Provider::Codex => ProviderChoice::Codex,
            Provider::Ollama { .. } => ProviderChoice::Ollama,
            Provider::Custom { .. } => ProviderChoice::Custom,
        }
    }

    fn provider(self, command: &str, model: &str) -> Provider {
        match self {
            ProviderChoice::ClaudeCode => Provider::ClaudeCode,
            ProviderChoice::Codex => Provider::Codex,
            ProviderChoice::Ollama => Provider::Ollama { model: model.trim().to_string() },
            ProviderChoice::Custom => Provider::Custom { command: command.trim().to_string() },
        }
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
