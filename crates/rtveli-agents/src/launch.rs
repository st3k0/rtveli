use std::path::PathBuf;

use rtveli_model::Provider;

/// Claude Code's ACP adapter. Pinned, so an adapter release never changes behaviour silently.
pub const CLAUDE_ACP_PACKAGE: &str = "@agentclientprotocol/claude-agent-acp@0.101.0";
/// Codex's ACP adapter, pinned for the same reason.
pub const CODEX_ACP_PACKAGE: &str = "@zed-industries/codex-acp@0.16.0";
/// Where Ollama listens unless `OLLAMA_HOST` says otherwise.
pub const OLLAMA_DEFAULT_URL: &str = "http://localhost:11434";

/// How to start one agent session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// An agent program spoken to over ACP.
    Acp(AcpLaunch),
    /// A model behind Ollama's HTTP API.
    Ollama(OllamaLaunch),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AcpLaunch {
    pub program: String,
    pub args: Vec<String>,
    /// The folder the agent works in; also the program's working directory.
    pub cwd: PathBuf,
    /// MCP servers the agent should connect to for this session.
    pub mcp_servers: Vec<McpServer>,
}

/// An MCP server the agent starts itself, over stdio.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct McpServer {
    /// The server's name; agents prefix its tools with it (`mcp__rtveli__handoff`).
    pub name: String,
    pub command: PathBuf,
    pub args: Vec<String>,
    pub env: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OllamaLaunch {
    /// The server, such as `http://localhost:11434`.
    pub base_url: String,
    pub model: String,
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
        let npx = |package: &str| {
            Launch::Acp(AcpLaunch {
                program: "npx".into(),
                args: vec!["-y".into(), package.into()],
                cwd: cwd.clone(),
                mcp_servers: Vec::new(),
            })
        };
        match provider {
            Provider::ClaudeCode => Ok(npx(CLAUDE_ACP_PACKAGE)),
            Provider::Codex => Ok(npx(CODEX_ACP_PACKAGE)),
            Provider::Custom { command } => {
                let mut words = shell_words::split(command).map_err(|_| LaunchError::BadQuoting)?.into_iter();
                let program = words.next().ok_or(LaunchError::EmptyCommand)?;
                Ok(Launch::Acp(AcpLaunch { program, args: words.collect(), cwd, mcp_servers: Vec::new() }))
            }
            Provider::Ollama { model } => {
                Ok(Launch::Ollama(OllamaLaunch { base_url: ollama_url(), model: model.clone() }))
            }
        }
    }

    /// Give the session an MCP server. Providers without tools (Ollama) ignore it.
    pub fn with_mcp_server(mut self, server: McpServer) -> Launch {
        if let Launch::Acp(acp) = &mut self {
            acp.mcp_servers.push(server);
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
    use super::*;

    fn acp(launch: Launch) -> AcpLaunch {
        match launch {
            Launch::Acp(acp) => acp,
            Launch::Ollama(o) => panic!("not an ACP launch: {o:?}"),
        }
    }

    #[test]
    fn presets_run_their_pinned_adapter_through_npx() {
        let launch = acp(Launch::for_provider(&Provider::ClaudeCode, "/w").unwrap());
        assert_eq!(launch.program, "npx");
        assert_eq!(launch.args, ["-y", CLAUDE_ACP_PACKAGE]);
        assert_eq!(launch.cwd, PathBuf::from("/w"));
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
    fn mcp_servers_go_to_acp_sessions_only() {
        let server = McpServer { name: "rtveli".into(), command: "/bin/hub".into(), args: vec![], env: vec![] };
        let claude = Launch::for_provider(&Provider::ClaudeCode, "/w").unwrap().with_mcp_server(server.clone());
        assert_eq!(acp(claude).mcp_servers, std::slice::from_ref(&server));
        let ollama = Launch::for_provider(&Provider::Ollama { model: "llama3.2".into() }, "/w").unwrap();
        assert!(matches!(ollama.with_mcp_server(server), Launch::Ollama(o) if o.model == "llama3.2"));
    }
}
