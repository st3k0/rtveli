//! Browse (<https://opencode.ai/product/browse>): an MCP server, started as `browse mcp`, that
//! lets an agent use the person's own browser through a browser extension. Rtveli doesn't
//! install it; it finds the program and hands it to the agents allowed to browse.

use std::path::PathBuf;

use crate::checkup::System;
use crate::launch::McpServer;

/// The program, and the name its tools go by (`mcp__browse__execute`).
pub const PROGRAM: &str = "browse";
pub const NAME: &str = rtveli_model::McpServerSpec::BROWSE;
/// Where to install it and its browser extension.
pub const INSTALL_PAGE: &str = "https://opencode.ai/product/browse";

/// How long an agent waits on one of its tools. Its hand-back waits up to ten minutes for the
/// person to sign in and press Continue; Codex's own limit, a minute, would cut that short.
pub const TOOL_TIMEOUT_SECS: u64 = 11 * 60;

/// Where Browse is installed: on the PATH, or where its installer puts it. An app opened from
/// the Dock or Finder doesn't get the PATH a terminal has, so `~/.local/bin` is looked in too.
pub fn locate(system: &dyn System) -> Option<PathBuf> {
    let file = format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX);
    let on_path = system.env("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    let installed =
        [system.env("XDG_BIN_HOME").map(PathBuf::from), system.home().map(|h| h.join(".local").join("bin"))];
    on_path
        .into_iter()
        .chain(installed.into_iter().flatten())
        .filter(|dir| dir.is_absolute())
        .map(|dir| dir.join(&file))
        .find(|path| system.exists(path))
}

/// Browse's server for an agent, from where it's installed.
pub fn server(program: PathBuf) -> McpServer {
    McpServer::Stdio { name: NAME.to_string(), command: program, args: vec!["mcp".into()], env: Vec::new() }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::Path;

    use super::*;
    use crate::checkup::Ran;

    #[derive(Default)]
    struct Fake {
        env: HashMap<&'static str, String>,
        files: Vec<PathBuf>,
    }

    impl System for Fake {
        fn run(&self, _program: &str, _args: &[&str]) -> Ran {
            Ran::Missing
        }
        fn env(&self, var: &str) -> Option<String> {
            self.env.get(var).cloned()
        }
        fn exists(&self, path: &Path) -> bool {
            self.files.iter().any(|f| f == path)
        }
        fn home(&self) -> Option<PathBuf> {
            Some(PathBuf::from("/home/nino"))
        }
    }

    fn program(dir: &str) -> PathBuf {
        Path::new(dir).join(format!("{PROGRAM}{}", std::env::consts::EXE_SUFFIX))
    }

    #[test]
    fn browse_is_found_on_the_path_or_where_its_installer_puts_it() {
        assert_eq!(locate(&Fake::default()), None);

        let local = Fake { files: vec![program("/home/nino/.local/bin")], ..Fake::default() };
        assert_eq!(locate(&local), Some(program("/home/nino/.local/bin")), "an app opened from the Dock");

        let path = std::env::join_paths(["/usr/bin", "/opt/tools"]).unwrap().into_string().unwrap();
        let both = Fake {
            env: HashMap::from([("PATH", path)]),
            files: vec![program("/home/nino/.local/bin"), program("/opt/tools")],
        };
        assert_eq!(locate(&both), Some(program("/opt/tools")), "the PATH comes first");

        let xdg = Fake {
            env: HashMap::from([("XDG_BIN_HOME", "/home/nino/bin".to_string())]),
            files: vec![program("/home/nino/bin")],
        };
        assert_eq!(locate(&xdg), Some(program("/home/nino/bin")));
    }

    #[test]
    fn agents_start_browse_as_its_mcp_server() {
        let server = server(PathBuf::from("/home/nino/.local/bin/browse"));
        assert_eq!(server.name(), "browse");
        let McpServer::Stdio { command, args, env, .. } = server else { panic!("Browse is started, not reached") };
        assert_eq!((command, args, env), (PathBuf::from("/home/nino/.local/bin/browse"), vec!["mcp".into()], vec![]));
    }
}
