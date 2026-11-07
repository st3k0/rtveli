//! The ACP client against the scripted fake agent: handshake, streaming, permissions, cancel.

use std::sync::Arc;
use std::time::Duration;

use rtveli_core::{AgentCommand, AgentConfig, AgentEvent, AgentHandle, spawn_agent};

fn start() -> AgentHandle {
    let config = AgentConfig {
        name: "Fake".into(),
        program: env!("CARGO_BIN_EXE_fake_agent").into(),
        args: vec![],
        cwd: std::env::temp_dir(),
    };
    let agent = spawn_agent(config, Arc::new(|| {})).unwrap_or_else(|e| panic!("spawn: {e}"));
    let ready = wait_for(&agent, |e| matches!(e, AgentEvent::Ready { .. }));
    assert!(matches!(ready.first(), Some(AgentEvent::Starting)), "{ready:?}");
    agent
}

/// Events up to and including the first one matching `done`.
fn wait_for(agent: &AgentHandle, done: impl Fn(&AgentEvent) -> bool) -> Vec<AgentEvent> {
    let mut seen = Vec::new();
    while let Some(event) = agent.next_event(Duration::from_secs(10)) {
        let stop = done(&event);
        seen.push(event);
        if stop {
            return seen;
        }
    }
    panic!("timed out; saw {seen:?}");
}

fn reply_text(events: &[AgentEvent]) -> String {
    events.iter().filter_map(|e| if let AgentEvent::MessageChunk(t) = e { Some(t.as_str()) } else { None }).collect()
}

#[test]
fn a_prompt_streams_back_in_chunks_and_ends_the_turn() {
    let agent = start();
    assert!(agent.send(AgentCommand::Prompt("hello Rtveli".into())));
    let events = wait_for(&agent, |e| matches!(e, AgentEvent::TurnEnded { .. }));
    assert_eq!(reply_text(&events), "You said: hello Rtveli");
    assert!(events.iter().filter(|e| matches!(e, AgentEvent::MessageChunk(_))).count() >= 2, "streamed in parts");
    assert_eq!(events.last(), Some(&AgentEvent::TurnEnded { stop_reason: "end_turn".into() }));

    // The session stays open for a second turn.
    agent.send(AgentCommand::Prompt("again".into()));
    let events = wait_for(&agent, |e| matches!(e, AgentEvent::TurnEnded { .. }));
    assert_eq!(reply_text(&events), "You said: again");
}

fn ask_permission(agent: &AgentHandle) -> rtveli_core::PermissionRequest {
    agent.send(AgentCommand::Prompt("please ask permission".into()));
    let events = wait_for(agent, |e| matches!(e, AgentEvent::PermissionRequest(_)));
    assert!(events.iter().any(|e| matches!(e, AgentEvent::ToolCall { id, status, .. } if id == "t1" && status == "pending")));
    let Some(AgentEvent::PermissionRequest(req)) = events.last().cloned() else { unreachable!() };
    assert_eq!(req.title, "Run `ls`");
    assert_eq!(req.options.len(), 2);
    req
}

#[test]
fn allowing_a_permission_lets_the_tool_call_finish() {
    let agent = start();
    let req = ask_permission(&agent);
    let allow = req.options.iter().find(|o| o.allows()).map(|o| o.id.clone());
    agent.send(AgentCommand::Permission { request_id: req.request_id, option_id: allow });
    let events = wait_for(&agent, |e| matches!(e, AgentEvent::TurnEnded { .. }));
    assert!(events.contains(&AgentEvent::ToolCallUpdate { id: "t1".into(), title: None, status: Some("completed".into()) }));
    assert_eq!(reply_text(&events), " Ran it.");
}

#[test]
fn refusing_or_cancelling_stops_the_tool_call() {
    let agent = start();
    let req = ask_permission(&agent);
    let reject = req.options.iter().find(|o| !o.allows()).map(|o| o.id.clone());
    agent.send(AgentCommand::Permission { request_id: req.request_id, option_id: reject });
    let events = wait_for(&agent, |e| matches!(e, AgentEvent::TurnEnded { .. }));
    assert!(events.contains(&AgentEvent::ToolCallUpdate { id: "t1".into(), title: None, status: Some("failed".into()) }));

    let req = ask_permission(&agent);
    agent.send(AgentCommand::Permission { request_id: req.request_id, option_id: None });
    let events = wait_for(&agent, |e| matches!(e, AgentEvent::TurnEnded { .. }));
    assert_eq!(events.last(), Some(&AgentEvent::TurnEnded { stop_reason: "cancelled".into() }));
}

#[test]
fn a_missing_program_is_an_error_not_a_panic() {
    let config = AgentConfig { name: "Nope".into(), program: "rtveli-no-such-agent".into(), args: vec![], cwd: std::env::temp_dir() };
    let err = spawn_agent(config, Arc::new(|| {})).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains("could not start `rtveli-no-such-agent`"), "{err}");
}
