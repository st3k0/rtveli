//! The core end to end against the scripted fake agent: agents, sessions, permissions, edits,
//! and history that survives reopening the database.

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{AgentId, AgentSpec, MessageBody, Provider, ToolStatus};
use rtveli_core::{Command, Core, CoreError, Outcome, Status};
use rtveli_store::StoreError;

fn spec(name: &str, folder: &Path, instructions: &str) -> AgentSpec {
    AgentSpec {
        name: name.into(),
        instructions: instructions.into(),
        provider: Provider::Custom { command: format!("\"{}\"", fake_agent().display()) },
        folder: folder.join(name),
    }
}

fn create(core: &mut Core, spec: AgentSpec) -> AgentId {
    match core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn send(core: &mut Core, agent: AgentId, text: &str) {
    core.execute(Command::Send { agent, text: text.into() }).unwrap_or_else(|e| panic!("send: {e}"));
}

/// Poll until `done` holds, as the window would on each wake.
fn wait_until(core: &mut Core, done: impl Fn(&Core) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(10) {
        core.poll();
        if done(core) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn finish_turn(core: &mut Core, agent: AgentId) {
    wait_until(core, |c| c.status(agent) == Status::Ready);
}

fn replies(core: &Core, agent: AgentId) -> Vec<String> {
    core.messages(agent)
        .iter()
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

fn open(path: &Path) -> Core {
    Core::open(path, Arc::new(|| {})).unwrap_or_else(|e| panic!("open: {e}"))
}

#[test]
fn a_message_starts_the_session_and_the_reply_streams_into_one_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(&dir.path().join("rtveli.db"));
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    assert_eq!(core.status(ada), Status::Idle);
    assert!(dir.path().join("Ada").is_dir(), "the agent's folder is created");

    send(&mut core, ada, "hello");
    assert!(core.status(ada).is_busy());
    finish_turn(&mut core, ada);
    // No instructions and no history: the first prompt is the message as typed.
    assert_eq!(replies(&core, ada), ["You said: hello"]);
    assert_eq!(core.messages(ada).len(), 2);
}

#[test]
fn a_new_session_is_told_the_instructions_and_later_prompts_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(&dir.path().join("rtveli.db"));
    let ada = create(&mut core, spec("Ada", dir.path(), "You fix bugs."));
    send(&mut core, ada, "first");
    finish_turn(&mut core, ada);
    send(&mut core, ada, "second");
    finish_turn(&mut core, ada);
    let replies = replies(&core, ada);
    assert!(
        replies[0].contains("You are Ada") && replies[0].contains("You fix bugs.") && replies[0].ends_with("first")
    );
    assert_eq!(replies[1], "You said: second");
}

#[test]
fn history_survives_a_restart_and_seeds_the_next_session() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let ada = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        send(&mut core, ada, "please edit the notes");
        finish_turn(&mut core, ada);
        ada
    };

    let mut core = open(&db);
    assert_eq!(core.agents().len(), 1);
    assert_eq!(core.status(ada), Status::Idle, "no session runs until the next message");
    let kinds: Vec<&str> = core.messages(ada).iter().map(|m| m.body.kind()).collect();
    assert_eq!(kinds, ["user", "agent", "tool"]);
    let MessageBody::Tool(edit) = &core.messages(ada)[2].body else { unreachable!() };
    assert_eq!((edit.status, edit.edits.len()), (ToolStatus::Completed, 1), "the diff is stored");

    send(&mut core, ada, "what did you do?");
    finish_turn(&mut core, ada);
    let last = replies(&core, ada).pop().unwrap_or_default();
    assert!(last.contains("restored from Rtveli's history"), "{last}");
    assert!(last.contains("User: please edit the notes") && last.contains("[Ada used a tool: Edit notes.txt (done)]"));
}

#[test]
fn permission_answers_reach_the_agent_and_are_noted() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    send(&mut core, ada, "permission please");
    wait_until(&mut core, |c| c.permission(ada).is_some());
    let allow = core.permission(ada).and_then(|p| p.options.iter().find(|o| o.kind.allows())).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { agent: ada, option_id: allow }).unwrap();
    finish_turn(&mut core, ada);

    let bodies: Vec<&MessageBody> = core.messages(ada).iter().map(|m| &m.body).collect();
    assert!(bodies.iter().any(|b| matches!(b, MessageBody::Tool(c) if c.status == ToolStatus::Completed)));
    assert!(bodies.contains(&&MessageBody::Notice { text: "Allow once: Run `ls`".into() }));
    assert!(replies(&core, ada).last().is_some_and(|r| r.ends_with("Ran it.")));
}

#[test]
fn stop_cancels_the_turn_and_its_open_question() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    send(&mut core, ada, "permission please");
    wait_until(&mut core, |c| c.permission(ada).is_some());

    let busy = core.execute(Command::Send { agent: ada, text: "another".into() });
    assert!(matches!(busy, Err(CoreError::Busy { .. })), "one turn at a time");

    core.execute(Command::Cancel { agent: ada }).unwrap();
    finish_turn(&mut core, ada);
    assert!(core.permission(ada).is_none());
    assert_eq!(core.messages(ada).last().map(|m| &m.body), Some(&MessageBody::Notice { text: "Stopped.".into() }));
}

#[test]
fn editing_an_agent_ends_its_session_and_deleting_removes_everything() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    send(&mut core, ada, "hi");
    finish_turn(&mut core, ada);

    core.execute(Command::UpdateAgent { agent: ada, spec: spec("Ada", dir.path(), "Be brief.") }).unwrap();
    assert_eq!(core.status(ada), Status::Idle);
    assert_eq!(core.agent(ada).map(|a| a.spec.instructions.as_str()), Some("Be brief."));

    core.execute(Command::DeleteAgent { agent: ada }).unwrap();
    assert!(core.agents().is_empty() && core.messages(ada).is_empty());
    let gone = core.execute(Command::Send { agent: ada, text: "hi".into() });
    assert!(matches!(gone, Err(CoreError::Store(StoreError::NoSuchAgent(_)))));
}

#[test]
fn bad_specs_and_messages_are_refused_with_a_reason() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));

    let taken = core.execute(Command::CreateAgent { spec: spec(" ada ", dir.path(), "") });
    assert_eq!(taken.err().map(|e| e.to_string()).as_deref(), Some("An agent named “ada” already exists."));
    let bad = core.execute(Command::CreateAgent { spec: spec("no spaces", dir.path(), "") });
    assert!(matches!(bad, Err(CoreError::Spec(_))));
    assert!(matches!(core.execute(Command::Send { agent: ada, text: "  ".into() }), Err(CoreError::EmptyMessage)));
    assert_eq!(core.agents().len(), 1);
}

#[test]
fn an_agent_that_cannot_start_reports_why() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let broken = AgentSpec {
        provider: Provider::Custom { command: "rtveli-no-such-agent".into() },
        ..spec("Ada", dir.path(), "")
    };
    let ada = create(&mut core, broken);
    let err = core.execute(Command::Send { agent: ada, text: "hi".into() }).err().map(|e| e.to_string());
    assert!(err.is_some_and(|e| e.contains("could not start `rtveli-no-such-agent`")));
    assert_eq!(core.status(ada), Status::Idle);
    assert!(core.messages(ada).is_empty(), "nothing is recorded for a message that never went out");
}
