//! The ACP client against the scripted fake agent: handshake, streaming, edits, permissions,
//! cancel, and a program that doesn't exist.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use rtveli_agents::{AcpLaunch, Launch, Session, SessionCommand, SessionEvent, spawn};
use rtveli_model::{PermissionRequest, ToolStatus};

fn launch(program: impl Into<String>, cwd: impl Into<std::path::PathBuf>) -> Launch {
    Launch::Acp(AcpLaunch {
        program: program.into(),
        args: vec![],
        cwd: cwd.into(),
        mcp_servers: vec![],
        model: None,
        effort: None,
        resume: None,
        env: Default::default(),
        access: Default::default(),
    })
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

fn start_with(model: Option<&str>, args: &[&str]) -> Session {
    let launch = Launch::Acp(AcpLaunch {
        program: env!("CARGO_BIN_EXE_fake_agent").into(),
        args: args.iter().map(|a| (*a).to_string()).collect(),
        cwd: std::env::temp_dir(),
        mcp_servers: vec![],
        effort: None,
        model: model.map(String::from),
        resume: None,
        env: Default::default(),
        access: Default::default(),
    });
    spawn(&launch, Arc::new(|| {})).unwrap_or_else(|e| panic!("spawn: {e}"))
}

#[test]
fn the_chosen_model_is_selected_and_the_offered_ones_reported() {
    let session = start_with(Some("fake-2"), &[]);
    let ready = wait_for(&session, |e| matches!(e, SessionEvent::Ready { .. }));
    let models = ready.iter().find_map(|e| if let SessionEvent::Models(m) = e { Some(m.clone()) } else { None });
    assert_eq!(
        models.map(|m| m.into_iter().map(|o| o.id).collect::<Vec<_>>()),
        Some(vec!["fake-1".into(), "fake-2".into()])
    );
    session.send(SessionCommand::Prompt("hi".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: hi [fake-2]");

    let unknown = start_with(Some("fake-9"), &[]);
    let ready = wait_for(&unknown, |e| matches!(e, SessionEvent::Ready { .. }));
    assert!(ready.iter().any(
        |e| matches!(e, SessionEvent::Error(m) if m.contains("no model called fake-9") && m.contains("fake-1, fake-2"))
    ));
}

#[test]
fn the_session_mode_follows_the_agents_access_and_planning_only_looks() {
    use rtveli_model::Access;
    let launch = Launch::Acp(AcpLaunch {
        program: env!("CARGO_BIN_EXE_fake_agent").into(),
        args: vec![],
        cwd: std::env::temp_dir(),
        mcp_servers: vec![],
        effort: None,
        model: None,
        resume: None,
        env: Default::default(),
        access: Access::FullAccess,
    });
    let session = spawn(&launch, Arc::new(|| {})).unwrap();
    session.send(SessionCommand::Prompt("hi".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: hi (mode bypassPermissions)", "set as it opens");
    session.send(SessionCommand::ReadOnly(true));
    session.send(SessionCommand::Prompt("plan".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: plan (plan mode)", "full access or not");
    session.send(SessionCommand::ReadOnly(false));
    session.send(SessionCommand::Access(Access::WorkspaceOnly));
    session.send(SessionCommand::Prompt("go".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: go", "Workspace only asks, and Rtveli answers");
    session.send(SessionCommand::Access(Access::AskFirst));
    session.send(SessionCommand::Prompt("ask".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: ask");
}

#[test]
fn a_mode_the_agent_switches_to_beyond_its_access_is_switched_back() {
    let session = start();
    // As a person picking "Yes, and bypass permissions" on Claude Code's plan card would.
    session.send(SessionCommand::Prompt("go [switch-mode bypassPermissions]".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: go [switch-mode bypassPermissions] (mode bypassPermissions)");
    session.send(SessionCommand::Prompt("again".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: again", "back in the mode that asks");
    // One that does less unasked, like planning, is left as it is.
    session.send(SessionCommand::Prompt("look [switch-mode plan]".into()));
    turn(&session);
    session.send(SessionCommand::Prompt("still".into()));
    assert_eq!(reply_text(&turn(&session)), "You said: still (plan mode)");
}

#[test]
fn a_plan_out_of_credit_is_a_limit_not_an_error() {
    let session = start_with(None, &["--limited"]);
    session.send(SessionCommand::Prompt("hi".into()));
    let events = turn(&session);
    assert!(
        events.contains(&SessionEvent::LimitReached("Claude AI usage limit reached|1794063600".into())),
        "{events:?}"
    );
    assert_eq!(events.last(), Some(&SessionEvent::TurnEnded { stop_reason: "error".into() }));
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

#[test]
fn the_program_and_its_mcp_servers_get_the_env_they_are_given() {
    use rtveli_agents::{Env, McpServer};
    let var = |name: &str, value: &str| (name.to_string(), value.to_string());
    let launch = Launch::Acp(AcpLaunch {
        program: env!("CARGO_BIN_EXE_fake_agent").into(),
        args: vec![],
        cwd: std::env::temp_dir(),
        mcp_servers: vec![
            McpServer::Stdio {
                name: "own".into(),
                command: "/bin/true".into(),
                args: vec![],
                env: Env::new([var("VAULT_TOKEN", "for-the-server")]),
            },
            McpServer::Stdio { name: "plain".into(), command: "/bin/true".into(), args: vec![], env: Env::default() },
        ],
        model: None,
        effort: None,
        resume: None,
        env: Env::new([var("VAULT_TOKEN", "for-the-program")]),
        access: Default::default(),
    });
    let session = spawn(&launch, Arc::new(|| {})).unwrap();
    session.send(SessionCommand::Prompt("[env VAULT_TOKEN] [env RTVELI_TEST_NOT_SET]".into()));
    let reply: String = turn(&session)
        .iter()
        .filter_map(|e| if let SessionEvent::MessageChunk(t) = e { Some(t.as_str()) } else { None })
        .collect();
    assert!(reply.contains("Env VAULT_TOKEN=for-the-program; servers: own=for-the-server, plain=unset."), "{reply}");
    assert!(reply.contains("Env RTVELI_TEST_NOT_SET=unset;"), "{reply}");
}

#[test]
fn an_address_gets_its_headers() {
    use rtveli_agents::{Env, McpServer};
    let launch = Launch::Acp(AcpLaunch {
        program: env!("CARGO_BIN_EXE_fake_agent").into(),
        args: vec!["--mcp-http".into()],
        cwd: std::env::temp_dir(),
        mcp_servers: vec![McpServer::Http {
            name: "github".into(),
            url: "https://api.githubcopilot.com/mcp/".into(),
            headers: Env::new([("Authorization".to_string(), "Bearer ghp-filled".to_string())]),
        }],
        model: None,
        effort: None,
        resume: None,
        env: Env::default(),
        access: Default::default(),
    });
    let session = spawn(&launch, Arc::new(|| {})).unwrap();
    session.send(SessionCommand::Prompt("[headers]".into()));
    let reply: String = turn(&session)
        .iter()
        .filter_map(|e| if let SessionEvent::MessageChunk(t) = e { Some(t.as_str()) } else { None })
        .collect();
    assert!(reply.contains("Headers: github [Authorization: Bearer ghp-filled]."), "{reply}");
}
