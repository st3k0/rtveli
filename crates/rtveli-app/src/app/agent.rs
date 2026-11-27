//! The agent form: what it holds, the model picker it opens, the suggestions it offers, and the
//! actions behind its controls.

use std::path::PathBuf;

use rtveli_core::model::{
    Access, Agent, AgentId, AgentSpec, AskedBy, Effort, Look, McpServerSpec, Provider, ProviderKind, Secret,
    SecretScope, SecretValue, Shape, Swatch,
};
use rtveli_core::{Command, Outcome, Place, paths};
use rtveli_i18n::{mark, tr};
use rune::TextEdit;

use super::{App, Followup, Pane, focused, name_problem, scope_with, value_field};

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
    /// How many threads it works on at the same time.
    pub threads_at_once: u8,
    /// How full its context gets, in percent, before Rtveli compacts it by itself; kept while
    /// `compact_never` is on, so turning it off again brings the number back.
    pub compact_at: u8,
    /// Rtveli never compacts its context by itself (it can still be compacted by hand).
    pub compact_never: bool,
    /// It may use a web browser: the browser panel, or with `browse` the person's own.
    pub browser: bool,
    /// The person's own browser, through Browse, rather than the panel.
    pub browse: bool,
    /// How much it may do without asking (What it may do), and who may ask it on a server.
    pub access: Access,
    pub asked_by: AskedBy,
    /// Its own MCP servers, and the one being added: a name, and a command or an address.
    pub mcp: Vec<McpServerSpec>,
    pub mcp_name: TextEdit,
    pub mcp_source: TextEdit,
    /// The folder and fallback show.
    pub more: bool,
    /// The model picker, while it's open.
    pub picker: Option<Picker>,
    /// The API key menu, while it's open, for the main provider or the fallback.
    pub key_menu: Option<Which>,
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
            threads_at_once: AgentSpec::THREADS_AT_ONCE,
            compact_at: AgentSpec::COMPACT_AT,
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
            threads_at_once: spec.threads_at_once,
            compact_at: spec.compact_at.unwrap_or(AgentSpec::COMPACT_AT),
            compact_never: spec.compact_at.is_none(),
            browser: spec.browser,
            browse: spec.browse,
            access: spec.access,
            asked_by: spec.asked_by,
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
            // Only providers with tools use a browser.
            browser: self.browser && self.provider.provider().has_tools(),
            browse: self.browse && self.browser,
            threads_at_once: self.threads_at_once.clamp(1, AgentSpec::MAX_THREADS_AT_ONCE),
            compact_at: (!self.compact_never).then(|| clamp_compact_at(self.compact_at)),
            access: self.access,
            asked_by: self.asked_by,
        }
    }

    /// Add the server typed, checked as the agent will be; the fields clear for the next.
    pub fn add_mcp(&mut self) {
        let server = McpServerSpec {
            name: self.mcp_name.text.trim().to_string(),
            source: self.mcp_source.text.trim().to_string(),
            headers: Vec::new(),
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
            let names: Vec<String> = self.core.secrets().into_iter().map(|s| s.name).collect();
            self.agent_editor.provider.settle_key(&names);
            self.agent_editor.fallback.settle_key(&names);
            self.pane = Pane::AgentEditor;
            self.error = None;
            self.form_kept();
        }
    }

    /// Save the agent. A key it takes from the vault is saved first, so a name that can't be used
    /// stops here with nothing saved; for a new agent it's saved as soon as the agent has an id.
    pub fn save_agent(&mut self) {
        let mut keys = Vec::new();
        for which in [Which::Main, Which::Fallback] {
            if which == Which::Fallback && !self.agent_editor.has_fallback {
                continue;
            }
            match self.key_plan(which) {
                Ok(plan) => keys.extend(plan),
                Err(problem) => {
                    self.provider_fields(which).key_error = Some(problem);
                    return;
                }
            }
        }
        let spec = self.agent_editor.spec(self.core.place() == Place::Here);
        if let Some(agent) = self.agent_editor.agent {
            if let Err(e) = self.save_keys(agent, keys) {
                self.agent_editor.error = Some(e);
                return;
            }
            match self.core.execute(Command::UpdateAgent { agent, spec }) {
                Ok(_) => {
                    self.form_done();
                    self.close_editor();
                }
                Err(e) => self.agent_editor.error = Some(e.to_string()),
            }
            return;
        }
        match self.core.execute(Command::CreateAgent { spec }) {
            Ok(Outcome::AgentCreated(id)) => {
                let saved = self.save_keys(id, keys);
                self.form_done();
                self.open_agent(id);
                // The agent is made: what's left to say is that its key isn't.
                self.error = saved.err();
            }
            Ok(_) => {
                self.form_done();
                self.close_editor();
            }
            Err(e) => self.agent_editor.error = Some(e.to_string()),
        }
    }

    /// What saving the agent does to the vault for one of its providers' keys: a new secret, one
    /// set again, or one shared with it. `Err` says what's wrong with a new secret's name.
    fn key_plan(&self, which: Which) -> Result<Option<KeyPlan>, String> {
        let fields = self.agent_editor.fields(which);
        if fields.kind != ProviderKind::OpenAi {
            return Ok(None);
        }
        let value = fields.key_value.text.trim().to_string();
        match &fields.key {
            KeySource::New if value.is_empty() => Ok(None),
            KeySource::New => {
                let name = Secret::normalize_name(&fields.key_name.text);
                match name_problem(self, &name, None) {
                    Some(problem) => Err(problem),
                    None => Ok(Some(KeyPlan::New { name, value: SecretValue::new(value) })),
                }
            }
            KeySource::Secret(name) => {
                let Some(secret) = self.core.secrets().into_iter().find(|s| &s.name == name) else { return Ok(None) };
                if secret.unreadable && fields.key_fixing && !value.is_empty() {
                    return Ok(Some(KeyPlan::Again {
                        name: name.clone(),
                        value: SecretValue::new(value),
                        scope: secret.scope,
                    }));
                }
                let shared = self.agent_editor.agent.is_some_and(|a| secret.scope.allows(a));
                Ok((!shared && secret.scope != SecretScope::All)
                    .then_some(KeyPlan::Share { secret: secret.id, scope: secret.scope }))
            }
            KeySource::Env => Ok(None),
        }
    }

    /// Carry out `keys` for `agent`, in the core's words when one fails.
    fn save_keys(&mut self, agent: AgentId, keys: Vec<KeyPlan>) -> Result<(), String> {
        for key in keys {
            let command = match key {
                KeyPlan::New { name, value } => {
                    Command::SetSecret { name, value, scope: SecretScope::Agents(vec![agent]) }
                }
                KeyPlan::Again { name, value, scope } => {
                    Command::SetSecret { name, value, scope: scope_with(&scope, &[agent]) }
                }
                KeyPlan::Share { secret, scope } => {
                    Command::ScopeSecret { secret, scope: scope_with(&scope, &[agent]) }
                }
            };
            self.core.execute(command).map_err(|e| e.to_string())?;
        }
        for fields in [&mut self.agent_editor.provider, &mut self.agent_editor.fallback] {
            fields.key_value = value_field();
            fields.key_revealed = false;
            fields.key_fixing = false;
        }
        Ok(())
    }

    /// Open or close the API key menu.
    pub fn toggle_key_menu(&mut self, which: Which) {
        self.agent_editor.key_menu = if self.agent_editor.key_menu == Some(which) { None } else { Some(which) };
    }

    pub fn close_key_menu(&mut self) {
        self.agent_editor.key_menu = None;
    }

    /// Take the API key from a secret, a new one, or an environment variable.
    pub fn choose_key(&mut self, which: Which, key: KeySource) {
        self.agent_editor.key_menu = None;
        let names: Vec<String> = self.core.secrets().into_iter().map(|s| s.name).collect();
        let fields = self.provider_fields(which);
        if key == KeySource::New {
            fields.key_name = TextEdit::new(fields.suggested_key_name(&names));
            fields.key_name_edited = false;
        }
        fields.key = key;
        fields.key_value = value_field();
        fields.key_value.focused = fields.key == KeySource::New;
        fields.key_revealed = false;
        fields.key_fixing = false;
        fields.key_error = None;
    }

    /// Set a picked secret that can't be read again, here: its value field shows.
    pub fn fix_key(&mut self, which: Which) {
        let fields = self.provider_fields(which);
        fields.key_fixing = true;
        fields.key_value = value_field();
        fields.key_value.focused = true;
    }

    /// The address changed: a new secret's name follows it until the person types one.
    pub fn follow_key_name(&mut self, which: Which) {
        let names: Vec<String> = self.core.secrets().into_iter().map(|s| s.name).collect();
        let fields = self.provider_fields(which);
        if fields.key == KeySource::New && !fields.key_name_edited {
            fields.key_name = TextEdit::new(fields.suggested_key_name(&names));
        }
    }

    /// The provider became the OpenAI-compatible one: its key comes from the vault, from a
    /// secret named as the address suggests if there is one, else a new one.
    fn start_key(&mut self, which: Which) {
        let names: Vec<String> = self.core.secrets().into_iter().map(|s| s.name).collect();
        let fields = self.provider_fields(which);
        if fields.kind != ProviderKind::OpenAi
            || fields.key != KeySource::Env
            || !fields.api_key_env.text.trim().is_empty()
        {
            return;
        }
        let base = fields.key_base();
        if names.iter().any(|n| n == base) {
            fields.key = KeySource::Secret(base.to_string());
        } else {
            fields.key = KeySource::New;
            fields.key_name = TextEdit::new(fields.suggested_key_name(&names));
            fields.key_value = value_field();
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

    /// The Threads at once stepper: one more, or one fewer, from 1 to 8.
    pub fn step_threads_at_once(&mut self, more: bool) {
        let now = self.agent_editor.threads_at_once.clamp(1, AgentSpec::MAX_THREADS_AT_ONCE);
        self.agent_editor.threads_at_once =
            if more { (now + 1).min(AgentSpec::MAX_THREADS_AT_ONCE) } else { now.saturating_sub(1).max(1) };
    }

    /// The Compact its context stepper: 5% fuller, or 5% less, from 10% to 95%. Stepping picks
    /// "When it's this full" over Never.
    pub fn step_compact_at(&mut self, more: bool) {
        let now = clamp_compact_at(self.agent_editor.compact_at);
        let next = if more { now.saturating_add(COMPACT_STEP) } else { now.saturating_sub(COMPACT_STEP) };
        self.agent_editor.compact_at = clamp_compact_at(next);
        self.agent_editor.compact_never = false;
    }

    /// Compact its context: by itself at the percent shown, or (`never`) never by itself.
    pub fn set_compact_never(&mut self, never: bool) {
        self.agent_editor.compact_never = never;
    }

    /// What it may do without asking: Ask first, Workspace only or Full access.
    pub fn set_agent_access(&mut self, access: Access) {
        self.agent_editor.access = access;
    }

    /// Who may ask it on a server: everyone, or owners only.
    pub fn set_agent_asked_by(&mut self, asked_by: AskedBy) {
        self.agent_editor.asked_by = asked_by;
    }

    pub fn toggle_plan_first(&mut self) {
        self.agent_editor.plan_first = !self.agent_editor.plan_first;
    }

    pub fn toggle_browser(&mut self) {
        self.agent_editor.browser = !self.agent_editor.browser;
    }

    /// Turned on, Rtveli looks for Browse, so the form can say if it's missing.
    pub fn toggle_browse(&mut self) {
        self.agent_editor.browse = !self.agent_editor.browse;
        if self.agent_editor.browse {
            self.check_browser();
        }
    }

    pub fn toggle_more(&mut self) {
        self.agent_editor.more = !self.agent_editor.more;
    }

    /// Fill the form from a suggestion. Words the person typed stay; a previous suggestion's go.
    /// Fill the form from the catalog's `index`th agent, leaving what was typed over it.
    pub fn take_template(&mut self, index: usize) {
        let agents = &rtveli_core::catalog().agents;
        let Some(template) = agents.get(index) else { return };
        let editor = &mut self.agent_editor;
        let previous = editor.template.and_then(|i| agents.get(i));
        let untouched = |current: &str, of: fn(&rtveli_core::model::CatalogAgent) -> &str| {
            current.trim().is_empty() || previous.is_some_and(|p| of(p) == current.trim())
        };
        if untouched(&editor.name.text, |t| &t.name) {
            editor.name = TextEdit::new(&template.name);
            editor.name_changed();
        }
        if untouched(&editor.instructions.text, |t| &t.instructions) {
            editor.instructions = TextEdit::new(&template.instructions);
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
        self.start_key(picker.which);
    }

    /// Keep the picker's provider, with no model chosen yet: a command or an API's address comes
    /// from the form.
    pub fn choose_provider(&mut self) {
        let Some(picker) = self.agent_editor.picker.take() else { return };
        if picker.which == Which::Fallback {
            self.agent_editor.has_fallback = true;
        }
        self.provider_fields(picker.which).kind = picker.tab;
        self.start_key(picker.which);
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

    /// Look at where Browse stands where agents run.
    pub fn check_browser(&mut self) {
        if self.core.place().can_manage() {
            self.post(Command::CheckBrowser, Followup::Chat);
        }
    }

    /// Set Browse up: download it if it's missing, open the browser at its extension, and wait
    /// for it to connect.
    pub fn set_up_browse(&mut self) {
        if self.core.place().can_manage() {
            self.post(Command::SetUpBrowse, Followup::Chat);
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
    /// Where the OpenAI-compatible API's key comes from.
    pub key: KeySource,
    /// A new secret's name and value, and whether the value shows as typed. The value also
    /// sets a picked secret that can't be read again (`key_fixing`).
    pub key_name: TextEdit,
    pub key_name_edited: bool,
    pub key_value: TextEdit,
    pub key_revealed: bool,
    pub key_fixing: bool,
    /// What's wrong with the new secret's name, found on Save.
    pub key_error: Option<String>,
}

/// Where an OpenAI-compatible agent's API key comes from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum KeySource {
    /// A secret in the vault, by name.
    Secret(String),
    /// A secret made when the agent is saved.
    New,
    /// An environment variable where Rtveli runs, as agents had before the vault.
    #[default]
    Env,
}

/// What saving an agent does to the vault for its key.
enum KeyPlan {
    New {
        name: String,
        value: SecretValue,
    },
    /// A secret that can't be read, set again, and given to the agent.
    Again {
        name: String,
        value: SecretValue,
        scope: SecretScope,
    },
    /// A secret kept for other agents, given to this one too.
    Share {
        secret: rtveli_core::model::SecretId,
        scope: SecretScope,
    },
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
                api_key_env: match &self.key {
                    KeySource::Secret(name) => Some(name.clone()),
                    KeySource::New => {
                        (!self.key_value.text.trim().is_empty()).then(|| Secret::normalize_name(&self.key_name.text))
                    }
                    KeySource::Env => optional(&self.api_key_env),
                },
            },
            _ => Provider::Custom { command: text(&self.command) },
        }
    }

    /// An agent opened to edit: a variable that names a secret is that secret.
    fn settle_key(&mut self, secrets: &[String]) {
        let var = self.api_key_env.text.trim();
        if self.kind == ProviderKind::OpenAi && secrets.iter().any(|s| s == var) {
            self.key = KeySource::Secret(var.to_string());
        }
    }

    /// The name a new secret for this address would have, before one is taken.
    fn key_base(&self) -> &'static str {
        if self.base_url.text.contains("openrouter.ai") { "OPENROUTER_API_KEY" } else { "OPENAI_API_KEY" }
    }

    /// [`key_base`](Self::key_base), or with `_2`, `_3`… when that's taken.
    fn suggested_key_name(&self, taken: &[String]) -> String {
        let base = self.key_base();
        let mut name = base.to_string();
        let mut n = 2;
        while taken.contains(&name) {
            name = format!("{base}_{n}");
            n += 1;
        }
        name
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

/// How far one press of the Compact its context stepper moves it, in percent.
const COMPACT_STEP: u8 = 5;

/// A percent compacting may start at: within the range the core takes.
pub fn clamp_compact_at(at: u8) -> u8 {
    at.clamp(*AgentSpec::COMPACT_AT_RANGE.start(), *AgentSpec::COMPACT_AT_RANGE.end())
}

/// `~/x` → the home folder's `x`, as people type folders.
fn expand_home(path: &str) -> String {
    match (path.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(home)) => PathBuf::from(home).join(rest).to_string_lossy().into_owned(),
        _ => path.to_string(),
    }
}
