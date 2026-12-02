//! Compacting agents' contexts, end to end against the scripted fake agent: after a turn past
//! `compact_at` and by hand, natively and by starting afresh with notes, a chat API's summary,
//! a provider that compacts by itself, threads, Stop and Pause, and a provider that doesn't say
//! how big its window is.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{
    AgentId, AgentRef, AgentSpec, Author, Budget, ChannelId, Limit, Message, MessageBody, Provider, ThreadId,
    ToolStatus, UsageRange,
};
use rtveli_core::prompt::{NOTES_ASK, NOTES_PREFACE, SUMMARY_PREFACE};
use rtveli_core::{Command, CompactHow, Core, CoreError, Outcome, Status, Workspace};
use serde_json::{Value, json};

/// The fake agent, with arguments (`--compacts`: it compacts as Claude Code does).
fn fake(args: &[&str]) -> Provider {
    let mut command = format!("\"{}\"", fake_agent().display());
    for arg in args {
        command.push(' ');
        command.push_str(arg);
    }
    Provider::Custom { command }
}

fn spec(name: &str, folder: &Path, provider: Provider) -> AgentSpec {
    AgentSpec { name: name.into(), provider, folder: folder.join(name), ..AgentSpec::default() }
}

fn create(core: &mut Core, spec: AgentSpec) -> AgentId {
    match core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn dm(core: &Core, agent: AgentId) -> ChannelId {
    core.direct_channel(agent).unwrap()
}

fn ada_ref(core: &Core, agent: AgentId) -> AgentRef {
    AgentRef { id: agent, name: core.agent(agent).unwrap().name().to_string() }
}

fn send(core: &mut Core, channel: ChannelId, text: &str) {
    core.execute(Command::send(channel, text)).unwrap();
}

fn compact(core: &mut Core, channel: ChannelId, agent: AgentId) -> Result<Outcome, CoreError> {
    core.execute(Command::CompactAgent { channel, agent, thread: None })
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

/// What each message says, in order: replies as they are, notices and errors marked.
fn said(messages: &[Message]) -> Vec<String> {
    messages
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Agent { text } => Some(text.clone()),
            MessageBody::Notice { text } => Some(format!("notice: {text}")),
            MessageBody::Error { text } => Some(format!("error: {text}")),
            _ => None,
        })
        .collect()
}

fn notices(messages: &[Message]) -> Vec<String> {
    said(messages).into_iter().filter(|s| s.starts_with("notice: ") || s.starts_with("error: ")).collect()
}

#[test]
fn the_context_is_compacted_after_a_turn_past_compact_at_and_before_what_waits() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compacts"])));
    let channel = dm(&core, ada);

    send(&mut core, channel, "first [context 120000/200000]");
    settle(&mut core);
    assert!(notices(core.messages(channel)).is_empty(), "60% is under 80%");

    // The turn waits for a permission answer, so the test sees it mid-turn without racing it.
    send(&mut core, channel, "second permission [context 170000/200000]");
    send(&mut core, channel, "third");
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    assert!(!core.compacting(ada, channel), "never mid-turn");
    let allow = core.permissions(channel)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    settle(&mut core);

    let shown = said(core.messages(channel));
    let second = shown.iter().position(|s| s.starts_with("You said: second")).unwrap();
    let event = shown.iter().position(|s| s == "notice: Ada compacted its context: 170k \u{2192} 21k tokens.").unwrap();
    let third = shown.iter().position(|s| s == "You said: third").unwrap();
    assert!(second < event && event < third, "after the turn, before the work that waited: {shown:?}");
    assert!(!shown.iter().any(|s| s.contains("/compact")), "what the compaction said isn't a reply: {shown:?}");
    let compaction = core.compacted(ada, channel).unwrap();
    assert_eq!(
        (compaction.how, compaction.before, compaction.after, compaction.automatic),
        (CompactHow::Native, Some(170_000), Some(21_250), true)
    );
    assert_eq!(core.usage(ada, channel).map(|u| u.used), Some(21_250));
    let line = core
        .messages(channel)
        .iter()
        .find(|m| matches!(&m.body, MessageBody::Notice { text } if text.contains("compacted its context")))
        .unwrap();
    assert_eq!(line.author, Author::System, "Rtveli's line, so a chat's preview doesn't name Ada twice");
    let preview = core.preview_for(channel).unwrap();
    assert_eq!((preview.author, preview.text.starts_with("You said")), (Author::Agent(ada_ref(&core, ada)), true));
    let session = core.snapshot().channels.into_iter().find(|c| c.channel.id == channel).unwrap().sessions;
    assert_eq!(session[0].compacted.as_ref().map(|c| c.how), Some(CompactHow::Native), "clients see it");
}

#[test]
fn compact_now_waits_for_a_pause_and_counts_what_it_spent() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, AgentSpec { compact_at: None, ..spec("Ada", dir.path(), fake(&["--compacts"])) });
    let channel = dm(&core, ada);
    assert_eq!(
        compact(&mut core, channel, ada).unwrap_err().to_string(),
        "Ada has no conversation to compact here yet."
    );

    send(&mut core, channel, "hello [context 170000/200000]");
    settle(&mut core);
    assert!(core.compacted(ada, channel).is_none(), "compact_at: None never compacts by itself");
    let one_turn = core.usage_report(UsageRange::default()).unwrap().total.tokens.total();

    core.execute(Command::PauseAgent { agent: ada, paused: true }).unwrap();
    compact(&mut core, channel, ada).unwrap();
    assert_eq!(compact(&mut core, channel, ada).unwrap_err().to_string(), "Ada is already compacting its context.");
    // A compaction that could start would have, here: nothing was sent, and nothing will be.
    assert!(!core.any_busy(), "paused work isn't about to run");
    assert_eq!(core.status(ada, channel), Status::Ready);
    assert!(core.compacted(ada, channel).is_none() && !core.compacting(ada, channel), "paused, it waits");

    core.execute(Command::PauseAgent { agent: ada, paused: false }).unwrap();
    settle(&mut core);
    let compaction = core.compacted(ada, channel).unwrap();
    assert_eq!((compaction.how, compaction.automatic), (CompactHow::Native, false));
    assert!(
        notices(core.messages(channel))
            .contains(&"notice: Ada compacted its context: 170k \u{2192} 21k tokens.".to_string())
    );
    assert_eq!(
        core.usage_report(UsageRange::default()).unwrap().total.tokens.total(),
        2 * one_turn,
        "the compaction's spending counts"
    );
}

#[test]
fn an_agent_without_a_compaction_of_its_own_starts_afresh_from_its_notes() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let spec = AgentSpec { instructions: "You fix bugs.".into(), ..spec("Ada", dir.path(), fake(&[])) };
    let ada = create(&mut core, spec);
    let channel = dm(&core, ada);
    for n in 1..=8 {
        send(&mut core, channel, &format!("step {n}"));
        settle(&mut core);
    }
    send(&mut core, channel, "nearly full [context 170000/200000]");
    settle(&mut core);

    let messages = core.messages(channel);
    let step = messages
        .iter()
        .find_map(|m| match &m.body {
            MessageBody::Tool(call) if call.title == "Write notes on the work so far" => Some(call.clone()),
            _ => None,
        })
        .expect("the notes show as a step");
    assert_eq!(step.status, ToolStatus::Completed);
    let notes = step.output.clone().unwrap();
    assert_eq!(notes, format!("You said: {NOTES_ASK}"), "the fake agent echoes what it was asked");
    assert!(!said(messages).iter().any(|s| s.contains(NOTES_ASK)), "they aren't a reply");
    assert_eq!(
        notices(messages).last().unwrap(),
        "notice: Ada started afresh with notes (its context was 170k tokens)."
    );
    assert_eq!(core.status(ada, channel), Status::Idle, "its old session ended");
    assert_eq!(core.compacted(ada, channel).map(|c| c.how), Some(CompactHow::Notes));

    send(&mut core, channel, "carry on [context 9000/200000]");
    settle(&mut core);
    let fresh = said(core.messages(channel)).into_iter().rev().find(|s| s.starts_with("You said: ")).unwrap();
    assert!(fresh.contains("You fix bugs."), "a fresh session has its instructions: {fresh}");
    assert!(fresh.contains(&format!("{NOTES_PREFACE}\n{notes}")), "and its notes: {fresh}");
    assert!(fresh.contains("earlier messages left out") && !fresh.contains("step 2"), "and the latest messages only");
    assert!(fresh.ends_with("carry on [context 9000/200000]"));

    send(&mut core, channel, "and again");
    settle(&mut core);
    assert_eq!(said(core.messages(channel)).last().unwrap(), "You said: and again", "the notes are said once");
}

#[test]
fn a_provider_that_compacts_by_itself_is_said_and_not_compacted_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compacts"])));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [context 100000/200000]");
    settle(&mut core);
    // Past 80% at the end of the turn, but only because the fake says so after compacting.
    send(&mut core, channel, "two [autocompact] [context 190000/200000]");
    settle(&mut core);

    assert_eq!(
        notices(core.messages(channel)),
        ["notice: Ada compacted its context by itself: 100k \u{2192} 13k tokens."]
    );
    let compaction = core.compacted(ada, channel).unwrap();
    assert_eq!((compaction.how, compaction.automatic), (CompactHow::Provider, false));
}

#[test]
fn a_thread_compacts_in_its_own_session_and_reports_after() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compacts"])));
    let channel = dm(&core, ada);
    let command = Command::StartThread {
        channel,
        parent: None,
        agent: None,
        text: "fix the export [context 170000/200000]".into(),
        attachments: Vec::new(),
    };
    let Ok(Outcome::ThreadStarted(thread)) = core.execute(command) else { panic!("no thread") };
    settle(&mut core);

    assert_eq!(notices(core.thread_messages(thread)), ["notice: Ada compacted its context: 170k \u{2192} 21k tokens."]);
    assert_eq!(core.thread_compacted(ada, thread).map(|c| c.how), Some(CompactHow::Native));
    assert!(core.compacted(ada, channel).is_none(), "the main chat's session is its own");
    assert!(
        core.messages(channel).iter().any(|m| matches!(m.body, MessageBody::ThreadReport { .. })),
        "the thread reports once it's settled"
    );
    let info = core.thread_info(thread, None).unwrap();
    assert!(info.sessions[0].compacted.is_some(), "clients see a thread's compaction");
}

#[test]
fn stop_during_a_compaction_leaves_the_session_as_it_was() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compact-holds"])));
    let channel = dm(&core, ada);
    send(&mut core, channel, "hello [context 50000/200000]");
    settle(&mut core);

    compact(&mut core, channel, ada).unwrap();
    wait_until(&mut core, |c| c.compacting(ada, channel));
    send(&mut core, channel, "this waits for it");
    assert_eq!(core.queued(ada, channel), 1, "a message waits for the compaction, not steered into it");
    core.execute(Command::Cancel { channel }).unwrap();
    settle(&mut core);

    assert_eq!(
        notices(core.messages(channel)).last().unwrap(),
        "notice: Ada stopped compacting its context, so its session is as it was."
    );
    assert!(core.compacted(ada, channel).is_none());
    assert_eq!(core.usage(ada, channel).map(|u| u.used), Some(50_000));
    assert!(!said(core.messages(channel)).iter().any(|s| s.contains("this waits")), "Stop drops what waited");
    assert!(!core.compacting(ada, channel));
}

#[test]
fn without_a_window_size_it_isnt_compacted_by_itself_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compacts"])));
    let never = create(&mut core, AgentSpec { compact_at: None, ..spec("Grace", dir.path(), fake(&[])) });
    let channel = dm(&core, ada);
    send(&mut core, channel, "hello");
    let other = dm(&core, never);
    send(&mut core, other, "hello");
    settle(&mut core);

    assert!(notices(core.messages(channel)).is_empty());
    let snapshot = core.snapshot();
    let state = |agent| snapshot.agents.iter().find(|a| a.agent.id == agent).unwrap().compact_off.clone();
    assert_eq!(
        state(ada).as_deref(),
        Some(
            "Ada's provider doesn't say how big its context window is, so Rtveli won't compact it by itself. \
             Compact it by hand when it gets long."
        )
    );
    assert_eq!(state(never), None, "it isn't meant to anyway");
    assert_eq!(Workspace::compact_off(&core, ada), state(ada), "the desktop reads it through Workspace");

    // By hand it still can.
    compact(&mut core, channel, ada).unwrap();
    settle(&mut core);
    assert_eq!(core.compacted(ada, channel).map(|c| c.how), Some(CompactHow::Native));
}

/// A stand-in OpenAI-compatible server: its model list gives a 100-token window, and every
/// request is answered "Noted", reporting 12 prompt tokens a message, so the context fills as
/// the conversation grows. Returns its URL and the requests' bodies.
fn chat_server() -> (String, Receiver<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (seen_tx, seen) = mpsc::channel();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { return };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let (mut request_line, mut length) = (String::new(), 0);
            reader.read_line(&mut request_line).unwrap();
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                if header.trim().is_empty() {
                    break;
                }
                if let Some(v) = header.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = v.trim().parse().unwrap();
                }
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let reply = if request_line.starts_with("POST") {
                let request: Value = serde_json::from_slice(&body).unwrap();
                let prompt = 12 * request["messages"].as_array().map_or(0, Vec::len);
                seen_tx.send(request).unwrap();
                let usage = json!({ "choices": [], "usage": { "prompt_tokens": prompt, "completion_tokens": 4 } });
                format!(
                    "data: {}\n\ndata: {usage}\n\ndata: [DONE]\n\n",
                    json!({ "choices": [{ "delta": { "content": "Noted" } }] })
                )
            } else {
                r#"{"data":[{"id":"tiny","context_length":100}]}"#.to_string()
            };
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", reply.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(reply.as_bytes()).unwrap();
        }
    });
    (url, seen)
}

#[test]
fn a_chat_api_summarises_its_earlier_messages_and_waits_to_grow_before_doing_it_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (url, seen) = chat_server();
    let provider = Provider::OpenAi { base_url: url, model: "tiny".into(), api_key_env: None };
    let ada = create(&mut core, spec("Ada", dir.path(), provider));
    let channel = dm(&core, ada);
    let summaries = |core: &Core| notices(core.messages(channel));
    // Each turn's request has two messages more: 16, 40, 64, then 88 tokens of 100.
    for n in 1..=4 {
        send(&mut core, channel, &format!("note {n}"));
        settle(&mut core);
    }
    assert_eq!(summaries(&core), ["notice: Ada summarised its earlier messages (its context was 88 tokens)."]);
    assert_eq!(core.compacted(ada, channel).map(|c| c.how), Some(CompactHow::Summary));
    assert_eq!(said(core.messages(channel)).iter().filter(|s| *s == "Noted").count(), 4, "the summary isn't a reply");
    assert_eq!(seen.try_iter().count(), 5, "four turns and the summary");

    send(&mut core, channel, "note 5");
    settle(&mut core);
    let after = seen.recv_timeout(Duration::from_secs(5)).unwrap();
    let messages = after["messages"].as_array().unwrap();
    assert_eq!(messages.len(), 7, "the opening with the summary, the last five, and the new one");
    let opening = messages[0]["content"].as_str().unwrap();
    assert!(opening.starts_with("You are Ada") && opening.ends_with(&format!("{SUMMARY_PREFACE}\nNoted")), "{opening}");
    assert!(!opening.contains("note 1"), "the first prompt's own words went into the summary: {opening}");
    // Still past 80% (88 again), but no fuller than right after compacting: not again yet.
    assert_eq!(summaries(&core).len(), 1, "{:?}", summaries(&core));

    // Grown by another tenth of the window (112), it is.
    send(&mut core, channel, "note 6");
    settle(&mut core);
    assert_eq!(summaries(&core).len(), 2, "{:?}", summaries(&core));
}

/// Answer the permission question waiting in the thread, allowing it.
fn allow_in_thread(core: &mut Core, channel: ChannelId, thread: ThreadId) {
    let (agent, option_id) = {
        let asks = core.thread_permissions(thread);
        let (agent, request) = asks.first().expect("a question waits");
        (*agent, request.options.first().map(|o| o.id.clone()))
    };
    core.execute(Command::AnswerPermission { channel, agent, option_id, thread: Some(thread) }).unwrap();
}

fn start_thread(core: &mut Core, channel: ChannelId, text: &str) -> ThreadId {
    let command =
        Command::StartThread { channel, parent: None, agent: None, text: text.into(), attachments: Vec::new() };
    match core.execute(command) {
        Ok(Outcome::ThreadStarted(thread)) => thread,
        other => panic!("start: {other:?}"),
    }
}

fn reports(core: &Core, channel: ChannelId) -> usize {
    core.messages(channel).iter().filter(|m| matches!(m.body, MessageBody::ThreadReport { .. })).count()
}

#[test]
fn compacting_a_thread_by_hand_while_it_works_settles_it_after_and_stays_by_hand() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compacts"])));
    let channel = dm(&core, ada);
    // Past 80% at its end too: Rtveli would compact by itself, but someone already asked.
    let thread = start_thread(&mut core, channel, "check the permission first [context 170000/200000]");
    wait_until(&mut core, |c| !c.thread_permissions(thread).is_empty());
    core.execute(Command::CompactAgent { channel, agent: ada, thread: Some(thread) }).unwrap();
    allow_in_thread(&mut core, channel, thread);
    settle(&mut core);

    let compaction = core.thread_compacted(ada, thread).unwrap();
    assert_eq!((compaction.how, compaction.automatic), (CompactHow::Native, false), "the wish stays theirs");
    assert_eq!(reports(&core, channel), 1, "the thread's run settles once its compaction is done");
}

#[test]
fn a_program_that_stops_mid_compaction_says_so_and_its_thread_settles() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compact-crashes"])));
    let channel = dm(&core, ada);
    let thread = start_thread(&mut core, channel, "check the permission first [context 50000/200000]");
    wait_until(&mut core, |c| !c.thread_permissions(thread).is_empty());
    core.execute(Command::CompactAgent { channel, agent: ada, thread: Some(thread) }).unwrap();
    allow_in_thread(&mut core, channel, thread);
    settle(&mut core);

    let lines = notices(core.thread_messages(thread));
    assert_eq!(lines.last().unwrap(), "error: Ada stopped while compacting its context, so it wasn't compacted.");
    assert!(!lines.iter().any(|l| l.starts_with("error: Ada stopped.")), "said once: {lines:?}");
    assert!(core.thread_compacted(ada, thread).is_none());
    assert_eq!(reports(&core, channel), 1, "its run settled, as the turn before ended");
}

#[test]
fn a_compaction_leaves_a_continue_once_to_the_work_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compacts"])));
    let channel = dm(&core, ada);
    send(&mut core, channel, "first");
    settle(&mut core);
    let budget = Budget { agent: Some(ada), limit: Limit::Tokens(1) };
    core.execute(Command::SetBudget { budget }).unwrap();
    send(&mut core, channel, "second");
    compact(&mut core, channel, ada).unwrap();
    settle(&mut core);
    assert!(!said(core.messages(channel)).contains(&"You said: second".to_string()), "the budget holds both");

    core.execute(Command::ContinueOnce { agent: ada }).unwrap();
    settle(&mut core);
    assert!(said(core.messages(channel)).contains(&"You said: second".to_string()), "the pass went to the work");
    assert!(core.compacted(ada, channel).is_none(), "the compaction still waits on the budget");
    assert!(!core.compacting(ada, channel));
}

#[test]
fn too_early_to_summarise_is_quiet_unless_asked_and_doesnt_stop_later_compactions() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (url, _seen) = chat_server();
    let provider = Provider::OpenAi { base_url: url, model: "tiny".into(), api_key_env: None };
    let ada = create(&mut core, AgentSpec { compact_at: Some(10), ..spec("Ada", dir.path(), provider) });
    let channel = dm(&core, ada);
    send(&mut core, channel, "note 1");
    settle(&mut core);
    assert!(notices(core.messages(channel)).is_empty(), "past 10% at once, but too early: no line");
    compact(&mut core, channel, ada).unwrap();
    settle(&mut core);
    assert_eq!(notices(core.messages(channel)), ["notice: Ada had nothing to compact yet."], "asked, it says so");

    for n in 2..=4 {
        send(&mut core, channel, &format!("note {n}"));
        settle(&mut core);
    }
    let lines = notices(core.messages(channel));
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[1].starts_with("notice: Ada summarised its earlier messages"), "{lines:?}");
}

#[test]
fn a_native_compaction_that_shortens_nothing_fails_and_notes_are_used_once_the_context_grows() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compact-noop"])));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one [context 170000/200000]");
    settle(&mut core);
    assert_eq!(
        notices(core.messages(channel)),
        ["error: Ada couldn't compact its context: it didn't shorten it. Its session is as it was."]
    );
    send(&mut core, channel, "two [context 175000/200000]");
    settle(&mut core);
    assert_eq!(notices(core.messages(channel)).len(), 1, "not tried again before it grows by a tenth of the window");

    send(&mut core, channel, "three [context 192000/200000]");
    settle(&mut core);
    assert_eq!(
        notices(core.messages(channel)).last().unwrap(),
        "notice: Ada started afresh with notes (its context was 192k tokens)."
    );
}

#[test]
fn a_plan_limit_while_compacting_is_handled_there_and_not_by_the_next_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&["--compact-limited"])));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one");
    settle(&mut core);
    compact(&mut core, channel, ada).unwrap();
    settle(&mut core);
    let limited = |core: &Core| notices(core.messages(channel)).iter().filter(|s| s.contains("hit its limit")).count();
    let lines = notices(core.messages(channel));
    assert!(
        lines.contains(
            &"error: Ada couldn't compact its context: its plan hit its limit. Its session is as it was.".into()
        ),
        "{lines:?}"
    );
    let after_compaction = limited(&core);

    send(&mut core, channel, "next");
    settle(&mut core);
    assert_eq!(said(core.messages(channel)).last().unwrap(), "You said: next");
    assert_eq!(limited(&core), after_compaction, "the next turn doesn't hit it again on the old news");
}

#[test]
fn notes_are_kept_until_the_fresh_session_gets_through_a_turn() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rtveli.db");
    let mut core = Core::open(&path, Arc::new(|| {})).unwrap();
    let ada = create(&mut core, spec("Ada", dir.path(), fake(&[])));
    let channel = dm(&core, ada);
    send(&mut core, channel, "one");
    settle(&mut core);
    compact(&mut core, channel, ada).unwrap();
    settle(&mut core);
    // The notes as a first prompt has them (a replayed reply quoting them is indented).
    let has_notes = |text: &str| text.contains(&format!("\n\n{NOTES_PREFACE}\n"));

    // Its first turn afresh falls over before it ends; started again, it has the notes still.
    send(&mut core, channel, "go on [crash:1]");
    settle(&mut core);
    let shown = said(core.messages(channel));
    assert!(shown.iter().any(|s| s.starts_with("error: Ada stopped")), "{shown:?}");
    assert!(has_notes(shown.last().unwrap()), "{shown:?}");
    drop(core);

    // That turn ended: a session afresh after a restart doesn't hear them again.
    let mut core = Core::open(&path, Arc::new(|| {})).unwrap();
    send(&mut core, channel, "and again");
    settle(&mut core);
    let last = said(core.messages(channel)).last().unwrap().clone();
    assert!(last.contains("You are Ada") && !has_notes(&last), "{last}");
}
