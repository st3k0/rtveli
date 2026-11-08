//! Whether a provider's program is installed and signed in, asked the way a person would in a
//! terminal: its version, then its own sign-in status command where it has one. Nothing here
//! signs in or changes a setting, and what's reported leaves out email addresses, since on a
//! server everyone signed in sees it.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use rtveli_model::{CheckState, ProviderCheck, ProviderKind, Timestamp};

use crate::launch::{
    CLINE_PROGRAM, CODEX_PROGRAM, CURSOR_PROGRAM, GEMINI_CLI_PACKAGE, GROK_PROGRAM, HERMES_PROGRAM, OPENCODE_PROGRAM,
};

/// How long one command may take: some go to the network to ask.
const TIMEOUT: Duration = Duration::from_secs(20);

/// What running a command came to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ran {
    /// The program isn't installed (or isn't on the PATH).
    Missing,
    /// It didn't finish in time, and was stopped.
    TimedOut,
    /// It finished: whether it succeeded, and what it printed (stdout, then stderr), plain.
    Done { ok: bool, out: String },
}

/// Where the check runs commands and looks things up: the real system, or a test's stand-in.
pub trait System {
    fn run(&self, program: &str, args: &[&str]) -> Ran;
    fn env(&self, var: &str) -> Option<String>;
    fn exists(&self, path: &Path) -> bool;
    fn home(&self) -> Option<PathBuf>;
}

/// This computer.
pub struct Here;

impl System for Here {
    fn run(&self, program: &str, args: &[&str]) -> Ran {
        run(program, args, TIMEOUT)
    }

    fn env(&self, var: &str) -> Option<String> {
        std::env::var(var).ok().filter(|v| !v.trim().is_empty())
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn home(&self) -> Option<PathBuf> {
        std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).map(PathBuf::from)
    }
}

/// Check the provider's program on this computer. `None` for providers that aren't programs
/// (Ollama, OpenAI-compatible APIs, custom commands).
pub fn check(kind: ProviderKind) -> Option<ProviderCheck> {
    check_on(&Here, kind)
}

pub fn check_on(system: &dyn System, kind: ProviderKind) -> Option<ProviderCheck> {
    let (state, detail, version) = match kind {
        ProviderKind::ClaudeCode => claude(system),
        ProviderKind::Codex => codex(system),
        ProviderKind::Gemini => gemini(system),
        ProviderKind::OpenCode => opencode(system),
        ProviderKind::Cursor => cursor(system),
        ProviderKind::Grok => grok(system),
        ProviderKind::Cline => cline(system),
        ProviderKind::Hermes => hermes(system),
        ProviderKind::Ollama | ProviderKind::OpenAi | ProviderKind::Custom => return None,
    };
    Some(ProviderCheck { provider: kind, state, detail, version, at: Timestamp::now() })
}

type Found = (CheckState, String, Option<String>);

fn missing(kind: ProviderKind) -> Found {
    let hint = kind.install_hint().unwrap_or("Install it, then sign in.");
    (CheckState::Missing, hint.to_string(), None)
}

/// Its version, or why there's none: `Err` is what to report.
fn version(system: &dyn System, kind: ProviderKind, program: &str, args: &[&str]) -> Result<Option<String>, Found> {
    match system.run(program, args) {
        Ran::Missing => Err(missing(kind)),
        Ran::TimedOut => Err((CheckState::Unclear, format!("`{program}` didn't answer in time."), None)),
        Ran::Done { out, .. } => Ok(version_in(&out)),
    }
}

/// Claude Code runs through `npx`, on the login the `claude` program keeps.
fn claude(system: &dyn System) -> Found {
    if system.run("npx", &["--version"]) == Ran::Missing {
        return (CheckState::Missing, "Node.js isn't installed, and Claude Code runs through `npx`.".into(), None);
    }
    let version = match version(system, ProviderKind::ClaudeCode, "claude", &["--version"]) {
        Ok(version) => version,
        Err(_) => {
            return (
                CheckState::Unclear,
                "Its `claude` program isn't installed, so its sign-in can't be checked. Install Claude Code and \
                 run `claude` once to sign in."
                    .into(),
                None,
            );
        }
    };
    match system.run("claude", &["auth", "status"]) {
        Ran::Done { out, .. } => match serde_json::from_str::<serde_json::Value>(&out) {
            Ok(status) if status["loggedIn"] == true => {
                let how = [status["authMethod"].as_str(), status["subscriptionType"].as_str()]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>();
                let how = match how.as_slice() {
                    [method, plan] => format!(" with {method}, on a {plan} plan"),
                    [method] => format!(" with {method}"),
                    _ => String::new(),
                };
                (CheckState::Ready, format!("Signed in{how}."), version)
            }
            Ok(_) => (CheckState::SignedOut, "Not signed in. Run `claude` once to sign in.".into(), version),
            Err(_) => (CheckState::Unclear, first_line(&out, "It didn't say whether it's signed in."), version),
        },
        _ => (CheckState::Unclear, "It didn't say whether it's signed in.".into(), version),
    }
}

fn codex(system: &dyn System) -> Found {
    let version = match version(system, ProviderKind::Codex, CODEX_PROGRAM, &["--version"]) {
        Ok(v) => v,
        Err(found) => return found,
    };
    match system.run(CODEX_PROGRAM, &["login", "status"]) {
        Ran::Done { ok: true, out } => (CheckState::Ready, sentence(&first_line(&out, "Signed in")), version),
        Ran::Done { ok: false, .. } => (CheckState::SignedOut, "Not signed in. Run `codex login`.".into(), version),
        _ => (CheckState::Unclear, "It didn't say whether it's signed in.".into(), version),
    }
}

/// The Gemini CLI runs through `npx`, pinned; it keeps its Google sign-in in `~/.gemini`, or takes
/// a key from the environment.
fn gemini(system: &dyn System) -> Found {
    if system.run("npx", &["--version"]) == Ran::Missing {
        return (CheckState::Missing, "Node.js isn't installed, and the Gemini CLI runs through `npx`.".into(), None);
    }
    let version = GEMINI_CLI_PACKAGE.rsplit('@').next().map(String::from);
    if let Some(var) = ["GEMINI_API_KEY", "GOOGLE_API_KEY"].into_iter().find(|v| system.env(v).is_some()) {
        return (CheckState::Ready, format!("Uses the key in {var}."), version);
    }
    let signed_in = system.home().is_some_and(|home| system.exists(&home.join(".gemini").join("oauth_creds.json")));
    if signed_in {
        (CheckState::Ready, "Signed in with Google.".into(), version)
    } else {
        (
            CheckState::SignedOut,
            "Not signed in. Run `npx @google/gemini-cli` once to sign in, or set GEMINI_API_KEY.".into(),
            version,
        )
    }
}

/// OpenCode works without a provider of its own, on its free models.
fn opencode(system: &dyn System) -> Found {
    let version = match version(system, ProviderKind::OpenCode, OPENCODE_PROGRAM, &["--version"]) {
        Ok(v) => v,
        Err(found) => return found,
    };
    let Ran::Done { out, .. } = system.run(OPENCODE_PROGRAM, &["auth", "list"]) else {
        return (CheckState::Unclear, "It didn't list its sign-ins.".into(), version);
    };
    let count = out.lines().find_map(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        let at = words.iter().position(|w| w.starts_with("credential"))?;
        words.get(at.checked_sub(1)?)?.parse::<u32>().ok()
    });
    match count {
        Some(0) => (
            CheckState::Ready,
            "No providers signed in, so it uses OpenCode's free models. Add one with `opencode auth login`.".into(),
            version,
        ),
        Some(1) => (CheckState::Ready, "1 provider signed in.".into(), version),
        Some(n) => (CheckState::Ready, format!("{n} providers signed in."), version),
        None => (CheckState::Unclear, first_line(&out, "It didn't list its sign-ins."), version),
    }
}

fn cursor(system: &dyn System) -> Found {
    let version = match version(system, ProviderKind::Cursor, CURSOR_PROGRAM, &["--version"]) {
        Ok(v) => v,
        Err(found) => return found,
    };
    match system.run(CURSOR_PROGRAM, &["status"]) {
        Ran::Done { out, .. } => {
            let said = out.to_lowercase();
            if said.contains("not logged in") || said.contains("not authenticated") {
                (CheckState::SignedOut, "Not signed in. Run `cursor-agent login`.".into(), version)
            } else if said.contains("logged in") {
                (CheckState::Ready, "Signed in to Cursor.".into(), version)
            } else {
                (CheckState::Unclear, first_line(&out, "It didn't say whether it's signed in."), version)
            }
        }
        _ => (CheckState::Unclear, "It didn't say whether it's signed in.".into(), version),
    }
}

/// Grok Build says who it's signed in as when it lists its models.
fn grok(system: &dyn System) -> Found {
    let version = match version(system, ProviderKind::Grok, GROK_PROGRAM, &["--version"]) {
        Ok(v) => v,
        Err(found) => return found,
    };
    match system.run(GROK_PROGRAM, &["models"]) {
        Ran::Done { out, .. } => {
            let said = out.to_lowercase();
            if said.contains("not authenticated") || said.contains("not logged in") {
                (CheckState::SignedOut, "Not signed in. Run `grok login`.".into(), version)
            } else if let Some(line) = out.lines().find(|l| l.to_lowercase().contains("logged in")) {
                (CheckState::Ready, sentence(&plain_words(line)), version)
            } else {
                (CheckState::Unclear, first_line(&out, "It didn't say whether it's signed in."), version)
            }
        }
        _ => (CheckState::Unclear, "It didn't say whether it's signed in.".into(), version),
    }
}

/// Cline has no sign-in status to ask without starting it.
fn cline(system: &dyn System) -> Found {
    match version(system, ProviderKind::Cline, CLINE_PROGRAM, &["--version"]) {
        Ok(version) => (
            CheckState::Unclear,
            "Its sign-in shows when an agent starts; set it up with `cline auth`.".into(),
            version,
        ),
        Err(found) => found,
    }
}

/// Hermes needs its ACP support added once; it then runs on the provider chosen with
/// `hermes model`.
fn hermes(system: &dyn System) -> Found {
    let version = match version(system, ProviderKind::Hermes, HERMES_PROGRAM, &["--version"]) {
        Ok(v) => v,
        Err(found) => return found,
    };
    match system.run(HERMES_PROGRAM, &["acp", "--check"]) {
        Ran::Done { ok: true, .. } => {
            (CheckState::Ready, "Ready for ACP, on the provider chosen with `hermes model`.".into(), version)
        }
        Ran::Done { ok: false, out } => (
            CheckState::SignedOut,
            format!(
                "Its ACP support isn't ready: {} Add it as Hermes' ACP guide says, and run `hermes model`.",
                sentence(&last_line(&out, "it said nothing"))
            ),
            version,
        ),
        _ => (CheckState::Unclear, "It didn't say whether ACP is ready.".into(), version),
    }
}

/// Run `program args…` with nothing on stdin, for at most `timeout`.
pub fn run(program: &str, args: &[&str], timeout: Duration) -> Ran {
    let mut command = Command::new(program);
    command.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    std::os::unix::process::CommandExt::process_group(&mut command, 0);
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ran::Missing,
        Err(e) => return Ran::Done { ok: false, out: e.to_string() },
    };
    let read = |pipe: Option<Box<dyn Read + Send>>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            if let Some(mut pipe) = pipe {
                let _ = pipe.read_to_string(&mut text);
            }
            text
        })
    };
    let stdout = read(child.stdout.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let stderr = read(child.stderr.take().map(|p| Box::new(p) as Box<dyn Read + Send>));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) if start.elapsed() < timeout => std::thread::sleep(Duration::from_millis(25)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let Some(status) = status else { return Ran::TimedOut };
    let out = format!("{}{}", stdout.join().unwrap_or_default(), stderr.join().unwrap_or_default());
    Ran::Done { ok: status.success(), out: strip_ansi(&out) }
}

/// Terminal colours and cursor moves out.
fn strip_ansi(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' {
            if chars.peek() == Some(&'[') {
                chars.next();
                for c in chars.by_ref() {
                    if c.is_ascii_alphabetic() {
                        break;
                    }
                }
            }
            continue;
        }
        out.push(c);
    }
    out
}

/// The first version-looking word: "codex-cli 0.167.0" → "0.167.0", "2.1.319 (Claude Code)".
fn version_in(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || c == '(' || c == ')').find_map(|word| {
        let word = word.trim_start_matches('v');
        let parts: Vec<&str> = word.split('.').collect();
        (parts.len() >= 2 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())))
            .then(|| word.to_string())
    })
}

/// A line without anything that looks like an email address.
fn plain_words(line: &str) -> String {
    line.split_whitespace().filter(|w| !w.contains('@')).collect::<Vec<_>>().join(" ")
}

fn first_line(text: &str, otherwise: &str) -> String {
    text.lines().map(plain_words).find(|l| !l.is_empty()).unwrap_or_else(|| otherwise.to_string())
}

fn last_line(text: &str, otherwise: &str) -> String {
    text.lines().rev().map(plain_words).find(|l| !l.is_empty()).unwrap_or_else(|| otherwise.to_string())
}

/// With a full stop.
fn sentence(text: &str) -> String {
    let text = text.trim();
    if text.ends_with(['.', '!', '?']) { text.to_string() } else { format!("{text}.") }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Commands answered as recorded from the real programs, signed in and out.
    #[derive(Default)]
    struct Fake {
        answers: HashMap<String, Ran>,
        env: HashMap<&'static str, String>,
        files: Vec<PathBuf>,
    }

    impl Fake {
        fn answer(mut self, command: &str, ok: bool, out: &str) -> Fake {
            self.answers.insert(command.into(), Ran::Done { ok, out: out.into() });
            self
        }
    }

    impl System for Fake {
        fn run(&self, program: &str, args: &[&str]) -> Ran {
            let line = std::iter::once(program).chain(args.iter().copied()).collect::<Vec<_>>().join(" ");
            self.answers.get(&line).cloned().unwrap_or(Ran::Missing)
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

    fn state(system: &Fake, kind: ProviderKind) -> (CheckState, String, Option<String>) {
        let check = check_on(system, kind).unwrap();
        (check.state, check.detail, check.version)
    }

    #[test]
    fn programs_that_arent_there_say_how_to_install_them() {
        for kind in ProviderKind::ALL.into_iter().filter(|k| k.is_program()) {
            let (state, detail, _) = state(&Fake::default(), kind);
            assert_eq!(state, CheckState::Missing, "{kind:?}");
            assert!(detail.contains("install") || detail.contains("Install"), "{kind:?}: {detail}");
        }
        assert_eq!(check_on(&Fake::default(), ProviderKind::Ollama), None);
    }

    #[test]
    fn claude_reads_its_json_status_without_the_email() {
        let signed_in = Fake::default()
            .answer("npx --version", true, "10.9.2")
            .answer("claude --version", true, "2.1.319 (Claude Code)")
            .answer(
                "claude auth status",
                true,
                r#"{"loggedIn": true, "authMethod": "claude.ai", "email": "nino@example.com", "subscriptionType": "team"}"#,
            );
        let (s, detail, version) = state(&signed_in, ProviderKind::ClaudeCode);
        assert_eq!((s, version.as_deref()), (CheckState::Ready, Some("2.1.319")));
        assert_eq!(detail, "Signed in with claude.ai, on a team plan.");
        let out = Fake::default()
            .answer("npx --version", true, "10.9.2")
            .answer("claude --version", true, "2.1.319 (Claude Code)")
            .answer("claude auth status", false, r#"{"loggedIn": false, "authMethod": "none"}"#);
        assert_eq!(state(&out, ProviderKind::ClaudeCode).0, CheckState::SignedOut);
        let no_claude = Fake::default().answer("npx --version", true, "10.9.2");
        assert_eq!(state(&no_claude, ProviderKind::ClaudeCode).0, CheckState::Unclear);
    }

    #[test]
    fn codex_grok_and_cursor_read_their_status_lines() {
        let codex = Fake::default().answer("codex --version", true, "codex-cli 0.167.0").answer(
            "codex login status",
            true,
            "Logged in using ChatGPT",
        );
        assert_eq!(
            state(&codex, ProviderKind::Codex),
            (CheckState::Ready, "Logged in using ChatGPT.".into(), Some("0.167.0".into()))
        );
        let codex = Fake::default().answer("codex --version", true, "codex-cli 0.167.0").answer(
            "codex login status",
            false,
            "Not logged in",
        );
        assert_eq!(state(&codex, ProviderKind::Codex).0, CheckState::SignedOut);

        let grok = Fake::default().answer("grok --version", true, "grok 1.0.77 (50ca579fa996)").answer(
            "grok models",
            true,
            "You are logged in with grok.com.\n\nDefault model: grok-4.7\n",
        );
        assert_eq!(
            state(&grok, ProviderKind::Grok),
            (CheckState::Ready, "You are logged in with grok.com.".into(), Some("1.0.77".into()))
        );
        let grok = Fake::default().answer("grok --version", true, "grok 1.0.77 (50ca579fa996)").answer(
            "grok models",
            true,
            "You are not authenticated.\n\nDefault model: grok-4.6\n",
        );
        assert_eq!(state(&grok, ProviderKind::Grok).0, CheckState::SignedOut);

        let cursor = Fake::default().answer("cursor-agent --version", true, "2026.10.30-a1b2c3").answer(
            "cursor-agent status",
            true,
            "✓ Logged in as nino@example.com",
        );
        let (s, detail, _) = state(&cursor, ProviderKind::Cursor);
        assert_eq!(s, CheckState::Ready);
        assert!(!detail.contains('@'));
        let cursor = Fake::default().answer("cursor-agent --version", true, "2026.10.30-a1b2c3").answer(
            "cursor-agent status",
            false,
            "Not logged in",
        );
        assert_eq!(state(&cursor, ProviderKind::Cursor).0, CheckState::SignedOut);
    }

    #[test]
    fn gemini_opencode_cline_and_hermes() {
        let node = || Fake::default().answer("npx --version", true, "10.9.2");
        assert_eq!(state(&node(), ProviderKind::Gemini).0, CheckState::SignedOut);
        let mut google = node();
        google.files.push(PathBuf::from("/home/nino/.gemini/oauth_creds.json"));
        assert_eq!(state(&google, ProviderKind::Gemini).1, "Signed in with Google.");
        let mut key = node();
        key.env.insert("GEMINI_API_KEY", "set".into());
        assert_eq!(state(&key, ProviderKind::Gemini).1, "Uses the key in GEMINI_API_KEY.");

        let free = Fake::default().answer("opencode --version", true, "1.18.16").answer(
            "opencode auth list",
            true,
            "\u{1b}[0m\n┌  Credentials \u{1b}[90m~/.local/share/opencode/auth.json\n│\n└  0 credentials\n",
        );
        let (s, detail, _) = state(&free, ProviderKind::OpenCode);
        assert_eq!(s, CheckState::Ready);
        assert!(detail.starts_with("No providers signed in"), "{detail}");
        let two = Fake::default().answer("opencode --version", true, "1.18.16").answer(
            "opencode auth list",
            true,
            "└  2 credentials",
        );
        assert_eq!(state(&two, ProviderKind::OpenCode).1, "2 providers signed in.");

        let cline = Fake::default().answer("cline --version", true, "cline 2.4.1");
        assert_eq!(state(&cline, ProviderKind::Cline).0, CheckState::Unclear);

        let hermes = Fake::default().answer("hermes --version", true, "Hermes Agent v0.9.0").answer(
            "hermes acp --check",
            true,
            "ACP ready",
        );
        assert_eq!(state(&hermes, ProviderKind::Hermes).0, CheckState::Ready);
        assert_eq!(state(&hermes, ProviderKind::Hermes).2.as_deref(), Some("0.9.0"));
        let no_acp = Fake::default().answer("hermes --version", true, "Hermes Agent v0.9.0").answer(
            "hermes acp --check",
            false,
            "agent-client-protocol is not installed",
        );
        let (s, detail, _) = state(&no_acp, ProviderKind::Hermes);
        assert_eq!(s, CheckState::SignedOut);
        assert!(detail.contains("agent-client-protocol is not installed."), "{detail}");
    }

    #[test]
    fn running_tells_missing_from_failing_and_stops_what_hangs() {
        assert_eq!(run("rtveli-no-such-program", &[], TIMEOUT), Ran::Missing);
        #[cfg(unix)]
        {
            assert_eq!(run("sh", &["-c", "echo hi; exit 3"], TIMEOUT), Ran::Done { ok: false, out: "hi\n".into() });
            assert_eq!(
                run("sh", &["-c", "printf '\\033[1mbold\\033[0m'"], TIMEOUT),
                Ran::Done { ok: true, out: "bold".into() }
            );
            let start = Instant::now();
            assert_eq!(run("sleep", &["5"], Duration::from_millis(200)), Ran::TimedOut);
            assert!(start.elapsed() < Duration::from_secs(2));
        }
    }
}
