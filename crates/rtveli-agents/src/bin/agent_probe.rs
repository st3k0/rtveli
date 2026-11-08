//! Smoke test against a real agent, any provider: start it, send one prompt, print every event
//! until the turn ends. Permission requests are refused, so the probe never runs anything on
//! your machine.
//!
//! ```sh
//! cargo run -p rtveli-agents --bin agent_probe                          # Claude Code
//! cargo run -p rtveli-agents --bin agent_probe -- --codex --model gpt-6-luna "Say hi."
//! cargo run -p rtveli-agents --bin agent_probe -- --gemini "Say hi."
//! cargo run -p rtveli-agents --bin agent_probe -- --grok      # also --opencode, --cursor, --cline, --hermes
//! cargo run -p rtveli-agents --bin agent_probe -- --ollama llama3.2 "Say hi."
//! cargo run -p rtveli-agents --bin agent_probe -- --command "my-agent --acp"
//! cargo run -p rtveli-agents --bin agent_probe -- --check     # which programs are installed and signed in
//! ```
//!
//! The agent works in an empty temporary folder.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::{Launch, SessionCommand, SessionEvent, spawn};
use rtveli_model::Provider;

const DEADLINE: Duration = Duration::from_secs(300);

fn main() -> ExitCode {
    let mut provider = Provider::default();
    let mut model = None;
    let mut prompt = "Reply with exactly: Rtveli works.".to_string();
    let mut args = std::env::args().skip(1);
    if std::env::args().any(|a| a == "--check") {
        for kind in rtveli_model::ProviderKind::ALL {
            if let Some(check) = rtveli_agents::checkup::check(kind) {
                let version = check.version.map(|v| format!(" {v}")).unwrap_or_default();
                println!("{:<12} {:<10} {}{version}", kind.label(), format!("{:?}", check.state), check.detail);
            }
        }
        return ExitCode::SUCCESS;
    }
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--codex" => provider = Provider::Codex { model: None },
            "--gemini" => provider = Provider::Gemini { model: None },
            "--opencode" => provider = Provider::OpenCode { model: None },
            "--cursor" => provider = Provider::Cursor { model: None },
            "--grok" => provider = Provider::Grok { model: None },
            "--cline" => provider = Provider::Cline { model: None },
            "--hermes" => provider = Provider::Hermes { model: None },
            "--model" => model = args.next(),
            "--command" => provider = Provider::Custom { command: args.next().unwrap_or_default() },
            "--ollama" => provider = Provider::Ollama { model: args.next().unwrap_or_default() },
            _ => prompt = arg,
        }
    }

    if let Some(program) = model.and_then(|model| Provider::program(provider.kind(), Some(model))) {
        provider = program;
    }
    let dir = std::env::temp_dir().join("rtveli-probe");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("could not create {}: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let launch = match Launch::for_provider(&provider, &dir) {
        Ok(launch) => launch,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    println!("agent: {}", provider.describe());
    if let Launch::Acp(acp) = &launch {
        println!("program: {} {}", acp.program, acp.args.join(" "));
    }
    let session = match spawn(&launch, Arc::new(|| {})) {
        Ok(session) => session,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };

    let start = Instant::now();
    let mut first_chunk = None;
    while start.elapsed() < DEADLINE {
        let Some(event) = session.next_event(Duration::from_millis(200)) else { continue };
        let t = start.elapsed().as_secs_f32();
        match &event {
            SessionEvent::Ready { session_id, .. } => {
                println!("[{t:6.2}s] ready, session {session_id}");
                println!("[{t:6.2}s] > {prompt}");
                session.send(SessionCommand::Prompt(prompt.clone()));
            }
            SessionEvent::MessageChunk(text) => {
                first_chunk.get_or_insert(t);
                println!("[{t:6.2}s] chunk {text:?}");
            }
            SessionEvent::PermissionRequest(req) => {
                println!("[{t:6.2}s] permission asked: {} (refusing)", req.title);
                let refuse = req.options.iter().find(|o| !o.kind.allows()).map(|o| o.id.clone());
                session.send(SessionCommand::Permission { request_id: req.request_id.clone(), option_id: refuse });
            }
            SessionEvent::TurnEnded { stop_reason } => {
                println!("[{t:6.2}s] turn ended: {stop_reason}");
                if let Some(first) = first_chunk {
                    println!("first reply text after {first:.2}s");
                }
                return ExitCode::SUCCESS;
            }
            SessionEvent::Exited(code) => {
                println!("[{t:6.2}s] agent exited: {code:?}");
                return ExitCode::FAILURE;
            }
            other => println!("[{t:6.2}s] {other:?}"),
        }
    }
    eprintln!("no reply within {DEADLINE:?}");
    ExitCode::FAILURE
}
