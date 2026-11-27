//! Threads end to end against the scripted fake agent: a side conversation with one agent, in a
//! session of its own beside the main chat, with its own queue, Stop, steering and side
//! questions; `start_threads` and the limit on how many run at once; reports and the combining
//! turn; branches of their own for isolated agents.
//!
//! Turns that must stay running carry `[hold]`, which the fake agent runs until stopped. Where a
//! person's message would replay it into another session's prompt, briefs spell its `[` as
//! JSON's `\u005b` inside the tool's arguments, so only the thread that gets the brief sees `[hold]`.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{fake_agent, rtveli_mcp};
use rtveli_core::model::{
    AgentId, AgentSpec, ChannelId, ChannelSpec, MessageBody, MessageId, Provider, ThreadId, ThreadOutcome, ThreadState,
};
use rtveli_core::{Command, Core, CoreError, Need, Outcome, SideState, Status};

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

fn agent(core: &mut Core, name: &str, folder: &Path) -> AgentId {
    create(
        core,
        AgentSpec { name: name.into(), provider: fake(&[]), folder: folder.join(name), ..AgentSpec::default() },
    )
}

/// An agent on a branch of its own in `repo`, working on `at_once` threads at the same time.
fn isolated(core: &mut Core, name: &str, repo: &Path, at_once: u8) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        provider: fake(&[]),
        folder: repo.to_path_buf(),
        isolated: true,
        threads_at_once: at_once,
        ..AgentSpec::default()
    };
    create(core, spec)
}

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Process::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository with one commit: `app.txt`.
fn repo(dir: &Path) -> PathBuf {
    let root = dir.join("app");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    git(&root, &["config", "user.email", "test@example.com"]);
    git(&root, &["config", "user.name", "Test"]);
    git(&root, &["config", "commit.gpgsign", "false"]);
    std::fs::write(root.join("app.txt"), "one\n").unwrap();
    git(&root, &["add", "."]);
    git(&root, &["commit", "-q", "-m", "first"]);
    root
}

fn dm(core: &Core, agent: AgentId) -> ChannelId {
    core.direct_channel(agent).unwrap()
}

fn send(core: &mut Core, channel: ChannelId, text: &str) {
    core.execute(Command::send(channel, text)).unwrap();
}

fn send_in(core: &mut Core, channel: ChannelId, thread: ThreadId, text: &str) -> Result<Outcome, CoreError> {
    core.execute(Command::Send {
        channel,
        text: text.into(),
        attachments: Vec::new(),
        reply_to: None,
        model: None,
        plan: false,
        thread: Some(thread),
    })
}

fn start(core: &mut Core, channel: ChannelId, parent: Option<MessageId>, text: &str) -> ThreadId {
    let command = Command::StartThread { channel, parent, agent: None, text: text.into(), attachments: Vec::new() };
    match core.execute(command) {
        Ok(Outcome::ThreadStarted(thread)) => thread,
        other => panic!("start: {other:?}"),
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

/// What agents said, in order: in the main chat, or in a thread.
fn said(messages: &[rtveli_core::model::Message]) -> Vec<String> {
    messages
        .iter()
        .filter(|m| m.author.agent().is_some())
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

/// The thread reports in the main chat: (thread, summary, how it ended).
fn reports(core: &Core, channel: ChannelId) -> Vec<(ThreadId, String, ThreadOutcome)> {
    core.messages(channel)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::ThreadReport { thread, summary, outcome, .. } => Some((*thread, summary.clone(), *outcome)),
            _ => None,
        })
        .collect()
}

fn states(core: &Core, threads: &[ThreadId]) -> Vec<ThreadState> {
    threads.iter().map(|&t| core.thread_state(t)).collect()
}

/// A direct chat with Ada that has said hello once: the message threads start from.
fn hello(core: &mut Core, ada: AgentId) -> (ChannelId, MessageId) {
    let channel = dm(core, ada);
    send(core, channel, "hi");
    settle(core);
    (channel, core.messages(channel)[0].id)
}

fn with_team_tools() -> Core {
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    core
}

/// A brief that runs until stopped, with its `[` written as JSON's `\u005b`, so only the
/// thread given it reads `[hold]`.
fn held(what: &str) -> String {
    escaped("hold", what)
}

/// A fake agent's `[marker]` and words after it, its `[` written as JSON's `\u005b`.
fn escaped(marker: &str, what: &str) -> String {
    format!("{}{marker}] {what}", "\\u005b")
}

/// The agent's turns that combined its threads, in the main chat.
fn combined(core: &Core, channel: ChannelId) -> Vec<String> {
    said(core.messages(channel)).into_iter().filter(|s| s.contains("Your threads are done")).collect()
}

/// Ada's message asking for `start_threads` with these (title, brief) pieces, written as JSON
/// by hand so a brief can spell `[hold]` as `[hold]`.
fn split(pieces: &[(&str, &str)]) -> String {
    let items: Vec<String> =
        pieces.iter().map(|(title, brief)| format!(r#"{{"title":"{title}","brief":"{brief}"}}"#)).collect();
    format!("Split it\nmcp start_threads {{\"threads\":[{}]}}", items.join(","))
}

#[test]
fn a_thread_runs_beside_the_main_chat_which_stays_free() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", dir.path());
    let (channel, hi) = hello(&mut core, ada);

    let thread = start(&mut core, channel, Some(hi), "[hold] look into the export");
    // Held, its echo stays as it ends: all of it has come once it ends with the words.
    wait_until(&mut core, |c| said(c.thread_messages(thread)).concat().ends_with("\n[hold] look into the export"));
    assert_eq!(core.thread_state(thread), ThreadState::Working);
    let t = core.thread(thread).unwrap().clone();
    assert_eq!((t.parent, t.agent, t.title.as_str()), (hi, ada, "[hold] look into the export"));
    // The person's words are in the thread, not in the main chat.
    let mine: Vec<_> = core.thread_messages(thread).iter().filter_map(|m| m.body.text()).collect();
    assert_eq!(mine[0], "[hold] look into the export");
    assert!(core.thread_messages(thread).iter().all(|m| m.thread == Some(thread)));
    assert!(core.messages(channel).iter().all(|m| m.body.text() != Some("[hold] look into the export")));

    // The main chat takes a message and answers it while the thread works.
    send(&mut core, channel, "status?");
    // The reply's text can come a poll before its turn's end: wait for both.
    wait_until(&mut core, |c| {
        said(c.messages(channel)).iter().any(|s| s == "You said: status?") && c.status(ada, channel) == Status::Ready
    });
    assert_eq!(core.thread_status(ada, thread), Status::Working);
    assert_eq!(core.status(ada, channel), Status::Ready);
    let info = core.snapshot().threads.into_iter().find(|i| i.thread.id == thread).unwrap();
    assert_eq!(
        (info.state, info.sessions[0].agent, info.sessions[0].status),
        (ThreadState::Working, ada, Status::Working)
    );

    // Its first prompt carried the chat up to where it started, then what it's for.
    let first = said(core.thread_messages(thread)).concat();
    assert!(first.contains("You're in a thread of your chat with the user, “[hold] look into the export”"), "{first}");
    assert!(first.contains("up to where this thread started:\nUser: hi"), "{first}");
    assert!(!first.contains("status?"), "it doesn't hear the main chat after it started: {first}");

    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn starting_a_thread_from_the_composer_posts_its_message_in_the_chat_for_one_agent() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", dir.path());
    let beka = agent(&mut core, "Beka", dir.path());
    let spec = ChannelSpec { name: "harvest".into(), members: vec![ada, beka], ..ChannelSpec::default() };
    let Outcome::ChannelCreated(harvest) = core.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };

    let one = |text: &str| Command::StartThread {
        channel: harvest,
        parent: None,
        agent: None,
        text: text.into(),
        attachments: Vec::new(),
    };
    assert_eq!(
        core.execute(one("@Ada @Beka both of you")).unwrap_err().to_string(),
        "A thread is with one agent. Mention just one."
    );
    assert_eq!(
        core.execute(one("nobody in particular")).unwrap_err().to_string(),
        "Mention an agent to start a thread."
    );
    assert!(core.messages(harvest).is_empty(), "nothing is posted for a thread that didn't start");

    let thread = start(&mut core, harvest, None, "@Ada sort the export\nanswer Sorted.");
    settle(&mut core);
    let t = core.thread(thread).unwrap();
    assert_eq!((t.agent, t.title.as_str()), (ada, "Sort the export"));
    // The message it started from is in the main chat, and only the thread worked on it.
    assert_eq!(core.messages(harvest)[0].id, t.parent);
    assert_eq!(core.status(ada, harvest), Status::Idle, "Ada's main chat never ran");
    assert_eq!(said(core.thread_messages(thread)), ["Sorted."]);
    assert_eq!(reports(&core, harvest), [(thread, "Sorted.".to_string(), ThreadOutcome::Done)]);

    // A follow-up runs in the thread, makes it unread and doesn't report again.
    let unread = core.thread_unread_for(None, thread);
    send_in(&mut core, harvest, thread, "answer Again.").unwrap();
    settle(&mut core);
    assert_eq!(said(core.thread_messages(thread)), ["Sorted.", "Again."]);
    assert_eq!(reports(&core, harvest).len(), 1, "a report posts once");
    assert_eq!(core.thread_unread_for(None, thread), unread + 1);
    let last = core.thread_messages(thread).last().unwrap().id;
    core.execute(Command::MarkRead { channel: harvest, message: last, thread: Some(thread) }).unwrap();
    assert_eq!(core.thread_unread_for(None, thread), 0);
}

#[test]
fn start_threads_runs_as_many_as_the_agent_may_and_the_rest_wait_their_turn() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = with_team_tools();
    let ada = isolated(&mut core, "Ada", &root, 2);
    let channel = dm(&core, ada);
    send(
        &mut core,
        channel,
        &split(&[("A", held("a").as_str()), ("B", held("b").as_str()), ("C", held("c").as_str())]),
    );
    wait_until(&mut core, |c| c.all_threads().count() == 3 && c.status(ada, channel) == Status::Ready);

    let answer = said(core.messages(channel)).concat();
    assert!(
        answer.contains(
            "Tool said: Started 3 threads: “A”, “B”, “C”. Two run now; one waits its turn (you work on 2 at once). \
             You'll get their reports here when all are done."
        ),
        "{answer}"
    );
    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
    wait_until(&mut core, |c| states(c, &threads[..2]) == [ThreadState::Working, ThreadState::Working]);
    assert_eq!(core.thread_state(threads[2]), ThreadState::Waiting);
    // They hang under Ada's message from that turn, from one batch, each on a branch of its own.
    let parent = core.messages(channel).iter().find(|m| m.author.agent() == Some(ada)).unwrap().id;
    assert!(
        core.all_threads()
            .all(|t| t.parent == parent && t.batch.is_some() && t.batch == core.thread(threads[0]).unwrap().batch)
    );
    assert_eq!(core.thread(threads[0]).unwrap().branch.as_deref(), Some("rtveli-threads/ada/a"));

    // One stops; the one waiting starts in its place.
    core.execute(Command::StopThread { thread: threads[0] }).unwrap();
    wait_until(&mut core, |c| c.thread_state(threads[2]) == ThreadState::Working);
    assert_eq!(core.thread_state(threads[0]), ThreadState::Stopped);
    assert_eq!(core.thread_state(threads[1]), ThreadState::Working);
    assert_eq!(reports(&core, channel), [(threads[0], String::new(), ThreadOutcome::Stopped)]);

    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn reports_post_once_and_the_agent_combines_its_threads_once_all_are_done() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    send(&mut core, channel, &split(&[("A", "answer Did A."), ("B", "answer Did B.")]));
    settle(&mut core);

    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
    assert_eq!(
        reports(&core, channel),
        [
            (threads[0], "Did A.".to_string(), ThreadOutcome::Done),
            (threads[1], "Did B.".to_string(), ThreadOutcome::Done)
        ]
    );
    let combined: Vec<String> =
        said(core.messages(channel)).into_iter().filter(|s| s.contains("Your threads are done")).collect();
    assert_eq!(
        combined,
        ["You said: Your threads are done. Their reports:\n- “A”: Did A.\n- “B”: Did B.\n\nCombine them for the \
          people here: what got done, what didn't, and anything that doesn't fit together."
            .to_string()],
        "one turn combines them, after the reports"
    );
    let last_report = core.messages(channel).iter().rposition(|m| matches!(m.body, MessageBody::ThreadReport { .. }));
    let combine_at = core.messages(channel).iter().rposition(|m| m.body.text().is_some_and(|t| t.contains("Combine")));
    assert!(last_report < combine_at);

    // list_threads tells the agent where each stands.
    send(&mut core, channel, "mcp list_threads {}");
    settle(&mut core);
    let listed = said(core.messages(channel)).concat();
    let (a, b) = (threads[0].0, threads[1].0);
    assert!(
        listed.contains(&format!("Threads in this chat:\n- {a} “A”: done. Did A.\n- {b} “B”: done. Did B.")),
        "{listed}"
    );
}

#[test]
fn an_agent_without_a_branch_of_its_own_runs_its_threads_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    let state = core.snapshot().agents.into_iter().find(|a| a.agent.id == ada).unwrap();
    assert_eq!((state.agent.spec.threads_at_once, state.thread_limit, state.threads_share_folder), (3, 1, true));

    send(&mut core, channel, &split(&[("A", held("a").as_str()), ("B", held("b").as_str())]));
    wait_until(&mut core, |c| c.all_threads().count() == 2 && c.status(ada, channel) == Status::Ready);
    assert!(
        said(core.messages(channel))
            .concat()
            .contains("Started 2 threads: “A”, “B”. One runs now; one waits its turn (you work on one at a time).")
    );
    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
    wait_until(&mut core, |c| c.thread_state(threads[0]) == ThreadState::Working);
    assert_eq!(core.thread_state(threads[1]), ThreadState::Waiting);

    core.execute(Command::StopThread { thread: threads[0] }).unwrap();
    wait_until(&mut core, |c| c.thread_state(threads[1]) == ThreadState::Working);
    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn an_isolated_agents_thread_works_on_a_branch_of_its_own_and_merges_into_the_agents() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 3);
    let channel = dm(&core, ada);
    let thread = start(&mut core, channel, None, "write csv.txt quoted");
    settle(&mut core);

    let branch = core.thread(thread).unwrap().branch.clone();
    assert_eq!(branch.as_deref(), Some("rtveli-threads/ada/write-csv-txt-quoted"));
    let own = core.branch(ada).unwrap().clone();
    let thread_tree = core
        .thread_messages(thread)
        .iter()
        .find_map(|m| match &m.body {
            MessageBody::Tool(call) => call.edits.first().map(|e| PathBuf::from(&e.path)),
            _ => None,
        })
        .unwrap();
    assert_eq!(std::fs::read_to_string(&thread_tree).unwrap(), "quoted\n");
    assert!(!thread_tree.starts_with(&own.worktree), "not in the agent's own worktree");
    assert!(!own.worktree.join("csv.txt").exists() && !root.join("csv.txt").exists());
    assert!(core.thread_messages(thread).iter().any(|m| matches!(m.body, MessageBody::Checkpoint { .. })));
    assert_eq!(core.thread_changes(thread).map(|c| c.files), Some(1));

    core.execute(Command::MergeThread { thread }).unwrap();
    assert_eq!(std::fs::read_to_string(own.worktree.join("csv.txt")).unwrap(), "quoted\n");
    assert!(!root.join("csv.txt").exists(), "your checkout is untouched: the agent's branch got it");
    let note = core.thread_messages(thread).last().and_then(|m| m.body.text()).unwrap().to_string();
    assert_eq!(note, "Merged “Write csv.txt quoted” into rtveli/ada.");

    // Deleting it removes its worktree; its branch stays.
    assert_eq!(thread_worktrees(&root).len(), 1);
    core.execute(Command::DeleteThread { thread }).unwrap();
    assert!(thread_worktrees(&root).is_empty());
    assert_eq!(
        git(&root, &["branch", "--list", "rtveli-threads/ada/write-csv-txt-quoted"]).trim(),
        "rtveli-threads/ada/write-csv-txt-quoted"
    );
}

#[test]
fn steering_and_side_questions_work_inside_a_thread() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let spec = AgentSpec {
        name: "Ada".into(),
        provider: fake(&["--steerable"]),
        folder: dir.path().join("Ada"),
        ..AgentSpec::default()
    };
    let ada = create(&mut core, spec);
    let (channel, hi) = hello(&mut core, ada);
    let thread = start(&mut core, channel, Some(hi), "permission please");
    wait_until(&mut core, |c| !c.thread_permissions(thread).is_empty());
    assert!(core.permissions(channel).is_empty(), "the question is the thread's");

    let steer = Command::Steer {
        channel,
        text: "Use the blue one.".into(),
        attachments: Vec::new(),
        reply_to: None,
        thread: Some(thread),
    };
    assert_eq!(core.execute(steer).unwrap(), Outcome::Sent { to: vec![ada] });
    let allow = core.thread_permissions(thread)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: Some(thread) }).unwrap();
    settle(&mut core);
    let replies = said(core.thread_messages(thread));
    assert!(replies.last().unwrap().contains("Steered: The user adds this while you work"), "{replies:?}");
    assert!(core.messages(channel).iter().all(|m| m.body.text() != Some("Use the blue one.")));

    // A side question about a thread reads the thread and where it started, not the chat since.
    let other = start(&mut core, channel, Some(hi), "look at the export");
    settle(&mut core);
    send(&mut core, channel, "later in the main chat");
    settle(&mut core);
    let ask = Command::AskSideQuestion { channel, agent: ada, text: "What happened?".into(), thread: Some(other) };
    core.execute(ask).unwrap();
    wait_until(&mut core, |c| c.side_questions_for(None).iter().any(|q| q.state != SideState::Asking));
    let asked = core.side_questions_for(None);
    // (The fake agent reads "no edits" in a side question's prompt as an edit, and is stopped.)
    assert_eq!(asked[0].thread, Some(other));
    let answer = &asked[0].answer;
    assert!(answer.contains("User: look at the export") && answer.contains("User: hi"), "{answer}");
    assert!(!answer.contains("later in the main chat"), "{answer}");
    // It's the asker's alone.
    assert!(core.snapshot_for(Some(rtveli_core::model::PersonId(99))).side_questions.is_empty());
}

#[test]
fn stopping_a_thread_stops_only_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", dir.path());
    let (channel, hi) = hello(&mut core, ada);
    let thread = start(&mut core, channel, Some(hi), "[hold] in the thread");
    wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Working);
    send(&mut core, channel, "[hold] in the main chat");
    wait_until(&mut core, |c| c.status(ada, channel) == Status::Working);

    core.execute(Command::StopThread { thread }).unwrap();
    wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Stopped);
    assert_eq!(core.status(ada, channel), Status::Working, "the main chat's turn goes on");
    assert_eq!(reports(&core, channel), [(thread, String::new(), ThreadOutcome::Stopped)]);

    core.execute(Command::Cancel { channel }).unwrap();
    settle(&mut core);
}

#[test]
fn a_thread_is_archived_restored_and_deleted_only_while_it_rests() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 3);
    let channel = dm(&core, ada);
    let thread = start(&mut core, channel, None, "[hold] busy");
    wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Working);
    let busy = "“[hold] busy” is under way. Stop it first.";
    assert_eq!(core.execute(Command::ArchiveThread { thread }).unwrap_err().to_string(), busy);
    assert_eq!(core.execute(Command::DeleteThread { thread }).unwrap_err().to_string(), busy);
    core.execute(Command::StopThread { thread }).unwrap();
    wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Stopped);

    core.execute(Command::ArchiveThread { thread }).unwrap();
    assert!(core.thread(thread).unwrap().archived);
    assert_eq!(
        send_in(&mut core, channel, thread, "more").unwrap_err().to_string(),
        "“[hold] busy” is archived. Restore it to write in it."
    );
    core.execute(Command::RestoreThread { thread }).unwrap();
    core.execute(Command::RenameThread { thread, title: "  Busy work \n".into() }).unwrap();
    assert_eq!(
        (core.thread(thread).unwrap().archived, core.thread(thread).unwrap().title.as_str()),
        (false, "Busy work")
    );

    let worktrees = thread_worktrees(&root);
    assert_eq!(worktrees.len(), 1, "its worktree: {worktrees:?}");
    core.execute(Command::DeleteThread { thread }).unwrap();
    assert!(core.thread(thread).is_none() && core.thread_messages(thread).is_empty());
    assert!(!worktrees[0].exists() && thread_worktrees(&root).is_empty(), "its worktree goes");
    assert_eq!(reports(&core, channel).len(), 1, "its report stays in the chat");
    assert_eq!(core.execute(Command::StopThread { thread }).unwrap_err().to_string(), "That thread is gone.");
}

/// The repository's thread worktrees: those under a `.threads` folder.
fn thread_worktrees(root: &Path) -> Vec<PathBuf> {
    git(root, &["worktree", "list", "--porcelain"])
        .lines()
        .filter_map(|l| l.strip_prefix("worktree "))
        .filter(|path| path.contains("/.threads/"))
        .map(PathBuf::from)
        .collect()
}

#[test]
fn what_a_thread_asks_points_into_the_thread() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let (channel, hi) = hello(&mut core, ada);
    let thread = start(&mut core, channel, Some(hi), "permission please");
    wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Asking);
    let need = core.needs().into_iter().find(|n| matches!(n, Need::Permission { .. })).unwrap();
    assert_eq!((need.channel(), need.thread()), (Some(channel), Some(thread)));
    let refuse = core.thread_permissions(thread)[0].1.options.iter().find(|o| !o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: refuse, thread: Some(thread) }).unwrap();
    settle(&mut core);
    assert!(said(core.thread_messages(thread)).concat().contains("Skipped it."));

    // A question an agent asks in the thread waits there, and its answer goes back there.
    send_in(&mut core, channel, thread, "mcp ask_person {\"question\":\"Quote every field?\"}").unwrap();
    settle(&mut core);
    let Some(Need::Question { message, thread: asked_in, .. }) =
        core.needs().into_iter().find(|n| matches!(n, Need::Question { .. }))
    else {
        panic!("no question")
    };
    assert_eq!((asked_in, core.thread_state(thread)), (Some(thread), ThreadState::Asking));
    core.execute(Command::AnswerQuestion { channel, message, answer: "answer Only those with commas.".into() })
        .unwrap();
    settle(&mut core);
    assert!(core.needs().iter().all(|n| n.thread() != Some(thread)));
    let heard = said(core.thread_messages(thread)).last().cloned().unwrap_or_default();
    assert!(heard.contains("The user answered your question (\"Quote every field?\")"), "{heard}");
}

#[test]
fn threads_and_their_messages_outlive_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let thread = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        let ada = agent(&mut core, "Ada", dir.path());
        let channel = dm(&core, ada);
        let thread = start(&mut core, channel, None, "answer Done.");
        settle(&mut core);
        thread
    };
    let core = Core::open(&db, Arc::new(|| {})).unwrap();
    assert_eq!(core.thread_state(thread), ThreadState::Done);
    assert_eq!(said(core.thread_messages(thread)), ["Done."]);
    let channel = core.thread(thread).unwrap().channel;
    assert!(core.messages(channel).iter().all(|m| m.thread.is_none()), "the main chat holds only its own");
    assert_eq!(reports(&core, channel).len(), 1);
}

#[test]
fn the_chats_stop_settles_its_threads_and_their_batch_closes_without_combining() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    send(&mut core, channel, &split(&[("A", held("a").as_str()), ("B", held("b").as_str())]));
    wait_until(&mut core, |c| c.all_threads().count() == 2 && c.status(ada, channel) == Status::Ready);
    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
    wait_until(&mut core, |c| states(c, &threads) == [ThreadState::Working, ThreadState::Waiting]);

    core.execute(Command::Cancel { channel }).unwrap();
    settle(&mut core);
    // The one that waited is stopped too, not "done", and both report; nothing combines them.
    assert_eq!(states(&core, &threads), [ThreadState::Stopped, ThreadState::Stopped]);
    let mut stopped: Vec<_> = reports(&core, channel).into_iter().map(|(t, _, o)| (t, o)).collect();
    stopped.sort_by_key(|(t, _)| *t);
    assert_eq!(stopped, [(threads[0], ThreadOutcome::Stopped), (threads[1], ThreadOutcome::Stopped)]);
    assert!(combined(&core, channel).is_empty(), "the person asked for everything to stop");
}

#[test]
fn stop_all_settles_threads_that_only_waited() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    send(&mut core, channel, &split(&[("A", held("a").as_str()), ("B", held("b").as_str())]));
    wait_until(&mut core, |c| c.all_threads().count() == 2 && c.status(ada, channel) == Status::Ready);
    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
    wait_until(&mut core, |c| c.thread_state(threads[0]) == ThreadState::Working);

    core.execute(Command::StopAll).unwrap();
    // The waiting one settles at once; the running one when its turn ends.
    assert_eq!(core.thread_state(threads[1]), ThreadState::Stopped);
    settle(&mut core);
    assert_eq!(states(&core, &threads), [ThreadState::Stopped, ThreadState::Stopped]);
    assert_eq!(reports(&core, channel).len(), 2);
    assert!(combined(&core, channel).is_empty());
}

#[test]
fn threads_cut_short_by_a_restart_settle_as_stopped_and_their_batch_still_combines() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, channel, threads) = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
        let ada = agent(&mut core, "Ada", dir.path());
        let channel = dm(&core, ada);
        send(&mut core, channel, &split(&[("A", held("a").as_str()), ("B", held("b").as_str())]));
        wait_until(&mut core, |c| c.all_threads().count() == 2 && c.status(ada, channel) == Status::Ready);
        let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
        wait_until(&mut core, |c| c.thread_state(threads[0]) == ThreadState::Working);
        (ada, channel, threads)
        // Quit, with one working and one waiting.
    };
    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    assert_eq!(states(&core, &threads), [ThreadState::Stopped, ThreadState::Stopped], "not done");
    assert_eq!(reports(&core, channel).len(), 2);
    // Their batch's combining turn waits for the first poll, which has the team tools.
    assert_eq!(core.waiting(ada, channel).len(), 1);
    settle(&mut core);
    assert_eq!(combined(&core, channel).len(), 1);
}

#[test]
fn a_combining_turn_waiting_at_a_restart_runs_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (ada, channel) = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
        let ada = agent(&mut core, "Ada", dir.path());
        let channel = dm(&core, ada);
        send(&mut core, channel, &split(&[("A", held("a").as_str()), ("B", held("b").as_str())]));
        wait_until(&mut core, |c| c.all_threads().count() == 2 && c.status(ada, channel) == Status::Ready);
        let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
        wait_until(&mut core, |c| c.thread_state(threads[0]) == ThreadState::Working);
        // Paused, its combining turn waits once both threads are stopped one by one.
        core.execute(Command::PauseAgent { agent: ada, paused: true }).unwrap();
        core.execute(Command::StopThread { thread: threads[1] }).unwrap();
        core.execute(Command::StopThread { thread: threads[0] }).unwrap();
        wait_until(&mut core, |c| c.waiting(ada, channel).iter().any(|w| w.kind == rtveli_core::WaitingKind::Threads));
        assert!(combined(&core, channel).is_empty());
        (ada, channel)
    };
    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    assert_eq!(core.waiting(ada, channel)[0].kind, rtveli_core::WaitingKind::Threads);
    settle(&mut core);
    assert_eq!(combined(&core, channel).len(), 1, "it ran once");
    drop(core);
    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    settle(&mut core);
    assert_eq!(combined(&core, channel).len(), 1, "and not again");
}

#[test]
fn a_thread_left_stopped_after_crashing_makes_room_for_the_next() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    let crash = escaped("crash", "a");
    send(&mut core, channel, &split(&[("A", crash.as_str()), ("B", held("b").as_str())]));
    wait_until(&mut core, |c| c.all_threads().count() == 2 && c.status(ada, channel) == Status::Ready);
    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();

    // A falls over, is started again, falls over again and is left stopped: B takes its place.
    wait_until(&mut core, |c| c.thread_state(threads[1]) == ThreadState::Working);
    assert_eq!(core.thread_state(threads[0]), ThreadState::Failed);
    assert_eq!(core.thread_status(ada, threads[0]), Status::Stopped);
    assert!(reports(&core, channel).contains(&(threads[0], String::new(), ThreadOutcome::Failed)));
    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn a_thread_whose_plan_is_discarded_stops_and_reports() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let spec = AgentSpec {
        name: "Ada".into(),
        provider: fake(&[]),
        folder: dir.path().join("Ada"),
        plan_first: true,
        ..AgentSpec::default()
    };
    let ada = create(&mut core, spec);
    let channel = dm(&core, ada);
    let thread = start(&mut core, channel, None, "Tidy the export\n1. Read it\n2. Tidy it");
    wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Asking);
    let card =
        core.thread_messages(thread).iter().find(|m| matches!(m.body, MessageBody::Plan { .. })).map(|m| m.id).unwrap();
    core.execute(Command::AnswerPlan { channel, message: card, answer: rtveli_core::PlanAnswer::Discard }).unwrap();
    settle(&mut core);
    assert_eq!(core.thread_state(thread), ThreadState::Stopped);
    assert_eq!(reports(&core, channel), [(thread, String::new(), ThreadOutcome::Stopped)]);
}

#[test]
fn deleting_the_thread_a_batch_waited_for_lets_the_rest_combine() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = with_team_tools();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    let ask = "mcp ask_person {\\\"question\\\":\\\"Which?\\\"}";
    send(&mut core, channel, &split(&[("A", "answer Did A."), ("B", ask)]));
    settle(&mut core);
    let threads: Vec<ThreadId> = core.all_threads().map(|t| t.id).collect();
    assert_eq!(states(&core, &threads), [ThreadState::Done, ThreadState::Asking]);
    assert!(combined(&core, channel).is_empty(), "B hasn't reported");

    core.execute(Command::DeleteThread { thread: threads[1] }).unwrap();
    settle(&mut core);
    let turns = combined(&core, channel);
    assert_eq!(turns.len(), 1);
    assert!(turns[0].contains("- “A”: Did A.") && !turns[0].contains("“B”"), "{turns:?}");
}

#[test]
fn an_isolated_agent_in_another_agents_thread_takes_turns_with_its_main_chat() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 3);
    let beka = isolated(&mut core, "Beka", &root, 3);
    let spec = ChannelSpec { name: "harvest".into(), members: vec![ada, beka], ..ChannelSpec::default() };
    let Outcome::ChannelCreated(harvest) = core.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };
    let thread = start(&mut core, harvest, None, "@Ada answer Ready.");
    settle(&mut core);

    // Beka, brought into Ada's thread, works in Beka's own worktree...
    send_in(&mut core, harvest, thread, "@Beka [hold] look").unwrap();
    wait_until(&mut core, |c| c.thread_status(beka, thread) == Status::Working);
    // ...so Beka's main chat waits for that turn rather than sharing the worktree with it.
    send(&mut core, harvest, "@Beka hello");
    assert_eq!((core.queued(beka, harvest), core.status(beka, harvest)), (1, Status::Idle));
    core.execute(Command::StopThread { thread }).unwrap();
    wait_until(&mut core, |c| said(c.messages(harvest)).iter().any(|s| s.contains("hello")));
    settle(&mut core);
}

#[test]
fn an_isolated_agent_in_a_repository_without_commits_runs_threads_one_at_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("empty");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 4);
    let state = core.snapshot().agents.into_iter().find(|a| a.agent.id == ada).unwrap();
    assert_eq!((state.thread_limit, state.threads_share_folder), (1, true));
}

#[test]
fn deleting_a_channel_removes_its_threads_worktrees() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 3);
    let spec = ChannelSpec { name: "harvest".into(), members: vec![ada], ..ChannelSpec::default() };
    let Outcome::ChannelCreated(harvest) = core.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };
    start(&mut core, harvest, None, "answer Done.");
    settle(&mut core);
    assert_eq!(thread_worktrees(&root).len(), 1);
    core.execute(Command::DeleteChannel { channel: harvest }).unwrap();
    assert!(thread_worktrees(&root).is_empty());
    assert_eq!(core.all_threads().count(), 0);
}

#[test]
fn an_isolated_agent_still_works_in_two_chats_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 3);
    let direct = dm(&core, ada);
    let spec = ChannelSpec { name: "harvest".into(), members: vec![ada], ..ChannelSpec::default() };
    let Outcome::ChannelCreated(harvest) = core.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };
    send(&mut core, direct, "[hold] one");
    send(&mut core, harvest, "[hold] two");
    wait_until(&mut core, |c| c.status(ada, direct) == Status::Working && c.status(ada, harvest) == Status::Working);
    core.execute(Command::StopAll).unwrap();
    settle(&mut core);
}

#[test]
fn a_chat_and_a_borrowed_thread_take_turns_in_the_agents_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = isolated(&mut core, "Ada", &root, 3);
    let beka = isolated(&mut core, "Beka", &root, 3);
    let spec = ChannelSpec { name: "harvest".into(), members: vec![ada, beka], ..ChannelSpec::default() };
    let Outcome::ChannelCreated(harvest) = core.execute(Command::CreateChannel { spec }).unwrap() else { panic!() };
    send(&mut core, harvest, "@Ada hi");
    settle(&mut core);
    let parent = core.messages(harvest)[0].id;
    let thread = start(&mut core, harvest, Some(parent), "look");
    settle(&mut core);

    // Beka's chat turn holds the worktree; Beka's turn in Ada's thread, then another in the chat,
    // both wait for it.
    send(&mut core, harvest, "@Beka permission please");
    wait_until(&mut core, |c| !c.permissions(harvest).is_empty());
    send_in(&mut core, harvest, thread, "@Beka\nanswer T.").unwrap();
    send(&mut core, harvest, "@Beka\nanswer S.");
    assert_eq!((core.thread_waiting(beka, thread).len(), core.queued(beka, harvest)), (1, 1));

    // When the chat's turn ends, the thread's goes first, then the chat's next.
    let allow = core.permissions(harvest)[0].1.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel: harvest, agent: beka, option_id: allow, thread: None }).unwrap();
    settle(&mut core);
    let id_of = |messages: &[rtveli_core::model::Message], text: &str| {
        messages.iter().find(|m| m.body.text() == Some(text)).map(|m| m.id).unwrap()
    };
    assert!(id_of(core.thread_messages(thread), "T.") < id_of(core.messages(harvest), "S."));
}

#[test]
fn a_thread_whose_idle_program_exited_waits_its_turn_and_starts() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    let first = start(&mut core, channel, None, "answer One.");
    settle(&mut core);
    // Its program exits between turns: not a crash.
    core.apply_thread_event(ada, first, rtveli_core::SessionEvent::Exited(Some(0))).unwrap();
    assert_eq!(core.thread_status(ada, first), Status::Stopped);
    let second = start(&mut core, channel, None, "[hold] two");
    wait_until(&mut core, |c| c.thread_state(second) == ThreadState::Working);

    send_in(&mut core, channel, first, "answer Again.").unwrap();
    assert_eq!(core.thread_state(first), ThreadState::Waiting, "waiting its turn, not failed");
    core.execute(Command::StopThread { thread: second }).unwrap();
    wait_until(&mut core, |c| said(c.thread_messages(first)).iter().any(|s| s == "Again."));
}

#[test]
fn a_combining_turn_taken_out_of_the_queue_doesnt_come_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let channel = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
        let ada = agent(&mut core, "Ada", dir.path());
        let channel = dm(&core, ada);
        send(&mut core, channel, &split(&[("A", held("a").as_str())]));
        wait_until(&mut core, |c| c.all_threads().count() == 1 && c.status(ada, channel) == Status::Ready);
        let thread = core.all_threads().next().unwrap().id;
        wait_until(&mut core, |c| c.thread_state(thread) == ThreadState::Working);
        core.execute(Command::PauseAgent { agent: ada, paused: true }).unwrap();
        core.execute(Command::StopThread { thread }).unwrap();
        wait_until(&mut core, |c| c.waiting(ada, channel).iter().any(|w| w.kind == rtveli_core::WaitingKind::Threads));
        let item = core.waiting(ada, channel)[0].id;
        core.execute(Command::CancelQueued { channel, item, thread: None }).unwrap();
        channel
    };
    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    settle(&mut core);
    assert!(combined(&core, channel).is_empty());
    assert!(core.agents().iter().all(|a| core.waiting(a.id, channel).is_empty()));
}

#[test]
fn a_thread_waiting_on_an_answer_still_waits_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let thread = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
        let ada = agent(&mut core, "Ada", dir.path());
        let channel = dm(&core, ada);
        let thread = start(&mut core, channel, None, "mcp ask_person {\"question\":\"Which rows?\"}");
        settle(&mut core);
        assert_eq!(core.thread_state(thread), ThreadState::Asking);
        thread
    };
    let core = Core::open(&db, Arc::new(|| {})).unwrap();
    assert_eq!(core.thread_state(thread), ThreadState::Asking);
    let channel = core.thread(thread).unwrap().channel;
    assert!(reports(&core, channel).is_empty(), "not reported as stopped");
}

#[test]
fn a_thread_that_hits_its_plans_limit_with_nowhere_to_go_reports_a_problem() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let spec = AgentSpec {
        name: "Ada".into(),
        provider: fake(&["--limited"]),
        folder: dir.path().join("Ada"),
        ..AgentSpec::default()
    };
    let ada = create(&mut core, spec);
    let channel = dm(&core, ada);
    let thread = start(&mut core, channel, None, "Fix the export");
    settle(&mut core);
    assert_eq!(core.thread_state(thread), ThreadState::Failed);
    assert_eq!(reports(&core, channel), [(thread, String::new(), ThreadOutcome::Failed)]);
}
