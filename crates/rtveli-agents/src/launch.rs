use std::path::PathBuf;

use rtveli_model::Provider;

/// Claude Code's ACP adapter. Pinned, so an adapter release never changes behaviour silently.
pub const CLAUDE_ACP_PACKAGE: &str = "@agentclientprotocol/claude-agent-acp@0.101.0";
/// Codex's ACP adapter, pinned for the same reason.
pub const CODEX_ACP_PACKAGE: &str = "@zed-industries/codex-acp@0.16.0";

/// How to start one agent program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Launch {
    pub program: String,
    pub args: Vec<String>,
    /// The folder the agent works in; also the program's working directory.
    pub cwd: PathBuf,
}

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum LaunchError {
    #[error("The command is empty.")]
    EmptyCommand,
    #[error("The command has an unmatched quote.")]
    BadQuoting,
}

impl Launch {
    /// The program that runs `provider`, working in `cwd`.
    pub fn for_provider(provider: &Provider, cwd: impl Into<PathBuf>) -> Result<Launch, LaunchError> {
        let cwd = cwd.into();
        let npx =
            |package: &str| Launch { program: "npx".into(), args: vec!["-y".into(), package.into()], cwd: cwd.clone() };
        match provider {
            Provider::ClaudeCode => Ok(npx(CLAUDE_ACP_PACKAGE)),
            Provider::Codex => Ok(npx(CODEX_ACP_PACKAGE)),
            Provider::Custom { command } => {
                let mut words = shell_words::split(command).map_err(|_| LaunchError::BadQuoting)?.into_iter();
                let program = words.next().ok_or(LaunchError::EmptyCommand)?;
                Ok(Launch { program, args: words.collect(), cwd })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_run_their_pinned_adapter_through_npx() {
        let launch = Launch::for_provider(&Provider::ClaudeCode, "/w").unwrap();
        assert_eq!(
            (launch.program.as_str(), launch.args.as_slice()),
            ("npx", ["-y".to_string(), CLAUDE_ACP_PACKAGE.into()].as_slice())
        );
        assert_eq!(launch.cwd, PathBuf::from("/w"));
    }

    #[test]
    fn custom_commands_split_like_a_shell() {
        let custom = Provider::Custom { command: r#"/opt/my agent/bin --name "Ada L" -v"#.into() };
        assert_eq!(Launch::for_provider(&custom, "/w").unwrap().args, ["agent/bin", "--name", "Ada L", "-v"]);
        let quoted = Provider::Custom { command: r#""/opt/my agent/bin" --acp"#.into() };
        assert_eq!(Launch::for_provider(&quoted, "/w").unwrap().program, "/opt/my agent/bin");
        let broken = Provider::Custom { command: r#"agent "oops"#.into() };
        assert_eq!(Launch::for_provider(&broken, "/w"), Err(LaunchError::BadQuoting));
        let empty = Provider::Custom { command: "  ".into() };
        assert_eq!(Launch::for_provider(&empty, "/w"), Err(LaunchError::EmptyCommand));
    }
}
