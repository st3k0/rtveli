//! The core end to end against the scripted fake agent: agents, channels, routing, sessions,
//! permissions, handoffs through the real team tools, and history that survives a restart.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{fake_agent, rtveli_mcp};
use rtveli_core::model::{
    AgentId, AgentSpec, ChannelId, ChannelSpec, MessageBody, Provider, ProviderKind, ToolStatus, UsageRange,
};
use rtveli_core::{Command, Core, CoreError, MAX_HANDOFF_DEPTH, Outcome, Status};
use rtveli_store::StoreError;
use serde_json::json;

fn spec(name: &str, folder: &Path, instructions: &str) -> AgentSpec {
    AgentSpec {
        name: name.into(),
        instructions: instructions.into(),
        provider: fake(&[]),
        folder: folder.join(name),
        fallback: None,
        ..AgentSpec::default()
    }
}

/// The fake agent, with arguments (`--limited`: every turn hits a plan limit).
fn fake(args: &[&str]) -> Provider {
    let mut command = format!("\"{}\"", fake_agent().display());
    for arg in args {
        command.push(' ');
        command.push_str(arg);
    }
    Provider::Custom { command }
}

fn create(core: &mut Core, spec: AgentSpec) -> AgentId {
    match core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn group(core: &mut Core, name: &str, members: &[AgentId]) -> ChannelId {
    let spec = ChannelSpec { name: name.into(), topic: "Ship v2".into(), members: members.to_vec(), lead: None };
    match core.execute(Command::CreateChannel { spec }) {
        Ok(Outcome::ChannelCreated(id)) => id,
        other => panic!("channel: {other:?}"),
    }
}

fn dm(core: &Core, agent: AgentId) -> ChannelId {
    core.direct_channel(agent).unwrap_or_else(|| panic!("no direct channel"))
}

fn send(core: &mut Core, channel: ChannelId, text: &str) -> Vec<AgentId> {
    match core.execute(Command::send(channel, text)) {
        Ok(Outcome::Sent { to }) => to,
        other => panic!("send: {other:?}"),
    }
}

/// Poll until `done` holds, as the window would on each wake.
fn wait_until(core: &mut Core, done: impl Fn(&Core) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        if done(core) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn settle(core: &mut Core) {
    wait_until(core, |c| !c.any_busy());
}

/// The agent's replies in the channel, in order.
fn replies(core: &Core, channel: ChannelId, agent: AgentId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter(|m| m.author.agent() == Some(agent))
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

fn open(path: &Path) -> Core {
    Core::open(path, Arc::new(|| {})).unwrap_or_else(|e| panic!("open: {e}"))
}

fn with_team_tools() -> Core {
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    core
}

// Direct channels (M1 behaviour)

#[test]
fn a_direct_message_starts_the_session_and_the_reply_streams_into_one_entry() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = open(&dir.path().join("rtveli.db"));
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    assert_eq!(core.status(ada, channel), Status::Idle);
    assert!(dir.path().join("Ada").is_dir(), "the agent's folder is created");

    assert_eq!(send(&mut core, channel, "hello"), [ada]);
    assert!(core.status(ada, channel).is_busy());
    settle(&mut core);
    // No instructions and no history: the first prompt is the message as typed.
    assert_eq!(replies(&core, channel, ada), ["You said: hello"]);
    assert_eq!(core.messages(channel).len(), 2);
}

#[test]
fn a_new_session_is_told_the_instructions_and_later_prompts_are_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), "You fix bugs."));
    let channel = dm(&core, ada);
    send(&mut core, channel, "first");
    settle(&mut core);
    send(&mut core, channel, "second");
    settle(&mut core);
    let replies = replies(&core, channel, ada);
    assert!(
        replies[0].contains("You are Ada") && replies[0].contains("You fix bugs.") && replies[0].ends_with("first")
    );
    assert_eq!(replies[1], "You said: second");
}

#[test]
fn messages_sent_while_busy_wait_their_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [slow]");
    send(&mut core, channel, "two");
    assert_eq!(core.queued(ada, channel), 1);
    settle(&mut core);
    assert_eq!(replies(&core, channel, ada), ["You said: one [slow]", "You said: two"]);
}

#[test]
fn history_survives_a_restart_and_seeds_the_next_session() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, channel) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let channel = dm(&core, ada);
        send(&mut core, channel, "please edit the notes");
        settle(&mut core);
        (ada, channel)
    };

    let mut core = open(&db);
    assert_eq!((core.agents().len(), core.direct_channel(ada)), (1, Some(channel)));
    assert_eq!(core.status(ada, channel), Status::Idle, "no session runs until the next message");
    let kinds: Vec<&str> = core.messages(channel).iter().map(|m| m.body.kind()).collect();
    assert_eq!(kinds, ["user", "agent", "tool"]);
    let MessageBody::Tool(edit) = &core.messages(channel)[2].body else { unreachable!() };
    assert_eq!((edit.status, edit.edits.len()), (ToolStatus::Completed, 1), "the diff is stored");

    send(&mut core, channel, "what did you do?");
    settle(&mut core);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(last.contains("restored from Rtveli's history"), "{last}");
    assert!(last.contains("User: please edit the notes") && last.contains("[Ada used a tool: Edit notes.txt (done)]"));
}

#[test]
fn an_agent_that_can_picks_its_session_up_again_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, channel) = {
        let mut core = open(&db);
        let spec = AgentSpec { provider: fake(&["--resumable"]), ..spec("Ada", dir.path(), "You fix failing tests.") };
        let ada = create(&mut core, spec);
        let channel = dm(&core, ada);
        send(&mut core, channel, "please edit the notes");
        settle(&mut core);
        (ada, channel)
    };

    // It remembers the conversation itself: it's only told what's new.
    let mut core = open(&db);
    send(&mut core, channel, "what did you do?");
    settle(&mut core);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(!last.contains("restored from Rtveli's history") && !last.contains("Your instructions"), "{last}");
    assert!(last.contains("what did you do?"), "{last}");

    // New instructions: its saved sessions knew the old ones, so it starts afresh.
    let spec = AgentSpec { instructions: "You review changes.".into(), ..core.agent(ada).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: ada, spec }).unwrap();
    drop(core);
    let mut core = open(&db);
    send(&mut core, channel, "and now?");
    settle(&mut core);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(last.contains("Your instructions:\nYou review changes."), "{last}");
}

#[test]
fn a_resumed_agent_hears_what_was_said_since_it_last_looked() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, launch) = {
        let mut core = open(&db);
        let ada = create(&mut core, AgentSpec { provider: fake(&["--resumable"]), ..spec("Ada", dir.path(), "") });
        let linus = create(&mut core, spec("Linus", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada, linus]);
        send(&mut core, launch, "@Ada first task");
        settle(&mut core);
        send(&mut core, launch, "@Linus meanwhile, look at the docs");
        settle(&mut core);
        (ada, launch)
    };
    let mut core = open(&db);
    send(&mut core, launch, "@Ada second task");
    settle(&mut core);
    let last = replies(&core, launch, ada).pop().unwrap_or_default();
    // What's new starts after its own last turn: the message to Linus, not the first task again.
    assert!(last.contains("New in #launch since your last turn:\nUser: @Linus meanwhile, look at the docs"), "{last}");
}

#[test]
fn permission_answers_reach_the_agent_and_are_noted() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    let (asker, request) = core.permissions(channel)[0];
    assert_eq!(asker, ada);
    let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    settle(&mut core);

    let bodies: Vec<&MessageBody> = core.messages(channel).iter().map(|m| &m.body).collect();
    assert!(bodies.iter().any(|b| matches!(b, MessageBody::Tool(c) if c.status == ToolStatus::Completed)));
    assert!(bodies.contains(&&MessageBody::Notice { text: "Allow once: Run `ls`".into() }));
    assert!(replies(&core, channel, ada).last().is_some_and(|r| r.ends_with("Ran it.")));
}

#[test]
fn files_named_with_an_at_sign_are_listed_and_passed_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let folder = core.agent(ada).unwrap().spec.folder.clone();
    std::fs::create_dir_all(folder.join("src")).unwrap();
    std::fs::create_dir_all(folder.join("node_modules/x")).unwrap();
    std::fs::write(folder.join("src/session.rs"), "fn main() {}").unwrap();
    std::fs::write(folder.join("node_modules/x/index.js"), "").unwrap();
    std::fs::write(folder.join(".env"), "SECRET=1").unwrap();
    let channel = dm(&core, ada);
    assert_eq!(core.files(channel).unwrap(), ["src/session.rs"], "no dependencies or hidden files");

    send(&mut core, channel, "look at @src/session.rs and @src/gone.rs");
    settle(&mut core);
    let heard = replies(&core, channel, ada).join("");
    assert!(heard.contains("Files mentioned") && heard.contains("- src/session.rs"), "{heard}");
    assert!(!heard.contains("- src/gone.rs"), "only files that are there");
}

#[test]
fn attached_files_are_kept_and_agents_are_told_where() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let shot = core.attach("../screens/login.png", b"\x89PNG fake").unwrap();
    assert_eq!((shot.name.as_str(), shot.size), ("login.png", 9), "folders in the name are dropped");
    assert_eq!(std::fs::read(&shot.path).unwrap(), b"\x89PNG fake");

    // Files alone are a message too.
    let sent = core
        .execute(Command::Send {
            channel,
            text: String::new(),
            attachments: vec![shot.id],
            reply_to: None,
            model: None,
            plan: false,
            thread: None,
        })
        .unwrap();
    assert_eq!(sent, Outcome::Sent { to: vec![ada] });
    settle(&mut core);
    let mine = core.messages(channel).iter().find(|m| m.author.agent().is_none()).unwrap();
    assert_eq!(mine.body.attachments(), std::slice::from_ref(&shot));
    let heard = replies(&core, channel, ada).join("");
    assert!(heard.contains(&shot.path.display().to_string()), "Ada was told where it is: {heard}");

    let too_big = vec![0u8; usize::try_from(rtveli_core::model::Attachment::MAX_SIZE).unwrap() + 1];
    let error = core.attach("huge.bin", &too_big).unwrap_err().to_string();
    assert!(error.starts_with("huge.bin is too big to attach"), "{error}");
    let gone = rtveli_core::model::AttachmentId(999);
    let error = core
        .execute(Command::Send {
            channel,
            text: "see".into(),
            attachments: vec![gone],
            reply_to: None,
            model: None,
            plan: false,
            thread: None,
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "That attachment is gone. Attach the file again.");
}

#[test]
fn each_reader_has_their_own_unread_news() {
    use rtveli_core::model::{Author, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "hello");
    settle(&mut core);
    assert_eq!(core.unread_for(None, channel), 1, "Ada's reply; your own message isn't news");

    // A newcomer starts with everything read; then has news of their own.
    let (nino, _) = core.invite("Nino", Role::Member).unwrap();
    assert_eq!(core.unread_for(Some(nino.id), channel), 0);
    let as_nino = Author::Person(nino.as_ref());
    core.execute_as(as_nino.clone(), Command::send(channel, "hi from Nino")).unwrap();
    settle(&mut core);
    assert_eq!(core.unread_for(Some(nino.id), channel), 1, "Ada's answer to Nino");
    assert_eq!(core.unread_for(None, channel), 3, "for you: Nino's message too");

    let last = core.messages(channel).last().unwrap().id;
    core.execute_as(as_nino, Command::MarkRead { channel, message: last, thread: None }).unwrap();
    assert_eq!((core.unread_for(Some(nino.id), channel), core.unread_for(None, channel)), (0, 3));
    let first = core.messages(channel)[0].id;
    core.execute(Command::MarkRead { channel, message: last, thread: None }).unwrap();
    core.execute(Command::MarkRead { channel, message: first, thread: None }).unwrap();
    assert_eq!(core.unread_for(None, channel), 0, "reading never moves back");
    let snapshot = core.snapshot_for(Some(nino.id));
    assert_eq!(snapshot.channels.iter().find(|c| c.channel.id == channel).map(|c| c.unread), Some(0));
}

#[test]
fn pins_keep_the_order_they_were_pinned_in_and_pinning_twice_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ops, launch, docs) = {
        let mut core = open(&db);
        let (ops, launch, docs) =
            (group(&mut core, "ops", &[]), group(&mut core, "launch", &[]), group(&mut core, "docs", &[]));
        let pin = |core: &mut Core, channel, pinned| core.execute(Command::PinChat { channel, pinned }).unwrap();
        pin(&mut core, launch, true);
        pin(&mut core, ops, true);
        pin(&mut core, launch, true);
        pin(&mut core, docs, false);
        assert_eq!(core.pinned_for(None), [launch, ops], "pinning again or unpinning what isn't changes nothing");
        pin(&mut core, launch, false);
        pin(&mut core, docs, true);
        pin(&mut core, launch, true);
        assert_eq!(rtveli_core::Workspace::pinned(&core), [ops, docs, launch], "a new pin goes last");
        (ops, launch, docs)
    };
    let mut core = open(&db);
    assert_eq!(core.snapshot().pinned, [ops, docs, launch], "pins survive a restart");
    let gone = ChannelId(999);
    let error = core.execute(Command::PinChat { channel: gone, pinned: true }).unwrap_err();
    assert!(matches!(error, CoreError::Store(StoreError::NoSuchChannel(c)) if c == gone), "{error:?}");
}

#[test]
fn each_person_has_their_own_pins_and_they_go_with_the_chat_and_the_person() {
    use rtveli_core::model::{Author, Role};
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ops, launch) = (group(&mut core, "ops", &[]), group(&mut core, "launch", &[]));
    let (nino, _) = core.invite("Nino", Role::Member).unwrap();
    let (lela, _) = core.invite("Lela", Role::Owner).unwrap();
    core.execute_as(Author::Person(nino.as_ref()), Command::PinChat { channel: launch, pinned: true }).unwrap();
    core.execute_as(Author::Person(lela.as_ref()), Command::PinChat { channel: ops, pinned: true }).unwrap();
    core.execute(Command::PinChat { channel: ops, pinned: true }).unwrap();
    core.execute(Command::PinChat { channel: launch, pinned: true }).unwrap();
    assert_eq!(core.snapshot_for(Some(nino.id)).pinned, [launch], "only Nino's own");
    assert_eq!(core.snapshot_for(Some(lela.id)).pinned, [ops]);
    assert_eq!(core.snapshot().pinned, [ops, launch]);

    core.execute(Command::DeleteChannel { channel: ops }).unwrap();
    assert_eq!((core.pinned_for(None), core.pinned_for(Some(lela.id))), (&[launch][..], &[][..]));
    core.remove_person(nino.id).unwrap();
    assert!(core.pinned_for(Some(nino.id)).is_empty());
    assert_eq!(core.snapshot().pinned, [launch], "removing someone leaves others' pins");
}

#[test]
fn permission_rules_answer_questions_without_asking() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let (ada_dm, linus_dm) = (dm(&core, ada), dm(&core, linus));

    // "Always allow" on a waiting question answers it at once, and the ones after it.
    send(&mut core, ada_dm, "permission please");
    wait_until(&mut core, |c| !c.permissions(ada_dm).is_empty());
    let title = core.permissions(ada_dm)[0].1.title.clone();
    core.execute(Command::AddPermissionRule { agent: Some(ada), pattern: title, allow: true }).unwrap();
    assert!(core.permissions(ada_dm).is_empty());
    settle(&mut core);
    send(&mut core, ada_dm, "permission again");
    settle(&mut core);
    let notes = |core: &Core, channel| -> Vec<String> {
        core.messages(channel)
            .iter()
            .filter_map(|m| match &m.body {
                MessageBody::Notice { text } if text.contains("by your rule") => Some(text.clone()),
                _ => None,
            })
            .collect()
    };
    assert_eq!(notes(&core, ada_dm), ["Allowed by your rule: Run `ls`"; 2]);
    assert!(replies(&core, ada_dm, ada).iter().filter(|r| r.ends_with("Ran it.")).count() == 2);

    // Ada's rule isn't Linus's; a rule for everyone that refuses is.
    send(&mut core, linus_dm, "permission please");
    wait_until(&mut core, |c| !c.permissions(linus_dm).is_empty());
    core.execute(Command::Cancel { channel: linus_dm }).unwrap();
    core.execute(Command::AddPermissionRule { agent: None, pattern: "Run `*".into(), allow: false }).unwrap();
    send(&mut core, linus_dm, "permission please");
    settle(&mut core);
    assert_eq!(notes(&core, linus_dm), ["Refused by your rule: Run `ls`"]);
    assert!(replies(&core, linus_dm, linus).last().is_some_and(|r| r.ends_with("Skipped it.")));
    // Ada's own rule still comes first for her.
    assert_eq!(core.rule_for(ada, "Run `ls`").map(|r| r.allow), Some(true));

    let everyone = core.rules().iter().find(|r| r.agent.is_none()).unwrap().id;
    core.execute(Command::RemovePermissionRule { rule: everyone }).unwrap();
    assert_eq!(core.rules().len(), 1);
    let error =
        core.execute(Command::AddPermissionRule { agent: None, pattern: "  ".into(), allow: true }).unwrap_err();
    assert!(error.to_string().starts_with("Write what the rule answers"));
}

#[test]
fn stop_cancels_the_turn_its_question_and_the_waiting_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "permission please");
    send(&mut core, channel, "and then this");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());

    core.execute(Command::Cancel { channel }).unwrap();
    settle(&mut core);
    assert!(core.permissions(channel).is_empty());
    assert_eq!(core.queued(ada, channel), 0);
    assert_eq!(core.messages(channel).last().map(|m| &m.body), Some(&MessageBody::Notice { text: "Stopped.".into() }));
}

#[test]
fn editing_an_agent_ends_its_sessions_and_deleting_removes_its_direct_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "hi");
    settle(&mut core);

    core.execute(Command::UpdateAgent { agent: ada, spec: spec("Grace", dir.path(), "Be brief.") }).unwrap();
    assert_eq!(core.status(ada, channel), Status::Idle);
    assert_eq!(core.channel(channel).map(|c| c.name()), Some("Grace"), "the direct channel follows the name");

    core.execute(Command::DeleteAgent { agent: ada }).unwrap();
    assert!(core.agents().is_empty() && core.channel(channel).is_none() && core.messages(channel).is_empty());
    let gone = core.execute(Command::send(channel, "hi"));
    assert!(matches!(gone, Err(CoreError::Store(StoreError::NoSuchChannel(_)))));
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
    let bad_channel = core
        .execute(Command::CreateChannel { spec: ChannelSpec { name: "two words".into(), ..ChannelSpec::default() } });
    assert!(matches!(bad_channel, Err(CoreError::Channel(_))));
    let empty = core.execute(Command::send(dm(&core, ada), "  "));
    assert!(matches!(empty, Err(CoreError::EmptyMessage)));
}

#[test]
fn commands_are_counted_when_they_succeed() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    assert_eq!(core.commands_run(), 0);
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    assert_eq!(core.commands_run(), 1);
    // A refused command changed nothing, so there is nothing to tell anyone.
    assert!(core.execute(Command::CreateAgent { spec: spec("Ada", dir.path(), "") }).is_err());
    assert_eq!(core.commands_run(), 1);
    let direct = dm(&core, ada);
    send(&mut core, direct, "hello");
    assert_eq!(core.commands_run(), 2);
}

#[test]
fn an_agent_that_cannot_start_says_why_in_the_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let broken = AgentSpec {
        provider: Provider::Custom { command: "rtveli-no-such-agent".into() },
        ..spec("Ada", dir.path(), "")
    };
    let ada = create(&mut core, broken);
    let channel = dm(&core, ada);
    send(&mut core, channel, "hi");
    assert_eq!(core.status(ada, channel), Status::Idle);
    let last = core.messages(channel).last().map(|m| (m.author.agent(), m.body.clone()));
    assert!(
        matches!(last, Some((Some(a), MessageBody::Error { text })) if a == ada && text.contains("could not start `rtveli-no-such-agent`"))
    );
}

// Group channels

#[test]
fn mentions_route_messages_to_members() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let grace = create(&mut core, spec("Grace", dir.path(), ""));
    let launch = group(&mut core, "#launch", &[ada, linus]);
    assert_eq!(core.channel(launch).map(|c| c.name()), Some("launch"), "a leading # is dropped");

    assert_eq!(send(&mut core, launch, "@ada fix the test"), [ada]);
    assert_eq!(send(&mut core, launch, "morning, everyone"), [], "no mention, two members: nobody");
    assert_eq!(send(&mut core, launch, "@all stand-up @Ada"), [ada, linus]);
    assert_eq!(send(&mut core, launch, "@Grace can you look?"), []);
    let note = core.messages(launch).last().map(|m| m.body.clone());
    assert_eq!(
        note,
        Some(MessageBody::Notice {
            text: "Grace isn't in #launch. Add them in the channel's settings to ask them here.".into()
        })
    );
    settle(&mut core);

    let solo = group(&mut core, "solo", &[grace]);
    assert_eq!(send(&mut core, solo, "no mention needed"), [grace], "the only member gets it");
    settle(&mut core);
}

#[test]
fn agents_learn_the_channel_and_what_others_said_since_their_last_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), "You fix failing tests."));
    let linus = create(&mut core, spec("Linus", dir.path(), "You review changes."));
    let launch = group(&mut core, "launch", &[ada, linus]);

    send(&mut core, launch, "@Linus hello");
    settle(&mut core);
    let first = replies(&core, launch, linus).pop().unwrap_or_default();
    assert!(first.contains("You are in the channel #launch. Topic: Ship v2"), "{first}");
    assert!(first.contains("- Ada: You fix failing tests."));
    assert!(!first.contains("handoff"), "no team tools without the hub");

    send(&mut core, launch, "@Ada status?");
    settle(&mut core);
    send(&mut core, launch, "@Linus and you?");
    settle(&mut core);
    let second = replies(&core, launch, linus).pop().unwrap_or_default();
    assert!(
        second.starts_with("You said: \nNew in #launch since your last turn:\nUser: @Ada status?\nAda: You said:"),
        "{second}"
    );
    assert!(second.ends_with("The user wrote, mentioning you:\n@Linus and you?"));
}

/// Poll, as the window would, until the core holds page calls for the app; take them.
fn page_calls(core: &mut Core) -> Vec<rtveli_core::PageCall> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        let calls = core.take_page_calls();
        if !calls.is_empty() {
            return calls;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("no page call came");
}

fn browsing(core: &mut Core, dir: &Path, name: &str) -> AgentId {
    core.set_pages_host(true);
    create(core, AgentSpec { browser: true, ..spec(name, dir, "") })
}

#[test]
fn page_tools_wait_for_the_app_to_answer_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = browsing(&mut core, dir.path(), "Ada");
    let own = dm(&core, ada);
    let call = json!({ "url": "http://localhost:5173" });
    send(&mut core, own, &format!("Check the app\nmcp open_page {call}"));
    let calls = page_calls(&mut core);
    assert_eq!(calls.len(), 1);
    let call = calls.into_iter().next().unwrap();
    assert_eq!((call.agent, call.channel, call.tool.as_str()), (ada, own, "open_page"));
    assert_eq!(call.args["url"], "http://localhost:5173", "this computer's pages need no yes");
    call.answer(Ok("Harvest tastings (http://localhost:5173/)".into()));
    settle(&mut core);
    let said = replies(&core, own, ada).join("");
    assert!(said.contains("You have a web browser beside the chat"), "told about the panel: {said}");
    assert!(said.contains("Tool said: Harvest tastings"), "{said}");
    assert!(core.permissions(own).is_empty(), "Rtveli approves its own tools");
}

#[test]
fn page_tools_are_only_for_agents_that_may_browse_where_pages_show() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let call = json!({ "url": "http://localhost:5173" });
    // No window that shows pages (a server, Linux).
    let ada = create(&mut core, AgentSpec { browser: true, ..spec("Ada", dir.path(), "") });
    let own = dm(&core, ada);
    send(&mut core, own, &format!("mcp open_page {call}"));
    settle(&mut core);
    assert!(replies(&core, own, ada).join("").contains("The browser panel isn't available to you here."));
    // Pages show, but the agent may not browse, or browses in Chrome through Browse.
    core.set_pages_host(true);
    for (name, browser, browse) in [("Linus", false, false), ("Grace", true, true)] {
        let agent = create(&mut core, AgentSpec { browser, browse, ..spec(name, dir.path(), "") });
        let own = dm(&core, agent);
        send(&mut core, own, "mcp read_page {}");
        settle(&mut core);
        let said = replies(&core, own, agent).join("");
        assert!(
            said.contains("isn't available to you here") && !said.contains("You have a web browser"),
            "{name}: {said}"
        );
    }
}

#[test]
fn another_site_asks_the_person_first() {
    use rtveli_core::Need;
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = browsing(&mut core, dir.path(), "Ada");
    let own = dm(&core, ada);
    let call = json!({ "url": "https://example.com/docs" });
    send(&mut core, own, &format!("mcp open_page {call}"));
    settle(&mut core);
    assert!(replies(&core, own, ada).join("").contains("Asked the user to let you open pages on example.com"));
    assert!(core.take_page_calls().is_empty(), "nothing opens before the yes");
    let asked = Need::PageSite { channel: own, agent: ada, site: "example.com".into() };
    assert!(core.needs().contains(&asked));
    assert!(core.snapshot().channels.iter().any(|c| c.channel.id == own && c.asking));

    // Always: a rule, a line in the chat, and the agent hears it and tries again.
    let allow = Command::AllowSite { channel: own, agent: ada, site: "example.com".into(), allow: true, always: true };
    core.execute(allow.clone()).unwrap();
    assert!(
        core.rules()
            .iter()
            .any(|r| r.agent == Some(ada) && r.allow && r.pattern == rtveli_core::site_rule("example.com"))
    );
    assert!(!core.needs().contains(&asked));
    assert!(core.execute(allow).is_err(), "answered already");
    settle(&mut core);
    assert!(replies(&core, own, ada).join("").contains("The user let you open pages on example.com"));
    send(&mut core, own, &format!("mcp open_page {call}"));
    assert_eq!(page_calls(&mut core)[0].args["url"], "https://example.com/docs", "the rule lets it through");

    // A refusal by rule says so at once.
    core.execute(Command::AddPermissionRule {
        agent: Some(ada),
        pattern: rtveli_core::site_rule("evil.test"),
        allow: false,
    })
    .unwrap();
    let evil = json!({ "url": "https://evil.test" });
    send(&mut core, own, &format!("mcp open_page {evil}"));
    settle(&mut core);
    assert!(replies(&core, own, ada).join("").contains("The user doesn't let you open pages on evil.test."));
}

#[test]
fn a_planning_turn_reads_pages_but_changes_nothing_on_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    core.set_pages_host(true);
    let ada = create(&mut core, AgentSpec { browser: true, plan_first: true, ..spec("Ada", dir.path(), "") });
    let own = dm(&core, ada);
    let click = json!({ "ref": "e4" });
    send(&mut core, own, &format!("mcp click {click}"));
    settle(&mut core);
    assert!(replies(&core, own, ada).join("").contains("You're planning: don't change anything yet."));
    assert!(core.take_page_calls().is_empty());
}

#[test]
fn an_agent_hands_work_to_another_through_the_team_tools() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), "You fix failing tests."));
    let linus = create(&mut core, spec("Linus", dir.path(), "You review changes."));
    let launch = group(&mut core, "launch", &[ada, linus]);

    let call = json!({ "to": "Linus", "task": "Review the notes" });
    send(&mut core, launch, &format!("@Ada fix it, then hand over\nmcp handoff {call}"));
    settle(&mut core);

    let ada_says = replies(&core, launch, ada).join("");
    assert!(ada_says.contains("handoff gives a task to another agent here"), "Ada was told about the tools");
    assert!(ada_says.contains("Tool said: Handed to Linus."), "{ada_says}");
    let handoff = core.messages(launch).iter().find_map(|m| match &m.body {
        MessageBody::Handoff { to, task, .. } => Some((m.author.agent(), to.id, task.clone())),
        _ => None,
    });
    assert_eq!(handoff, Some((Some(ada), linus, "Review the notes".into())));
    let linus_says = replies(&core, launch, linus).join("");
    assert!(linus_says.contains("Ada handed you a task:\nReview the notes"), "{linus_says}");
    assert!(core.permissions(launch).is_empty(), "Rtveli approves its own tools");
}

#[test]
fn agents_remember_through_the_tool_and_start_sessions_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let mine = json!({ "note": "Tests run with  cargo test" });
    let team = json!({ "note": "We ship on Fridays", "team": true });
    send(&mut core, channel, &format!("note these\nmcp remember {mine}\nmcp remember {team}"));
    settle(&mut core);
    let notes: Vec<(Option<AgentId>, String)> = core.memories().iter().map(|m| (m.agent, m.text.clone())).collect();
    assert_eq!(notes, [(Some(ada), "Tests run with cargo test".into()), (None, "We ship on Fridays".into())]);
    let said: Vec<&MessageBody> = core.messages(channel).iter().map(|m| &m.body).collect();
    assert!(said.contains(&&MessageBody::Notice { text: "Ada will remember: Tests run with cargo test".into() }));

    // A new session starts with both.
    let spec = AgentSpec { instructions: "Be brief.".into(), ..core.agent(ada).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: ada, spec }).unwrap();
    send(&mut core, channel, "hello again");
    settle(&mut core);
    let heard = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(heard.contains("What you remember from earlier sessions:\n- Tests run with cargo test"), "{heard}");
    assert!(heard.contains("What your team remembers:\n- We ship on Fridays"), "{heard}");

    // People forget, and add their own; notes are kept short.
    let team_note = core.memories()[1].id;
    core.execute(Command::Forget { memory: team_note }).unwrap();
    core.execute(Command::Remember { agent: None, text: "Use British spelling".into() }).unwrap();
    assert_eq!(core.memories().len(), 2);
    let error = core.execute(Command::Remember { agent: Some(ada), text: "x".repeat(501) }).unwrap_err();
    assert!(error.to_string().starts_with("Keep it to 500 characters"), "{error}");
}

#[test]
fn a_message_starting_with_a_skill_gives_agents_its_instructions() {
    use rtveli_core::model::SkillSpec;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "/review src/session.rs");
    settle(&mut core);
    let mine = core.messages(channel).iter().find(|m| m.author.agent().is_none()).unwrap();
    assert_eq!(mine.body.text(), Some("/review src/session.rs"), "the chat shows what was typed");
    let heard = replies(&core, channel, ada).join("");
    assert!(heard.contains("Use the skill /review (Review changes for bugs and risks):"), "{heard}");
    assert!(heard.contains("It's for: src/session.rs"), "{heard}");

    // Skills are made, changed and deleted; a name that isn't one is just text.
    let spec = SkillSpec { name: "/Deploy".into(), description: "Ship it".into(), text: "Run make deploy.".into() };
    core.execute(Command::CreateSkill { spec }).unwrap();
    let deploy = core.skills().iter().find(|s| s.spec.name == "deploy").unwrap().id;
    let bad = SkillSpec { name: "ship it".into(), description: String::new(), text: "x".into() };
    let error = core.execute(Command::UpdateSkill { skill: deploy, spec: bad }).unwrap_err().to_string();
    assert!(error.starts_with("Name the skill with lowercase letters"), "{error}");
    core.execute(Command::DeleteSkill { skill: deploy }).unwrap();
    assert_eq!(core.skills().len(), 3);
    send(&mut core, channel, "/deploy now");
    settle(&mut core);
    assert!(replies(&core, channel, ada).last().is_some_and(|r| !r.contains("Use the skill")));
}

#[test]
fn a_running_browse_handoff_waits_on_the_person() {
    use rtveli_agents::{SessionEvent, ToolCallUpdate};
    use rtveli_core::Need;
    use rtveli_core::model::ToolCall;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, AgentSpec { browser: true, ..spec("Ada", dir.path(), "") });
    let channel = dm(&core, ada);
    let call = |id: &str, title: &str, input: &str| {
        SessionEvent::ToolCall(ToolCall {
            call_id: id.into(),
            title: title.into(),
            kind: "other".into(),
            status: ToolStatus::InProgress,
            input: Some(input.into()),
            ..ToolCall::default()
        })
    };
    let browser_needs =
        |core: &Core| -> Vec<Need> { core.needs().into_iter().filter(|n| matches!(n, Need::Browser { .. })).collect() };
    let done = |id: &str| {
        SessionEvent::ToolCallUpdate(ToolCallUpdate {
            call_id: id.into(),
            status: Some(ToolStatus::Completed),
            ..ToolCallUpdate::default()
        })
    };

    core.apply_event(ada, channel, call("1", "mcp__browse__navigate", r#"{"url":"https://github.com"}"#)).unwrap();
    assert_eq!(browser_needs(&core), [], "browsing alone needs nobody");
    core.apply_event(ada, channel, done("1")).unwrap();

    let script = r#"{"code":"await handoff('Sign in to GitHub')"}"#;
    core.apply_event(ada, channel, call("2", "mcp__browse__execute", script)).unwrap();
    let waiting = Need::Browser { channel, agent: ada, text: "Sign in to GitHub".into() };
    assert_eq!(browser_needs(&core), std::slice::from_ref(&waiting));
    assert!(waiting.blocks() && waiting.channel() == Some(channel) && waiting.agent() == Some(ada));
    core.apply_event(ada, channel, done("2")).unwrap();
    assert_eq!(browser_needs(&core), [], "Continue was pressed");

    // A program that stops with the call still running leaves nobody waiting.
    core.apply_event(ada, channel, call("3", "mcp__browse__handoff", r#"{"message":"Pay"}"#)).unwrap();
    assert_eq!(browser_needs(&core).len(), 1);
    core.apply_event(ada, channel, SessionEvent::Exited(Some(0))).unwrap();
    assert_eq!(browser_needs(&core), []);
}

#[test]
fn plan_usage_is_kept_per_provider_window_by_window() {
    use rtveli_agents::SessionEvent;
    use rtveli_core::model::UsageWindow;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let window = |label: &str, used_percent: f32| UsageWindow { label: label.into(), used_percent, resets_at: None };
    core.apply_event(ada, channel, SessionEvent::PlanUsage(vec![window("5-hour", 10.0), window("Weekly", 3.0)]))
        .unwrap();
    core.apply_event(ada, channel, SessionEvent::PlanUsage(vec![window("5-hour", 55.0)])).unwrap();
    let kind = ProviderKind::Custom;
    let shown: Vec<(&str, f32)> = core.plan_usage(kind).iter().map(|w| (w.label.as_str(), w.used_percent)).collect();
    assert_eq!(shown, [("5-hour", 55.0), ("Weekly", 3.0)], "a window is replaced; the others stay");
    let snapshot = core.snapshot();
    assert_eq!(snapshot.plan_usage.iter().map(|u| u.kind).collect::<Vec<_>>(), [kind]);
}

#[test]
fn a_started_task_goes_to_its_agent_and_moves_on_when_the_turn_ends() {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);

    let spec = TaskSpec {
        title: "Fix sign-in".into(),
        notes: "The expiry check is off by one.".into(),
        assignee: Some(ada),
        channel: Some(launch),
        source: None,
    };
    let Outcome::TaskCreated(task) = core.execute(Command::CreateTask { spec }).unwrap() else { panic!("no task") };
    core.execute(Command::StartTask { task }).unwrap();
    assert_eq!(core.tasks()[0].status, TaskStatus::Doing);
    let posted =
        core.messages(launch).iter().find(|m| m.author.agent().is_none()).and_then(|m| m.body.text().map(String::from));
    assert_eq!(posted.as_deref(), Some("@Ada **Task:** Fix sign-in\n\nThe expiry check is off by one."));
    settle(&mut core);
    assert_eq!(core.tasks()[0].status, TaskStatus::Review, "the turn ended");
    let said: Vec<&MessageBody> = core.messages(launch).iter().map(|m| &m.body).collect();
    assert!(
        said.contains(&&MessageBody::Notice {
            text: "The task \u{201c}Fix sign-in\u{201d} is ready for review.".into()
        })
    );
    core.execute(Command::MoveTask { task, status: TaskStatus::Done }).unwrap();

    // Agents put tasks on the board, list them and move them, but don't mark them done.
    let create = json!({ "title": "Write the release notes", "assignee": "Linus" });
    let update = json!({ "id": task.0, "status": "done" });
    send(
        &mut core,
        launch,
        &format!("@Ada split it\nmcp create_task {create}\nmcp list_tasks {{}}\nmcp update_task {update}"),
    );
    settle(&mut core);
    let notes = core
        .tasks()
        .iter()
        .find(|t| t.spec.title == "Write the release notes")
        .map(|t| (t.spec.assignee, t.status, t.spec.channel));
    assert_eq!(notes, Some((Some(linus), TaskStatus::Todo, Some(launch))));
    let heard = replies(&core, launch, ada).join("");
    assert!(heard.contains("[Done] Fix sign-in (Ada)"), "{heard}");
    assert!(heard.contains("People mark tasks done"), "{heard}");

    // A task needs someone to start it; deleting goes.
    let spec = TaskSpec { title: "Unassigned".into(), ..TaskSpec::default() };
    let Outcome::TaskCreated(lonely) = core.execute(Command::CreateTask { spec }).unwrap() else { panic!("no task") };
    let error = core.execute(Command::StartTask { task: lonely }).unwrap_err().to_string();
    assert_eq!(error, "Choose who does it first.");
    core.execute(Command::DeleteTask { task: lonely }).unwrap();
    assert_eq!(core.tasks().len(), 2);
}

#[test]
fn a_webhook_puts_tasks_on_the_board_and_starts_them_if_it_says() {
    use rtveli_core::model::{HookSpec, TaskStatus};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let spec = HookSpec { name: "GitHub issues".into(), assignee: Some(ada), channel: None, start: true };
    let Outcome::HookCreated { token, .. } = core.execute(Command::CreateHook { spec }).unwrap() else {
        panic!("no hook")
    };

    let opened = json!({ "action": "opened", "issue": { "number": 12, "title": "Sign-in fails", "body": "Since 1.4", "html_url": "https://github.com/a/b/issues/12" } });
    let task = core.hook_task(&token, &opened).unwrap().unwrap();
    assert_eq!(core.hook_task(&token, &opened).unwrap(), Some(task), "a delivery sent again is the same task");
    assert_eq!(core.tasks().len(), 1);
    let made = &core.tasks()[0];
    assert_eq!(
        (made.spec.title.as_str(), made.status, made.spec.assignee),
        ("#12 Sign-in fails", TaskStatus::Doing, Some(ada))
    );
    let channel = dm(&core, ada);
    let posted = core
        .messages(channel)
        .iter()
        .find(|m| m.author == rtveli_core::model::Author::System)
        .and_then(|m| m.body.text().map(String::from));
    assert!(posted.is_some_and(|p| p.starts_with("**Task:** #12 Sign-in fails")), "posted by Rtveli");
    settle(&mut core);
    assert_eq!(core.tasks()[0].status, TaskStatus::Review);

    assert_eq!(core.hook_task(&token, &json!({ "zen": "ping" })).unwrap(), None, "nothing asked");
    assert_eq!(core.hook_task("not-a-token", &opened).unwrap_err().to_string(), "No webhook has that address.");
}

#[test]
fn team_tools_refuse_what_they_should() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);

    let calls = [json!({ "to": "Bob", "task": "x" }), json!({ "to": "Ada", "task": "x" }), json!({ "to": "Linus" })];
    let lines: Vec<String> = calls.iter().map(|c| format!("mcp handoff {c}")).collect();
    send(&mut core, launch, &format!("@Ada try these\n{}\nmcp list_members {{}}", lines.join("\n")));
    settle(&mut core);
    let said = replies(&core, launch, ada).join("");
    assert!(said.contains("Tool said: No agent named Bob is in #launch."), "{said}");
    assert!(said.contains("Tool said: That's you."));
    assert!(said.contains("Tool said: Give `task`."));
    assert!(
        said.contains(
            "Tool said: Agents in #launch:\n- Ada (you) (Custom command, busy)\n- Linus (Custom command, free)"
        )
    );

    let direct = dm(&core, ada);
    send(&mut core, direct, &format!("mcp handoff {}", json!({ "to": "Linus", "task": "x" })));
    settle(&mut core);
    assert!(replies(&core, direct, ada).join("").contains("Tool said: Handoffs work in group channels"));
}

#[test]
fn handoff_chains_stop_at_the_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);

    // Ada → Linus → Ada → … : each task tells the receiver to hand the rest back.
    let mut task = "finish".to_string();
    for level in 1..=MAX_HANDOFF_DEPTH + 1 {
        let to = if level % 2 == 1 { "Linus" } else { "Ada" };
        task = format!("mcp handoff {}", json!({ "to": to, "task": task }));
    }
    send(&mut core, launch, &format!("@Ada start\n{task}"));
    settle(&mut core);

    let handoffs = core.messages(launch).iter().filter(|m| matches!(m.body, MessageBody::Handoff { .. })).count();
    assert_eq!(handoffs, usize::from(MAX_HANDOFF_DEPTH));
    let refused = replies(&core, launch, ada).join("");
    assert!(refused.contains("This work has been handed on 4 times already"), "{refused}");
}

// Providers

#[test]
fn an_agent_moved_mid_task_carries_on_with_the_new_provider() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build [slow]");
    assert!(core.status(ada, channel).is_busy());

    // Other changes wait while Ada works; a new provider doesn't.
    let renamed = core.execute(Command::UpdateAgent { agent: ada, spec: spec("Grace", dir.path(), "") });
    assert!(matches!(renamed, Err(CoreError::Busy { .. })));
    let other = fake(&["--other"]);
    core.execute(Command::SwitchProvider { agent: ada, provider: other.clone() }).unwrap();
    assert_eq!(core.active_provider(ada), Some(&other));
    settle(&mut core);

    let notes: Vec<String> = core.messages(channel).iter().filter_map(|m| m.body.text().map(String::from)).collect();
    assert!(notes.contains(&"Ada moved from Custom command to Custom command.".to_string()), "{notes:?}");
    let resumed = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(resumed.contains("Rtveli moved you from Custom command to Custom command in the middle of this task."));
    assert!(resumed.contains("User: fix the build [slow]") && resumed.contains("Carry on with the task"), "{resumed}");
}

#[test]
fn a_plan_limit_moves_the_agent_to_its_fallback() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let limited =
        AgentSpec { provider: fake(&["--limited"]), fallback: Some(fake(&[])), ..spec("Ada", dir.path(), "") };
    let ada = create(&mut core, limited);
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the build");
    settle(&mut core);

    assert!(core.on_fallback(ada));
    assert_eq!(core.active_provider(ada), Some(&fake(&[])));
    let bodies: Vec<&MessageBody> = core.messages(channel).iter().map(|m| &m.body).collect();
    assert!(bodies.contains(&&MessageBody::Error { text: "Claude AI usage limit reached|1794063600".into() }));
    let note = "Ada's Custom command plan hit its limit, so Ada carries on with Custom command.";
    assert!(bodies.contains(&&MessageBody::Notice { text: note.into() }), "{bodies:?}");
    let resumed = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(resumed.contains("plan hit its limit, so Rtveli moved you") && resumed.contains("User: fix the build"));

    // Choosing a provider by hand ends the fallback.
    core.execute(Command::SwitchProvider { agent: ada, provider: fake(&["--other"]) }).unwrap();
    assert!(!core.on_fallback(ada));
}

#[test]
fn a_plan_limit_without_a_fallback_says_how_to_set_one() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, AgentSpec { provider: fake(&["--limited"]), ..spec("Ada", dir.path(), "") });
    let channel = dm(&core, ada);
    send(&mut core, channel, "one");
    send(&mut core, channel, "two");
    settle(&mut core);
    assert_eq!(core.queued(ada, channel), 0, "waiting work is dropped, not retried against the limit");
    let last = core.messages(channel).last().and_then(|m| m.body.text()).unwrap_or_default().to_string();
    assert!(last.contains("Give Ada a fallback provider"), "{last}");
}

#[test]
fn sessions_report_the_models_their_provider_offers() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    assert!(core.models(ProviderKind::Custom).is_empty());
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "hi");
    settle(&mut core);
    let ids: Vec<&str> = core.models(ProviderKind::Custom).iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["fake-1", "fake-2"]);
}

// Workflows

use rtveli_core::model::{RunStatus, Schedule, Step, StepOutcome, Weekday, WorkflowId, WorkflowSpec};

fn report_workflow(channel: ChannelId, ada: AgentId, schedule: Option<Schedule>) -> WorkflowSpec {
    WorkflowSpec {
        name: "Weekly report".into(),
        channel,
        trigger: schedule.map(rtveli_core::model::Trigger::Schedule),
        steps: vec![
            Step::ask(ada, "Write this week's report."),
            Step::approve("Publish the report?"),
            Step::ask(ada, "Publish it."),
        ],
        enabled: true,
        start_at: None,
    }
}

fn create_workflow(core: &mut Core, spec: WorkflowSpec) -> WorkflowId {
    match core.execute(Command::CreateWorkflow { spec }) {
        Ok(Outcome::WorkflowCreated(id)) => id,
        other => panic!("workflow: {other:?}"),
    }
}

fn status_of(core: &Core, workflow: WorkflowId) -> Option<RunStatus> {
    core.last_run(workflow).map(|r| r.status)
}

#[test]
fn a_workflow_runs_its_steps_and_waits_for_approval() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));

    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::AwaitingApproval));
    let first = replies(&core, launch, ada).pop().unwrap_or_default();
    assert!(first.contains("The workflow “Weekly report” asks you to do this:\nWrite this week's report."), "{first}");
    let again = core.execute(Command::RunWorkflow { workflow: report, from_step: None });
    assert!(matches!(again, Err(CoreError::WorkflowBusy { .. })), "one run at a time");

    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Done));
    let last = replies(&core, launch, ada).pop().unwrap_or_default();
    assert!(last.contains("Publish it."), "{last}");
    let bodies: Vec<&MessageBody> = core.messages(launch).iter().map(|m| &m.body).collect();
    assert!(bodies.iter().any(|b| matches!(b, MessageBody::Approval { approved: Some(true), .. })));
    assert_eq!(bodies.last(), Some(&&MessageBody::Notice { text: "Workflow “Weekly report” finished.".into() }));
}

#[test]
fn a_rejected_approval_ends_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    core.execute(Command::AnswerApproval { run, step: None, approve: false, note: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Rejected));
    assert_eq!(replies(&core, launch, ada).len(), 1, "the step after the approval never ran");
    let logged = core.activity().unwrap();
    assert_eq!(
        (logged[0].who.as_str(), logged[0].kind, logged[0].text.as_str()),
        ("You", rtveli_core::model::ActivityKind::Approval, "Rejected step 2 of \u{201c}Weekly report\u{201d}")
    );
    assert!(matches!(
        core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }),
        Err(CoreError::NoSuchRun)
    ));
}

#[test]
fn a_rejection_names_the_teammate_who_answered() {
    use rtveli_core::model::{Author, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let (nino, _) = core.invite("Nino", Role::Member).unwrap();
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    let answer = Command::AnswerApproval { run, step: None, approve: false, note: None };
    core.execute_as(Author::Person(nino.as_ref()), answer).unwrap();
    settle(&mut core);
    assert!(
        notices(&core, launch)
            .contains(&"Workflow \u{201c}Weekly report\u{201d} stopped: Nino rejected step 2.".into()),
        "{:?}",
        notices(&core, launch)
    );
}

#[test]
fn a_schedule_starts_the_run_once_and_an_approval_waits_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let mondays = Schedule { days: vec![Weekday::Monday], hour: 9, minute: 0 };
    let (ada, launch, report) = {
        let mut core = open(&db);
        core.set_time_zone(rtveli_core::TimeZone::UTC);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada]);
        let report = create_workflow(&mut core, report_workflow(launch, ada, Some(mondays)));
        let next = core.next_run_at(report).unwrap_or_else(|| panic!("no next run"));
        assert!(!core.run_due_workflows(rtveli_core::model::Timestamp(next.0 - 60_000)), "not a minute early");
        assert!(core.run_due_workflows(next), "starts on time");
        assert!(!core.run_due_workflows(next), "and only once");
        settle(&mut core);
        assert_eq!(status_of(&core, report), Some(RunStatus::AwaitingApproval));
        (ada, launch, report)
    };

    let mut core = open(&db);
    let run = core.active_run(report).map(|r| r.id).unwrap_or_else(|| panic!("the approval was lost"));
    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Done));
    assert!(replies(&core, launch, ada).last().is_some_and(|r| r.contains("Publish it.")));
}

#[test]
fn a_step_that_fails_stops_the_run_unless_a_fallback_carries_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let stuck = create(&mut core, AgentSpec { provider: fake(&["--limited"]), ..spec("Ada", dir.path(), "") });
    let rescued = create(
        &mut core,
        AgentSpec { provider: fake(&["--limited"]), fallback: Some(fake(&[])), ..spec("Grace", dir.path(), "") },
    );
    let launch = group(&mut core, "launch", &[stuck, rescued]);
    let one_step =
        |agent| WorkflowSpec { steps: vec![Step::ask(agent, "Write it.")], ..report_workflow(launch, agent, None) };
    let failing = create_workflow(&mut core, WorkflowSpec { name: "Stuck".into(), ..one_step(stuck) });
    let carried = create_workflow(&mut core, WorkflowSpec { name: "Rescued".into(), ..one_step(rescued) });
    core.execute(Command::RunWorkflow { workflow: failing, from_step: None }).unwrap();
    core.execute(Command::RunWorkflow { workflow: carried, from_step: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, failing), Some(RunStatus::Failed));
    assert_eq!(status_of(&core, carried), Some(RunStatus::Done), "the run went with Grace to the fallback");
}

#[test]
fn workflows_only_ask_agents_in_their_channel_and_stop_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let outsider = core.execute(Command::CreateWorkflow { spec: report_workflow(launch, linus, None) });
    assert_eq!(
        outsider.err().map(|e| e.to_string()).as_deref(),
        Some("Linus isn't in #launch. Add Linus to the channel, or pick an agent who is.")
    );

    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    core.execute(Command::RunWorkflow { workflow: report, from_step: None }).unwrap();
    core.execute(Command::Cancel { channel: launch }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Cancelled));
}

fn step_ids(core: &Core, workflow: WorkflowId) -> Vec<u32> {
    core.workflow(workflow).map(|w| w.spec.steps.iter().map(|s| s.id.0).collect()).unwrap_or_default()
}

#[test]
fn creating_a_workflow_gives_its_steps_unique_ids() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    assert_eq!(step_ids(&core, report), [1, 2, 3]);
}

#[test]
fn updating_a_workflow_keeps_its_step_ids_and_gives_new_steps_fresh_ones() {
    use rtveli_core::model::Point;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps.remove(0);
    edited.steps[1].at = Some(Point { x: 80, y: 200 });
    edited.steps.insert(0, Step::ask(ada, "Read last week's report."));
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    assert_eq!(step_ids(&core, report), [4, 2, 3], "the new step comes after the largest id");
    assert_eq!(core.workflow(report).unwrap().spec.steps[2].at, Some(Point { x: 80, y: 200 }));
}

#[test]
fn updating_a_workflow_keeps_where_its_start_card_sits() {
    use rtveli_core::model::Point;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let placed = WorkflowSpec { start_at: Some(Point { x: -280, y: 40 }), ..report_workflow(launch, ada, None) };
    let report = create_workflow(&mut core, placed);
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.name = "Monthly report".into();
    edited.steps.remove(1);
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    assert_eq!(core.workflow(report).unwrap().spec.start_at, Some(Point { x: -280, y: 40 }));
}

#[test]
fn duplicate_step_ids_are_given_fresh_ones() {
    use rtveli_core::model::StepId;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let mut twins = report_workflow(launch, ada, None);
    for step in &mut twins.steps {
        step.id = StepId(5);
    }
    let report = create_workflow(&mut core, twins);
    assert_eq!(step_ids(&core, report), [5, 6, 7], "the first keeps its id");
}

fn notices(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

/// The report workflow with ids, whose approval sends a rejection back to the first step.
fn report_with_rework(channel: ChannelId, ada: AgentId) -> WorkflowSpec {
    use rtveli_core::model::{StepId, StepKind};
    let mut spec = report_workflow(channel, ada, None);
    for (i, step) in spec.steps.iter_mut().enumerate() {
        step.id = StepId(i as u32 + 1);
    }
    spec.steps[1].kind = StepKind::Approve { text: "Publish the report?".into(), on_reject: Some(StepId(1)) };
    spec
}

#[test]
fn a_rejection_with_a_note_goes_back_and_the_step_hears_why() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_with_rework(launch, ada));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);

    let note = Some("  Add the numbers.  ".to_string());
    core.execute(Command::AnswerApproval { run, step: None, approve: false, note }).unwrap();
    settle(&mut core);
    assert_eq!(core.active_run(report).map(|r| (r.status, r.step)), Some((RunStatus::AwaitingApproval, 1)));
    assert!(
        notices(&core, launch).contains(&"Workflow “Weekly report” goes back to step 1: you rejected step 2.".into())
    );
    let again = replies(&core, launch, ada).pop().unwrap_or_default();
    assert!(again.contains("Write this week's report."), "{again}");
    assert!(
        again.contains(
            "You're here because the approval “Publish the report?” was rejected. The note: Add the numbers."
        ),
        "{again}"
    );
    let answered: Vec<_> = core
        .messages(launch)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Approval { approved: Some(false), note, .. } => Some(note.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(answered, [Some("Add the numbers.".to_string())]);

    let run = core.active_run(report).map(|r| r.id).unwrap_or_else(|| panic!("the run ended"));
    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: Some("  ".into()) }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Done));
}

#[test]
fn a_failed_step_goes_on_to_its_branch() {
    use rtveli_core::model::{Next, StepId, StepKind};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let stuck = create(&mut core, AgentSpec { provider: fake(&["--limited"]), ..spec("Ada", dir.path(), "") });
    let grace = create(&mut core, spec("Grace", dir.path(), ""));
    let launch = group(&mut core, "launch", &[stuck, grace]);
    let steps = vec![
        Step {
            id: StepId(1),
            kind: StepKind::Ask { agent: stuck, text: "Write it.".into(), on_fail: Some(StepId(3)) },
            ..Step::ask(stuck, "")
        },
        Step { id: StepId(2), next: Next::End, ..Step::approve("Ship it?") },
        Step { id: StepId(3), next: Next::Step(StepId(2)), ..Step::ask(grace, "Write it instead.") },
    ];
    let flow = create_workflow(&mut core, WorkflowSpec { steps, ..report_workflow(launch, stuck, None) });
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);

    assert_eq!(core.active_run(flow).map(|r| (r.status, r.step)), Some((RunStatus::AwaitingApproval, 1)));
    let said = notices(&core, launch);
    assert!(
        said.iter().any(|n| n.starts_with("Workflow “Weekly report” goes on to step 3: step 1 didn't finish (")),
        "{said:?}"
    );
    let rescue = replies(&core, launch, grace).pop().unwrap_or_default();
    assert!(rescue.contains("Write it instead.\n\nYou're here because step 1 didn't finish: "), "{rescue}");
}

#[test]
fn a_step_that_keeps_coming_round_stops_the_run() {
    use rtveli_core::model::{StepId, StepKind};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let stuck = create(&mut core, AgentSpec { provider: fake(&["--limited"]), ..spec("Ada", dir.path(), "") });
    let launch = group(&mut core, "launch", &[stuck]);
    // Failing, the step tries again, and fails again.
    let retry = Step {
        id: StepId(1),
        kind: StepKind::Ask { agent: stuck, text: "Write it.".into(), on_fail: Some(StepId(1)) },
        ..Step::ask(stuck, "")
    };
    let flow = create_workflow(&mut core, WorkflowSpec { steps: vec![retry], ..report_workflow(launch, stuck, None) });
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, flow), Some(RunStatus::Failed));
    let said = notices(&core, launch);
    // Four times back; the fifth failure stops the run without announcing a sixth go.
    assert_eq!(said.iter().filter(|n| n.contains("goes back to step 1")).count(), 4, "{said:?}");
    assert!(!said[said.len() - 2].contains("goes back"), "{said:?}");
    assert_eq!(
        said.last().map(String::as_str),
        Some("Workflow “Weekly report” stopped: step 1 ran 5 times in this run.")
    );
}

/// The steps a run went through: each one's id, number and outcome. Checks that every step has
/// ended, in order, but the one still going.
fn path_of(run: Option<&rtveli_core::model::Run>) -> Vec<(u32, usize, StepOutcome)> {
    let path = run.map(|r| r.path.clone()).unwrap_or_default();
    for (i, step) in path.iter().enumerate() {
        let last = i + 1 == path.len();
        assert_eq!(step.finished_at.is_none(), step.outcome.is_open(), "{step:?}");
        assert!(!step.outcome.is_open() || last, "only the last step can still be going: {path:?}");
        assert!(step.finished_at.is_none_or(|end| end >= step.started_at), "{step:?}");
        if let Some(next) = path.get(i + 1) {
            assert!(next.started_at >= step.started_at, "{path:?}");
        }
    }
    path.into_iter().map(|s| (s.step.0, s.number, s.outcome)).collect()
}

#[test]
fn a_runs_path_records_each_step_and_how_it_went() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    assert_eq!(path_of(core.active_run(report)), [(1, 1, StepOutcome::Done), (2, 2, StepOutcome::Waiting)]);

    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);
    let done = [(1, 1, StepOutcome::Done), (2, 2, StepOutcome::Approved), (3, 3, StepOutcome::Done)];
    assert_eq!(path_of(core.last_run(report)), done);
    let listed = core.workflow_runs(report).unwrap();
    assert_eq!(path_of(listed.first()), done, "the runs list has the path the store kept");
}

#[test]
fn a_rejection_loop_is_kept_in_the_path_with_its_note() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_with_rework(launch, ada));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    let note = Some("  Add the numbers.  ".to_string());
    core.execute(Command::AnswerApproval { run, step: None, approve: false, note }).unwrap();
    settle(&mut core);
    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);

    let rejected = StepOutcome::Rejected { note: Some("Add the numbers.".into()) };
    assert_eq!(
        path_of(core.last_run(report)),
        [
            (1, 1, StepOutcome::Done),
            (2, 2, rejected),
            (1, 1, StepOutcome::Done),
            (2, 2, StepOutcome::Approved),
            (3, 3, StepOutcome::Done),
        ]
    );
}

#[test]
fn a_failed_step_and_the_branch_it_took_are_both_in_the_path() {
    use rtveli_core::model::{Next, StepId, StepKind};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let stuck = create(&mut core, AgentSpec { provider: fake(&["--limited"]), ..spec("Ada", dir.path(), "") });
    let grace = create(&mut core, spec("Grace", dir.path(), ""));
    let launch = group(&mut core, "launch", &[stuck, grace]);
    let steps = vec![
        Step {
            id: StepId(1),
            kind: StepKind::Ask { agent: stuck, text: "Write it.".into(), on_fail: Some(StepId(3)) },
            ..Step::ask(stuck, "")
        },
        Step { id: StepId(2), next: Next::End, ..Step::approve("Ship it?") },
        Step { id: StepId(3), next: Next::Step(StepId(2)), ..Step::ask(grace, "Write it instead.") },
    ];
    let flow = create_workflow(&mut core, WorkflowSpec { steps, ..report_workflow(launch, stuck, None) });
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);

    let path = path_of(core.active_run(flow));
    assert!(
        matches!(&path[..], [(1, 1, StepOutcome::Failed { why }), (3, 3, StepOutcome::Done), (2, 2, StepOutcome::Waiting)]
            if !why.is_empty() && !why.ends_with('.')),
        "{path:?}"
    );
}

#[test]
fn a_cancelled_run_ends_its_step_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    core.execute(Command::RunWorkflow { workflow: report, from_step: None }).unwrap();
    core.execute(Command::Cancel { channel: launch }).unwrap();
    settle(&mut core);
    assert_eq!(path_of(core.last_run(report)), [(1, 1, StepOutcome::Stopped)]);
}

#[test]
fn a_restart_keeps_the_path_and_fails_a_step_it_cut_short() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (waiting, cut_short) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada]);
        let waiting = create_workflow(&mut core, report_workflow(launch, ada, None));
        core.execute(Command::RunWorkflow { workflow: waiting, from_step: None }).unwrap();
        settle(&mut core);
        assert_eq!(status_of(&core, waiting), Some(RunStatus::AwaitingApproval));
        // Started as Rtveli closes: its first step is under way.
        let cut_short =
            create_workflow(&mut core, WorkflowSpec { name: "Notes".into(), ..report_workflow(launch, ada, None) });
        core.execute(Command::RunWorkflow { workflow: cut_short, from_step: None }).unwrap();
        (waiting, cut_short)
    };

    let mut core = open(&db);
    assert_eq!(path_of(core.active_run(waiting)), [(1, 1, StepOutcome::Done), (2, 2, StepOutcome::Waiting)]);
    let why = "Rtveli closed in the middle of a step".to_string();
    assert_eq!(path_of(core.last_run(cut_short)), [(1, 1, StepOutcome::Failed { why })]);

    let run = core.active_run(waiting).map(|r| r.id).unwrap_or_else(|| panic!("the approval was lost"));
    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);
    assert_eq!(
        path_of(core.last_run(waiting)),
        [(1, 1, StepOutcome::Done), (2, 2, StepOutcome::Approved), (3, 3, StepOutcome::Done)]
    );
}

#[test]
fn a_restart_between_one_step_ending_and_the_next_starting_fails_the_run_on_its_path() {
    use rtveli_core::model::{RunStep, RunTrigger, Timestamp};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (report, first) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada]);
        let report = create_workflow(&mut core, report_workflow(launch, ada, None));
        let first = core.workflow(report).map(|w| w.spec.steps[0].id).unwrap_or_else(|| panic!("no workflow"));
        (report, first)
    };
    // What an older build left when it stopped between storing step 1 as done and storing step 2
    // as started: the run still on step 1, its path's last step closed.
    {
        let mut store = rtveli_store::Store::open(&db).unwrap();
        let mut run = store.create_run(report, RunTrigger::Manual, None, None).unwrap();
        run.step_id = first;
        run.path.push(RunStep {
            step: first,
            number: 1,
            started_at: Timestamp(run.started_at.0 - 10),
            finished_at: Some(run.started_at),
            outcome: StepOutcome::Done,
            thread: 0,
        });
        store.update_run(&run).unwrap();
    }

    let core = open(&db);
    let run = core.last_run(report).unwrap_or_else(|| panic!("the run was lost"));
    assert_eq!(run.status, RunStatus::Failed);
    let why = "Rtveli closed in the middle of a step".to_string();
    assert_eq!(path_of(Some(run)), [(first.0, 1, StepOutcome::Done), (first.0, 1, StepOutcome::Failed { why })]);
    assert_eq!(run.path[1].started_at, run.path[0].finished_at.unwrap_or_default(), "it starts when step 1 ended");
}

#[test]
fn a_restart_keeps_count_of_how_often_each_step_ran() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let reject = |core: &mut Core, report| {
        let run = core.active_run(report).map(|r| r.id).unwrap_or_else(|| panic!("the run ended"));
        core.execute(Command::AnswerApproval { run, step: None, approve: false, note: None }).unwrap();
        settle(core);
    };
    let (launch, report) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada]);
        let report = create_workflow(&mut core, report_with_rework(launch, ada));
        core.execute(Command::RunWorkflow { workflow: report, from_step: None }).unwrap();
        settle(&mut core);
        for _ in 0..3 {
            reject(&mut core, report);
        }
        let ran = path_of(core.active_run(report)).iter().filter(|(step, ..)| *step == 1).count();
        assert_eq!(ran, 4, "step 1 ran four times before the restart");
        (launch, report)
    };

    let mut core = open(&db);
    reject(&mut core, report);
    assert_eq!(status_of(&core, report), Some(RunStatus::AwaitingApproval), "the fifth time is allowed");
    reject(&mut core, report);
    assert_eq!(status_of(&core, report), Some(RunStatus::Failed));
    assert_eq!(
        notices(&core, launch).last().map(String::as_str),
        Some("Workflow “Weekly report” stopped: step 1 ran 5 times in this run.")
    );
}

// Decide, Wait and Post steps

use rtveli_core::model::{Next, StepId, StepKind, Timestamp, WaitFor};

/// A workflow called "Gate" of these steps, with ids 1, 2, 3… in order.
fn gate(channel: ChannelId, steps: Vec<StepKind>) -> WorkflowSpec {
    let steps = steps
        .into_iter()
        .enumerate()
        .map(|(i, kind)| Step { id: StepId(i as u32 + 1), kind, ..Step::approve("") })
        .collect();
    WorkflowSpec { name: "Gate".into(), channel, trigger: None, steps, enabled: true, start_at: None }
}

/// Ada decides `question` (the fake agent replies with what follows `answer `); yes goes on to a
/// post saying so, no to a post saying not yet.
fn decided(question: &str) -> (Core, ChannelId, WorkflowId, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let mut spec = gate(
        launch,
        vec![
            StepKind::Decide { agent: ada, question: question.into(), on_no: Some(StepId(3)) },
            StepKind::Post { text: "Shipping.".into() },
            StepKind::Post { text: "Not yet.".into() },
        ],
    );
    spec.steps[1].next = Next::End;
    let flow = create_workflow(&mut core, spec);
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);
    (core, launch, flow, dir)
}

#[test]
fn a_decide_step_answered_yes_goes_on_by_next() {
    let (core, launch, flow, _dir) = decided("answer **Yes**, the tests pass.");
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Decided { yes: true }), (2, 2, StepOutcome::Done)]);
    let said = notices(&core, launch);
    assert!(said.contains(&"Workflow “Gate” goes on to step 2: Ada answered yes.".to_string()), "{said:?}");
    assert!(said.contains(&"Shipping.".to_string()) && !said.contains(&"Not yet.".to_string()), "{said:?}");
}

#[test]
fn a_decide_step_answered_no_goes_to_its_branch() {
    let (core, launch, flow, _dir) = decided("answer No. Two tests fail.");
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Decided { yes: false }), (3, 3, StepOutcome::Done)]);
    let said = notices(&core, launch);
    assert!(said.contains(&"Workflow “Gate” goes on to step 3: Ada answered no.".to_string()), "{said:?}");
    assert!(said.contains(&"Not yet.".to_string()) && !said.contains(&"Shipping.".to_string()), "{said:?}");
}

#[test]
fn a_decide_step_answered_no_without_a_branch_stops_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let decide = StepKind::Decide { agent: ada, question: "answer n".into(), on_no: None };
    let flow = create_workflow(&mut core, gate(launch, vec![decide]));
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, flow), Some(RunStatus::Cancelled));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Decided { yes: false })]);
    assert_eq!(notices(&core, launch).last().map(String::as_str), Some("Workflow “Gate” stopped: Ada answered no."));
}

#[test]
fn a_decide_answer_that_is_not_yes_or_no_fails_the_run() {
    // The fake agent echoes its prompt, so its reply starts "You said:".
    let (core, launch, flow, _dir) = decided("Is it ready?");
    assert_eq!(status_of(&core, flow), Some(RunStatus::Failed), "no is a branch, not where a bad answer goes");
    let why = "step 1's answer wasn't yes or no".to_string();
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Failed { why })]);
    assert_eq!(
        notices(&core, launch).last().map(String::as_str),
        Some("Workflow “Gate” stopped: step 1's answer wasn't yes or no.")
    );
    let ada = core.agents()[0].id;
    let reply = replies(&core, launch, ada).pop().unwrap_or_default();
    assert!(
        reply.ends_with(
            "Is it ready?\n\nStart your reply with the English word Yes or No, then say why in a sentence or two."
        ),
        "{reply}"
    );
}

#[test]
fn a_decide_step_that_falls_back_mid_turn_is_still_asked_and_still_branches() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let limited = |name: &str| AgentSpec {
        provider: fake(&["--limited"]),
        fallback: Some(fake(&[])),
        ..spec(name, dir.path(), "")
    };
    let ada = create(&mut core, limited("Ada"));
    let grace = create(&mut core, limited("Grace"));
    // Each in a channel of its own, so neither hears the other's step.
    let (launch, review) = (group(&mut core, "launch", &[ada]), group(&mut core, "review", &[grace]));
    let decides = |channel, agent, question: &str| {
        let mut spec = gate(
            channel,
            vec![
                StepKind::Decide { agent, question: question.into(), on_no: Some(StepId(3)) },
                StepKind::Post { text: "Shipping.".into() },
                StepKind::Post { text: "Not yet.".into() },
            ],
        );
        spec.steps[1].next = Next::End;
        spec
    };
    // The fake agent echoes the prompt its fallback starts with.
    let echoed =
        create_workflow(&mut core, WorkflowSpec { name: "Echoed".into(), ..decides(launch, ada, "Is it ready?") });
    // It answers from the step, replayed in the history its fallback starts with.
    let answered = create_workflow(
        &mut core,
        WorkflowSpec { name: "Answered".into(), ..decides(review, grace, "Is it ready?\nanswer No, not yet.") },
    );
    core.execute(Command::RunWorkflow { workflow: echoed, from_step: None }).unwrap();
    core.execute(Command::RunWorkflow { workflow: answered, from_step: None }).unwrap();
    settle(&mut core);

    let resumed = replies(&core, launch, ada).pop().unwrap_or_default();
    assert!(resumed.contains("Rtveli moved you to"), "the fallback's turn: {resumed}");
    assert!(
        resumed.ends_with("\nStart your reply with the English word Yes or No, then say why in a sentence or two."),
        "{resumed}"
    );
    assert_eq!(status_of(&core, echoed), Some(RunStatus::Failed), "and its echo is read as the answer");

    assert_eq!(status_of(&core, answered), Some(RunStatus::Done));
    let path = [(1, 1, StepOutcome::Decided { yes: false }), (3, 3, StepOutcome::Done)];
    assert_eq!(path_of(core.last_run(answered)), path);
    assert!(notices(&core, review).contains(&"Workflow “Answered” goes on to step 3: Grace answered no.".to_string()));
}

#[test]
fn a_decide_reads_the_turn_of_the_agent_it_asked_when_the_step_changes_agent_mid_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let grace = create(&mut core, spec("Grace", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, grace]);
    let decide = |agent| StepKind::Decide { agent, question: "answer Yes, ship it.".into(), on_no: None };
    let flow = create_workflow(&mut core, gate(launch, vec![decide(ada)]));
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    // Ada's turn is under way when the step is given to Grace.
    let mut edited = core.workflow(flow).unwrap().spec.clone();
    edited.steps[0].kind = decide(grace);
    core.execute(Command::UpdateWorkflow { workflow: flow, spec: edited }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Decided { yes: true })]);
    assert!(replies(&core, launch, grace).is_empty(), "Grace was never asked");
}

#[test]
fn two_decides_for_one_agent_each_read_only_their_own_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let asks = |name: &str, question: &str| WorkflowSpec {
        name: name.into(),
        ..gate(launch, vec![StepKind::Decide { agent: ada, question: question.into(), on_no: None }])
    };
    let ship = create_workflow(&mut core, asks("Ship", "answer Yes, ship it."));
    // The fake agent echoes this one, which is no answer; Ship's yes comes after this step was
    // posted, but in another turn.
    let ready = create_workflow(&mut core, asks("Ready", "Is it ready?"));
    core.execute(Command::RunWorkflow { workflow: ship, from_step: None }).unwrap();
    core.execute(Command::RunWorkflow { workflow: ready, from_step: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, ship), Some(RunStatus::Done));
    assert_eq!(status_of(&core, ready), Some(RunStatus::Failed));
    let why = "step 1's answer wasn't yes or no".to_string();
    assert_eq!(path_of(core.last_run(ready)), [(1, 1, StepOutcome::Failed { why })]);
}

#[test]
fn a_reply_in_pieces_is_decided_by_its_first_piece_that_says_yes_or_no() {
    let (core, launch, flow, _dir) = decided("answer Yes, all tests pass.[tool]Tagged v1.2.");
    let ada = core.agents()[0].id;
    assert_eq!(replies(&core, launch, ada), ["Yes, all tests pass.", "Tagged v1.2."], "two pieces");
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Decided { yes: true }), (2, 2, StepOutcome::Done)]);

    let (core, _launch, flow, _dir) = decided("answer Let me check.[tool]No, two tests fail.");
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Decided { yes: false }), (3, 3, StepOutcome::Done)]);
}

#[test]
fn a_no_tells_the_step_it_leads_to_what_was_answered() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let mut spec = gate(
        launch,
        vec![
            StepKind::Decide {
                agent: ada,
                question: "Is it ready?\nanswer No.  Two tests fail.".into(),
                on_no: Some(StepId(3)),
            },
            StepKind::Post { text: "Shipping.".into() },
            StepKind::Ask { agent: ada, text: "Fix them.".into(), on_fail: None },
        ],
    );
    spec.steps[1].next = Next::End;
    let flow = create_workflow(&mut core, spec);
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    // The fake agent echoes the step's prompt.
    let fixing = replies(&core, launch, ada).pop().unwrap_or_default();
    assert!(
        fixing.ends_with(
            "asks you to do this:\nFix them.\n\nYou're here because Ada answered no to \u{201c}Is it ready? answer No. \
             Two tests fail.\u{201d}: No. Two tests fail.\n\nWhen you are done, reply in the channel with what you did."
        ),
        "{fixing}"
    );
}

/// A run of "Gate": wait as `wait` says, then post "Time's up." Returns the run's resume time.
fn start_waiting(core: &mut Core, launch: ChannelId, wait: WaitFor) -> (WorkflowId, Timestamp) {
    let flow = create_workflow(
        core,
        gate(launch, vec![StepKind::Wait { wait }, StepKind::Post { text: "Time's up.".into() }]),
    );
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(core);
    let run = core.active_run(flow).unwrap_or_else(|| panic!("the run didn't wait"));
    assert_eq!(run.status, RunStatus::Running);
    assert_eq!(path_of(Some(run)), [(1, 1, StepOutcome::Waiting)]);
    (flow, run.resume_at.unwrap_or_else(|| panic!("no time to go on")))
}

fn launch_with_ada(core: &mut Core, dir: &Path) -> ChannelId {
    let ada = create(core, spec("Ada", dir, ""));
    group(core, "launch", &[ada])
}

#[test]
fn a_wait_for_minutes_goes_on_when_its_time_comes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let launch = launch_with_ada(&mut core, dir.path());
    let before = Timestamp::now();
    let (flow, resume_at) = start_waiting(&mut core, launch, WaitFor::Minutes { minutes: 30 });
    let half_hour = 30 * 60_000;
    assert!((before.0 + half_hour..=Timestamp::now().0 + half_hour).contains(&resume_at.0), "{resume_at:?}");

    assert!(!core.resume_waiting_runs(Timestamp(resume_at.0 - 1)), "not a moment early");
    assert!(!notices(&core, launch).contains(&"Time's up.".to_string()));
    assert!(core.resume_waiting_runs(resume_at));
    assert!(!core.resume_waiting_runs(resume_at), "and only once");
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Done), (2, 2, StepOutcome::Done)]);
    assert_eq!(core.last_run(flow).and_then(|r| r.resume_at), None);
    assert!(notices(&core, launch).contains(&"Time's up.".to_string()));
}

#[test]
fn a_wait_until_a_time_goes_on_the_next_time_the_clock_says_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.set_time_zone(rtveli_core::TimeZone::UTC);
    let launch = launch_with_ada(&mut core, dir.path());
    let before = Timestamp::now();
    let (flow, resume_at) = start_waiting(&mut core, launch, WaitFor::Until { hour: 9, minute: 15 });
    const DAY: i64 = 24 * 60 * 60_000;
    assert_eq!(resume_at.0.rem_euclid(DAY), (9 * 60 + 15) * 60_000, "09:15 UTC");
    assert!(resume_at.0 > before.0 && resume_at.0 <= before.0 + DAY, "within the next day: {resume_at:?}");

    assert!(!core.resume_waiting_runs(Timestamp(resume_at.0 - 60_000)));
    assert!(core.resume_waiting_runs(Timestamp(resume_at.0 + 60_000)), "late is fine");
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
}

#[test]
fn editing_the_wait_a_run_is_in_times_it_again_from_when_the_step_started() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.set_time_zone(rtveli_core::TimeZone::UTC);
    let launch = launch_with_ada(&mut core, dir.path());
    let (flow, _) = start_waiting(&mut core, launch, WaitFor::Minutes { minutes: 30 });
    let started = core.active_run(flow).unwrap().path[0].started_at;
    let rewait = |core: &mut Core, wait: WaitFor| {
        let mut edited = core.workflow(flow).unwrap().spec.clone();
        edited.steps[0].kind = StepKind::Wait { wait };
        core.execute(Command::UpdateWorkflow { workflow: flow, spec: edited }).unwrap();
        core.active_run(flow).unwrap().resume_at.unwrap_or_else(|| panic!("no time to go on"))
    };

    assert_eq!(rewait(&mut core, WaitFor::Minutes { minutes: 2 }), Timestamp(started.0 + 2 * 60_000));
    const DAY: i64 = 24 * 60 * 60_000;
    let until = rewait(&mut core, WaitFor::Until { hour: 9, minute: 15 });
    assert_eq!(until.0.rem_euclid(DAY), (9 * 60 + 15) * 60_000, "09:15 UTC");
    assert!(until.0 > started.0 && until.0 <= started.0 + DAY, "the first 09:15 after it started: {until:?}");

    let resume_at = rewait(&mut core, WaitFor::Minutes { minutes: 1 });
    assert_eq!(resume_at, Timestamp(started.0 + 60_000));
    assert_eq!(path_of(core.active_run(flow)), [(1, 1, StepOutcome::Waiting)], "still the same wait");
    assert!(core.resume_waiting_runs(resume_at));
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
}

#[test]
fn a_waiting_run_keeps_waiting_across_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (launch, flow, resume_at) = {
        let mut core = open(&db);
        let launch = launch_with_ada(&mut core, dir.path());
        let (flow, resume_at) = start_waiting(&mut core, launch, WaitFor::Minutes { minutes: 10 });
        (launch, flow, resume_at)
    };

    let mut core = open(&db);
    let run = core.active_run(flow).unwrap_or_else(|| panic!("the wait was lost"));
    assert_eq!((run.status, run.resume_at), (RunStatus::Running, Some(resume_at)));
    assert_eq!(path_of(Some(run)), [(1, 1, StepOutcome::Waiting)]);
    assert!(core.resume_waiting_runs(resume_at));
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert!(notices(&core, launch).contains(&"Time's up.".to_string()));
}

#[test]
fn a_waiting_run_can_be_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let launch = launch_with_ada(&mut core, dir.path());
    let (flow, resume_at) = start_waiting(&mut core, launch, WaitFor::Minutes { minutes: 5 });
    core.execute(Command::Cancel { channel: launch }).unwrap();
    assert_eq!(status_of(&core, flow), Some(RunStatus::Cancelled));
    assert_eq!(path_of(core.last_run(flow)), [(1, 1, StepOutcome::Stopped)]);
    assert!(!core.resume_waiting_runs(resume_at), "nothing left to go on");
}

#[test]
fn a_post_step_posts_its_text_and_goes_on_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let post = StepKind::Post { text: "  @Ada, the release starts at noon.  ".into() };
    let approve = StepKind::Approve { text: "Start the release?".into(), on_reject: None };
    let flow = create_workflow(&mut core, gate(launch, vec![post, approve]));
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    assert_eq!(status_of(&core, flow), Some(RunStatus::AwaitingApproval), "on to the next step in one go");
    assert_eq!(path_of(core.active_run(flow)), [(1, 1, StepOutcome::Done), (2, 2, StepOutcome::Waiting)]);
    assert!(notices(&core, launch).contains(&"@Ada, the release starts at noon.".to_string()));
    settle(&mut core);
    assert!(replies(&core, launch, ada).is_empty(), "a mention in a post starts no one");
}

#[test]
fn a_run_follows_its_step_through_an_edit() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);

    // A step goes in before the approval the run waits on.
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps.insert(0, Step::ask(ada, "Read last week's report."));
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    assert_eq!(core.active_run(report).map(|r| r.step), Some(2), "still on the approval, now third");
    let waiting: Vec<_> = core
        .needs()
        .into_iter()
        .filter_map(|n| if let rtveli_core::Need::Approval { text, .. } = n { Some(text) } else { None })
        .collect();
    assert_eq!(waiting, ["Publish the report?"]);

    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Done));
    let asked = replies(&core, launch, ada);
    assert_eq!(asked.len(), 2, "the step put in before it didn't run");
    assert!(asked[1].contains("Publish it."), "{}", asked[1]);

    // Removing the step a run waits on ends the run.
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps.remove(2);
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    let answered = core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None });
    assert!(matches!(answered, Err(CoreError::NoSuchRun)), "{answered:?}");
    assert_eq!(status_of(&core, report), Some(RunStatus::Cancelled));
    assert_eq!(
        notices(&core, launch).last().map(String::as_str),
        Some("Workflow “Weekly report” stopped: the step it was on was removed.")
    );
}

#[test]
fn workflows_refuse_branches_to_steps_that_are_gone() {
    use rtveli_core::model::{Next, StepId, StepKind, WorkflowError};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_with_rework(launch, ada));

    // Removing the step the approval sends a rejection to.
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps.remove(0);
    let refused = core.execute(Command::UpdateWorkflow { workflow: report, spec: edited });
    assert!(matches!(refused, Err(CoreError::Workflow(WorkflowError::RejectGone(1)))), "{refused:?}");
    assert_eq!(
        refused.err().map(|e| e.to_string()).as_deref(),
        Some("If step 1 is rejected, it goes to a step that was removed.")
    );

    // A link to the step that follows anyway is saved as no link.
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps[0].next = Next::Step(StepId(2));
    edited.steps[2].next = Next::End;
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    let saved = &core.workflow(report).unwrap().spec.steps;
    assert!(saved.iter().all(|s| s.next == Next::Following), "{saved:?}");
    assert!(matches!(saved[1].kind, StepKind::Approve { on_reject: Some(StepId(1)), .. }));
}

#[test]
fn a_run_stops_when_the_step_it_waits_on_becomes_another_kind() {
    use rtveli_core::model::StepId;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    core.execute(Command::RunWorkflow { workflow: report, from_step: None }).unwrap();
    settle(&mut core);
    assert_eq!(core.active_run(report).map(|r| (r.status, r.step_id)), Some((RunStatus::AwaitingApproval, StepId(2))));

    // The approval goes, and a new step that a client gave the same id takes its place.
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps[1] = Step { id: StepId(2), ..Step::ask(ada, "Check the numbers.") };
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Cancelled));
    assert_eq!(
        notices(&core, launch).last().map(String::as_str),
        Some("Workflow “Weekly report” stopped: the step it was on was changed.")
    );
    assert_eq!(replies(&core, launch, ada).len(), 1, "the new step never ran");
}

#[test]
fn a_new_step_never_takes_the_id_of_a_step_just_removed() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps.pop();
    edited.steps.push(Step::ask(ada, "Send it round."));
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    assert_eq!(step_ids(&core, report), [1, 2, 4]);
}

/// Save the workflow again with a new step on the end that sends `id`.
fn readd_with_id(core: &mut Core, workflow: WorkflowId, ada: AgentId, id: u32) {
    use rtveli_core::model::StepId;
    let mut edited = core.workflow(workflow).unwrap().spec.clone();
    edited.steps.push(Step { id: StepId(id), ..Step::ask(ada, "Send it round.") });
    core.execute(Command::UpdateWorkflow { workflow, spec: edited }).unwrap();
}

#[test]
fn a_new_step_sending_a_removed_steps_id_gets_a_fresh_one_and_its_links_follow() {
    use rtveli_core::model::{StepId, StepKind};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps.pop();
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    assert_eq!(step_ids(&core, report), [1, 2]);

    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps[1].kind = StepKind::Approve { text: "Publish the report?".into(), on_reject: Some(StepId(3)) };
    edited.steps.push(Step { id: StepId(3), ..Step::ask(ada, "Fix it.") });
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    assert_eq!(step_ids(&core, report), [1, 2, 4]);
    let approval = &core.workflow(report).unwrap().spec.steps[1];
    assert_eq!(approval.branch(), Some(StepId(4)), "the rejection goes to the new step");
}

#[test]
fn the_highest_step_id_used_survives_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, report) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada]);
        let report = create_workflow(&mut core, report_workflow(launch, ada, None));
        let mut edited = core.workflow(report).unwrap().spec.clone();
        edited.steps.pop();
        core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
        (ada, report)
    };

    let mut core = open(&db);
    readd_with_id(&mut core, report, ada, 3);
    assert_eq!(step_ids(&core, report), [1, 2, 4]);
}

#[test]
fn a_step_id_a_past_run_ended_at_is_never_handed_out_again() {
    use rtveli_core::model::{RunTrigger, StepId};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, report) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        let launch = group(&mut core, "launch", &[ada]);
        (ada, create_workflow(&mut core, report_workflow(launch, ada, None)))
    };
    // A run that ended on step 5, from before the workflow kept its highest id.
    {
        let mut store = rtveli_store::Store::open(&db).unwrap();
        let mut run = store.create_run(report, RunTrigger::Manual, None, None).unwrap();
        run.status = RunStatus::Done;
        run.step_id = StepId(5);
        store.update_run(&run).unwrap();
    }

    let mut core = open(&db);
    readd_with_id(&mut core, report, ada, 5);
    assert_eq!(step_ids(&core, report), [1, 2, 3, 6]);
}

/// Steps 1 to 3: an ask, then two approvals.
fn two_approvals(channel: ChannelId, ada: AgentId) -> WorkflowSpec {
    use rtveli_core::model::StepId;
    let mut spec = report_workflow(channel, ada, None);
    spec.steps[2] = Step::approve("Send it out?");
    for (i, step) in spec.steps.iter_mut().enumerate() {
        step.id = StepId(i as u32 + 1);
    }
    spec
}

/// The approval cards in the channel: the step each asks about, and its answer.
fn approvals(core: &Core, channel: ChannelId) -> Vec<(Option<u32>, Option<bool>)> {
    core.messages(channel)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Approval { step, approved, .. } => Some((step.map(|s| s.0), *approved)),
            _ => None,
        })
        .collect()
}

#[test]
fn an_answer_naming_another_step_is_refused_and_changes_nothing() {
    use rtveli_core::model::StepId;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let flow = create_workflow(&mut core, two_approvals(launch, ada));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: flow, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    assert_eq!(approvals(&core, launch), [(Some(2), None)], "the card names its step");

    for step in [1, 3] {
        let answer = Command::AnswerApproval { run, step: Some(StepId(step)), approve: true, note: None };
        let refused = core.execute(answer);
        assert!(matches!(refused, Err(CoreError::ApprovalAnswered)), "step {step}: {refused:?}");
    }
    assert_eq!(CoreError::ApprovalAnswered.to_string(), "That approval was already answered.");
    assert_eq!(core.active_run(flow).map(|r| (r.status, r.step)), Some((RunStatus::AwaitingApproval, 1)));
    assert_eq!(approvals(&core, launch), [(Some(2), None)]);
}

#[test]
fn a_second_answer_to_an_approval_the_run_moved_past_is_refused() {
    use rtveli_core::model::StepId;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let flow = create_workflow(&mut core, two_approvals(launch, ada));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: flow, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);

    let answer = Command::AnswerApproval { run, step: Some(StepId(2)), approve: true, note: None };
    core.execute(answer.clone()).unwrap();
    settle(&mut core);
    assert_eq!(approvals(&core, launch), [(Some(2), Some(true)), (Some(3), None)]);
    assert!(matches!(core.execute(answer.clone()), Err(CoreError::ApprovalAnswered)));
    assert_eq!(core.active_run(flow).map(|r| (r.status, r.step)), Some((RunStatus::AwaitingApproval, 2)));
    assert_eq!(approvals(&core, launch), [(Some(2), Some(true)), (Some(3), None)]);

    // Without a step, as older clients send it, the answer is for the approval waiting now.
    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, flow), Some(RunStatus::Done));
    assert!(matches!(core.execute(answer), Err(CoreError::ApprovalAnswered)), "the run is over");
}

#[test]
fn taking_a_workflow_step_out_of_the_queue_stops_the_run_without_its_branch() {
    use rtveli_core::model::{StepId, StepKind};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let steps = vec![
        Step {
            id: StepId(1),
            kind: StepKind::Ask { agent: ada, text: "Write it.".into(), on_fail: Some(StepId(2)) },
            ..Step::ask(ada, "")
        },
        Step { id: StepId(2), ..Step::ask(ada, "Rescue it.") },
    ];
    let flow = create_workflow(&mut core, WorkflowSpec { steps, ..report_workflow(launch, ada, None) });
    send(&mut core, launch, "@Ada one [slow]");
    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    let step = core.waiting(ada, launch).last().map(|w| w.id).unwrap_or_else(|| panic!("the step isn't waiting"));
    core.execute(Command::CancelQueued { channel: launch, item: step, thread: None }).unwrap();
    assert_eq!(status_of(&core, flow), Some(RunStatus::Cancelled));
    assert!(core.waiting(ada, launch).is_empty(), "the branch wasn't queued");
    assert!(
        notices(&core, launch)
            .contains(&"Workflow “Weekly report” stopped: its step was taken out of the queue.".into())
    );
    settle(&mut core);
    assert!(!replies(&core, launch, ada).iter().any(|r| r.contains("Rescue it.")));
}

#[test]
fn a_note_with_an_approval_is_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let report = create_workflow(&mut core, report_workflow(launch, ada, None));
    let Ok(Outcome::RunStarted(run)) = core.execute(Command::RunWorkflow { workflow: report, from_step: None }) else {
        panic!("run")
    };
    settle(&mut core);
    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: Some("Lovely charts.".into()) })
        .unwrap();
    settle(&mut core);
    assert_eq!(status_of(&core, report), Some(RunStatus::Done));
    let approved: Vec<_> = core
        .messages(launch)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Approval { approved: Some(true), note, .. } => Some(note.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(approved, [None]);
    let asked = replies(&core, launch, ada);
    assert!(!asked.iter().any(|r| r.contains("Lovely charts.")), "{asked:?}");
}

/// Steps as the web form lists them: A fails to D; B (an approval) ends the run, and sends a
/// rejection to C; C goes on to D.
fn web_listed(channel: ChannelId, stuck: AgentId, grace: AgentId) -> WorkflowSpec {
    use rtveli_core::model::{Next, StepId, StepKind};
    let steps = vec![
        Step {
            id: StepId(1),
            kind: StepKind::Ask { agent: stuck, text: "A".into(), on_fail: Some(StepId(4)) },
            ..Step::ask(stuck, "")
        },
        Step {
            id: StepId(2),
            next: Next::End,
            kind: StepKind::Approve { text: "B".into(), on_reject: Some(StepId(3)) },
            ..Step::approve("")
        },
        Step { id: StepId(3), ..Step::ask(grace, "C") },
        Step { id: StepId(4), ..Step::ask(grace, "D") },
    ];
    WorkflowSpec { steps, ..report_workflow(channel, grace, None) }
}

#[test]
fn workflows_are_saved_and_numbered_by_the_chain_then_the_branches() {
    use rtveli_core::model::{Next, StepId};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let stuck = create(&mut core, AgentSpec { provider: fake(&["--limited"]), ..spec("Ada", dir.path(), "") });
    let grace = create(&mut core, spec("Grace", dir.path(), ""));
    let launch = group(&mut core, "launch", &[stuck, grace]);

    let mut blank = web_listed(launch, stuck, grace);
    blank.steps[2] = Step { id: StepId(3), ..Step::ask(grace, " ") };
    let refused = core.execute(Command::CreateWorkflow { spec: blank });
    assert_eq!(refused.err().map(|e| e.to_string()).as_deref(), Some("Step 4 needs some text."), "C is fourth");

    let flow = create_workflow(&mut core, web_listed(launch, stuck, grace));
    let saved: Vec<_> =
        core.workflow(flow).unwrap().spec.steps.iter().map(|s| (s.text().to_string(), s.next)).collect();
    let saved: Vec<_> = saved.iter().map(|(t, n)| (t.as_str(), *n)).collect();
    assert_eq!(saved, [("A", Next::Following), ("B", Next::End), ("D", Next::End), ("C", Next::Step(StepId(4)))]);

    core.execute(Command::RunWorkflow { workflow: flow, from_step: None }).unwrap();
    settle(&mut core);
    let said = notices(&core, launch);
    assert!(said.iter().any(|n| n.contains("goes on to step 3: step 1 didn't finish")), "{said:?}");
    assert_eq!(core.last_run(flow).map(|r| (r.status, r.step)), Some((RunStatus::Done, 2)), "D, third");
}

#[test]
fn workflows_saved_before_step_ids_get_them_when_loaded() {
    use rtveli_core::model::{StepId, StepKind};
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, launch) = {
        let mut core = open(&db);
        let ada = create(&mut core, spec("Ada", dir.path(), ""));
        (ada, group(&mut core, "launch", &[ada]))
    };
    let old = report_workflow(launch, ada, None);
    assert!(old.steps.iter().all(|s| s.id == StepId(0)));
    let report = rtveli_store::Store::open(&db).unwrap().create_workflow(&old).unwrap().id;

    drop(open(&db));
    let stored = rtveli_store::Store::open(&db).unwrap().workflows().unwrap();
    let ids: Vec<u32> = stored[0].spec.steps.iter().map(|s| s.id.0).collect();
    assert_eq!(ids, [1, 2, 3], "stored as they loaded");

    // A branch to one of them, as the desktop saves it, holds.
    let mut core = open(&db);
    let mut edited = core.workflow(report).unwrap().spec.clone();
    edited.steps[1].kind =
        StepKind::Approve { text: "Publish the report?".into(), on_reject: Some(edited.steps[0].id) };
    core.execute(Command::UpdateWorkflow { workflow: report, spec: edited }).unwrap();
    let saved = &core.workflow(report).unwrap().spec.steps;
    assert!(matches!(saved[1].kind, StepKind::Approve { on_reject: Some(StepId(1)), .. }), "{saved:?}");
}

// People (shared workspaces)

#[test]
fn people_write_as_themselves_and_agents_know_who_wrote() {
    use rtveli_core::model::{Author, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (mirian, owner_token) = core.invite("Mirian", Role::Owner).unwrap();
    let (nino, nino_token) = core.invite("Nino", Role::Member).unwrap();
    assert_eq!(owner_token.len(), 64, "256 random bits, as hex");
    assert_eq!(core.person_for_token(&nino_token).unwrap(), Some(nino.clone()));
    assert_eq!(core.person_for_token("not a token").unwrap(), None);
    assert!(matches!(core.invite("nino", Role::Member), Err(CoreError::Store(StoreError::PersonNameTaken(_)))));

    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);
    let say = |core: &mut Core, who: &rtveli_core::model::Person, text: &str| {
        core.execute_as(Author::Person(who.as_ref()), Command::send(launch, text)).unwrap();
    };
    say(&mut core, &nino, "@Ada can you check the build?");
    settle(&mut core);
    say(&mut core, &mirian, "@Ada and the docs too");
    settle(&mut core);

    let authors: Vec<Option<&str>> =
        core.messages(launch).iter().filter(|m| m.author.is_person()).map(|m| m.author.person_name()).collect();
    assert_eq!(authors, [Some("Nino"), Some("Mirian")]);
    let replies = replies(&core, launch, ada);
    assert!(replies[0].ends_with("Nino wrote, mentioning you:\n@Ada can you check the build?"), "{}", replies[0]);
    assert!(replies[1].ends_with("Mirian wrote, mentioning you:\n@Ada and the docs too"));
    // A new session replays the channel with everyone's name.
    say(&mut core, &mirian, "@Linus catch up, please");
    settle(&mut core);
    let linus_first = self::replies(&core, launch, linus).pop().unwrap_or_default();
    assert!(linus_first.contains("Nino: @Ada can you check the build?\nAda: You said:"), "{linus_first}");

    let fresh = core.renew_token(nino.id).unwrap();
    assert_eq!(core.person_for_token(&nino_token).unwrap(), None, "the old token stops working");
    assert_eq!(core.person_for_token(&fresh).unwrap().map(|p| p.name), Some("Nino".into()));
}

#[test]
fn only_providers_that_can_say_are_asked_for_models() {
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    for kind in [ProviderKind::Ollama, ProviderKind::OpenAi, ProviderKind::Custom] {
        assert_eq!(core.execute(Command::LoadModels { provider: kind }).unwrap(), Outcome::Done);
        assert!(!core.loading_models(kind), "{kind:?} needs a model or command first");
    }
    assert!(core.snapshot().loading_models.is_empty());
}

/// A provider check runs off the core's thread; its answer lands in the snapshot. Providers that
/// aren't programs aren't checked.
#[test]
fn checking_a_provider_runs_aside_and_reports_in_the_snapshot() {
    use rtveli_core::model::{CheckState, ProviderCheck, Timestamp};
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (go, gate) = std::sync::mpsc::channel::<()>();
    let gate = std::sync::Mutex::new(gate);
    core.set_checker(Arc::new(move |kind| {
        let _ = gate.lock().unwrap().recv();
        Some(ProviderCheck {
            provider: kind,
            state: CheckState::SignedOut,
            detail: "Not signed in. Run `grok login`.".into(),
            version: Some("1.0.77".into()),
            at: Timestamp::now(),
        })
    }));
    assert_eq!(core.execute(Command::CheckProvider { provider: ProviderKind::Grok }).unwrap(), Outcome::Done);
    assert!(core.checking_provider(ProviderKind::Grok), "it doesn't wait for the answer");
    assert_eq!(core.snapshot().checking, vec![ProviderKind::Grok]);
    core.execute(Command::CheckProvider { provider: ProviderKind::Grok }).unwrap();
    go.send(()).unwrap();
    wait_until(&mut core, |c| c.provider_check(ProviderKind::Grok).is_some());
    assert!(!core.checking_provider(ProviderKind::Grok));
    let snapshot = core.snapshot();
    assert_eq!(snapshot.checks.len(), 1, "asking twice while checking checks once");
    assert_eq!(snapshot.checks[0].state, CheckState::SignedOut);
    assert!(snapshot.checking.is_empty());

    core.execute(Command::CheckProvider { provider: ProviderKind::Ollama }).unwrap();
    assert!(!core.checking_provider(ProviderKind::Ollama), "Ollama isn't a program to check");
}

#[test]
fn an_agents_effort_and_look_survive_an_edit() {
    use rtveli_core::model::{Effort, Look, Shape, Swatch};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let mut ada = spec("Ada", dir.path(), "Fix bugs.");
    ada.effort = Some(Effort::Low);
    ada.look = Some(Look { shape: Shape::Drop, color: Swatch::Wine });
    let Outcome::AgentCreated(id) = core.execute(Command::CreateAgent { spec: ada.clone() }).unwrap() else { panic!() };
    let agent = core.agent(id).unwrap();
    assert_eq!(
        (agent.spec.effort, agent.look()),
        (Some(Effort::Low), Look { shape: Shape::Drop, color: Swatch::Wine })
    );
    assert_eq!(core.snapshot().agents[0].face, agent.look());
}

/// A long channel opens on its latest 1,000 messages; older ones come a page at a time, in
/// front, until the first, and a client can ask for any page back.
#[test]
fn older_messages_come_a_page_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let channel = {
        let mut core = open(&db);
        let channel = group(&mut core, "notes", &[]);
        for i in 0..1_150 {
            send(&mut core, channel, &format!("note {i}"));
        }
        channel
    };
    let text = |core: &Core, i: usize| core.messages(channel)[i].body.text().unwrap_or_default().to_string();

    // Going back to a message far behind what's loaded brings the pages before it.
    let mut core = open(&db);
    let first = core.messages(channel)[0].id;
    let (older, _) = core.messages_before(channel, first, 1_000).unwrap();
    let note_10 = older.iter().find(|m| m.body.text() == Some("note 10")).map(|m| m.id).unwrap();
    assert_eq!(rtveli_core::Workspace::load_earlier_to(&mut core, channel, note_10).unwrap(), 150);
    assert!(core.messages(channel).iter().any(|m| m.id == note_10));

    let mut core = open(&db);
    assert_eq!(core.messages(channel).len(), 1_000);
    assert_eq!(text(&core, 0), "note 150");
    assert!(core.has_earlier(channel));

    assert_eq!(core.load_earlier(channel).unwrap(), 100);
    assert_eq!((core.messages(channel).len(), text(&core, 0)), (1_100, "note 50".to_string()));
    assert!(core.has_earlier(channel));
    assert_eq!(core.load_earlier(channel).unwrap(), 50);
    assert_eq!(text(&core, 0), "note 0");
    assert!(!core.has_earlier(channel), "that was the first");
    assert_eq!(core.load_earlier(channel).unwrap(), 0);

    // New messages still land at the end.
    send(&mut core, channel, "one more");
    assert_eq!(text(&core, 1_150), "one more");

    // A page for a client: before "note 100", ten, with more before them.
    let before = core.messages(channel)[100].id;
    let (page, more) = core.messages_before(channel, before, 10).unwrap();
    let texts: Vec<&str> = page.iter().filter_map(|m| m.body.text()).collect();
    assert_eq!((texts.first().copied(), texts.last().copied(), more), (Some("note 90"), Some("note 99"), true));
    let (page, more) = core.messages_before(channel, core.messages(channel)[5].id, 10).unwrap();
    assert_eq!((page.len(), more), (5, false));
}

/// The errors the agent's channel shows, in order.
fn errors(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Error { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

/// An agent whose program falls over mid-turn is started again once, says why it stopped, and
/// carries on with what it was doing.
#[test]
fn an_agent_that_falls_over_mid_turn_is_started_again_and_carries_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "[crash:1] fix the failing test");
    wait_until(&mut core, |c| !replies(c, channel, ada).is_empty() && !c.any_busy());

    let errors = errors(&core, channel);
    assert!(errors.iter().any(|e| e.contains("told to crash")), "its last words: {errors:?}");
    assert!(errors.iter().any(|e| e.contains("Ada stopped (exit code 3). Rtveli is starting it again")), "{errors:?}");
    let last = replies(&core, channel, ada).pop().unwrap();
    assert!(last.contains("started it again"), "told why: {last}");
    assert_eq!(core.status(ada, channel), Status::Ready);
    assert_eq!(core.queued(ada, channel), 0);
}

/// Falling over again right after, it stays stopped with its work kept, until someone restarts it.
#[test]
fn an_agent_that_falls_over_twice_waits_to_be_restarted() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "[crash:2] fix the failing test");
    wait_until(&mut core, |c| errors(c, channel).iter().any(|e| e.contains("stopped again")));
    assert_eq!(core.status(ada, channel), Status::Stopped);
    assert_eq!(core.queued(ada, channel), 1, "what it was doing is kept");
    assert!(replies(&core, channel, ada).iter().all(|r| r == "Starting on it."), "it never got through");

    assert_eq!(core.execute(Command::RestartAgent { agent: ada, channel, thread: None }).unwrap(), Outcome::Done);
    wait_until(&mut core, |c| !replies(c, channel, ada).is_empty() && !c.any_busy());
    assert_eq!(core.queued(ada, channel), 0);
    assert!(replies(&core, channel, ada).pop().unwrap().contains("started it again"));
}

/// Each turn's tokens go on its last message and into the ledger; a model's price makes its
/// turns cost money, the ones before it included; the report adds it all up by day, agent,
/// channel and model.
#[test]
fn turns_record_what_they_spend_and_prices_make_it_money() {
    use rtveli_core::model::{ModelPrice, Spend, Tokens};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let turn = Tokens { input: 1200, output: 300, cached: 200 };

    send(&mut core, channel, "fix the failing test");
    settle(&mut core);
    let spent: Vec<Spend> = core.messages(channel).iter().filter_map(|m| m.spent).collect();
    assert_eq!(spent, [Spend { tokens: turn, cost_micros: None }], "on the turn's last message, unpriced");
    let last = core.messages(channel).last().unwrap();
    assert_eq!((last.author.agent(), last.spent.is_some()), (Some(ada), true));

    // $3 per million read ($0.30 cached), $15 written.
    let price = ModelPrice { model: "custom/default".into(), input: 3.0, output: 15.0, cached: Some(0.3) };
    core.execute(Command::SetPrice { price: price.clone() }).unwrap();
    send(&mut core, channel, "and the docs");
    settle(&mut core);
    let cost = price.cost_micros(turn);
    assert_eq!(cost, 3_000 + 60 + 4_500);
    assert_eq!(core.messages(channel).last().and_then(|m| m.spent).and_then(|s| s.cost_micros), Some(cost));

    let report = core.usage_report(UsageRange::default()).unwrap();
    assert_eq!(report.days.len(), 30);
    let today = report.days.last().unwrap().spend;
    assert_eq!((today.tokens.total(), today.cost_micros), (3_000, Some(2 * cost)), "both turns, at the price");
    assert_eq!((report.total.tokens.input, report.total.tokens.cached), (2_400, 400));
    assert_eq!((report.agents.len(), report.agents[0].name.as_str()), (1, "Ada"));
    assert_eq!((report.channels.len(), report.models.len()), (1, 1));
    assert_eq!((report.models[0].model.as_str(), report.models[0].price.as_ref()), ("custom/default", Some(&price)));

    let bad = ModelPrice { model: "x".into(), input: -1.0, output: 0.0, cached: None };
    assert!(core.execute(Command::SetPrice { price: bad }).is_err());
    core.execute(Command::RemovePrice { model: "custom/default".into() }).unwrap();
    assert!(core.usage_report(UsageRange::default()).unwrap().prices.is_empty());
}

/// A workspace in UTC (no clock changes: ten days ago is ten dates back) with Ada, whose model
/// is "custom/default", and her chat.
fn spending_team(dir: &Path) -> (Core, AgentId, ChannelId) {
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.set_time_zone(jiff::tz::TimeZone::UTC);
    let ada = create(&mut core, spec("Ada", dir, ""));
    let channel = dm(&core, ada);
    (core, ada, channel)
}

/// `input` tokens read and none written.
fn read(input: u64) -> rtveli_core::model::Tokens {
    rtveli_core::model::Tokens { input, output: 0, cached: 0 }
}

/// The report covers the 7, 30 or 90 days asked for: a slot a day with its date, today last, and
/// nothing from before them.
#[test]
fn the_usage_report_covers_the_days_asked_for() {
    use rtveli_core::model::Timestamp;
    const DAY: i64 = 24 * 60 * 60_000;
    let dir = tempfile::tempdir().unwrap();
    let (mut core, ada, channel) = spending_team(dir.path());
    let date_of = |at: Timestamp| {
        jiff::Timestamp::from_millisecond(at.0).unwrap().to_zoned_datetime(jiff::tz::TimeZone::UTC).date()
    };
    let now = Timestamp::now();
    let ten_days_ago = Timestamp(now.0 - 10 * DAY);
    core.record_spend_at(ada, channel, read(1), now).unwrap();
    core.record_spend_at(ada, channel, read(10), ten_days_ago).unwrap();
    core.record_spend_at(ada, channel, read(100), Timestamp(now.0 - 40 * DAY)).unwrap();

    for (range, days, total) in [(UsageRange::Week, 7, 1), (UsageRange::Month, 30, 11), (UsageRange::Quarter, 90, 111)]
    {
        let before = date_of(Timestamp::now());
        let report = core.usage_report(range).unwrap();
        let after = date_of(Timestamp::now());
        assert_eq!((report.days.len(), report.total.tokens.input), (days, total), "{range:?}");

        let dates: Vec<jiff::civil::Date> = report.days.iter().map(|day| day.date.parse().unwrap()).collect();
        assert!(dates.windows(2).all(|pair| pair[0].tomorrow().unwrap() == pair[1]), "a slot a day, oldest first");
        assert!(dates.last().is_some_and(|last| *last == before || *last == after), "today is last");
        for (day, date) in report.days.iter().zip(&dates) {
            assert_eq!(day.date, date.strftime("%Y-%m-%d").to_string());
            assert_eq!(day.day, date.strftime("%b %-d").to_string(), "the label older clients show");
        }
        let spent_on = |at: Timestamp| {
            let date = date_of(at).to_string();
            report.days.iter().find(|day| day.date == date).map(|day| day.spend.tokens.input)
        };
        assert_eq!(spent_on(now), Some(1));
        assert_eq!(spent_on(ten_days_ago), (days > 7).then_some(10));
    }
}

/// Beside a stretch's spending comes that of the equally long one before it, up to the same
/// time of day: today is a part of a day, and compares with a part of one.
#[test]
fn the_usage_report_compares_with_the_stretch_before() {
    use rtveli_core::model::{Spend, Timestamp};
    const HOUR: i64 = 60 * 60_000;
    const DAY: i64 = 24 * HOUR;
    let dir = tempfile::tempdir().unwrap();
    let (mut core, ada, channel) = spending_team(dir.path());
    let now = Timestamp::now().0;
    for (input, at) in [
        (1, now),
        // A week ago: a little earlier in the day than it is now, and a little later.
        (10, now - 7 * DAY - 2 * HOUR),
        (100, now - 7 * DAY + 2 * HOUR),
        (1_000, now - 15 * DAY),
        (10_000, now - 45 * DAY),
    ] {
        core.record_spend_at(ada, channel, read(input), Timestamp(at)).unwrap();
    }

    let week = core.usage_report(UsageRange::Week).unwrap();
    assert_eq!(
        week.previous,
        Some(Spend { tokens: read(10), cost_micros: None }),
        "the seven days before, to this hour"
    );
    let month = core.usage_report(UsageRange::Month).unwrap();
    assert_eq!((month.total.tokens.input, month.previous.map(|p| p.tokens.input)), (1_111, Some(10_000)));
    let quarter = core.usage_report(UsageRange::Quarter).unwrap();
    assert_eq!(quarter.previous, Some(Spend::default()), "nothing spent before is nothing, not unknown");

    // What the stretch before cost shows once its model has a price.
    let price =
        rtveli_core::model::ModelPrice { model: "custom/default".into(), input: 2.0, output: 0.0, cached: None };
    core.execute(Command::SetPrice { price }).unwrap();
    assert_eq!(core.usage_report(UsageRange::Week).unwrap().previous.and_then(|p| p.cost_micros), Some(20));
}

/// The tokens of turns whose model has no price are in the total and counted apart, so a total
/// in dollars can say what it leaves out.
#[test]
fn turns_with_no_price_are_counted_apart() {
    use rtveli_core::model::{ModelPrice, Timestamp, Tokens};
    let dir = tempfile::tempdir().unwrap();
    let (mut core, _, channel) = spending_team(dir.path());
    let codex = Provider::Codex { model: Some("gpt-6-luna".into()) };
    let linus = create(&mut core, AgentSpec { provider: codex, ..spec("Linus", dir.path(), "") });
    let price = ModelPrice { model: "gpt-6-luna".into(), input: 2.0, output: 10.0, cached: None };
    core.execute(Command::SetPrice { price: price.clone() }).unwrap();
    assert_eq!(core.usage_report(UsageRange::Month).unwrap().unpriced, Tokens::default(), "nothing spent yet");

    send(&mut core, channel, "fix the failing test");
    settle(&mut core);
    let adas = Tokens { input: 1200, output: 300, cached: 200 };
    let linuses = Tokens { input: 5_000, output: 1_000, cached: 0 };
    core.record_spend_at(linus, dm(&core, linus), linuses, Timestamp::now()).unwrap();

    let report = core.usage_report(UsageRange::Month).unwrap();
    assert_eq!(report.unpriced, adas, "Ada's model has no price");
    assert_eq!(report.total.tokens.total(), adas.total() + linuses.total());
    assert_eq!(report.total.cost_micros, Some(price.cost_micros(linuses)), "the money is Linus's alone");
}

/// Pricing a model prices the turns it ran before it had a price. A turn that already cost
/// something keeps that when the price changes, other models' turns stay unpriced, and a message
/// keeps what it said its turn spent.
#[test]
fn pricing_a_model_prices_its_earlier_unpriced_turns() {
    use rtveli_core::model::{ModelPrice, Timestamp, Tokens};
    let dir = tempfile::tempdir().unwrap();
    let (mut core, _, channel) = spending_team(dir.path());
    let codex = Provider::Codex { model: Some("gpt-6-luna".into()) };
    let linus = create(&mut core, AgentSpec { provider: codex, ..spec("Linus", dir.path(), "") });
    let turn = Tokens { input: 1200, output: 300, cached: 200 };
    let linuses = Tokens { input: 5_000, output: 1_000, cached: 0 };

    send(&mut core, channel, "fix the failing test");
    settle(&mut core);
    core.record_spend_at(linus, dm(&core, linus), linuses, Timestamp::now()).unwrap();
    let report = core.usage_report(UsageRange::Month).unwrap();
    assert_eq!((report.total.cost_micros, report.unpriced.total()), (None, turn.total() + linuses.total()));

    // The name is kept trimmed, and that is the model whose turns are priced.
    let first = ModelPrice { model: " custom/default ".into(), input: 3.0, output: 15.0, cached: Some(0.3) };
    core.execute(Command::SetPrice { price: first.clone() }).unwrap();
    let cost = first.cost_micros(turn);
    let report = core.usage_report(UsageRange::Month).unwrap();
    assert_eq!(report.total.cost_micros, Some(cost), "the earlier turn costs what the price makes it");
    assert_eq!(report.days.last().map(|day| day.spend.cost_micros), Some(Some(cost)));
    assert_eq!(report.unpriced, linuses, "another model's turns stay unpriced");
    let ada_model = report.models.iter().find(|m| m.model == "custom/default").unwrap();
    assert_eq!((ada_model.spend.cost_micros, ada_model.price.is_some()), (Some(cost), true));
    let said = core.messages(channel).iter().filter_map(|m| m.spent).next_back().unwrap();
    assert_eq!(said.cost_micros, None, "the message says what it said then");

    // A new price is for the turns after it.
    let second = ModelPrice { model: "custom/default".into(), input: 30.0, output: 150.0, cached: None };
    core.execute(Command::SetPrice { price: second.clone() }).unwrap();
    assert_eq!(
        core.usage_report(UsageRange::Month).unwrap().total.cost_micros,
        Some(cost),
        "a priced turn keeps its cost"
    );
    send(&mut core, channel, "and the docs");
    settle(&mut core);
    let report = core.usage_report(UsageRange::Month).unwrap();
    assert_eq!(report.total.cost_micros, Some(cost + second.cost_micros(turn)));
    assert_eq!(report.unpriced, linuses);
}

/// The team tools for asking and looking: a question that waits for a person's answer (which
/// comes back as a new message), search over the agent's channels, a task in full, and the
/// agent's notes to forget one.
#[test]
fn agents_ask_people_search_read_tasks_and_forget() {
    use rtveli_core::model::{Answer, MemoryId, TaskSpec};
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    // Tool calls split a turn's reply into pieces: all of them, together.
    let last_reply = |core: &Core| replies(core, channel, ada).join("\n");

    // A question, posted as a card; the turn goes on.
    send(&mut core, channel, r#"mcp ask_person {"question": "Ship on Friday?", "options": ["Yes", "No"]}"#);
    settle(&mut core);
    assert!(last_reply(&core).contains("Tool said: Asked in #Ada."), "{}", last_reply(&core));
    let question = core.messages(channel).iter().find(|m| matches!(m.body, MessageBody::Question { .. })).unwrap();
    let id = question.id;
    assert_eq!(
        question.body,
        MessageBody::Question {
            text: "Ship on Friday?".into(),
            options: vec!["Yes".into(), "No".into()],
            answer: None
        }
    );
    core.execute(Command::AnswerQuestion { channel, message: id, answer: "Yes".into() }).unwrap();
    settle(&mut core);
    let answered = core.messages(channel).iter().find(|m| m.id == id).map(|m| m.body.clone()).unwrap();
    let MessageBody::Question { answer: Some(Answer { text, by }), .. } = answered else { panic!("not answered") };
    assert_eq!((text.as_str(), by.as_str()), ("Yes", "The user"));
    assert!(last_reply(&core).contains("The user answered your question (\"Ship on Friday?\"): Yes"), "it hears");
    let again = core.execute(Command::AnswerQuestion { channel, message: id, answer: "No".into() });
    assert!(again.unwrap_err().to_string().contains("answered it already"));

    // Search, in its own channels.
    send(&mut core, channel, "the zebra migration plan is approved");
    settle(&mut core);
    send(&mut core, channel, r#"mcp search_messages {"query": "zebra"}"#);
    settle(&mut core);
    assert!(last_reply(&core).contains("#Ada, User,") && last_reply(&core).contains("zebra migration plan"));

    // A task in full.
    let spec = TaskSpec {
        title: "Fix sign-in".into(),
        notes: "Tokens expire a second early.".into(),
        assignee: Some(ada),
        ..TaskSpec::default()
    };
    let Ok(Outcome::TaskCreated(task)) = core.execute(Command::CreateTask { spec }) else { panic!("no task") };
    send(&mut core, channel, &format!("mcp get_task {{\"id\": {}}}", task.0));
    settle(&mut core);
    let reply = last_reply(&core);
    assert!(
        reply.contains(&format!("#{} Fix sign-in", task.0)) && reply.contains("Tokens expire a second early."),
        "{reply}"
    );

    // Its notes, numbered, and forgetting one.
    core.execute(Command::Remember { agent: Some(ada), text: "Tests run with cargo test".into() }).unwrap();
    let note: MemoryId = core.memories()[0].id;
    send(&mut core, channel, &format!("mcp list_memories {{}}\nmcp forget {{\"id\": {}}}", note.0));
    settle(&mut core);
    assert!(last_reply(&core).contains(&format!("#{}: Tests run with cargo test", note.0)), "{}", last_reply(&core));
    assert!(core.memories().is_empty(), "forgotten");
    assert!(
        core.messages(channel)
            .iter()
            .any(|m| m.body == MessageBody::Notice { text: "Ada forgot: Tests run with cargo test".into() })
    );
}

/// An agent's own MCP servers reach its sessions next to Rtveli's: one it starts, and one at an
/// address only when the agent can reach addresses (else it's told what it works without).
/// Names are checked: `rtveli` is taken, and each must be different.
#[test]
fn an_agents_own_mcp_servers_reach_its_sessions() {
    use rtveli_core::model::McpServerSpec;
    let dir = tempfile::tempdir().unwrap();
    let servers = vec![
        McpServerSpec::new("github", "npx -y @modelcontextprotocol/server-github"),
        McpServerSpec::new("docs", "https://mcp.example.com/mcp"),
    ];
    let mut core = with_team_tools();
    let plain = AgentSpec { mcp_servers: servers.clone(), ..spec("Ada", dir.path(), "") };
    let ada = create(&mut core, plain);
    let reaching =
        AgentSpec { provider: fake(&["--mcp-http"]), mcp_servers: servers.clone(), ..spec("Linus", dir.path(), "") };
    let linus = create(&mut core, reaching);

    let (ada_dm, linus_dm) = (dm(&core, ada), dm(&core, linus));
    send(&mut core, ada_dm, "[servers]");
    send(&mut core, linus_dm, "[servers]");
    settle(&mut core);
    let ada_heard = replies(&core, dm(&core, ada), ada).join("\n");
    assert!(ada_heard.contains("Servers: rtveli, github."), "{ada_heard}");
    let notices: Vec<String> = core
        .messages(dm(&core, ada))
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect();
    assert!(
        notices.iter().any(|n| n.contains("can't reach MCP servers at an address, so it works without docs")),
        "{notices:?}"
    );
    let linus_heard = replies(&core, dm(&core, linus), linus).join("\n");
    assert!(linus_heard.contains("Servers: rtveli, github, docs (address)."), "{linus_heard}");

    // Names are checked.
    for (bad, why) in [
        (vec![McpServerSpec::new("rtveli", "x")], "another"),
        (vec![servers[0].clone(), McpServerSpec::new("GitHub", "y")], "same name"),
        (vec![McpServerSpec::new("my server", "x")], "letters, digits"),
        (vec![McpServerSpec::new("x", " ")], "command"),
    ] {
        let spec = AgentSpec { mcp_servers: bad, ..core.agent(ada).unwrap().spec.clone() };
        let error = core.execute(Command::UpdateAgent { agent: ada, spec }).unwrap_err().to_string();
        assert!(error.contains(why), "{error}");
    }
}

/// Browse on a pretend computer: installed or not, what installing and setup do, and what its
/// status says each time it's asked.
#[derive(Default)]
struct FakeBrowse {
    program: std::sync::Mutex<Option<std::path::PathBuf>>,
    install: Option<Result<std::path::PathBuf, String>>,
    finish: Option<String>,
    /// The extension, look by look (connected, unpaired, or None: not seen); the last holds after.
    connected: std::sync::Mutex<std::collections::VecDeque<Option<bool>>>,
    /// The steps taken, in order.
    did: std::sync::Mutex<Vec<&'static str>>,
}

impl FakeBrowse {
    fn installed(path: &str) -> FakeBrowse {
        FakeBrowse { program: std::sync::Mutex::new(Some(path.into())), ..FakeBrowse::default() }
    }
}

impl rtveli_core::BrowseWork for FakeBrowse {
    fn locate(&self) -> Option<std::path::PathBuf> {
        self.program.lock().unwrap().clone()
    }
    fn install(&self) -> Result<std::path::PathBuf, String> {
        self.did.lock().unwrap().push("install");
        let done = self.install.clone().unwrap_or(Ok("/home/nino/.local/bin/browse".into()));
        if let Ok(program) = &done {
            *self.program.lock().unwrap() = Some(program.clone());
        }
        done
    }
    fn finish(&self, _program: &std::path::Path) -> Result<(), String> {
        self.did.lock().unwrap().push("finish");
        self.finish.clone().map_or(Ok(()), Err)
    }
    fn status(&self, _program: &std::path::Path) -> rtveli_agents::browse::BrowseStatus {
        self.did.lock().unwrap().push("status");
        let mut looks = self.connected.lock().unwrap();
        let look = if looks.len() > 1 { looks.pop_front() } else { looks.front().copied() };
        // Each look: Some(true) connected, Some(false) unpaired, None not seen yet.
        let (connected, unpaired) = match look.flatten() {
            Some(connected) => (connected, !connected),
            None => (false, false),
        };
        let step = (!connected).then(|| "Add the Browse extension to your browser, then come back.".to_string());
        rtveli_agents::browse::BrowseStatus { version: Some("0.1.5".into()), connected, unpaired, step }
    }
    fn pause(&self) {}
}

fn browse_settled(core: &mut Core) -> rtveli_core::model::BrowseState {
    wait_until(core, |c| !c.browse_running());
    core.browse_state().cloned().unwrap()
}

#[test]
fn an_agent_that_may_browse_gets_browse_after_rtveli() {
    use rtveli_core::model::McpServerSpec;
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    assert_eq!(core.browse_state(), None, "nobody looked yet");
    core.set_browse_work(Arc::new(FakeBrowse::installed("/home/nino/.local/bin/browse")));
    let github = McpServerSpec::new("github", "npx -y @modelcontextprotocol/server-github");
    let browsing = AgentSpec { browser: true, browse: true, mcp_servers: vec![github], ..spec("Ada", dir.path(), "") };
    let ada = create(&mut core, browsing);
    let ada_dm = dm(&core, ada);
    send(&mut core, ada_dm, "[servers]");
    settle(&mut core);
    let heard = replies(&core, dm(&core, ada), ada).join("\n");
    assert!(heard.contains("Servers: rtveli, browse, github."), "{heard}");

    // A server of its own can't take Browse's name while it browses.
    let mut spec = core.agent(ada).unwrap().spec.clone();
    spec.mcp_servers.push(McpServerSpec::new("Browse", "browse mcp"));
    let error = core.execute(Command::UpdateAgent { agent: ada, spec }).unwrap_err().to_string();
    assert!(error.contains("browser this agent uses"), "{error}");
}

#[test]
fn a_missing_browse_posts_a_notice_and_the_turn_goes_on() {
    use rtveli_core::model::BrowseState;
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    core.set_browse_work(Arc::new(FakeBrowse::default()));
    let ada = create(&mut core, AgentSpec { browser: true, browse: true, ..spec("Ada", dir.path(), "") });
    let ada_dm = dm(&core, ada);
    send(&mut core, ada_dm, "[servers]");
    settle(&mut core);
    let heard = replies(&core, dm(&core, ada), ada).join("\n");
    assert!(heard.contains("Servers: rtveli."), "{heard}");
    let notices: Vec<String> = core
        .messages(dm(&core, ada))
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect();
    assert!(
        notices.iter().any(|n| n
            .starts_with("Ada can't use your Chrome: Browse isn't installed on this computer. Set it up in Settings")),
        "{notices:?}"
    );
    assert_eq!(core.browse_state(), Some(&BrowseState::Missing));

    // Installed since: looking again finds it, with no restart, and says what's left to do.
    core.set_browse_work(Arc::new(FakeBrowse::installed("/usr/local/bin/browse")));
    core.execute(Command::CheckBrowser).unwrap();
    let state = browse_settled(&mut core);
    assert!(matches!(state, BrowseState::Ready { connected: false, step: Some(_), .. }), "{state:?}");
}

#[test]
fn setting_up_browse_downloads_it_opens_the_browser_and_waits_for_the_extension() {
    use rtveli_core::model::{BrowseState, BrowseStep};
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let fake =
        // Not seen, then added but unpaired (setup pairs it), then connected.
        Arc::new(FakeBrowse {
            connected: std::sync::Mutex::new([None, Some(false), Some(true)].into()),
            ..FakeBrowse::default()
        });
    core.set_browse_work(fake.clone());
    core.execute(Command::SetUpBrowse).unwrap();
    assert_eq!(core.browse_state(), Some(&BrowseState::Busy { step: BrowseStep::Downloading }), "at once");
    core.execute(Command::SetUpBrowse).unwrap();
    // Each step shows as it comes.
    let mut seen = Vec::new();
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        if let Some(BrowseState::Busy { step }) = core.browse_state()
            && seen.last() != Some(step)
        {
            seen.push(*step);
        }
        if !core.browse_running() {
            break;
        }
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        core.browse_state(),
        Some(&BrowseState::Ready { version: Some("0.1.5".into()), connected: true, step: None })
    );
    assert!(seen.iter().all(|s| [BrowseStep::Downloading, BrowseStep::Opening, BrowseStep::Waiting].contains(s)));
    assert_eq!(
        *fake.did.lock().unwrap(),
        ["install", "finish", "status", "status", "finish", "status"],
        "pressed twice, set up once; paired as soon as the extension came"
    );

    // Pressed while a look at Browse runs: it starts once the look ends.
    let fake = Arc::new(FakeBrowse {
        connected: std::sync::Mutex::new([Some(true)].into()),
        ..FakeBrowse::installed("/b/browse")
    });
    core.set_browse_work(fake.clone());
    core.execute(Command::CheckBrowser).unwrap();
    core.execute(Command::SetUpBrowse).unwrap();
    browse_settled(&mut core);
    wait_until(&mut core, |c| !c.browse_running());
    assert_eq!(*fake.did.lock().unwrap(), ["status", "finish", "status"], "the look, then the setup");

    // Installed already: no download; and a failure says why.
    let fake =
        Arc::new(FakeBrowse { finish: Some("the relay didn't start".into()), ..FakeBrowse::installed("/b/browse") });
    core.set_browse_work(fake.clone());
    core.execute(Command::SetUpBrowse).unwrap();
    assert_eq!(browse_settled(&mut core), BrowseState::Failed { why: "the relay didn't start".into() });
    assert_eq!(*fake.did.lock().unwrap(), ["finish"]);
}

/// A channel's lead gets the messages that mention nobody, is told it leads, and the tasks it
/// puts up are that message's plan. Without a lead such messages go to nobody; a lead must be a
/// member.
#[test]
fn a_channel_lead_takes_unmentioned_messages_and_plans_them() {
    use rtveli_core::model::ChannelSpec;
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);
    assert_eq!(send(&mut core, launch, "anyone?"), [], "nobody leads yet");

    let mut channel = core.channel(launch).unwrap().spec.clone();
    channel.lead = Some(ada);
    core.execute(Command::UpdateChannel { channel: launch, spec: channel.clone() }).unwrap();
    let plan = r#"ship the login fix
mcp create_task {"title": "Fix the expiry check", "assignee": "Ada"}
mcp create_task {"title": "Review the fix", "assignee": "Linus"}"#;
    assert_eq!(send(&mut core, launch, plan), [ada], "the lead takes it");
    settle(&mut core);
    let asked = core.messages(launch).iter().rev().find(|m| m.body.text() == Some(plan)).map(|m| m.id).unwrap();
    let planned: Vec<(&str, Option<AgentId>)> = core
        .tasks()
        .iter()
        .filter(|t| t.asked_in == Some(asked))
        .map(|t| (t.spec.title.as_str(), t.spec.assignee))
        .collect();
    assert_eq!(planned, [("Fix the expiry check", Some(ada)), ("Review the fix", Some(linus))]);
    let heard = replies(&core, launch, ada).join("\n");
    assert!(
        heard.contains("You lead this channel") && heard.contains("mentioning nobody, so it's yours to lead"),
        "{heard}"
    );

    // Mentioning someone still goes to them.
    assert_eq!(send(&mut core, launch, "@Linus look at this"), [linus]);
    settle(&mut core);

    // A lead must be in the channel.
    let stranger = create(&mut core, spec("Grace", dir.path(), ""));
    let bad = ChannelSpec { lead: Some(stranger), ..channel };
    let error = core.execute(Command::UpdateChannel { channel: launch, spec: bad }).unwrap_err();
    assert!(error.to_string().contains("one of the channel's agents"), "{error}");
}

/// Budgets hold an agent's next turns once reached: its work waits (the channel says why, once),
/// "continue once" lets one through, raising the cap lets the rest go, and the workspace's
/// monthly cap counts money from priced turns.
#[test]
fn budgets_hold_work_until_raised_or_let_through_once() {
    use rtveli_core::model::{Budget, Limit, ModelPrice};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let turns = |core: &Core| replies(core, channel, ada).len();
    let notices = |core: &Core| {
        core.messages(channel)
            .iter()
            .filter(|m| matches!(&m.body, MessageBody::Notice { text } if text.contains("budget")))
            .count()
    };
    // Each turn of the fake agent spends 1,500 tokens.
    core.execute(Command::SetBudget { budget: Budget { agent: Some(ada), limit: Limit::Tokens(1_500) } }).unwrap();

    send(&mut core, channel, "one");
    settle(&mut core);
    assert_eq!(turns(&core), 1, "under the cap, it works");
    send(&mut core, channel, "two");
    send(&mut core, channel, "three");
    settle(&mut core);
    assert_eq!((turns(&core), core.queued(ada, channel)), (1, 2), "at the cap, its work waits");
    assert_eq!(core.budget_hold(ada), Some("Ada reached its daily budget: 1.5k tokens of 1.5k tokens."));
    assert_eq!(notices(&core), 1, "said once");

    core.execute(Command::ContinueOnce { agent: ada }).unwrap();
    settle(&mut core);
    assert_eq!((turns(&core), core.queued(ada, channel)), (2, 1), "one more turn, then held again");

    core.execute(Command::SetBudget { budget: Budget { agent: Some(ada), limit: Limit::Tokens(10_000) } }).unwrap();
    settle(&mut core);
    assert_eq!((turns(&core), core.queued(ada, channel), core.budget_hold(ada)), (3, 0, None), "raised, the rest goes");

    // The workspace's monthly cap, in money: only priced turns count. Pricing the model priced
    // the three turns before it too, at $0.0015 each.
    core.execute(Command::RemoveBudget { agent: Some(ada) }).unwrap();
    let price = ModelPrice { model: "custom/default".into(), input: 1.0, output: 1.0, cached: None };
    core.execute(Command::SetPrice { price }).unwrap();
    core.execute(Command::SetBudget { budget: Budget { agent: None, limit: Limit::Dollars(6_000) } }).unwrap();
    send(&mut core, channel, "four");
    settle(&mut core);
    send(&mut core, channel, "five");
    settle(&mut core);
    assert_eq!(turns(&core), 4, "the fourth turn's $0.0015 reaches the cap");
    assert!(core.budget_hold(ada).is_some_and(|h| h.starts_with("The workspace reached its monthly budget")));
    let report = core.usage_report(UsageRange::default()).unwrap();
    assert_eq!(report.budgets.len(), 1);
    assert_eq!((report.budgets[0].budget.agent, report.budgets[0].spent.cost_micros), (None, Some(6_000)));

    core.execute(Command::RemoveBudget { agent: None }).unwrap();
    settle(&mut core);
    assert_eq!(turns(&core), 5);
    assert!(core.execute(Command::SetBudget { budget: Budget { agent: None, limit: Limit::Tokens(0) } }).is_err());
}

/// Each decision goes in the activity log with who made it: a person answering, a rule, someone
/// inviting or removing, a webhook.
#[test]
fn the_activity_log_says_who_decided_what() {
    use rtveli_core::model::{ActivityKind, Author, HookSpec, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (mirian, _) = core.invite("Mirian", Role::Owner).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);

    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    let allow = core.permissions(channel)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute_as(
        Author::Person(mirian.as_ref()),
        Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None },
    )
    .unwrap();
    settle(&mut core);
    core.execute(Command::AddPermissionRule { agent: Some(ada), pattern: "Run `ls`".into(), allow: true }).unwrap();
    send(&mut core, channel, "permission please");
    settle(&mut core);

    let kim = core.acting_as(Author::Person(mirian.as_ref()), |core| core.invite("Kim", Role::Member)).unwrap().0;
    core.acting_as(Author::Person(mirian.as_ref()), |core| core.remove_person(kim.id)).unwrap();
    let spec = HookSpec { name: "GitHub issues".into(), assignee: None, channel: None, start: false };
    let Outcome::HookCreated { token, .. } = core.execute(Command::CreateHook { spec }).unwrap() else {
        panic!("hook")
    };
    core.hook_task(&token, &json!({ "title": "Sign-in fails" })).unwrap();

    let mut log: Vec<(String, ActivityKind, String)> =
        core.activity().unwrap().into_iter().map(|a| (a.who, a.kind, a.text)).collect();
    log.reverse();
    let row = |who: &str, kind, text: &str| (who.to_string(), kind, text.to_string());
    assert_eq!(
        log,
        [
            row("You", ActivityKind::Invite, "Invited Mirian as an owner"),
            row("Mirian", ActivityKind::Permission, "Allow once: Run `ls` (Ada's chat)"),
            row("A rule", ActivityKind::Permission, "Allowed by your rule: Run `ls` (Ada's chat)"),
            row("Mirian", ActivityKind::Invite, "Invited Kim as a member"),
            row("Mirian", ActivityKind::Removal, "Removed Kim"),
            row(
                "Webhook \u{201c}GitHub issues\u{201d}",
                ActivityKind::Webhook,
                "Put task #1 on the board: Sign-in fails"
            ),
        ]
    );
}

/// A reply keeps what it answers; naming no one, it goes to the agent it answers, who hears the
/// quote first; a mention still decides; a message from elsewhere can't be answered.
#[test]
fn a_reply_goes_to_the_agent_it_answers_with_the_quote() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);
    send(&mut core, launch, "@Ada what broke?");
    settle(&mut core);
    let answer = core.messages(launch).iter().rfind(|m| m.author.agent() == Some(ada)).unwrap().id;

    let reply = |core: &mut Core, text: &str| {
        core.execute(Command::Send {
            channel: launch,
            text: text.into(),
            attachments: vec![],
            reply_to: Some(answer),
            model: None,
            plan: false,
            thread: None,
        })
    };
    assert_eq!(reply(&mut core, "Why that one?").unwrap(), Outcome::Sent { to: vec![ada] }, "to the agent it answers");
    settle(&mut core);
    let mine = core.messages(launch).iter().rfind(|m| m.author.is_person()).unwrap().clone();
    let MessageBody::User { reply_to: Some(quoted), .. } = &mine.body else { panic!("no reply kept: {:?}", mine.body) };
    assert_eq!((quoted.message, quoted.author.as_str()), (answer, "Ada"));
    assert!(quoted.text.starts_with("You said:"), "{}", quoted.text);
    let heard = replies(&core, launch, ada).pop().unwrap();
    assert!(heard.contains("In reply to Ada: \u{201c}You said:"), "{heard}");

    assert_eq!(
        reply(&mut core, "@Linus what do you think?").unwrap(),
        Outcome::Sent { to: vec![linus] },
        "a mention decides"
    );
    settle(&mut core);

    let elsewhere = dm(&core, ada);
    let error = core
        .execute(Command::Send {
            channel: elsewhere,
            text: "hm".into(),
            attachments: vec![],
            reply_to: Some(answer),
            model: None,
            plan: false,
            thread: None,
        })
        .unwrap_err();
    assert_eq!(error.to_string(), "The message you're answering isn't in this channel any more.");
}

/// You change what you wrote: it shows edited; work it asked for that's still waiting takes the
/// new words; an agent that already had it hears of the change at its next turn. What others
/// wrote isn't yours to change.
#[test]
fn an_edit_changes_the_message_and_the_agents_hear_of_it() {
    use rtveli_core::model::{Author, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "fix the sign-in test");
    settle(&mut core);
    let first = core.messages(channel).iter().find(|m| m.author.is_person()).unwrap().id;
    let edit = |core: &mut Core, message, text: &str| {
        core.execute(Command::EditMessage { channel, message, text: text.into() })
    };

    edit(&mut core, first, "fix the sign-out test").unwrap();
    let changed = core.messages(channel).iter().find(|m| m.id == first).unwrap().body.clone();
    let MessageBody::User { text, edited, .. } = changed else { panic!("not a message") };
    assert_eq!((text.as_str(), edited.is_some()), ("fix the sign-out test", true));
    send(&mut core, channel, "and the docs");
    settle(&mut core);
    let heard = replies(&core, channel, ada).pop().unwrap();
    assert!(
        heard.contains("You changed an earlier message. It now says: \u{201c}fix the sign-out test\u{201d}"),
        "{heard}"
    );
    send(&mut core, channel, "thanks");
    settle(&mut core);
    assert!(!replies(&core, channel, ada).pop().unwrap().contains("changed an earlier message"), "told once");

    // Still waiting behind another turn: it goes with the new words.
    send(&mut core, channel, "[slow] one");
    send(&mut core, channel, "two");
    let waiting = core.messages(channel).iter().rfind(|m| m.author.is_person()).unwrap().id;
    edit(&mut core, waiting, "two, changed").unwrap();
    settle(&mut core);
    assert!(replies(&core, channel, ada).pop().unwrap().contains("two, changed"));

    let (nino, _) = core.invite("Nino", Role::Member).unwrap();
    let theirs = core
        .execute_as(Author::Person(nino.as_ref()), Command::EditMessage { channel, message: first, text: "x".into() });
    assert_eq!(theirs.unwrap_err().to_string(), "You can only change what you wrote.");
    assert_eq!(edit(&mut core, first, "  ").unwrap_err().to_string(), "Type a message first.");
}

/// A backup copies the database while it's open, and the attached files; a backup folder opens
/// as the workspace it was. A folder with something in it isn't written over.
#[test]
fn a_backup_holds_the_workspace_and_its_files() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("data");
    let mut core = Core::open(&data.join(rtveli_core::paths::DATABASE_FILE), Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let shot = core.attach("login.png", b"\x89PNG fake").unwrap();
    core.execute(Command::Send {
        channel,
        text: "see this".into(),
        attachments: vec![shot.id],
        reply_to: None,
        model: None,
        plan: false,
        thread: None,
    })
    .unwrap();
    settle(&mut core);

    let folder = dir.path().join("backup");
    let made = core.backup(&folder).unwrap();
    assert_eq!((made.files, made.bytes), (1, 9));
    assert!(folder.join("README.txt").exists() && rtveli_core::backup::is_backup(&folder));
    let error = core.backup(&folder).unwrap_err().to_string();
    assert!(error.ends_with("isn't empty: choose a new folder for the backup."), "{error}");

    let copy = Core::open(&folder.join(rtveli_core::paths::DATABASE_FILE), Arc::new(|| {})).unwrap();
    let ada_again = copy.agents().iter().find(|a| a.name() == "Ada").unwrap().id;
    let said: Vec<&str> =
        copy.messages(copy.direct_channel(ada_again).unwrap()).iter().filter_map(|m| m.body.text()).collect();
    assert!(said.contains(&"see this"), "{said:?}");
    let kept = std::fs::read_dir(folder.join("attachments")).unwrap().count();
    assert_eq!(kept, 1);
}

/// A chat exports as Markdown: a title, the day, who wrote what and when, edits and replies
/// marked, files named, and the steps agents took as single lines.
#[test]
fn a_chat_exports_as_markdown() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    let allow = core.permissions(channel)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    settle(&mut core);
    let first = core.messages(channel).iter().find(|m| m.author.is_person()).unwrap().id;
    core.execute(Command::EditMessage { channel, message: first, text: "permission please, now".into() }).unwrap();
    let answer = core.messages(channel).iter().rfind(|m| m.author.agent() == Some(ada)).unwrap().id;
    core.execute(Command::Send {
        channel,
        text: "thanks".into(),
        attachments: vec![],
        reply_to: Some(answer),
        model: None,
        plan: false,
        thread: None,
    })
    .unwrap();
    // The quote says "permission" again, so the scripted agent asks again.
    wait_until(&mut core, |c| !c.permissions(channel).is_empty() || !c.any_busy());
    if let Some((_, request)) = core.permissions(channel).first() {
        let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
        core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    }
    settle(&mut core);

    let text = core.export_chat(channel).unwrap();
    assert!(text.starts_with("# Chat with Ada\n\n"), "{text}");
    assert!(text.contains("Exported from Rtveli on "));
    assert!(text.lines().any(|l| l.starts_with("## ")), "a day heading: {text}");
    assert!(text.lines().any(|l| l.starts_with("**You** · ") && l.ends_with(" (edited)")), "{text}");
    assert!(text.contains("permission please, now"));
    assert!(text.contains("- *Ada: Run `ls` (done)*"), "{text}");
    assert!(text.contains("*Allow once: Run `ls`*"));
    assert!(text.contains("> Replying to Ada: Ran it."), "{text}");
}

// Steering the queue

/// What waits for `agent` in `channel`, by preview, first in line first.
fn waiting(core: &Core, agent: AgentId, channel: ChannelId) -> Vec<String> {
    core.waiting(agent, channel).into_iter().map(|w| w.preview).collect()
}

fn item(core: &Core, agent: AgentId, channel: ChannelId, preview: &str) -> rtveli_core::WorkId {
    core.waiting(agent, channel)
        .into_iter()
        .find(|w| w.preview == preview)
        .map(|w| w.id)
        .unwrap_or_else(|| panic!("{preview} isn't waiting"))
}

/// Ada's replies to the plain messages, without the slow first one.
fn said_after_first(core: &Core, channel: ChannelId, agent: AgentId) -> Vec<String> {
    replies(core, channel, agent).into_iter().skip(1).collect()
}

#[test]
fn moving_a_queued_item_changes_what_starts_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [slow]");
    send(&mut core, channel, "two");
    send(&mut core, channel, "three");
    assert_eq!(waiting(&core, ada, channel), ["two", "three"]);
    let three = item(&core, ada, channel, "three");
    core.execute(Command::MoveQueued { channel, item: three, up: true, thread: None }).unwrap();
    assert_eq!(waiting(&core, ada, channel), ["three", "two"]);
    // Already first: nothing moves.
    core.execute(Command::MoveQueued { channel, item: three, up: true, thread: None }).unwrap();
    settle(&mut core);
    assert_eq!(said_after_first(&core, channel, ada), ["You said: three", "You said: two"]);
}

#[test]
fn cancelling_a_queued_item_takes_it_out_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [slow]");
    send(&mut core, channel, "two");
    send(&mut core, channel, "three");
    let two = item(&core, ada, channel, "two");
    core.execute(Command::CancelQueued { channel, item: two, thread: None }).unwrap();
    assert_eq!(waiting(&core, ada, channel), ["three"]);
    let noted = core.messages(channel).iter().any(
        |m| matches!(&m.body, MessageBody::Notice { text } if text == "Took \u{201c}two\u{201d} out of Ada's queue."),
    );
    assert!(noted, "the chat says what was taken out");
    settle(&mut core);
    assert_eq!(said_after_first(&core, channel, ada), ["You said: three"]);
    // Gone now: steering it again says so.
    let again = core.execute(Command::CancelQueued { channel, item: two, thread: None });
    assert!(matches!(again, Err(CoreError::NotWaiting)), "{again:?}");
}

#[test]
fn run_now_stops_the_turn_and_starts_the_item() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [slow]");
    send(&mut core, channel, "two");
    send(&mut core, channel, "three");
    let three = item(&core, ada, channel, "three");
    core.execute(Command::RunQueuedNow { channel, item: three, thread: None }).unwrap();
    assert_eq!(waiting(&core, ada, channel), ["three", "two"], "first in line, while the turn stops");
    settle(&mut core);
    let said = replies(&core, channel, ada);
    let at = |text: &str| said.iter().position(|r| r == text).unwrap_or_else(|| panic!("{text}: {said:?}"));
    assert!(at("You said: three") < at("You said: two"), "{said:?}");
}

#[test]
fn paused_agents_start_nothing_and_resume_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    core.execute(Command::PauseAgent { agent: ada, paused: true }).unwrap();
    assert!(core.is_paused(ada));
    send(&mut core, channel, "one");
    send(&mut core, channel, "two");
    assert!(!core.any_busy(), "paused work isn't about to run");
    assert_eq!(waiting(&core, ada, channel), ["one", "two"]);
    assert!(replies(&core, channel, ada).is_empty());
    let needs = core.needs();
    assert!(needs.contains(&rtveli_core::Need::Paused { agent: ada, waiting: 2 }), "{needs:?}");

    core.execute(Command::PauseAgent { agent: ada, paused: false }).unwrap();
    settle(&mut core);
    let said = replies(&core, channel, ada);
    // The first turn of a session carries its instructions, then the message.
    assert!(said.len() == 2 && said[0].ends_with("one") && said[1] == "You said: two", "{said:?}");
}

#[test]
fn queued_items_keep_their_number_when_the_message_is_edited() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [slow]");
    send(&mut core, channel, "two");
    let before = core.waiting(ada, channel);
    let message = before[0].message.unwrap_or_else(|| panic!("no message"));
    core.execute(Command::EditMessage { channel, message, text: "two, edited".into() }).unwrap();
    let after = core.waiting(ada, channel);
    assert_eq!((after[0].id, after[0].preview.as_str()), (before[0].id, "two, edited"));
    settle(&mut core);
}

#[test]
fn a_queued_item_is_steered_only_in_its_own_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let other = group(&mut core, "launch", &[ada]);
    send(&mut core, channel, "one [slow]");
    send(&mut core, channel, "two");
    let two = item(&core, ada, channel, "two");
    let elsewhere = core.execute(Command::CancelQueued { channel: other, item: two, thread: None });
    assert!(matches!(elsewhere, Err(CoreError::NotWaiting)), "{elsewhere:?}");
    assert_eq!(waiting(&core, ada, channel), ["two"]);
    settle(&mut core);
}

// A model for one message

fn send_with_model(core: &mut Core, channel: ChannelId, text: &str, model: &str) -> Result<Outcome, CoreError> {
    core.execute(Command::Send {
        channel,
        text: text.into(),
        attachments: Vec::new(),
        reply_to: None,
        model: Some(model.into()),
        plan: false,
        thread: None,
    })
}

#[test]
fn a_model_picked_for_one_message_answers_it_then_the_agents_own_comes_back() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "first");
    settle(&mut core);

    send_with_model(&mut core, channel, "second", "fake-2").unwrap();
    settle(&mut core);
    send(&mut core, channel, "third");
    settle(&mut core);
    let said = replies(&core, channel, ada);
    assert_eq!(said[1..], ["You said: second [fake-2]", "You said: third [fake-1]"], "{said:?}");

    // The turn says which model answered it; the others don't.
    let models: Vec<Option<&str>> =
        core.messages(channel).iter().filter(|m| m.spent.is_some()).map(|m| m.model.as_deref()).collect();
    assert_eq!(models, [None, Some("fake-2"), None]);
    let report = core.usage_report(UsageRange::default()).unwrap();
    assert!(report.models.iter().any(|m| m.model == "fake-2"), "priced as the model that answered");
}

#[test]
fn a_model_must_be_offered_and_go_to_one_agent() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "first");
    settle(&mut core);
    let unknown = send_with_model(&mut core, channel, "hi", "fake-9");
    assert!(matches!(unknown, Err(CoreError::NoSuchModel { .. })), "{unknown:?}");

    let both = group(&mut core, "launch", &[ada, linus]);
    let everyone = send_with_model(&mut core, both, "@all hi", "fake-2");
    assert!(matches!(everyone, Err(CoreError::ModelForOne)), "{everyone:?}");
    assert!(core.messages(both).is_empty(), "nothing was posted");
}

// Forking a chat

fn fork(core: &mut Core, channel: ChannelId, message: rtveli_core::model::MessageId) -> ChannelId {
    match core.execute(Command::ForkChannel { channel, message, name: None }) {
        Ok(Outcome::ChannelCreated(id)) => id,
        other => panic!("fork: {other:?}"),
    }
}

#[test]
fn a_fork_copies_the_history_up_to_the_message_and_goes_its_own_way() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let linus = create(&mut core, spec("Linus", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, linus]);
    send(&mut core, launch, "@Ada one");
    settle(&mut core);
    let at = core.messages(launch).last().map(|m| m.id).unwrap_or_else(|| panic!("nothing said"));
    send(&mut core, launch, "@Ada two");
    settle(&mut core);

    let forked = fork(&mut core, launch, at);
    let channel = core.channel(forked).cloned().unwrap_or_else(|| panic!("no fork"));
    assert_eq!((channel.name(), channel.spec.members.clone()), ("launch-fork", vec![ada, linus]));
    let texts: Vec<String> = core.messages(forked).iter().filter_map(|m| m.body.text().map(String::from)).collect();
    assert_eq!(texts[0], "@Ada one");
    assert!(texts.iter().all(|t| t != "@Ada two"), "what came after stays behind: {texts:?}");
    assert!(texts.last().is_some_and(|t| t.starts_with("Forked from #launch")), "{texts:?}");
    assert_eq!(core.unread_for(None, forked), 0, "the fork opens read");

    // The agents start afresh there, with the history so far.
    send(&mut core, forked, "@Ada three");
    settle(&mut core);
    let said = replies(&core, forked, ada);
    let first = said.last().unwrap_or_else(|| panic!("no answer"));
    assert!(first.contains("@Ada one") && first.ends_with("@Ada three"), "{first}");
    assert!(!first.contains("@Ada two"));
    // The original is as it was.
    assert!(core.messages(launch).iter().all(|m| m.body.text() != Some("@Ada three")));
    assert_eq!(
        fork(&mut core, launch, at),
        core.channels().iter().find(|c| c.name() == "launch-fork-2").map(|c| c.id).unwrap()
    );
}

#[test]
fn a_fork_leaves_what_waits_for_an_answer_behind() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, r#"mcp ask_person {"question": "Squash or keep?", "options": ["Squash", "Keep"]}"#);
    settle(&mut core);
    let question = core.messages(channel).iter().rev().find(|m| matches!(m.body, MessageBody::Question { .. }));
    let Some(question) = question.map(|m| m.id) else { panic!("no question: {:?}", core.messages(channel)) };
    let forked = fork(&mut core, channel, question);
    let kept = core.messages(forked).iter().any(|m| matches!(m.body, MessageBody::Question { .. }));
    assert!(!kept, "the question isn't answerable in the fork");
    let noted = core
        .messages(forked)
        .iter()
        .any(|m| matches!(&m.body, MessageBody::Notice { text } if text.starts_with("Asked: Squash or keep?")));
    assert!(noted);
    let wrong =
        core.execute(Command::ForkChannel { channel, message: rtveli_core::model::MessageId(9_999), name: None });
    assert!(matches!(wrong, Err(CoreError::NoSuchMessage)), "{wrong:?}");
}

// Plan first, then act

fn planner(core: &mut Core, dir: &Path) -> (AgentId, ChannelId) {
    let ada = create(core, AgentSpec { plan_first: true, ..spec("Ada", dir, "") });
    let channel = dm(core, ada);
    (ada, channel)
}

fn plan_card(core: &Core, channel: ChannelId) -> Option<(rtveli_core::model::MessageId, MessageBody)> {
    core.messages(channel)
        .iter()
        .rev()
        .find(|m| matches!(m.body, MessageBody::Plan { .. }))
        .map(|m| (m.id, m.body.clone()))
}

fn plan_state(core: &Core, channel: ChannelId) -> Option<rtveli_core::model::PlanState> {
    match plan_card(core, channel) {
        Some((_, MessageBody::Plan { state, .. })) => Some(state),
        _ => None,
    }
}

const PROPOSE: &str = r#"mcp propose_plan {"summary": "Fix the booking check", "steps": ["Read booking.rs", "Change < to <=", "Run the tests"]}"#;

#[test]
fn a_plan_first_agent_proposes_waits_and_carries_it_out_once_approved() {
    use rtveli_core::model::{PlanState, StepStatus};
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let (ada, channel) = planner(&mut core, dir.path());
    send(&mut core, channel, &format!("fix it\n{PROPOSE}"));
    settle(&mut core);
    let planning = replies(&core, channel, ada).join("\n");
    assert!(planning.contains("Plan first.") && planning.contains("(plan mode)"), "{planning}");
    let Some((card, MessageBody::Plan { text, steps, state, .. })) = plan_card(&core, channel) else {
        panic!("no plan: {:?}", core.messages(channel))
    };
    assert_eq!((text.as_str(), steps.len(), state), ("Fix the booking check", 3, PlanState::Proposed));
    assert!(core.needs().iter().any(|n| matches!(n, rtveli_core::Need::Plan { message, .. } if *message == card)));

    // While it waits, nothing else starts for Ada here.
    send(&mut core, channel, "and then the docs");
    settle(&mut core);
    assert_eq!(core.queued(ada, channel), 1, "held behind the plan");

    core.execute(Command::AnswerPlan { channel, message: card, answer: rtveli_core::PlanAnswer::Approve }).unwrap();
    settle(&mut core);
    let said = replies(&core, channel, ada);
    let carried = said.iter().find(|r| r.contains("approved your plan")).unwrap_or_else(|| panic!("{said:?}"));
    assert!(carried.contains("1. Read booking.rs") && !carried.contains("(plan mode)"), "{carried}");
    let first = core.messages(channel).iter().find(|m| m.id == card).map(|m| m.body.clone());
    let Some(MessageBody::Plan { state, steps, by, .. }) = first else { panic!("gone") };
    assert_eq!((state, by.as_deref()), (PlanState::Done, Some("The user")));
    assert!(steps.iter().all(|s| s.status == StepStatus::Done));
    // The held message ran after, and Ada planned it first in turn.
    assert!(said.iter().any(|r| r.contains("and then the docs")), "{said:?}");
    assert_eq!(plan_state(&core, channel), Some(PlanState::Proposed));
    let again = core.execute(Command::AnswerPlan { channel, message: card, answer: rtveli_core::PlanAnswer::Approve });
    assert!(matches!(again, Err(CoreError::NoSuchPlan)), "{again:?}");
}

#[test]
fn a_plan_can_be_changed_or_discarded() {
    use rtveli_core::model::PlanState;
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let (ada, channel) = planner(&mut core, dir.path());
    send(&mut core, channel, &format!("fix it\n{PROPOSE}"));
    settle(&mut core);
    let (first, _) = plan_card(&core, channel).unwrap_or_else(|| panic!("no plan"));
    let empty = core.execute(Command::AnswerPlan {
        channel,
        message: first,
        answer: rtveli_core::PlanAnswer::Edit { note: " ".into() },
    });
    assert!(matches!(empty, Err(CoreError::ChangesWithoutNote)));
    let note = format!("Test first.\n{PROPOSE}");
    core.execute(Command::AnswerPlan { channel, message: first, answer: rtveli_core::PlanAnswer::Edit { note } })
        .unwrap();
    settle(&mut core);
    let replanned = replies(&core, channel, ada).join("\n");
    assert!(replanned.contains("wants changes to your plan: Test first.") && replanned.contains("Plan first."));
    let (second, _) = plan_card(&core, channel).unwrap_or_else(|| panic!("no new plan"));
    assert_ne!(second, first, "a new plan");
    let first_state = core.messages(channel).iter().find(|m| m.id == first).map(|m| m.body.clone());
    assert!(matches!(first_state, Some(MessageBody::Plan { state: PlanState::Revised, .. })));

    send(&mut core, channel, "something else");
    core.execute(Command::AnswerPlan { channel, message: second, answer: rtveli_core::PlanAnswer::Discard }).unwrap();
    settle(&mut core);
    assert_eq!(plan_state(&core, channel), Some(PlanState::Proposed), "the next message planned in its turn");
    let told = replies(&core, channel, ada).join("\n");
    assert!(told.contains("discarded your plan"), "{told}");
}

#[test]
fn a_planning_turn_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let (_, channel) = planner(&mut core, dir.path());
    // It asks to do something: Rtveli says no for it, and its reply becomes the plan.
    send(&mut core, channel, "permission to deploy");
    settle(&mut core);
    let notes: Vec<String> = core
        .messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect();
    assert!(notes.iter().any(|n| n.contains("while planning. Rtveli said no")), "{notes:?}");
    assert!(core.permissions(channel).is_empty(), "nobody is asked");
    assert!(matches!(plan_card(&core, channel), Some((_, MessageBody::Plan { .. }))), "its reply is the plan");

    // It edits a file: the turn stops, and there's no plan to approve.
    let (_, channel) = {
        let linus = create(&mut core, AgentSpec { plan_first: true, ..spec("Linus", dir.path(), "") });
        (linus, dm(&core, linus))
    };
    send(&mut core, channel, "edit the notes");
    settle(&mut core);
    let stopped = core.messages(channel).iter().any(
        |m| matches!(&m.body, MessageBody::Notice { text } if text.contains("started changing files while planning")),
    );
    assert!(stopped, "{:?}", core.messages(channel));
    assert!(plan_card(&core, channel).is_none());
}

#[test]
fn a_waiting_plan_still_holds_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    let (ada, channel) = {
        let mut core = open(&path);
        core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
        let (ada, channel) = planner(&mut core, dir.path());
        send(&mut core, channel, &format!("fix it\n{PROPOSE}"));
        settle(&mut core);
        assert!(plan_card(&core, channel).is_some());
        (ada, channel)
    };
    let mut core = open(&path);
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    send(&mut core, channel, "something else");
    settle(&mut core);
    assert_eq!(core.queued(ada, channel), 1, "held behind the plan still waiting");
}

#[test]
fn messages_can_ask_for_a_plan_first_and_everyone_else_acts_as_before() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "just do it");
    settle(&mut core);
    assert!(plan_card(&core, channel).is_none());
    core.execute(Command::Send {
        channel,
        text: format!("plan this one\n{PROPOSE}"),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: true,
        thread: None,
    })
    .unwrap();
    settle(&mut core);
    assert!(plan_card(&core, channel).is_some(), "a plan for that message alone");
}

// Steering and side questions

fn steer(core: &mut Core, channel: ChannelId, text: &str) -> Result<Outcome, CoreError> {
    core.execute(Command::Steer { channel, text: text.into(), attachments: Vec::new(), reply_to: None, thread: None })
}

/// The agents whose turn the person's message saying `text` went into.
fn steered(core: &Core, channel: ChannelId, text: &str) -> Vec<AgentId> {
    core.messages(channel)
        .iter()
        .find_map(|m| match &m.body {
            MessageBody::User { text: t, steered, .. } if t == text => Some(steered.clone()),
            _ => None,
        })
        .unwrap_or_default()
}
fn stopped_noted(core: &Core, channel: ChannelId) -> bool {
    core.messages(channel).iter().any(|m| matches!(&m.body, MessageBody::Notice { text } if text == "Stopped."))
}

#[test]
fn steering_a_turn_that_cant_take_it_stops_it_and_the_agent_carries_on_with_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());

    assert_eq!(steer(&mut core, channel, "Use the blue one.").unwrap(), Outcome::Sent { to: vec![ada] });
    assert_eq!(core.queued(ada, channel), 0, "it doesn't wait its turn");
    settle(&mut core);

    // What the stopped turn said stays; one more turn, in the same session, carries on with it.
    assert_eq!(
        replies(&core, channel, ada),
        [
            "You said: permission please".to_string(),
            "You said: Rtveli stopped your turn so the user could add this to the task you were working on:\n\
             Use the blue one.\n\nCarry on with that same task from where you stopped, taking this into account. \
             Check what is already done before doing it again."
                .to_string(),
        ]
    );
    assert_eq!(steered(&core, channel, "Use the blue one."), [ada]);
    assert!(!stopped_noted(&core, channel), "carrying on isn't stopping");
    assert_eq!(core.status(ada, channel), Status::Ready);
}

#[test]
fn steering_a_turn_that_takes_it_goes_into_the_turn_as_it_runs() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, AgentSpec { provider: fake(&["--steerable"]), ..spec("Ada", dir.path(), "") });
    let channel = dm(&core, ada);
    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());

    steer(&mut core, channel, "Use the blue one.").unwrap();
    let allow = core.permissions(channel)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    settle(&mut core);

    // The same turn went on with it: what it says after the steering shows after it.
    let said = replies(&core, channel, ada);
    assert_eq!(said.len(), 2, "{said:?}");
    assert_eq!(said[0], "You said: permission please");
    assert_eq!(
        said[1],
        " Ran it. Steered: The user adds this while you work. Take it into account and carry on with your task:\n\
         Use the blue one."
    );
    assert_eq!(steered(&core, channel, "Use the blue one."), [ada]);
    assert!(!stopped_noted(&core, channel));
    // Its next turn is told only what it's for: not the words it already had.
    send(&mut core, channel, "next");
    settle(&mut core);
    assert_eq!(replies(&core, channel, ada).last().map(String::as_str), Some("You said: next"));
}

#[test]
fn steering_an_agent_that_isnt_working_is_an_ordinary_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    assert_eq!(steer(&mut core, channel, "Use the blue one.").unwrap(), Outcome::Sent { to: vec![ada] });
    settle(&mut core);
    assert_eq!(replies(&core, channel, ada), ["You said: Use the blue one."]);
    assert!(steered(&core, channel, "Use the blue one.").is_empty(), "nothing was running to steer");
}

#[test]
fn a_waiting_message_can_be_steered_into_the_running_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    send(&mut core, channel, "Use the blue one.");
    let blue = item(&core, ada, channel, "Use the blue one.");

    core.execute(Command::SteerQueued { channel, item: blue, thread: None }).unwrap();
    assert!(waiting(&core, ada, channel).is_empty(), "out of the queue, into the turn");
    settle(&mut core);
    assert_eq!(steered(&core, channel, "Use the blue one."), [ada]);
    let said = replies(&core, channel, ada);
    assert_eq!(said.len(), 2, "one turn carried on, and the message didn't run again: {said:?}");
    assert!(said[1].starts_with("You said: Rtveli stopped your turn") && said[1].contains("Use the blue one."));
    let again = core.execute(Command::SteerQueued { channel, item: blue, thread: None });
    assert!(matches!(again, Err(CoreError::NotWaiting)), "{again:?}");
}

#[test]
fn a_workflows_step_cant_be_steered() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada]);
    let check = create_workflow(
        &mut core,
        WorkflowSpec {
            name: "Check".into(),
            channel: launch,
            trigger: None,
            steps: vec![Step::ask(ada, "Look, with permission please.")],
            enabled: true,
            start_at: None,
        },
    );
    core.execute(Command::RunWorkflow { workflow: check, from_step: None }).unwrap();
    wait_until(&mut core, |c| !c.permissions(launch).is_empty());
    let before = core.messages(launch).len();

    let refused = steer(&mut core, launch, "Faster, please.").unwrap_err();
    assert_eq!(
        refused.to_string(),
        "Ada is doing a workflow's step, which can't be steered. Wait for it to finish, or stop the run."
    );
    assert_eq!(core.messages(launch).len(), before, "nothing was posted");
    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn a_side_question_is_answered_to_the_asker_alone_and_stays_out_of_the_chat() {
    use rtveli_core::SideState;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    send(&mut core, channel, "hello");
    settle(&mut core);
    let spent_before = core.usage_report(UsageRange::default()).unwrap().total.tokens.input;
    // Busy with its real turn: the side question doesn't wait for it.
    send(&mut core, channel, "permission please");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    let before = core.messages(channel).len();

    let ask = |text: &str| Command::AskSideQuestion { channel, agent: ada, text: text.into(), thread: None };
    core.execute(ask("answer Forty-two.")).unwrap();
    let again = core.execute(ask("And now?")).unwrap_err();
    assert_eq!(again.to_string(), "You're already asking Ada something on the side. Wait for the answer, or stop it.");
    wait_until(&mut core, |c| c.side_questions_for(None).iter().any(|q| q.state != SideState::Asking));

    let asked = core.side_questions_for(None);
    assert_eq!(asked.len(), 1);
    assert_eq!((asked[0].state, asked[0].answer.as_str(), asked[0].agent), (SideState::Answered, "Forty-two.", ada));
    assert_eq!(core.snapshot().side_questions, asked, "the person who asked sees it");
    let someone_else = core.snapshot_for(Some(rtveli_core::model::PersonId(99)));
    assert!(someone_else.side_questions.is_empty(), "nobody else does");
    assert_eq!(core.messages(channel).len(), before, "nothing new in the chat");
    assert_eq!(
        core.usage_report(UsageRange::default()).unwrap().total.tokens.input,
        spent_before + 1200,
        "what it spent counts"
    );

    // The agent's own session never heard it: its turns say only what they were asked.
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: None, thread: None }).unwrap();
    send(&mut core, channel, "again");
    settle(&mut core);
    let said = replies(&core, channel, ada);
    assert!(said.iter().all(|r| !r.contains("Forty-two") && !r.contains("side question")), "{said:?}");
    assert_eq!(said.last().map(String::as_str), Some("You said: again"));

    core.execute(Command::DismissSideQuestion { agent: ada }).unwrap();
    assert!(core.side_questions_for(None).is_empty());
}

#[test]
fn stopping_a_side_question_keeps_what_it_answered_and_dismissing_puts_it_away() {
    use rtveli_core::SideState;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let asked = |c: &Core| c.side_questions_for(None).into_iter().next().unwrap_or_else(|| panic!("none asked"));
    core.execute(Command::AskSideQuestion { channel, agent: ada, text: "What now? [hold]".into(), thread: None })
        .unwrap();
    wait_until(&mut core, |c| asked(c).answer.ends_with("What now? [hold]"));

    core.execute(Command::StopSideQuestion { agent: ada }).unwrap();
    let stopped = asked(&core);
    assert_eq!(stopped.state, SideState::Stopped);
    assert!(stopped.answer.starts_with("You said: ") && stopped.answer.ends_with("What now? [hold]"), "{stopped:?}");
    assert_eq!(core.snapshot().side_questions, std::slice::from_ref(&stopped), "clients get it as it stopped");
    // Stopping one that isn't running leaves it as it is.
    core.execute(Command::StopSideQuestion { agent: ada }).unwrap();
    assert_eq!(asked(&core), stopped);

    core.execute(Command::DismissSideQuestion { agent: ada }).unwrap();
    assert!(core.side_questions_for(None).is_empty());
    assert!(core.messages(channel).is_empty(), "none of it was in the chat");
}

/// Ada with a session that exists only through `apply_event`, ready: her turns start when work
/// comes and end when the test says, and her steers are answered when it says.
fn previewed(core: &mut Core, dir: &Path) -> (AgentId, ChannelId) {
    let ada = create(core, spec("Ada", dir, ""));
    let channel = dm(core, ada);
    core.apply_event(ada, channel, rtveli_agents::SessionEvent::Ready { session_id: "p".into(), resumed: false })
        .unwrap();
    (ada, channel)
}

fn stopped_notes(core: &Core, channel: ChannelId) -> usize {
    core.messages(channel)
        .iter()
        .filter(|m| matches!(&m.body, MessageBody::Notice { text } if text == "Stopped."))
        .count()
}

#[test]
fn a_message_names_only_the_agents_whose_turn_took_it_and_isnt_news_to_them_later() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, AgentSpec { provider: fake(&["--steerable"]), ..spec("Ada", dir.path(), "") });
    let bea = create(&mut core, spec("Bea", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, bea]);
    send(&mut core, launch, "@Ada permission please");
    wait_until(&mut core, |c| !c.permissions(launch).is_empty());

    // Ada is working and takes it into her turn; Bea isn't, and gets it as a message.
    let to = steer(&mut core, launch, "@all Use the blue one.").unwrap();
    assert_eq!(to, Outcome::Sent { to: vec![ada, bea] });
    let allow = core.permissions(launch)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel: launch, agent: ada, option_id: allow, thread: None }).unwrap();
    // The fake agent asks again whenever "permission" is in what it reads: let it from now on.
    core.execute(Command::AddPermissionRule { agent: None, pattern: "Run `ls`".into(), allow: true }).unwrap();
    settle(&mut core);
    assert_eq!(steered(&core, launch, "@all Use the blue one."), [ada]);

    // Her next turn hears what's new, but not the words she already had.
    send(&mut core, launch, "@Ada next");
    settle(&mut core);
    let asked = core.messages(launch).iter().rposition(|m| m.body.text() == Some("@Ada next")).unwrap();
    let last: String = core.messages(launch)[asked..]
        .iter()
        .filter(|m| m.author.agent() == Some(ada))
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.as_str()) } else { None })
        .collect();
    assert!(last.contains("New in #launch since your last turn:") && last.contains("Bea: You said:"), "{last}");
    assert!(!last.contains("User: @all Use the blue one."), "{last}");
}

#[test]
fn steering_cant_plan_first_or_pick_a_model() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, channel) = previewed(&mut core, dir.path());
    send(&mut core, channel, "one");
    core.execute(Command::Send {
        channel,
        text: "Plan the refunds".into(),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: true,
        thread: None,
    })
    .unwrap();
    let waiting = core.waiting(ada, channel);
    assert!(waiting[0].plan, "clients see it plans first");
    let refused = core.execute(Command::SteerQueued { channel, item: waiting[0].id, thread: None }).unwrap_err();
    assert_eq!(refused.to_string(), "Steering joins the work under way, so it can't plan first or use another model.");

    // An agent that plans everything first takes steering as an ordinary message, which plans.
    let spec = AgentSpec { plan_first: true, ..core.agent(ada).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: ada, spec }).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(steer(&mut core, channel, "Use the blue one.").unwrap(), Outcome::Sent { to: vec![ada] });
    let waiting = core.waiting(ada, channel);
    assert!(waiting.iter().any(|w| w.preview == "Use the blue one." && w.plan), "{waiting:?}");
    assert!(steered(&core, channel, "Use the blue one.").is_empty());
}

#[test]
fn a_stopped_turn_that_wont_carry_on_says_it_stopped() {
    use rtveli_agents::SessionEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, channel) = previewed(&mut core, dir.path());
    send(&mut core, channel, "one");
    steer(&mut core, channel, "Use the blue one.").unwrap();
    steer(&mut core, channel, "And the green one.").unwrap();
    // The first can't go in: the turn stops for it, while the second is still unanswered.
    core.apply_event(ada, channel, SessionEvent::Steered { id: 0, injected: false }).unwrap();
    core.apply_event(ada, channel, SessionEvent::TurnEnded { stop_reason: "cancelled".into() }).unwrap();
    assert_eq!(stopped_notes(&core, channel), 0, "it may yet carry on");
    assert_eq!(core.status(ada, channel), Status::Working);

    core.execute(Command::Cancel { channel }).unwrap();
    assert_eq!(stopped_notes(&core, channel), 1);
    assert!(steered(&core, channel, "Use the blue one.").is_empty(), "it never reached Ada");
    assert_eq!(core.status(ada, channel), Status::Ready);
}

#[test]
fn a_program_gone_while_its_turn_waits_on_a_steer_ends_the_turn_and_keeps_the_words() {
    use rtveli_agents::SessionEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, channel) = previewed(&mut core, dir.path());
    send(&mut core, channel, "one");
    steer(&mut core, channel, "Use the blue one.").unwrap();
    let tokens = rtveli_core::model::Tokens { input: 500, output: 50, cached: 0 };
    core.apply_event(ada, channel, SessionEvent::Tokens(tokens)).unwrap();
    core.apply_event(ada, channel, SessionEvent::TurnEnded { stop_reason: "end_turn".into() }).unwrap();
    core.apply_event(ada, channel, SessionEvent::Exited(Some(1))).unwrap();
    // The ended turn's spending is kept, and the words wait for the program started again.
    settle(&mut core);
    assert_eq!(core.usage_report(UsageRange::default()).unwrap().total.tokens.input, 500 + 1200);
    let last = replies(&core, channel, ada).pop().unwrap_or_default();
    assert!(last.ends_with("Use the blue one."), "{last}");
}

#[test]
fn run_now_goes_ahead_of_steering_and_sends_again_only_what_was_refused() {
    use rtveli_agents::SessionEvent;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, channel) = previewed(&mut core, dir.path());
    send(&mut core, channel, "one");
    steer(&mut core, channel, "Use the blue one.").unwrap();
    steer(&mut core, channel, "And the green one.").unwrap();
    send(&mut core, channel, "two");
    // Blue was refused, so the turn stops for it; green is still unanswered when the turn ends.
    core.apply_event(ada, channel, SessionEvent::Steered { id: 0, injected: false }).unwrap();
    core.apply_event(ada, channel, SessionEvent::TurnEnded { stop_reason: "cancelled".into() }).unwrap();

    let two = item(&core, ada, channel, "two");
    core.execute(Command::RunQueuedNow { channel, item: two, thread: None }).unwrap();
    // Two runs; blue waits after it. Green may have gone in already, so it isn't sent again.
    assert_eq!(waiting(&core, ada, channel), ["Use the blue one."]);
    assert_eq!(core.status(ada, channel), Status::Working);
    // Green's answer comes too late to matter.
    core.apply_event(ada, channel, SessionEvent::Steered { id: 1, injected: true }).unwrap();
    assert_eq!(waiting(&core, ada, channel), ["Use the blue one."]);
    assert!(steered(&core, channel, "Use the blue one.").is_empty());
}

#[test]
fn side_questions_follow_budgets_stop_all_and_who_is_still_here() {
    use rtveli_core::SideState;
    use rtveli_core::model::{Author, Budget, Limit, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let bea = create(&mut core, spec("Bea", dir.path(), ""));
    let launch = group(&mut core, "launch", &[ada, bea]);
    let ask = |agent, text: &str| Command::AskSideQuestion { channel: launch, agent, text: text.into(), thread: None };

    // Held by a budget: no side questions either.
    core.execute(Command::SetBudget { budget: Budget { agent: Some(ada), limit: Limit::Tokens(1_500) } }).unwrap();
    send(&mut core, launch, "@Ada one");
    settle(&mut core);
    assert_eq!(
        core.execute(ask(ada, "answer Hi.")).unwrap_err().to_string(),
        "Ada reached its daily budget: 1.5k tokens of 1.5k tokens. Raise the budget in Usage, on the rail, to \
         ask it something on the side."
    );
    core.execute(Command::RemoveBudget { agent: Some(ada) }).unwrap();

    // Paused, it may still be asked; Stop all stops it, and it stays to read.
    core.execute(Command::PauseAgent { agent: ada, paused: true }).unwrap();
    core.execute(ask(ada, "What now? [hold]")).unwrap();
    assert!(core.any_busy());
    core.execute(Command::StopAll).unwrap();
    assert_eq!(core.side_questions_for(None)[0].state, SideState::Stopped);
    assert!(!core.any_busy());

    // An agent who leaves the channel, or is deleted, takes them away; so does a person removed.
    core.execute(ask(bea, "What now? [hold]")).unwrap();
    let only_ada = ChannelSpec { name: "launch".into(), topic: "Ship v2".into(), members: vec![ada], lead: None };
    core.execute(Command::UpdateChannel { channel: launch, spec: only_ada }).unwrap();
    assert!(core.side_questions_for(None).iter().all(|q| q.agent != bea));
    core.execute(Command::DeleteAgent { agent: ada }).unwrap();
    assert!(core.side_questions_for(None).is_empty());

    let cid = create(&mut core, spec("Cid", dir.path(), ""));
    let (kim, _) = core.invite("Kim", Role::Member).unwrap();
    let cid_dm = dm(&core, cid);
    core.execute_as(
        Author::Person(kim.as_ref()),
        Command::AskSideQuestion { channel: cid_dm, agent: cid, text: "What now? [hold]".into(), thread: None },
    )
    .unwrap();
    assert_eq!(core.side_questions_for(Some(kim.id)).len(), 1);
    core.remove_person(kim.id).unwrap();
    assert!(core.side_questions_for(Some(kim.id)).is_empty());
}

#[test]
fn someone_elses_side_question_doesnt_make_your_workspace_busy() {
    use rtveli_core::model::{Author, Role};
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (owner, _) = core.invite("Mirian", Role::Owner).unwrap();
    let (member, _) = core.invite("Kim", Role::Member).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), ""));
    let channel = dm(&core, ada);
    let ask = Command::AskSideQuestion { channel, agent: ada, text: "What now? [hold]".into(), thread: None };
    core.execute_as(Author::Person(member.as_ref()), ask).unwrap();

    assert!(core.snapshot_for(Some(member.id)).busy, "the one who asked sees it run");
    assert!(!core.snapshot_for(Some(owner.id)).busy, "nobody else does");
    assert!(core.any_busy(), "this computer still knows something runs");
    core.execute_as(Author::Person(member.as_ref()), Command::DismissSideQuestion { agent: ada }).unwrap();
    assert!(!core.any_busy());
}
