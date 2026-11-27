use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The longest agent name we accept. Names are short handles (`@Ada`), not descriptions.
pub const MAX_NAME_LEN: usize = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct AgentId(pub i64);

impl fmt::Display for AgentId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "agent#{}", self.0)
    }
}

/// How an agent's AI runs: an agent program (spoken to over ACP, or Codex's own protocol), or a
/// model behind an HTTP API. `model: None` means the provider's own default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Provider {
    /// Claude Code through its ACP adapter, on the user's own Claude login.
    ClaudeCode {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// OpenAI Codex, through the user's installed `codex` (its app server), login and settings.
    Codex {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// Google's Gemini CLI in ACP mode, on the user's own Google login or API key.
    Gemini {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// OpenCode in ACP mode (`opencode acp`), on the providers signed in with `opencode auth login`.
    #[serde(rename = "opencode")]
    OpenCode {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// Cursor's CLI agent in ACP mode (`cursor-agent acp`), on the user's Cursor login.
    Cursor {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// xAI's Grok Build over ACP (`grok agent stdio`), on the user's grok.com login.
    Grok {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// Cline's CLI in ACP mode (`cline --acp`), on the account set up with `cline auth`.
    Cline {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// Nous Research's Hermes Agent in ACP mode (`hermes acp`), on the provider chosen with
    /// `hermes model`.
    Hermes {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        model: Option<String>,
    },
    /// Any other ACP agent program, as a command line (`program arg ...`).
    Custom { command: String },
    /// A local model served by Ollama (`OLLAMA_HOST`, default `http://localhost:11434`). Chat only:
    /// it has no tools, so it reads no files and cannot hand off.
    Ollama { model: String },
    /// Any OpenAI-compatible chat API (OpenAI, OpenRouter, LM Studio, vLLM…). Chat only. The API
    /// key is read from the environment variable `api_key_env`, never stored.
    OpenAi {
        base_url: String,
        model: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        api_key_env: Option<String>,
    },
}

impl Default for Provider {
    fn default() -> Provider {
        Provider::ClaudeCode { model: None }
    }
}

/// The kinds of provider, for pickers and for grouping what a provider offers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderKind {
    #[default]
    ClaudeCode,
    Codex,
    Gemini,
    #[serde(rename = "opencode")]
    OpenCode,
    Cursor,
    Grok,
    Cline,
    Hermes,
    Ollama,
    OpenAi,
    Custom,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 11] = [
        ProviderKind::ClaudeCode,
        ProviderKind::Codex,
        ProviderKind::Gemini,
        ProviderKind::OpenCode,
        ProviderKind::Cursor,
        ProviderKind::Grok,
        ProviderKind::Cline,
        ProviderKind::Hermes,
        ProviderKind::Ollama,
        ProviderKind::OpenAi,
        ProviderKind::Custom,
    ];

    /// Whether you can choose how hard its agents think.
    pub fn has_effort(self) -> bool {
        matches!(self, ProviderKind::ClaudeCode | ProviderKind::Codex | ProviderKind::Gemini | ProviderKind::Grok)
    }

    /// Whether it is a known agent program: it picks a default model, says which models it offers,
    /// and can be asked for them before any agent runs on it.
    pub fn is_program(self) -> bool {
        Provider::program(self, None).is_some()
    }

    /// How to install and sign in to the program, for when it isn't found.
    pub fn install_hint(self) -> Option<&'static str> {
        Some(match self {
            ProviderKind::Codex => "Install it with `npm i -g @openai/codex`, then run `codex login`.",
            ProviderKind::OpenCode => {
                "Install it with `curl -fsSL https://opencode.ai/install | bash`, then run `opencode auth login`."
            }
            ProviderKind::Cursor => {
                "Install it with `curl https://cursor.com/install -fsS | bash`, then run `cursor-agent login`."
            }
            ProviderKind::Grok => "Install Grok Build from x.ai, then run `grok` once to sign in.",
            ProviderKind::Cline => "Install it with `npm i -g cline`, then run `cline auth`.",
            ProviderKind::Hermes => {
                "Install it with `curl -fsSL https://hermes-agent.nousresearch.com/install.sh | bash`, add its ACP \
                 support (see its ACP guide), then run `hermes model` to choose a provider."
            }
            ProviderKind::ClaudeCode | ProviderKind::Gemini => "It runs through `npx`: install Node.js.",
            ProviderKind::Ollama | ProviderKind::OpenAi | ProviderKind::Custom => return None,
        })
    }

    /// Its name in JSON and in keys: `claude_code`, `opencode`.
    pub fn id(self) -> &'static str {
        match self {
            ProviderKind::ClaudeCode => "claude_code",
            ProviderKind::Codex => "codex",
            ProviderKind::Gemini => "gemini",
            ProviderKind::OpenCode => "opencode",
            ProviderKind::Cursor => "cursor",
            ProviderKind::Grok => "grok",
            ProviderKind::Cline => "cline",
            ProviderKind::Hermes => "hermes",
            ProviderKind::Ollama => "ollama",
            ProviderKind::OpenAi => "open_ai",
            ProviderKind::Custom => "custom",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ProviderKind::ClaudeCode => "Claude Code",
            ProviderKind::Codex => "Codex",
            ProviderKind::Gemini => "Gemini",
            ProviderKind::OpenCode => "OpenCode",
            ProviderKind::Cursor => "Cursor",
            ProviderKind::Grok => "Grok",
            ProviderKind::Cline => "Cline",
            ProviderKind::Hermes => "Hermes",
            ProviderKind::Ollama => "Ollama",
            ProviderKind::OpenAi => "OpenAI-compatible",
            ProviderKind::Custom => "Custom command",
        }
    }
}

/// How much of a plan's allowance one of its windows has used, as the provider reports it: the
/// five hours Claude Code and Codex count in, or the week.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    /// "5-hour", "Weekly", "Weekly Opus".
    pub label: String,
    /// 0 to 100.
    pub used_percent: f32,
    /// When the window starts again, if the provider says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<crate::Timestamp>,
}

impl UsageWindow {
    /// Merge `new` into `windows`: a window with the same label is replaced, others are kept, as
    /// providers report one window at a time.
    pub fn merge(windows: &mut Vec<UsageWindow>, new: Vec<UsageWindow>) {
        for window in new {
            match windows.iter_mut().find(|w| w.label == window.label) {
                Some(old) => *old = window,
                None => windows.push(window),
            }
        }
    }
}

/// Where setting up Browse (the person's own browser, for agents) stands, on the computer agents
/// run on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum BrowseState {
    /// The program isn't installed.
    Missing,
    /// Setting it up, now at this step.
    Busy { step: BrowseStep },
    /// Installed: its version, whether its browser extension is connected, and else what to do.
    Ready {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
        connected: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        step: Option<String>,
    },
    /// Setting it up failed, and why.
    Failed { why: String },
}

/// A step of setting Browse up, for clients to say in their own words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BrowseStep {
    /// Downloading and checking the program.
    Downloading,
    /// Starting it and opening the person's browser at the extension.
    Opening,
    /// Waiting for the extension to connect.
    Waiting,
}

impl BrowseState {
    pub fn is_busy(&self) -> bool {
        matches!(self, BrowseState::Busy { .. })
    }

    /// Agents can use it now.
    pub fn is_connected(&self) -> bool {
        matches!(self, BrowseState::Ready { connected: true, .. })
    }
}

/// What checking a provider's program found: whether it's installed, and signed in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderCheck {
    pub provider: ProviderKind,
    pub state: CheckState,
    /// What it said, or what to do: "Logged in using ChatGPT", "Run `grok login`."
    pub detail: String,
    /// Its version, when it's installed and says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    pub at: crate::Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CheckState {
    /// Installed and signed in: agents on it can start.
    Ready,
    /// Installed, but needs signing in first.
    SignedOut,
    /// Not on this computer (or server).
    Missing,
    /// Installed, but whether it's signed in couldn't be told.
    Unclear,
}

/// A model a provider offers, as its session reports it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelOption {
    /// What to put in [`Provider`]'s `model` ("gpt-6-luna").
    pub id: String,
    /// What to show ("GPT-6-Luna").
    pub name: String,
}

impl Provider {
    /// A known agent program of this kind, on `model` (`None`: its default). `None` for chat APIs
    /// and custom commands, which need more than a model.
    pub fn program(kind: ProviderKind, model: Option<String>) -> Option<Provider> {
        Some(match kind {
            ProviderKind::ClaudeCode => Provider::ClaudeCode { model },
            ProviderKind::Codex => Provider::Codex { model },
            ProviderKind::Gemini => Provider::Gemini { model },
            ProviderKind::OpenCode => Provider::OpenCode { model },
            ProviderKind::Cursor => Provider::Cursor { model },
            ProviderKind::Grok => Provider::Grok { model },
            ProviderKind::Cline => Provider::Cline { model },
            ProviderKind::Hermes => Provider::Hermes { model },
            ProviderKind::Ollama | ProviderKind::OpenAi | ProviderKind::Custom => return None,
        })
    }

    pub fn kind(&self) -> ProviderKind {
        match self {
            Provider::ClaudeCode { .. } => ProviderKind::ClaudeCode,
            Provider::Codex { .. } => ProviderKind::Codex,
            Provider::Gemini { .. } => ProviderKind::Gemini,
            Provider::OpenCode { .. } => ProviderKind::OpenCode,
            Provider::Cursor { .. } => ProviderKind::Cursor,
            Provider::Grok { .. } => ProviderKind::Grok,
            Provider::Cline { .. } => ProviderKind::Cline,
            Provider::Hermes { .. } => ProviderKind::Hermes,
            Provider::Custom { .. } => ProviderKind::Custom,
            Provider::Ollama { .. } => ProviderKind::Ollama,
            Provider::OpenAi { .. } => ProviderKind::OpenAi,
        }
    }

    pub fn label(&self) -> &'static str {
        self.kind().label()
    }

    /// The chosen model, if any.
    pub fn model(&self) -> Option<&str> {
        match self {
            Provider::ClaudeCode { model }
            | Provider::Codex { model }
            | Provider::Gemini { model }
            | Provider::OpenCode { model }
            | Provider::Cursor { model }
            | Provider::Grok { model }
            | Provider::Cline { model }
            | Provider::Hermes { model } => model.as_deref(),
            Provider::Ollama { model } | Provider::OpenAi { model, .. } => Some(model),
            Provider::Custom { .. } => None,
        }
    }

    /// "Codex (gpt-6-luna)", or just the label when the provider picks the model.
    pub fn describe(&self) -> String {
        match self.model() {
            Some(model) => format!("{} ({model})", self.label()),
            None => self.label().to_string(),
        }
    }

    /// Whether the agent has tools: reads and changes files, runs commands, and gets Rtveli's
    /// team tools. Chat-only providers don't.
    pub fn has_tools(&self) -> bool {
        !matches!(self, Provider::Ollama { .. } | Provider::OpenAi { .. })
    }

    fn validate(&self) -> Result<(), SpecError> {
        let blank = |s: &str| s.trim().is_empty();
        match self {
            Provider::Custom { command } if blank(command) => Err(SpecError::CommandEmpty),
            Provider::Ollama { model } | Provider::OpenAi { model, .. } if blank(model) => Err(SpecError::ModelEmpty),
            Provider::OpenAi { base_url, .. }
                if !(base_url.starts_with("http://") || base_url.starts_with("https://")) =>
            {
                Err(SpecError::UrlInvalid)
            }
            Provider::OpenAi { api_key_env: Some(var), .. }
                if var.is_empty() || !var.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_') =>
            {
                Err(SpecError::EnvVarInvalid)
            }
            _ => Ok(()),
        }
    }
}

/// Everything the user chooses about an agent: what [`Agent`] holds besides its id.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentSpec {
    /// A short handle, unique per workspace (case-insensitive).
    pub name: String,
    /// Standing instructions: role, style, rules. Sent at the start of every session.
    pub instructions: String,
    pub provider: Provider,
    /// The folder the agent works in. Created when missing.
    pub folder: PathBuf,
    /// Where the agent carries on when its provider's plan hits a limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<Provider>,
    /// How hard it thinks, where the provider lets you choose; `None`: the provider's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub effort: Option<crate::Effort>,
    /// Its avatar; `None`: one picked from its id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<crate::Look>,
    /// Work on a branch of its own, in its own worktree, when its folder is in a git repository.
    #[serde(default)]
    pub isolated: bool,
    /// MCP servers of its own, next to Rtveli's team tools: for agents whose provider takes them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp_servers: Vec<McpServerSpec>,
    /// Its branch merges only once a review approved it as it is.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub needs_review: bool,
    /// It proposes a plan and waits for approval before carrying out what people ask.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub plan_first: bool,
    /// It may use a web browser: the desktop app's browser panel, where the app runs it, or
    /// with [`browse`](Self::browse) the person's own browser.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browser: bool,
    /// With [`browser`](Self::browser): the person's own browser, through Browse's MCP server
    /// (named [`McpServerSpec::BROWSE`]), rather than the browser panel.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub browse: bool,
    /// How many threads it works on at the same time, 1 to 8; more wait their turn. Its main
    /// chat doesn't count. Without a branch of its own, its threads run one at a time anyway:
    /// they'd change the same files.
    #[serde(default = "default_threads_at_once")]
    pub threads_at_once: u8,
    /// How full its context may get, as a percent of the context window, before Rtveli compacts
    /// it between turns; `None`: never by itself (it can still be compacted by hand). Absent
    /// means the default, and `null` never.
    #[serde(default = "default_compact_at")]
    pub compact_at: Option<u8>,
    /// How much it may do without asking a person. Agents made before there was a choice ask first.
    #[serde(default)]
    pub access: Access,
    /// Who may ask it something on a server: everyone, or owners only. Agents' handoffs and
    /// workflows owners made reach it either way.
    #[serde(default)]
    pub asked_by: AskedBy,
}

/// How much an agent may do without asking a person first. Rtveli's team tools and the permission
/// rules answer for themselves in every one, and a turn that plans, or a side question, only looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Access {
    /// Every permission question its provider asks comes to a person.
    #[default]
    AskFirst,
    /// It reads and changes files in its own folder (its worktree, on a branch of its own) without
    /// asking; commands, the network and files elsewhere still ask.
    WorkspaceOnly,
    /// Nothing asks: it does what it decides, except what a refusing rule says no to.
    FullAccess,
}

impl Access {
    pub const ALL: [Access; 3] = [Access::AskFirst, Access::WorkspaceOnly, Access::FullAccess];

    /// Its name in JSON and the database: `workspace_only`.
    pub fn id(self) -> &'static str {
        match self {
            Access::AskFirst => "ask_first",
            Access::WorkspaceOnly => "workspace_only",
            Access::FullAccess => "full_access",
        }
    }

    pub fn parse(id: &str) -> Option<Access> {
        Access::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            Access::AskFirst => "Ask first",
            Access::WorkspaceOnly => "Workspace only",
            Access::FullAccess => "Full access",
        }
    }
}

/// Who may ask an agent something on a server. On this computer everyone is its owner.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskedBy {
    #[default]
    Everyone,
    Owners,
}

impl AskedBy {
    pub const ALL: [AskedBy; 2] = [AskedBy::Everyone, AskedBy::Owners];

    /// Its name in JSON and the database: `owners`.
    pub fn id(self) -> &'static str {
        match self {
            AskedBy::Everyone => "everyone",
            AskedBy::Owners => "owners",
        }
    }

    pub fn parse(id: &str) -> Option<AskedBy> {
        AskedBy::ALL.into_iter().find(|a| a.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            AskedBy::Everyone => "everyone",
            AskedBy::Owners => "owners only",
        }
    }
}

impl AgentSpec {
    /// How many threads an agent works on at once unless told otherwise.
    pub const THREADS_AT_ONCE: u8 = 3;
    /// The most threads an agent may work on at once.
    pub const MAX_THREADS_AT_ONCE: u8 = 8;
    /// How full an agent's context gets before it's compacted, unless told otherwise.
    pub const COMPACT_AT: u8 = 80;
    /// The percents of the context window compacting may be set to start at.
    pub const COMPACT_AT_RANGE: std::ops::RangeInclusive<u8> = 10..=95;
}

fn default_threads_at_once() -> u8 {
    AgentSpec::THREADS_AT_ONCE
}

fn default_compact_at() -> Option<u8> {
    Some(AgentSpec::COMPACT_AT)
}

impl Default for AgentSpec {
    fn default() -> AgentSpec {
        AgentSpec {
            name: String::new(),
            instructions: String::new(),
            provider: Provider::default(),
            folder: PathBuf::new(),
            fallback: None,
            effort: None,
            look: None,
            isolated: false,
            mcp_servers: Vec::new(),
            needs_review: false,
            plan_first: false,
            browser: false,
            browse: false,
            threads_at_once: AgentSpec::THREADS_AT_ONCE,
            compact_at: Some(AgentSpec::COMPACT_AT),
            access: Access::AskFirst,
            asked_by: AskedBy::Everyone,
        }
    }
}

/// A verdict on an isolated agent's branch, as it was at one commit: someone (a person, or
/// another agent) approved it or asked for changes. It holds while the branch stays there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Review {
    pub approved: bool,
    /// What the reviewer said; for changes asked, what to change.
    pub note: String,
    /// Who reviewed, as named then.
    pub by: String,
    /// The branch's commit it was given on.
    pub commit: String,
    pub at: crate::Timestamp,
}

/// An MCP server an agent connects to: a command it starts (`npx -y @modelcontextprotocol/server-github`)
/// or an address it reaches (`https://mcp.example.com/mcp`). Keys stay out of its settings, which
/// every client sees: one started by command gets the secrets the agent may have in its
/// environment, and an address's headers name them as `${NAME}`, filled in only as it starts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpServerSpec {
    /// What its tools are prefixed with: letters, digits, `-` or `_`.
    pub name: String,
    /// The command line, or the address.
    pub source: String,
    /// HTTP headers sent to an address (`Authorization: Bearer ${GITHUB_TOKEN}`), only for one.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub headers: Vec<McpHeader>,
}

/// A header for an MCP server at an address. Its value may name secrets as `${NAME}`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct McpHeader {
    pub name: String,
    pub value: String,
}

/// `template` with each `${NAME}` replaced by `lookup(NAME)`; the first name it can't fill, if
/// any. A `$` not followed by `{NAME}` stays as it is.
pub fn fill_secrets<'a>(template: &str, lookup: impl Fn(&str) -> Option<&'a str>) -> Result<String, String> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        match after.find('}') {
            Some(end) => {
                let name = &after[..end];
                out.push_str(lookup(name).ok_or_else(|| name.to_string())?);
                rest = &after[end + 1..];
            }
            None => {
                out.push_str(&rest[start..]);
                rest = "";
            }
        }
    }
    out.push_str(rest);
    Ok(out)
}

/// The secrets `template` names as `${NAME}`.
pub fn secret_refs(template: &str) -> Vec<&str> {
    template.split("${").skip(1).filter_map(|part| part.split_once('}').map(|(name, _)| name)).collect()
}

impl McpServerSpec {
    /// A server with no headers.
    pub fn new(name: impl Into<String>, source: impl Into<String>) -> McpServerSpec {
        McpServerSpec { name: name.into(), source: source.into(), headers: Vec::new() }
    }

    /// The name Rtveli's own team tools go by.
    pub const RESERVED: &'static str = "rtveli";
    /// The name Browse's server goes by for an agent that may use the browser.
    pub const BROWSE: &'static str = "browse";

    /// Whether it's reached at an address rather than started.
    pub fn is_address(&self) -> bool {
        let source = self.source.trim();
        source.starts_with("http://") || source.starts_with("https://")
    }

    /// Check one server as typed; that each has its own name is the agent's check.
    pub fn validate(&self) -> Result<(), SpecError> {
        let name = self.name.trim();
        if name.is_empty()
            || name.len() > 40
            || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        {
            return Err(SpecError::McpNameInvalid);
        }
        if name.eq_ignore_ascii_case(Self::RESERVED) {
            return Err(SpecError::McpNameReserved);
        }
        let source = self.source.trim();
        if source.is_empty() {
            return Err(SpecError::McpSourceEmpty);
        }
        if self.is_address() && source.contains(char::is_whitespace) {
            return Err(SpecError::UrlInvalid);
        }
        if !self.headers.is_empty() && !self.is_address() {
            return Err(SpecError::McpHeadersNeedAddress);
        }
        let token = |c: char| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c);
        for header in &self.headers {
            if header.name.is_empty() || !header.name.chars().all(token) || header.value.contains(['\r', '\n']) {
                return Err(SpecError::McpHeaderInvalid);
            }
        }
        Ok(())
    }
}

/// An isolated agent's branch: where it forked, and the worktree it works in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    pub agent: AgentId,
    /// The repository's top folder.
    pub repo: PathBuf,
    /// `rtveli/ada`
    pub name: String,
    /// The branch it forked from (`main`), and the commit it forked at.
    pub base_branch: String,
    pub base_commit: String,
    pub worktree: PathBuf,
}

impl AgentSpec {
    /// Whether it uses the person's own browser through Browse.
    pub fn uses_browse(&self) -> bool {
        self.browser && self.browse
    }

    /// Check the fields a user typed. Uniqueness is the store's job.
    pub fn validate(&self) -> Result<(), SpecError> {
        let name = self.name.as_str();
        if name.is_empty() {
            return Err(SpecError::NameEmpty);
        }
        if name.chars().count() > MAX_NAME_LEN {
            return Err(SpecError::NameTooLong);
        }
        // A handle that can follow an `@` in a message: starts with a letter, then letters,
        // digits, `-` or `_`.
        let mut chars = name.chars();
        let starts_with_letter = chars.next().is_some_and(char::is_alphabetic);
        if !starts_with_letter || !chars.all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
            return Err(SpecError::NameInvalid);
        }
        self.provider.validate()?;
        if let Some(fallback) = &self.fallback {
            fallback.validate()?;
            if *fallback == self.provider {
                return Err(SpecError::FallbackSame);
            }
        }
        if !self.folder.is_absolute() {
            return Err(SpecError::FolderNotAbsolute);
        }
        if !(1..=AgentSpec::MAX_THREADS_AT_ONCE).contains(&self.threads_at_once) {
            return Err(SpecError::ThreadsAtOnce);
        }
        if self.compact_at.is_some_and(|at| !AgentSpec::COMPACT_AT_RANGE.contains(&at)) {
            return Err(SpecError::CompactAt);
        }
        for (i, server) in self.mcp_servers.iter().enumerate() {
            server.validate()?;
            if self.mcp_servers[..i].iter().any(|s| s.name.trim().eq_ignore_ascii_case(server.name.trim())) {
                return Err(SpecError::McpNameTaken);
            }
            if self.uses_browse() && server.name.trim().eq_ignore_ascii_case(McpServerSpec::BROWSE) {
                return Err(SpecError::McpNameBrowse);
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SpecError {
    #[error("Give the agent a name.")]
    NameEmpty,
    #[error("Keep the name to {MAX_NAME_LEN} characters or fewer.")]
    NameTooLong,
    #[error("Start the name with a letter, then use only letters, digits, - or _.")]
    NameInvalid,
    #[error("Enter the command that starts the agent program.")]
    CommandEmpty,
    #[error("Enter the model to use, such as llama3.2.")]
    ModelEmpty,
    #[error("Enter the API's address, starting with http:// or https://.")]
    UrlInvalid,
    #[error("Name the environment variable that holds the API key, like OPENAI_API_KEY.")]
    EnvVarInvalid,
    #[error("The fallback must differ from the main provider.")]
    FallbackSame,
    #[error("Choose a full folder path, such as /Users/you/projects/app.")]
    FolderNotAbsolute,
    #[error("Name the MCP server with letters, digits, - or _, like github.")]
    McpNameInvalid,
    #[error("rtveli is the name of Rtveli's own tools: give the MCP server another.")]
    McpNameReserved,
    #[error("Two MCP servers have the same name: give each its own.")]
    McpNameTaken,
    #[error("browse is the name of the browser this agent uses: give the MCP server another.")]
    McpNameBrowse,
    #[error("Enter the command that starts the MCP server, or its address.")]
    McpSourceEmpty,
    #[error("Headers go only with an MCP server reached at an address.")]
    McpHeadersNeedAddress,
    #[error("Name each header with letters, digits or -, like Authorization, and keep its value on one line.")]
    McpHeaderInvalid,
    #[error("An agent works on 1 to {} threads at once.", AgentSpec::MAX_THREADS_AT_ONCE)]
    ThreadsAtOnce,
    #[error(
        "Compact the context when it's between {}% and {}% full.",
        AgentSpec::COMPACT_AT_RANGE.start(),
        AgentSpec::COMPACT_AT_RANGE.end()
    )]
    CompactAt,
}

/// A named AI worker with a role.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub id: AgentId,
    #[serde(flatten)]
    pub spec: AgentSpec,
}

impl Agent {
    pub fn name(&self) -> &str {
        &self.spec.name
    }

    /// Its avatar: the one chosen, or the one its id gives.
    pub fn look(&self) -> crate::Look {
        self.spec.look.unwrap_or_else(|| crate::Look::for_id(self.id.0))
    }

    /// The first line of the instructions, as a one-line role ("You fix failing tests.").
    pub fn role(&self) -> &str {
        self.spec.instructions.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(name: &str) -> AgentSpec {
        AgentSpec { name: name.into(), folder: PathBuf::from("/tmp/ada"), ..AgentSpec::default() }
    }

    #[test]
    fn names_are_mentionable_handles() {
        assert_eq!(spec("Ada").validate(), Ok(()));
        assert_eq!(spec("code-reviewer_2").validate(), Ok(()));
        assert_eq!(spec("ნინო").validate(), Ok(()), "non-Latin letters are fine");
        assert_eq!(spec("").validate(), Err(SpecError::NameEmpty));
        assert_eq!(spec("2fast").validate(), Err(SpecError::NameInvalid));
        assert_eq!(spec("Ada Lovelace").validate(), Err(SpecError::NameInvalid));
        assert_eq!(spec(&"a".repeat(MAX_NAME_LEN + 1)).validate(), Err(SpecError::NameTooLong));
    }

    #[test]
    fn custom_commands_and_folders_are_checked() {
        let custom = AgentSpec { provider: Provider::Custom { command: "  ".into() }, ..spec("Ada") };
        assert_eq!(custom.validate(), Err(SpecError::CommandEmpty));
        let ollama = AgentSpec { provider: Provider::Ollama { model: " ".into() }, ..spec("Ada") };
        assert_eq!(ollama.validate(), Err(SpecError::ModelEmpty));
        let relative = AgentSpec { folder: "work/ada".into(), ..spec("Ada") };
        assert_eq!(relative.validate(), Err(SpecError::FolderNotAbsolute));
    }

    #[test]
    fn openai_endpoints_and_fallbacks_are_checked() {
        let api = |base_url: &str, key: Option<&str>| Provider::OpenAi {
            base_url: base_url.into(),
            model: "gpt-x".into(),
            api_key_env: key.map(String::from),
        };
        let with = |provider| AgentSpec { provider, ..spec("Ada") };
        assert_eq!(with(api("https://api.example.com/v1", Some("EXAMPLE_KEY"))).validate(), Ok(()));
        assert_eq!(with(api("api.example.com", None)).validate(), Err(SpecError::UrlInvalid));
        assert_eq!(with(api("http://localhost:1234/v1", Some("sk-123"))).validate(), Err(SpecError::EnvVarInvalid));

        let same = AgentSpec { fallback: Some(Provider::default()), ..spec("Ada") };
        assert_eq!(same.validate(), Err(SpecError::FallbackSame));
        let codex = AgentSpec { fallback: Some(Provider::Codex { model: Some("gpt-6-luna".into()) }), ..spec("Ada") };
        assert_eq!(codex.validate(), Ok(()));
    }

    #[test]
    fn a_server_named_browse_is_refused_while_the_browser_is_on() {
        let browse = McpServerSpec::new("Browse", "browse mcp");
        let by_hand = AgentSpec { mcp_servers: vec![browse], ..spec("Ada") };
        assert_eq!(by_hand.validate(), Ok(()), "without the browser, the name is free");
        let panel = AgentSpec { browser: true, ..by_hand.clone() };
        assert_eq!(panel.validate(), Ok(()), "the browser panel doesn't take the name");
        let both = AgentSpec { browser: true, browse: true, ..by_hand };
        assert_eq!(both.validate(), Err(SpecError::McpNameBrowse));
        // Off, it is left out of the JSON, so clients that don't know it read the same agent.
        let json = serde_json::to_value(spec("Ada")).unwrap();
        assert!(json.get("browser").is_none());
        let on = serde_json::to_value(AgentSpec { browser: true, ..spec("Ada") }).unwrap();
        assert_eq!(on["browser"], true);
    }

    #[test]
    fn compacting_starts_at_80_percent_unless_set_and_null_means_never() {
        let mut json = serde_json::to_value(spec("Ada")).unwrap();
        assert_eq!(json["compact_at"], 80);
        json.as_object_mut().unwrap().remove("compact_at");
        assert_eq!(serde_json::from_value::<AgentSpec>(json.clone()).unwrap().compact_at, Some(80), "older clients");
        json["compact_at"] = serde_json::Value::Null;
        assert_eq!(serde_json::from_value::<AgentSpec>(json).unwrap().compact_at, None);
        assert_eq!(AgentSpec { compact_at: Some(5), ..spec("Ada") }.validate(), Err(SpecError::CompactAt));
        assert_eq!(AgentSpec { compact_at: None, ..spec("Ada") }.validate(), Ok(()));
    }

    #[test]
    fn agents_from_older_clients_ask_first_and_anyone_may_ask_them() {
        let mut json = serde_json::to_value(spec("Ada")).unwrap();
        assert_eq!((json["access"].as_str(), json["asked_by"].as_str()), (Some("ask_first"), Some("everyone")));
        let object = json.as_object_mut().unwrap();
        object.remove("access");
        object.remove("asked_by");
        let older: AgentSpec = serde_json::from_value(json).unwrap();
        assert_eq!((older.access, older.asked_by), (Access::AskFirst, AskedBy::Everyone));
        let set = AgentSpec { access: Access::FullAccess, asked_by: AskedBy::Owners, ..spec("Ada") };
        let json = serde_json::to_value(&set).unwrap();
        assert_eq!((json["access"].as_str(), json["asked_by"].as_str()), (Some("full_access"), Some("owners")));
        for access in Access::ALL {
            assert_eq!(Access::parse(access.id()), Some(access));
        }
        for asked_by in AskedBy::ALL {
            assert_eq!(AskedBy::parse(asked_by.id()), Some(asked_by));
        }
    }

    #[test]
    fn providers_serialize_with_a_kind_tag() {
        let json = serde_json::to_string(&Provider::Custom { command: "my-agent --acp".into() }).unwrap();
        assert_eq!(json, r#"{"kind":"custom","command":"my-agent --acp"}"#);
        // M1 and M2 stored presets without a model; they read back as "the provider's default".
        assert_eq!(serde_json::from_str::<Provider>(r#"{"kind":"codex"}"#).unwrap(), Provider::Codex { model: None });
        let luna = Provider::Codex { model: Some("gpt-6-luna".into()) };
        assert_eq!(serde_json::to_string(&luna).unwrap(), r#"{"kind":"codex","model":"gpt-6-luna"}"#);
        assert_eq!(luna.describe(), "Codex (gpt-6-luna)");
        assert_eq!(Provider::default().describe(), "Claude Code");
    }

    #[test]
    fn agent_programs_are_built_from_their_kind_and_named_plainly() {
        let programs: Vec<ProviderKind> = ProviderKind::ALL.into_iter().filter(|k| k.is_program()).collect();
        assert_eq!(programs.len(), 8);
        for kind in programs {
            let provider = Provider::program(kind, Some("m".into())).unwrap();
            assert_eq!((provider.kind(), provider.model()), (kind, Some("m")));
            assert!(provider.has_tools() && kind.install_hint().is_some(), "{kind:?}");
            let json = serde_json::to_value(provider).unwrap();
            assert_eq!(json["kind"], serde_json::to_value(kind).unwrap());
        }
        for kind in ProviderKind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.id(), "the id is the JSON name");
        }
        assert_eq!(Provider::program(ProviderKind::Ollama, Some("m".into())), None);
        assert!(ProviderKind::Grok.has_effort() && !ProviderKind::OpenCode.has_effort());
    }

    #[test]
    fn headers_go_with_addresses_and_name_secrets() {
        let header = |value: &str| McpHeader { name: "Authorization".into(), value: value.into() };
        let mut github = McpServerSpec::new("github", "https://api.githubcopilot.com/mcp/");
        github.headers = vec![header("Bearer ${GITHUB_TOKEN}")];
        assert_eq!(github.validate(), Ok(()));
        let mut started = McpServerSpec::new("git", "uvx mcp-server-git");
        started.headers = vec![header("x")];
        assert_eq!(started.validate(), Err(SpecError::McpHeadersNeedAddress));
        github.headers = vec![McpHeader { name: "Bad Name".into(), value: "x".into() }];
        assert_eq!(github.validate(), Err(SpecError::McpHeaderInvalid));
        // Old JSON, without headers, still reads; none written when there are none.
        let old: McpServerSpec = serde_json::from_str(r#"{"name":"git","source":"uvx mcp-server-git"}"#).unwrap();
        assert_eq!(serde_json::to_string(&old).unwrap(), r#"{"name":"git","source":"uvx mcp-server-git"}"#);

        let lookup = |name: &str| (name == "GITHUB_TOKEN").then_some("ghp-1");
        assert_eq!(fill_secrets("Bearer ${GITHUB_TOKEN}", lookup), Ok("Bearer ghp-1".to_string()));
        assert_eq!(fill_secrets("${OTHER} and ${GITHUB_TOKEN}", lookup), Err("OTHER".to_string()));
        assert_eq!(fill_secrets("costs $5, ${unclosed", lookup), Ok("costs $5, ${unclosed".to_string()));
        assert_eq!(secret_refs("${A}:${B} ${"), ["A", "B"]);
    }
}
