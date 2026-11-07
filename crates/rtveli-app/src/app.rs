//! The window's state and the actions its controls trigger. Everything that changes agents or
//! history goes through [`Core::execute`]; this module only holds what the window itself needs
//! (selection, form fields, the composer, an error to show).

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::rc::Rc;

use rtveli_core::model::{Agent, AgentId, AgentSpec, MessageId, Provider};
use rtveli_core::{Command, Core, Outcome, paths};
use rune::TextEdit;

use crate::ui::diff::DiffLines;

/// What the main pane shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Chat,
    Editor,
}

pub struct App {
    pub core: Core,
    pub selected: Option<AgentId>,
    pub pane: Pane,
    pub editor: Editor,
    pub composer: TextEdit,
    /// The last command error, shown until dismissed or replaced.
    pub error: Option<String>,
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
        let selected = core.agents().first().map(|a| a.id);
        let pane = if selected.is_some() { Pane::Chat } else { Pane::Editor };
        let mut app = App {
            core,
            selected,
            pane,
            editor: Editor::default(),
            composer: focused(""),
            error: None,
            diffs: RefCell::default(),
        };
        if pane == Pane::Editor {
            app.new_agent();
        }
        app
    }

    pub fn selected_agent(&self) -> Option<&Agent> {
        self.selected.and_then(|id| self.core.agent(id))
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

    pub fn select(&mut self, id: AgentId) {
        if self.selected != Some(id) {
            self.composer = focused("");
        }
        self.selected = Some(id);
        self.pane = Pane::Chat;
        self.error = None;
    }

    pub fn dismiss_error(&mut self) {
        self.error = None;
    }

    // Chat

    pub fn submit(&mut self) {
        let Some(agent) = self.selected else { return };
        let text = self.composer.text.trim().to_string();
        if text.is_empty() || self.core.status(agent).is_busy() {
            return;
        }
        if self.run(Command::Send { agent, text }).is_some() {
            self.composer = focused("");
        }
    }

    pub fn answer(&mut self, option_id: Option<String>) {
        if let Some(agent) = self.selected {
            self.run(Command::AnswerPermission { agent, option_id });
        }
    }

    pub fn stop(&mut self) {
        if let Some(agent) = self.selected {
            self.run(Command::Cancel { agent });
        }
    }

    // Agents

    pub fn new_agent(&mut self) {
        self.editor = Editor::for_new();
        self.pane = Pane::Editor;
        self.error = None;
    }

    pub fn edit_agent(&mut self) {
        if let Some(agent) = self.selected_agent() {
            self.editor = Editor::for_agent(agent);
            self.pane = Pane::Editor;
            self.error = None;
        }
    }

    pub fn close_editor(&mut self) {
        if self.selected.is_some() {
            self.pane = Pane::Chat;
        }
        self.editor.error = None;
    }

    pub fn save_agent(&mut self) {
        let spec = self.editor.spec();
        let command = match self.editor.agent {
            Some(agent) => Command::UpdateAgent { agent, spec },
            None => Command::CreateAgent { spec },
        };
        match self.core.execute(command) {
            Ok(Outcome::AgentCreated(id)) => self.select(id),
            Ok(Outcome::Done) => self.close_editor(),
            Err(e) => self.editor.error = Some(e.to_string()),
        }
    }

    pub fn delete_agent(&mut self) {
        let Some(agent) = self.editor.agent else { return };
        if !self.editor.confirm_delete {
            self.editor.confirm_delete = true;
            return;
        }
        if let Err(e) = self.core.execute(Command::DeleteAgent { agent }) {
            self.editor.error = Some(e.to_string());
            return;
        }
        self.selected = self.core.agents().first().map(|a| a.id);
        match self.selected {
            Some(id) => self.select(id),
            None => self.new_agent(),
        }
    }

    pub fn set_folder(&mut self, folder: PathBuf) {
        self.editor.folder = TextEdit::new(folder.to_string_lossy());
        self.editor.folder_edited = true;
    }
}

/// The agent form's fields.
#[derive(Default)]
pub struct Editor {
    /// The agent being edited; `None` for a new one.
    pub agent: Option<AgentId>,
    pub name: TextEdit,
    pub instructions: TextEdit,
    pub provider: ProviderChoice,
    pub command: TextEdit,
    pub folder: TextEdit,
    /// Until the user types a folder, a new agent's folder follows its name.
    pub folder_edited: bool,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

impl Editor {
    fn for_new() -> Editor {
        Editor {
            name: focused(""),
            folder: TextEdit::new(paths::default_agent_folder("").to_string_lossy()),
            ..Editor::default()
        }
    }

    fn for_agent(agent: &Agent) -> Editor {
        let spec = &agent.spec;
        let command = match &spec.provider {
            Provider::Custom { command } => command.as_str(),
            _ => "",
        };
        Editor {
            agent: Some(agent.id),
            name: focused(&spec.name),
            instructions: TextEdit::new(&spec.instructions),
            provider: ProviderChoice::of(&spec.provider),
            command: TextEdit::new(command),
            folder: TextEdit::new(spec.folder.to_string_lossy()),
            folder_edited: true,
            ..Editor::default()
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
            provider: self.provider.provider(&self.command.text),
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
    Custom,
}

impl ProviderChoice {
    pub const ALL: [ProviderChoice; 3] = [ProviderChoice::ClaudeCode, ProviderChoice::Codex, ProviderChoice::Custom];

    pub fn label(self) -> &'static str {
        match self {
            ProviderChoice::ClaudeCode => "Claude Code",
            ProviderChoice::Codex => "Codex",
            ProviderChoice::Custom => "Custom",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            ProviderChoice::ClaudeCode => "Runs on your own Claude plan. Sign in once with `claude` in a terminal.",
            ProviderChoice::Codex => "Runs on your own ChatGPT plan or OpenAI key. Sign in once with `codex`.",
            ProviderChoice::Custom => "Any program that speaks the Agent Client Protocol (ACP) on stdin and stdout.",
        }
    }

    fn of(provider: &Provider) -> ProviderChoice {
        match provider {
            Provider::ClaudeCode => ProviderChoice::ClaudeCode,
            Provider::Codex => ProviderChoice::Codex,
            Provider::Custom { .. } => ProviderChoice::Custom,
        }
    }

    fn provider(self, command: &str) -> Provider {
        match self {
            ProviderChoice::ClaudeCode => Provider::ClaudeCode,
            ProviderChoice::Codex => Provider::Codex,
            ProviderChoice::Custom => Provider::Custom { command: command.trim().to_string() },
        }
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
