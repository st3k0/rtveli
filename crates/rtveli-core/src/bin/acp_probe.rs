//! Smoke test against a real agent: start it, send one prompt, print every event until the turn
//! ends. Permission requests are refused, so the probe never runs anything on your machine.
//!
//! `cargo run -p rtveli-core --bin acp_probe -- "Reply with one short sentence."`
//! The agent works in an empty temporary folder. `RTVELI_AGENT_CMD` picks another agent.

use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_core::{AgentCommand, AgentConfig, AgentEvent, spawn_agent};

fn main() -> ExitCode {
    let prompt = std::env::args().nth(1).unwrap_or_else(|| "Reply with exactly: Rtveli M0 works.".into());
    let dir = std::env::temp_dir().join("rtveli-probe");
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("could not create {}: {e}", dir.display());
        return ExitCode::FAILURE;
    }
    let config = AgentConfig::from_env(&dir);
    println!("agent: {} {}", config.program, config.args.join(" "));
    let agent = match spawn_agent(config, Arc::new(|| {})) {
        Ok(agent) => agent,
        Err(e) => {
            eprintln!("{e}");
            return ExitCode::FAILURE;
        }
    };
    let start = Instant::now();
    let mut first_chunk = None;
    let deadline = Duration::from_secs(300);
    while start.elapsed() < deadline {
        let Some(event) = agent.next_event(Duration::from_millis(200)) else { continue };
        let t = start.elapsed().as_secs_f32();
        match &event {
            AgentEvent::Ready { session_id } => {
                println!("[{t:6.2}s] ready, session {session_id}");
                println!("[{t:6.2}s] > {prompt}");
                agent.send(AgentCommand::Prompt(prompt.clone()));
            }
            AgentEvent::MessageChunk(text) => {
                first_chunk.get_or_insert(t);
                println!("[{t:6.2}s] chunk {text:?}");
            }
            AgentEvent::PermissionRequest(req) => {
                println!("[{t:6.2}s] permission asked: {} (refusing)", req.title);
                let refuse = req.options.iter().find(|o| !o.allows()).map(|o| o.id.clone());
                agent.send(AgentCommand::Permission { request_id: req.request_id.clone(), option_id: refuse });
            }
            AgentEvent::TurnEnded { stop_reason } => {
                println!("[{t:6.2}s] turn ended: {stop_reason}");
                if let Some(first) = first_chunk {
                    println!("first reply text after {first:.2}s");
                }
                return ExitCode::SUCCESS;
            }
            AgentEvent::Exited(code) => {
                println!("[{t:6.2}s] agent exited: {code:?}");
                return ExitCode::FAILURE;
            }
            other => println!("[{t:6.2}s] {other:?}"),
        }
    }
    eprintln!("no reply within {deadline:?}");
    ExitCode::FAILURE
}
