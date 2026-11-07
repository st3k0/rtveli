//! Smoke test against a real agent (any provider): start it, send one prompt, print every event until the turn
//! ends. Permission requests are refused, so the probe never runs anything on your machine.
//!
//! ```sh
//! cargo run -p rtveli-agents --bin acp_probe                       # Claude Code
//! cargo run -p rtveli-agents --bin acp_probe -- --codex "Say hi."   # Codex
//! cargo run -p rtveli-agents --bin acp_probe -- --command "my-agent --acp"
//! cargo run -p rtveli-agents --bin acp_probe -- --ollama llama3.2 "Say hi."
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
    let mut provider = Provider::ClaudeCode;
    let mut prompt = "Reply with exactly: Rtveli works.".to_string();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--codex" => provider = Provider::Codex,
            "--command" => provider = Provider::Custom { command: args.next().unwrap_or_default() },
            "--ollama" => provider = Provider::Ollama { model: args.next().unwrap_or_default() },
            _ => prompt = arg,
        }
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
    match &launch {
        Launch::Acp(acp) => println!("agent: {} {}", acp.program, acp.args.join(" ")),
        Launch::Ollama(ollama) => println!("agent: Ollama {} at {}", ollama.model, ollama.base_url),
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
            SessionEvent::Ready { session_id } => {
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
