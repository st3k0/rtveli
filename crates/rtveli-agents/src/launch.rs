use std::path::PathBuf;

use rtveli_model::{Access, Effort, Provider};

/// Claude Code's ACP adapter. Pinned, so an adapter release never changes behaviour silently.
pub const CLAUDE_ACP_PACKAGE: &str = "@agentclientprotocol/claude-agent-acp@0.101.0";
/// The Gemini CLI, which speaks ACP itself with `--acp`. Pinned for the same reason.
pub const GEMINI_CLI_PACKAGE: &str = "@google/gemini-cli@0.67.0";
/// Codex runs as the user's own `codex` program, in app-server mode.
pub const CODEX_PROGRAM: &str = "codex";
/// These run as the user's own installed programs, with their own sign-in and settings.
pub const OPENCODE_PROGRAM: &str = "opencode";
/// Cursor's installer also adds it as `agent`; `cursor-agent` can't be another program's.
pub const CURSOR_PROGRAM: &str = "cursor-agent";
pub const GROK_PROGRAM: &str = "grok";
pub const CLINE_PROGRAM: &str = "cline";
pub const HERMES_PROGRAM: &str = "hermes";
/// Where Ollama listens unless `OLLAMA_HOST` says otherwise.
pub const OLLAMA_DEFAULT_URL: &str = "http://localhost:11434";

/// Environment variables Rtveli adds for a program it starts: secrets from the vault, and an
/// account's sign-in. Names in `unset` are taken out of what the program would inherit, for a
/// sign-in that another variable would override (an empty value isn't always read as unset). Its
/// `Debug` shows the names only, so a launch can be logged without its values.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Env {
    vars: Vec<(String, String)>,
    unset: Vec<String>,
}

impl Env {
    pub fn new(vars: impl IntoIterator<Item = (String, String)>) -> Env {
        Env { vars: vars.into_iter().collect(), unset: Vec::new() }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&str, &str)> {
        self.vars.iter().map(|(name, value)| (name.as_str(), value.as_str()))
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.iter().find(|(n, _)| *n == name).map(|(_, value)| value)
    }

    pub fn is_empty(&self) -> bool {
        self.vars.is_empty() && self.unset.is_empty()
    }

    pub fn push(&mut self, name: impl Into<String>, value: impl Into<String>) {
        self.vars.push((name.into(), value.into()));
    }

    /// Set `name` to `value`, replacing what it had.
    pub fn set(&mut self, name: impl Into<String>, value: impl Into<String>) {
        let name = name.into();
        self.vars.retain(|(n, _)| *n != name);
        self.unset.retain(|n| *n != name);
        self.vars.push((name, value.into()));
    }

    /// Leave `name` out of the program's environment, even where Rtveli itself has it.
    pub fn unset(&mut self, name: impl Into<String>) {
        let name = name.into();
        self.vars.retain(|(n, _)| *n != name);
        if !self.unset.contains(&name) {
            self.unset.push(name);
        }
    }

    /// The names left out of the program's environment.
    pub fn unset_names(&self) -> impl Iterator<Item = &str> {
        self.unset.iter().map(String::as_str)
    }

    /// Give a command this environment: the names left out, then the variables.
    pub fn apply(&self, command: &mut std::process::Command) {
        for name in &self.unset {
            command.env_remove(name);
        }
        command.envs(self.iter());
    }

    /// Hides these values in text, by name.
    pub fn redactor(&self) -> rtveli_model::Redactor {
        rtveli_model::Redactor::new(self.iter())
    }
}

impl From<Vec<(String, String)>> for Env {
    fn from(vars: Vec<(String, String)>) -> Env {
        Env::new(vars)
    }
}

impl std::fmt::Debug for Env {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let unset = self.unset.iter().map(|name| format!("-{name}"));
        f.debug_list().entries(self.vars.iter().map(|(name, _)| name.clone()).chain(unset)).finish()
    }
}

/// How to start one agent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// An agent program spoken to over ACP.
    Acp(AcpLaunch),
    /// The user's `codex`, spoken to over its app-server protocol.
    Codex(CodexLaunch),
    /// A model behind an HTTP chat API.
    Http(HttpLaunch),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpLaunch {
    pub program: String,
    pub args: Vec<String>,
    /// The folder the agent works in; also the program's working directory.
    pub cwd: PathBuf,
    /// MCP servers the agent should connect to for this session.
    pub mcp_servers: Vec<McpServer>,
    /// The model to select, through the session's `model` config option.
    pub model: Option<String>,
    /// How hard it thinks, through the session's `thought_level` config option, if it has one.
    pub effort: Option<Effort>,
    /// A session to pick up again, if the agent can; else a new one opens.
    pub resume: Option<String>,
    /// Added to the program's environment.
    pub env: Env,
    /// How much it may do without asking, through the session's modes where it has them.
    pub access: Access,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CodexLaunch {
    pub program: String,
    pub cwd: PathBuf,
    pub mcp_servers: Vec<McpServer>,
    pub model: Option<String>,
    /// Codex's reasoning effort.
    pub effort: Option<Effort>,
    /// A thread to pick up again; else a new one starts.
    pub resume: Option<String>,
    /// Added to the program's environment.
    pub env: Env,
    /// How much it may do without asking: Codex's approval policy and sandbox.
    pub access: Access,
}

/// An MCP server for the agent: one it starts itself, over stdio, or one it reaches at an
/// address (streamable HTTP). Its name prefixes its tools (`mcp__rtveli__handoff`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum McpServer {
    Stdio {
        name: String,
        command: PathBuf,
        args: Vec<String>,
        env: Env,
    },
    /// `headers` go with each request; their values hold secrets, so they print by name only.
    Http {
        name: String,
        url: String,
        headers: Env,
    },
}

impl McpServer {
    pub fn name(&self) -> &str {
        match self {
            McpServer::Stdio { name, .. } | McpServer::Http { name, .. } => name,
        }
    }

    /// An agent's own server: its address, or its command line split as a shell would. An
    /// address's headers are as written, `${NAME}` and all: the caller fills them in.
    pub fn from_spec(spec: &rtveli_model::McpServerSpec) -> Result<McpServer, LaunchError> {
        let name = spec.name.trim().to_string();
        if spec.is_address() {
            let headers = Env::new(spec.headers.iter().map(|h| (h.name.clone(), h.value.clone())));
            return Ok(McpServer::Http { name, url: spec.source.trim().to_string(), headers });
        }
        let mut words = shell_words::split(&spec.source).map_err(|_| LaunchError::BadQuoting)?.into_iter();
        let command = words.next().ok_or(LaunchError::EmptyCommand)?;
        Ok(McpServer::Stdio { name, command: PathBuf::from(command), args: words.collect(), env: Env::default() })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HttpLaunch {
    pub api: HttpApi,
    /// The server, such as `http://localhost:11434` or `https://api.openai.com/v1`.
    pub base_url: String,
    pub model: String,
    /// The variable holding the API key, if the API needs one: looked up in `env` (the vault)
    /// first, then in Rtveli's environment.
    pub api_key_env: Option<String>,
    pub env: Env,
}

/// Which HTTP chat API a server speaks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HttpApi {
    /// Ollama's `/api/chat`, newline-delimited JSON.
    Ollama,
    /// OpenAI's `/chat/completions`, server-sent events.
    OpenAi,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LaunchError {
    #[error("The command is empty.")]
    EmptyCommand,
    #[error("The command has an unmatched quote.")]
    BadQuoting,
}

impl Launch {
    /// How to run `provider`, working in `cwd`.
    pub fn for_provider(provider: &Provider, cwd: impl Into<PathBuf>) -> Result<Launch, LaunchError> {
        let cwd = cwd.into();
        let acp = |program: &str, args: &[&str], model: &Option<String>| {
            Launch::Acp(AcpLaunch {
                program: program.into(),
                args: args.iter().map(|a| (*a).to_string()).collect(),
                cwd: cwd.clone(),
                mcp_servers: Vec::new(),
                model: model.clone(),
                effort: None,
                resume: None,
                env: Env::default(),
                access: Access::AskFirst,
            })
        };
        match provider {
            Provider::ClaudeCode { model } => Ok(acp("npx", &["-y", CLAUDE_ACP_PACKAGE], model)),
            Provider::Gemini { model } => Ok(acp("npx", &["-y", GEMINI_CLI_PACKAGE, "--acp"], model)),
            Provider::OpenCode { model } => Ok(acp(OPENCODE_PROGRAM, &["acp"], model)),
            Provider::Cursor { model } => Ok(acp(CURSOR_PROGRAM, &["acp"], model)),
            Provider::Grok { model } => Ok(acp(GROK_PROGRAM, &["agent", "stdio"], model)),
            Provider::Cline { model } => Ok(acp(CLINE_PROGRAM, &["--acp"], model)),
            Provider::Hermes { model } => Ok(acp(HERMES_PROGRAM, &["acp"], model)),
            Provider::Codex { model } => Ok(Launch::Codex(CodexLaunch {
                program: CODEX_PROGRAM.into(),
                cwd,
                mcp_servers: Vec::new(),
                model: model.clone(),
                effort: None,
                resume: None,
                env: Env::default(),
                access: Access::AskFirst,
            })),
            Provider::Custom { command } => {
                let mut words = shell_words::split(command).map_err(|_| LaunchError::BadQuoting)?.into_iter();
                let program = words.next().ok_or(LaunchError::EmptyCommand)?;
                Ok(Launch::Acp(AcpLaunch {
                    program,
                    args: words.collect(),
                    cwd,
                    mcp_servers: Vec::new(),
                    model: None,
                    effort: None,
                    resume: None,
                    env: Env::default(),
                    access: Access::AskFirst,
                }))
            }
            Provider::Ollama { model } => Ok(Launch::Http(HttpLaunch {
                api: HttpApi::Ollama,
                base_url: ollama_url(),
                model: model.clone(),
                api_key_env: None,
                env: Env::default(),
            })),
            Provider::OpenAi { base_url, model, api_key_env } => Ok(Launch::Http(HttpLaunch {
                api: HttpApi::OpenAi,
                base_url: base_url.trim_end_matches('/').to_string(),
                model: model.clone(),
                api_key_env: api_key_env.clone(),
                env: Env::default(),
            })),
        }
    }

    /// Think this hard, where the agent lets us choose. Chat-only providers ignore it.
    pub fn with_effort(mut self, effort: Option<Effort>) -> Launch {
        match &mut self {
            Launch::Acp(acp) => acp.effort = effort,
            Launch::Codex(codex) => codex.effort = effort,
            Launch::Http(_) => {}
        }
        self
    }

    /// How much it may do without asking, where its provider has a mode for it. Chat-only
    /// providers have no tools, so nothing to ask about.
    pub fn with_access(mut self, access: Access) -> Launch {
        match &mut self {
            Launch::Acp(acp) => acp.access = access,
            Launch::Codex(codex) => codex.access = access,
            Launch::Http(_) => {}
        }
        self
    }

    /// Pick up this session again, where the agent can. Chat-only providers ignore it.
    pub fn with_resume(mut self, session: Option<String>) -> Launch {
        match &mut self {
            Launch::Acp(acp) => acp.resume = session,
            Launch::Codex(codex) => codex.resume = session,
            Launch::Http(_) => {}
        }
        self
    }

    /// Add these variables to the program's environment; a chat API looks its key up in them.
    pub fn with_env(mut self, env: Env) -> Launch {
        match &mut self {
            Launch::Acp(acp) => acp.env = env,
            Launch::Codex(codex) => codex.env = env,
            Launch::Http(http) => http.env = env,
        }
        self
    }

    /// Give the session an MCP server. Chat-only providers ignore it.
    pub fn with_mcp_server(mut self, server: McpServer) -> Launch {
        match &mut self {
            Launch::Acp(acp) => acp.mcp_servers.push(server),
            Launch::Codex(codex) => codex.mcp_servers.push(server),
            Launch::Http(_) => {}
        }
        self
    }
}

/// `OLLAMA_HOST` as Ollama reads it (`host:port` or a URL), or the default.
fn ollama_url() -> String {
    match std::env::var("OLLAMA_HOST") {
        Ok(host) if host.starts_with("http://") || host.starts_with("https://") => host.trim_end_matches('/').into(),
        Ok(host) if !host.trim().is_empty() => format!("http://{}", host.trim()),
        _ => OLLAMA_DEFAULT_URL.into(),
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn a_name_left_out_is_gone_from_the_program_even_when_rtveli_has_it() {
        let mut env = super::Env::new([("KEEP".to_string(), "kept".to_string())]);
        env.unset("HOME");
        env.unset("KEEP_TOO");
        env.set("KEEP_TOO", "back");
        let mut command = std::process::Command::new("sh");
        command.args(["-c", r#"printf '%s|%s|%s' "${HOME-unset}" "$KEEP" "$KEEP_TOO""#]);
        env.apply(&mut command);
        let out = command.output().unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), "unset|kept|back");
    }

    use super::*;

    fn acp(launch: Launch) -> AcpLaunch {
        match launch {
            Launch::Acp(acp) => acp,
            other => panic!("not an ACP launch: {other:?}"),
        }
    }

    #[test]
    fn presets_run_their_pinned_programs_with_the_chosen_model() {
        let claude = acp(Launch::for_provider(&Provider::default(), "/w").unwrap());
        assert_eq!(claude.program, "npx");
        assert_eq!(claude.args, ["-y", CLAUDE_ACP_PACKAGE]);
        assert_eq!((claude.cwd, claude.model), (PathBuf::from("/w"), None));

        let gemini = acp(Launch::for_provider(&Provider::Gemini { model: Some("gemini-3-pro".into()) }, "/w").unwrap());
        assert_eq!(gemini.args.last().map(String::as_str), Some("--acp"));
        assert_eq!(gemini.model.as_deref(), Some("gemini-3-pro"));

        let codex = Launch::for_provider(&Provider::Codex { model: Some("gpt-6-luna".into()) }, "/w").unwrap();
        assert!(
            matches!(codex, Launch::Codex(c) if c.program == CODEX_PROGRAM && c.model.as_deref() == Some("gpt-6-luna"))
        );
    }

    #[test]
    fn installed_programs_run_in_acp_mode() {
        let run = |provider: Provider| {
            let launch = acp(Launch::for_provider(&provider, "/w").unwrap());
            (launch.program, launch.args.join(" "), launch.model)
        };
        let grok = Some("grok-4.7".to_string());
        assert_eq!(run(Provider::OpenCode { model: None }), ("opencode".into(), "acp".into(), None));
        assert_eq!(run(Provider::Cursor { model: None }), ("cursor-agent".into(), "acp".into(), None));
        assert_eq!(run(Provider::Grok { model: grok.clone() }), ("grok".into(), "agent stdio".into(), grok));
        assert_eq!(run(Provider::Cline { model: None }), ("cline".into(), "--acp".into(), None));
        assert_eq!(run(Provider::Hermes { model: None }), ("hermes".into(), "acp".into(), None));
    }

    #[test]
    fn custom_commands_split_like_a_shell() {
        let custom = Provider::Custom { command: r#"/opt/my agent/bin --name "Ada L" -v"#.into() };
        assert_eq!(acp(Launch::for_provider(&custom, "/w").unwrap()).args, ["agent/bin", "--name", "Ada L", "-v"]);
        let quoted = Provider::Custom { command: r#""/opt/my agent/bin" --acp"#.into() };
        assert_eq!(acp(Launch::for_provider(&quoted, "/w").unwrap()).program, "/opt/my agent/bin");
        let broken = Provider::Custom { command: r#"agent "oops"#.into() };
        assert_eq!(Launch::for_provider(&broken, "/w"), Err(LaunchError::BadQuoting));
        let empty = Provider::Custom { command: "  ".into() };
        assert_eq!(Launch::for_provider(&empty, "/w"), Err(LaunchError::EmptyCommand));
    }

    #[test]
    fn http_providers_speak_their_api() {
        let openai = Provider::OpenAi {
            base_url: "https://api.example.com/v1/".into(),
            model: "gpt-x".into(),
            api_key_env: Some("EXAMPLE_KEY".into()),
        };
        let Launch::Http(http) = Launch::for_provider(&openai, "/w").unwrap() else { panic!("not HTTP") };
        assert_eq!((http.api, http.base_url.as_str()), (HttpApi::OpenAi, "https://api.example.com/v1"));
        let ollama = Launch::for_provider(&Provider::Ollama { model: "llama3.2".into() }, "/w").unwrap();
        assert!(matches!(ollama, Launch::Http(h) if h.api == HttpApi::Ollama && h.model == "llama3.2"));
    }

    #[test]
    fn an_env_names_its_variables_but_never_shows_their_values() {
        let env = Env::new([("OPENAI_API_KEY".to_string(), "sk-secret-value".to_string())]);
        let launch = Launch::for_provider(&Provider::default(), "/w").unwrap().with_env(env.clone());
        let shown = format!("{launch:?}");
        assert!(shown.contains("OPENAI_API_KEY") && !shown.contains("sk-secret-value"), "{shown}");
        assert_eq!(acp(launch).env.get("OPENAI_API_KEY"), Some("sk-secret-value"));
    }

    #[test]
    fn mcp_servers_go_to_agents_with_tools_only() {
        let server =
            McpServer::Stdio { name: "rtveli".into(), command: "/bin/hub".into(), args: vec![], env: Env::default() };
        let claude = Launch::for_provider(&Provider::default(), "/w").unwrap().with_mcp_server(server.clone());
        assert_eq!(acp(claude).mcp_servers, std::slice::from_ref(&server));
        let codex =
            Launch::for_provider(&Provider::Codex { model: None }, "/w").unwrap().with_mcp_server(server.clone());
        assert!(matches!(codex, Launch::Codex(c) if c.mcp_servers.len() == 1));
        let ollama = Launch::for_provider(&Provider::Ollama { model: "x".into() }, "/w").unwrap();
        assert!(matches!(ollama.with_mcp_server(server), Launch::Http(_)));
    }
}
