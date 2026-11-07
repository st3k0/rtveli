//! The ACP client against the scripted fake agent: handshake, streaming, edits, permissions,
//! cancel, and a program that doesn't exist.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use rtveli_agents::{AcpLaunch, Launch, Session, SessionCommand, SessionEvent, spawn};
use rtveli_model::{PermissionRequest, ToolStatus};

fn launch(program: impl Into<String>, cwd: impl Into<std::path::PathBuf>) -> Launch {
    Launch::Acp(AcpLaunch { program: program.into(), args: vec![], cwd: cwd.into(), mcp_servers: vec![] })
}

fn start() -> Session {
    let launch = launch(env!("CARGO_BIN_EXE_fake_agent"), std::env::temp_dir());
    let session = spawn(&launch, Arc::new(|| {})).unwrap_or_else(|e| panic!("spawn: {e}"));
    let ready = wait_for(&session, |e| matches!(e, SessionEvent::Ready { .. }));
    assert!(matches!(ready.first(), Some(SessionEvent::Starting)), "{ready:?}");
    session
}

/// Events up to and including the first one matching `done`.
fn wait_for(session: &Session, done: impl Fn(&SessionEvent) -> bool) -> Vec<SessionEvent> {
    let mut seen = Vec::new();
    while let Some(event) = session.next_event(Duration::from_secs(10)) {
        let stop = done(&event);
        seen.push(event);
        if stop {
            return seen;
        }
    }
    panic!("timed out; saw {seen:?}");
}

fn turn(session: &Session) -> Vec<SessionEvent> {
    wait_for(session, |e| matches!(e, SessionEvent::TurnEnded { .. }))
}

fn reply_text(events: &[SessionEvent]) -> String {
    events.iter().filter_map(|e| if let SessionEvent::MessageChunk(t) = e { Some(t.as_str()) } else { None }).collect()
}

#[test]
fn a_prompt_streams_back_in_chunks_and_ends_the_turn() {
    let session = start();
    assert!(session.send(SessionCommand::Prompt("hello Rtveli".into())));
    let events = turn(&session);
    assert_eq!(reply_text(&events), "You said: hello Rtveli");
    assert!(events.iter().filter(|e| matches!(e, SessionEvent::MessageChunk(_))).count() >= 2, "streamed in parts");
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop_reason: "end_turn".into() }));

    // The session stays open for a second turn.
    session.send(SessionCommand::Prompt("again".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: again");
}

#[test]
fn prompts_sent_before_the_session_is_ready_wait_for_it() {
    let launch = launch(env!("CARGO_BIN_EXE_fake_agent"), std::env::temp_dir());
    let session = spawn(&launch, Arc::new(|| {})).unwrap_or_else(|e| panic!("spawn: {e}"));
    session.send(SessionCommand::Prompt("early".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: early");
}

#[test]
fn edits_arrive_with_their_diff() {
    let session = start();
    session.send(SessionCommand::Prompt("please edit the notes".into()));
    let events = turn(&session);
    let Some(SessionEvent::ToolCall(call)) = events.iter().find(|e| matches!(e, SessionEvent::ToolCall(_))) else {
        panic!("no tool call in {events:?}");
    };
    assert_eq!((call.kind.as_str(), call.status), ("edit", ToolStatus::Completed));
    assert_eq!(call.edits.len(), 1);
    assert!(call.edits[0].path.ends_with("notes.txt"));
    assert_eq!(call.edits[0].new_text, "one\n2\nthree\n");
}

fn ask_permission(session: &Session) -> PermissionRequest {
    session.send(SessionCommand::Prompt("please ask permission".into()));
    let events = wait_for(session, |e| matches!(e, SessionEvent::PermissionRequest(_)));
    assert!(events.iter().any(|e| matches!(e, SessionEvent::ToolCall(c) if c.call_id == "t1")));
    let Some(SessionEvent::PermissionRequest(req)) = events.last().cloned() else { unreachable!() };
    assert_eq!(req.title, "Run `ls`");
    assert_eq!(req.options.len(), 2);
    req
}

fn status_of_t1(events: &[SessionEvent]) -> Option<ToolStatus> {
    events.iter().find_map(|e| match e {
        SessionEvent::ToolCallUpdate(u) if u.call_id == "t1" => u.status,
        _ => None,
    })
}

#[test]
fn allowing_a_permission_lets_the_tool_call_finish() {
    let session = start();
    let req = ask_permission(&session);
    let allow = req.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    session.send(SessionCommand::Permission { request_id: req.request_id, option_id: allow });
    let events = turn(&session);
    assert_eq!(status_of_t1(&events), Some(ToolStatus::Completed));
    assert_eq!(reply_text(&events), " Ran it.");
}

#[test]
fn refusing_or_cancelling_stops_the_tool_call() {
    let session = start();
    let req = ask_permission(&session);
    let reject = req.options.iter().find(|o| !o.kind.allows()).map(|o| o.id.clone());
    session.send(SessionCommand::Permission { request_id: req.request_id, option_id: reject });
    assert_eq!(status_of_t1(&turn(&session)), Some(ToolStatus::Failed));

    let req = ask_permission(&session);
    session.send(SessionCommand::Permission { request_id: req.request_id, option_id: None });
    assert_eq!(turn(&session).last(), Some(&SessionEvent::TurnEnded { stop_reason: "cancelled".into() }));
}

#[test]
fn a_missing_program_is_an_error_not_a_panic() {
    let launch = launch("rtveli-no-such-agent", std::env::temp_dir());
    let err = spawn(&launch, Arc::new(|| {})).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains("could not start `rtveli-no-such-agent`"), "{err}");
}

#[test]
fn a_missing_folder_is_an_error_not_a_panic() {
    let launch = launch("true", "/rtveli/no/such/folder");
    let err = spawn(&launch, Arc::new(|| {})).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(err.contains("/rtveli/no/such/folder"), "{err}");
}
