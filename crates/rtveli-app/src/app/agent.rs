//! The agent form: what it holds, the model picker it opens, the suggestions it offers, and the
//! actions behind its controls.

use std::path::PathBuf;

use rtveli_core::model::{
    Agent, AgentId, AgentSpec, Effort, Look, McpServerSpec, Provider, ProviderKind, Shape, Swatch,
};
use rtveli_core::{Command, Outcome, Place, paths};
use rtveli_i18n::{mark, tr};
use rune::TextEdit;

use super::{App, Followup, Pane, focused};

/// The agent form's fields.
#[derive(Default)]
pub struct AgentEditor {
    /// The agent being edited; `None` for a new one.
    pub agent: Option<AgentId>,
    pub name: TextEdit,
    pub instructions: TextEdit,
    pub look: Look,
    pub provider: ProviderFields,
    /// How hard it thinks; `None` is the provider's default.
    pub effort: Option<Effort>,
    /// Whether the agent has a fallback provider, and which.
    pub has_fallback: bool,
    pub fallback: ProviderFields,
    pub folder: TextEdit,
    /// Until the user types a folder, a new agent's folder follows its name, in this folder.
    pub folder_edited: bool,
    folder_base: PathBuf,
    /// Work on a branch of its own, when the folder is in a git repository.
    pub isolated: bool,
    /// Its branch merges only once reviewed.
    pub needs_review: bool,
    /// It proposes a plan and waits for approval before acting.
    pub plan_first: bool,
    /// It may use the person's web browser, through Browse.
    pub browser: bool,
    /// Its own MCP servers, and the one being added: a name, and a command or an address.
    pub mcp: Vec<McpServerSpec>,
    pub mcp_name: TextEdit,
    pub mcp_source: TextEdit,
    /// The folder and fallback show.
    pub more: bool,
    /// The model picker, while it's open.
    pub picker: Option<Picker>,
    /// The suggestion last taken, so taking another replaces its words but not the person's.
    template: Option<usize>,
    pub confirm_delete: bool,
    pub error: Option<String>,
}

/// The model picker: which provider it's for, the provider tab shown, and the search.
pub struct Picker {
    pub which: Which,
    pub tab: ProviderKind,
    pub search: TextEdit,
}

/// Which provider of the agent form: the main one or the fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Which {
    Main,
    Fallback,
}

impl AgentEditor {
    fn for_new(folder_base: PathBuf, look: Look) -> AgentEditor {
        AgentEditor {
            name: focused(""),
            look,
            folder: TextEdit::new(paths::agent_folder_in(&folder_base, "").to_string_lossy()),
            folder_base,
            fallback: ProviderFields { kind: ProviderKind::Codex, ..ProviderFields::default() },
            // Agents in one repository stay out of each other's way unless you say otherwise.
            isolated: true,
            ..AgentEditor::default()
        }
    }

    fn for_agent(agent: &Agent, folder_base: PathBuf) -> AgentEditor {
        let spec = &agent.spec;
        AgentEditor {
            agent: Some(agent.id),
            name: focused(&spec.name),
            instructions: TextEdit::new(&spec.instructions),
            look: agent.look(),
            provider: ProviderFields::of(&spec.provider),
            effort: spec.effort,
            has_fallback: spec.fallback.is_some(),
            fallback: spec.fallback.as_ref().map_or_else(
                || ProviderFields { kind: ProviderKind::Codex, ..ProviderFields::default() },
                ProviderFields::of,
            ),
            folder: TextEdit::new(spec.folder.to_string_lossy()),
            folder_edited: true,
            folder_base,
            isolated: spec.isolated,
            needs_review: spec.needs_review,
            plan_first: spec.plan_first,
            browser: spec.browser,
            mcp: spec.mcp_servers.clone(),
            // Servers to look after show the folder's part of the form.
            more: !spec.mcp_servers.is_empty(),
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
            // Only providers that take one keep an effort.
            effort: self.effort.filter(|_| self.provider.kind.has_effort()),
            look: Some(self.look),
            isolated: self.isolated,
            mcp_servers: self.mcp.clone(),
            needs_review: self.needs_review && self.isolated,
            plan_first: self.plan_first,
            // Only providers with tools take Browse.
            browser: self.browser && self.provider.provider().has_tools(),
        }
    }

    /// Add the server typed, checked as the agent will be; the fields clear for the next.
    pub fn add_mcp(&mut self) {
        let server = McpServerSpec {
            name: self.mcp_name.text.trim().to_string(),
            source: self.mcp_source.text.trim().to_string(),
        };
        let taken = self.mcp.iter().any(|s| s.name.eq_ignore_ascii_case(&server.name));
        match server.validate() {
            Ok(()) if taken => self.error = Some(rtveli_core::model::SpecError::McpNameTaken.to_string()),
            Ok(()) => {
                self.mcp.push(server);
                self.mcp_name = TextEdit::default();
                self.mcp_source = TextEdit::default();
                self.error = None;
            }
            Err(e) => self.error = Some(e.to_string()),
        }
    }

    pub fn remove_mcp(&mut self, i: usize) {
        if i < self.mcp.len() {
            self.mcp.remove(i);
        }
    }

    pub fn fields(&self, which: Which) -> &ProviderFields {
        match which {
            Which::Main => &self.provider,
            Which::Fallback => &self.fallback,
        }
    }
}

impl App {
    pub fn new_agent(&mut self) {
        if !self.may_leave() {
            return;
        }
        // A look nobody has yet, as far as the next id goes.
        let next = self.core.agents().iter().map(|a| a.id.0).max().unwrap_or(0) + 1;
        self.agent_editor = AgentEditor::for_new(self.core.agents_folder(), Look::for_id(next));
        self.pane = Pane::AgentEditor;
        self.error = None;
        self.form_kept();
    }

    pub fn edit_agent(&mut self, agent: AgentId) {
        if !self.may_leave() {
            return;
        }
        let base = self.core.agents_folder();
        if let Some(agent) = self.core.agent(agent) {
            self.agent_editor = AgentEditor::for_agent(agent, base);
            self.pane = Pane::AgentEditor;
            self.error = None;
            self.form_kept();
        }
    }

    pub fn save_agent(&mut self) {
        let spec = self.agent_editor.spec(self.core.place() == Place::Here);
        let command = match self.agent_editor.agent {
            Some(agent) => Command::UpdateAgent { agent, spec },
            None => Command::CreateAgent { spec },
        };
        match self.core.execute(command) {
            Ok(Outcome::AgentCreated(id)) => {
                self.form_done();
                self.open_agent(id);
            }
            Ok(_) => {
                self.form_done();
                self.close_editor();
            }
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

    pub fn provider_fields(&mut self, which: Which) -> &mut ProviderFields {
        match which {
            Which::Main => &mut self.agent_editor.provider,
            Which::Fallback => &mut self.agent_editor.fallback,
        }
    }

    pub fn set_color(&mut self, color: Swatch) {
        self.agent_editor.look.color = color;
    }

    pub fn set_shape(&mut self, shape: Shape) {
        self.agent_editor.look.shape = shape;
    }

    pub fn toggle_isolated(&mut self) {
        self.agent_editor.isolated = !self.agent_editor.isolated;
    }

    pub fn toggle_needs_review(&mut self) {
        self.agent_editor.needs_review = !self.agent_editor.needs_review;
    }

    pub fn toggle_plan_first(&mut self) {
        self.agent_editor.plan_first = !self.agent_editor.plan_first;
    }

    /// Turned on, Rtveli looks for Browse, so the form can say if it's missing.
    pub fn toggle_browser(&mut self) {
        self.agent_editor.browser = !self.agent_editor.browser;
        if self.agent_editor.browser {
            self.check_browser();
        }
    }

    pub fn toggle_more(&mut self) {
        self.agent_editor.more = !self.agent_editor.more;
    }

    /// Fill the form from a suggestion. Words the person typed stay; a previous suggestion's go.
    pub fn take_template(&mut self, index: usize) {
        let Some(template) = TEMPLATES.get(index) else { return };
        let editor = &mut self.agent_editor;
        let previous = editor.template.and_then(|i| TEMPLATES.get(i));
        let untouched = |current: &str, of: fn(&Template) -> &str| {
            current.trim().is_empty() || previous.is_some_and(|p| of(p) == current.trim())
        };
        if untouched(&editor.name.text, |t| t.name) {
            editor.name = TextEdit::new(template.name);
            editor.name_changed();
        }
        if untouched(&editor.instructions.text, |t| t.instructions) {
            editor.instructions = TextEdit::new(template.instructions);
        }
        editor.look = template.look;
        editor.template = Some(index);
    }

    // The model picker

    /// Open the picker for the main provider or the fallback, on its current provider's tab.
    pub fn open_picker(&mut self, which: Which) {
        let tab = self.agent_editor.fields(which).kind;
        self.agent_editor.picker = Some(Picker { which, tab, search: focused("") });
        self.load_models(tab);
    }

    pub fn close_picker(&mut self) {
        self.agent_editor.picker = None;
    }

    pub fn picker_tab(&mut self, tab: ProviderKind) {
        if let Some(picker) = &mut self.agent_editor.picker {
            picker.tab = tab;
            picker.search = focused("");
        }
        self.load_models(tab);
    }

    /// Choose the picker's provider with this model (`None`: the provider's default), and close it.
    pub fn choose_model(&mut self, model: Option<String>) {
        let Some(picker) = self.agent_editor.picker.take() else { return };
        if picker.which == Which::Fallback {
            self.agent_editor.has_fallback = true;
        }
        let fields = self.provider_fields(picker.which);
        fields.kind = picker.tab;
        fields.model = TextEdit::new(model.unwrap_or_default());
    }

    /// Keep the picker's provider, with no model chosen yet: a command or an API's address comes
    /// from the form.
    pub fn choose_provider(&mut self) {
        let Some(picker) = self.agent_editor.picker.take() else { return };
        if picker.which == Which::Fallback {
            self.agent_editor.has_fallback = true;
        }
        self.provider_fields(picker.which).kind = picker.tab;
    }

    pub fn choose_no_fallback(&mut self) {
        self.agent_editor.has_fallback = false;
        self.agent_editor.picker = None;
    }

    pub fn set_effort(&mut self, effort: Option<Effort>) {
        self.agent_editor.effort = effort;
    }

    /// Ask a provider for its models, once, so the picker can list them.
    pub fn load_models(&mut self, kind: ProviderKind) {
        let can = self.core.place().can_manage();
        if can && self.core.models(kind).is_empty() && !self.core.loading_models(kind) {
            self.post(Command::LoadModels { provider: kind }, Followup::Chat);
        }
    }

    /// Look for Browse where agents run.
    pub fn check_browser(&mut self) {
        if self.core.place().can_manage() {
            self.post(Command::CheckBrowser, Followup::Chat);
        }
    }

    /// Check whether the provider's program is installed and signed in.
    pub fn check_provider(&mut self, kind: ProviderKind) {
        if self.core.place().can_manage() && !self.core.checking_provider(kind) {
            self.post(Command::CheckProvider { provider: kind }, Followup::Chat);
        }
    }
}

/// The fields that pick a provider. Only those its kind uses count.
#[derive(Default)]
pub struct ProviderFields {
    pub kind: ProviderKind,
    /// Optional for agent programs (the provider's default); needed for chat models.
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
        if let Some(program) = Provider::program(self.kind, optional(&self.model)) {
            return program;
        }
        match self.kind {
            ProviderKind::Ollama => Provider::Ollama { model: text(&self.model) },
            ProviderKind::OpenAi => Provider::OpenAi {
                base_url: text(&self.base_url),
                model: text(&self.model),
                api_key_env: optional(&self.api_key_env),
            },
            _ => Provider::Custom { command: text(&self.command) },
        }
    }

    /// The model as people read it: its name when the provider listed it, else the id typed.
    pub fn model_label(&self, models: &[rtveli_core::model::ModelOption]) -> String {
        let id = self.model.text.trim();
        if id.is_empty() {
            return match self.kind {
                ProviderKind::Custom => tr("Custom command"),
                ProviderKind::Ollama | ProviderKind::OpenAi => tr("Choose a model"),
                _ => tr("Default model"),
            };
        }
        models.iter().find(|m| m.id == id).map_or_else(|| id.to_string(), |m| m.name.clone())
    }
}

/// The provider picker's short labels, translated where shown with `tr`.
pub fn short_label(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::OpenAi => "OpenAI API",
        ProviderKind::Custom => mark("Custom"),
        other => other.label(),
    }
}

/// A line about what a provider needs and can do, translated where shown with `tr`.
pub fn hint(kind: ProviderKind) -> &'static str {
    match kind {
        ProviderKind::ClaudeCode => mark("Runs on your own Claude plan. Sign in once with `claude` in a terminal."),
        ProviderKind::Codex => {
            mark("Runs your installed `codex` on its own login and settings. Sign in once with `codex`.")
        }
        ProviderKind::Gemini => {
            mark("Runs the Gemini CLI on your Google login or API key. The first start asks you to sign in.")
        }
        ProviderKind::OpenCode => {
            mark("Runs your installed `opencode` on the providers you signed in to with `opencode auth login`.")
        }
        ProviderKind::Cursor => {
            mark("Runs your installed Cursor CLI on your Cursor plan. Sign in once with `cursor-agent login`.")
        }
        ProviderKind::Grok => mark("Runs your installed Grok Build on your xAI plan. Sign in once by running `grok`."),
        ProviderKind::Cline => mark("Runs your installed Cline CLI on the account you set up with `cline auth`."),
        ProviderKind::Hermes => mark(
            "Runs your installed Hermes Agent on the provider you chose with `hermes model`. It needs its ACP \
             support added once.",
        ),
        ProviderKind::Ollama => {
            mark("A local model, free and private. Chat only: it can't read files, run commands or hand off work.")
        }
        ProviderKind::OpenAi => {
            mark("Any OpenAI-compatible API: OpenAI, OpenRouter, LM Studio, vLLM. Chat only, like Ollama.")
        }
        ProviderKind::Custom => mark("Any program that speaks the Agent Client Protocol (ACP) on stdin and stdout."),
    }
}

/// A ready-made agent to start from.
pub struct Template {
    /// Its name, which becomes the agent's: kept as it is, like any agent's name.
    pub name: &'static str,
    /// One line for its card, translated where shown.
    pub about: &'static str,
    pub instructions: &'static str,
    pub look: Look,
}

const fn look(shape: Shape, color: Swatch) -> Look {
    Look { shape, color }
}

pub const TEMPLATES: [Template; 6] = [
    Template {
        name: "Fixer",
        about: mark("Finds why tests fail and fixes the cause."),
        instructions: "You fix bugs and keep the tests green.\nFind the cause before you change code, and say what it was.",
        look: look(Shape::Triangle, Swatch::Sky),
    },
    Template {
        name: "Reviewer",
        about: mark("Reviews changes before they ship."),
        instructions: "You review changes before they ship.\nBe specific: say what to change and why, and approve when it's right.",
        look: look(Shape::Square, Swatch::Orange),
    },
    Template {
        name: "Writer",
        about: mark("Keeps the README, guides and changelog current."),
        instructions: "You write and update the docs: the README, guides and the changelog.\nKeep them short and true to the code.",
        look: look(Shape::Flower, Swatch::Magenta),
    },
    Template {
        name: "Tester",
        about: mark("Adds tests where there are none."),
        instructions: "You write tests for code that has none.\nCover the edge cases, and keep each test about one behaviour.",
        look: look(Shape::Hexagon, Swatch::Green),
    },
    Template {
        name: "Releaser",
        about: mark("Prepares releases: versions, changelog, build."),
        instructions: "You prepare releases: bump versions, write the changelog and check the build.\nAsk before you publish anything.",
        look: look(Shape::Shield, Swatch::Indigo),
    },
    Template {
        name: "Guide",
        about: mark("Reads the code and explains how it works."),
        instructions: "You answer questions about this codebase.\nRead before you answer, and name the files you read.",
        look: look(Shape::Drop, Swatch::Teal),
    },
];

/// `~/x` → the home folder's `x`, as people type folders.
fn expand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest).to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_suggestion_is_a_valid_agent() {
        for template in &TEMPLATES {
            let spec = AgentSpec {
                name: template.name.into(),
                instructions: template.instructions.into(),
                folder: PathBuf::from("/tmp/x"),
                ..AgentSpec::default()
            };
            assert_eq!(spec.validate(), Ok(()), "{}", template.name);
        }
    }
}
