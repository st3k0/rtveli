//! Milestone acceptance tests against real Claude Code, in a small Python repo with a real bug.
//!
//! - M1: Ada fixes the bug, and the history (with the edit's diff) survives reopening the database.
//! - M2: in a channel, Ada fixes it and hands the review to Linus, who finishes without the user.
//!
//! Ignored by default: they need Node.js, a signed-in `claude`, and use your Claude plan.
//! `cargo test -p rtveli-core --test acceptance -- --ignored --nocapture --test-threads 1`

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::rtveli_mcp;
use rtveli_core::model::{AgentId, AgentSpec, ChannelId, ChannelSpec, MessageBody, Provider};
use rtveli_core::{Command, Core, Outcome};

const CALC: &str = "def average(numbers):\n    \"\"\"The mean of a non-empty list.\"\"\"\n    return sum(numbers) / len(numbers) - 1\n";
const TEST: &str = "import unittest\nfrom calc import average\n\n\nclass AverageTest(unittest.TestCase):\n    def test_average(self):\n        self.assertEqual(average([2, 4, 6]), 4)\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n";
/// Asking for the edit tool (not `sed`) makes the change arrive as a diff, which M1 checks.
const ADA: &str = "You fix failing tests. Change the code, never the tests. Change files with your file editing \
                   tool, not shell commands. Be brief.";
const LINUS: &str = "You review changes other agents made. Read the code and run the tests, but don't change \
                     files. Reply with your verdict in two sentences.";

fn broken_repo(dir: &Path) -> PathBuf {
    let repo = dir.join("calc");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::write(repo.join("calc.py"), CALC).unwrap();
    std::fs::write(repo.join("test_calc.py"), TEST).unwrap();
    assert!(!tests_pass(&repo), "the test repo starts broken");
    repo
}

fn tests_pass(repo: &Path) -> bool {
    Process::new("python3").args(["-m", "unittest", "-q"]).current_dir(repo).output().is_ok_and(|o| o.status.success())
}

fn agent(core: &mut Core, name: &str, instructions: &str, folder: &Path) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        instructions: instructions.into(),
        provider: Provider::default(),
        folder: folder.into(),
        fallback: None,
        ..AgentSpec::default()
    };
    let Ok(Outcome::AgentCreated(id)) = core.execute(Command::CreateAgent { spec }) else { panic!("create {name}") };
    id
}

/// Poll until nothing runs or waits, approving whatever the agents ask (as a user watching
/// would) and counting it. Prints the channel at the end.
fn run(core: &mut Core, channel: ChannelId) -> usize {
    let start = Instant::now();
    let mut approvals = 0;
    while core.any_busy() || start.elapsed() < Duration::from_secs(1) {
        assert!(start.elapsed() < Duration::from_secs(900), "not done within 15 minutes");
        core.poll();
        let asks: Vec<(AgentId, String, Option<String>)> = core
            .permissions(channel)
            .into_iter()
            .map(|(agent, r)| {
                (agent, r.title.clone(), r.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone()))
            })
            .collect();
        for (agent, title, allow) in asks {
            eprintln!("approving for {agent}: {title}");
            approvals += 1;
            core.execute(Command::AnswerPermission { channel, agent, option_id: allow, thread: None }).unwrap();
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    for m in core.messages(channel) {
        let who = core.agent(m.author.agent().unwrap_or(AgentId(0))).map_or("user", |a| a.name());
        let what = match &m.body {
            MessageBody::Tool(call) => format!("[tool] {}", call.title),
            MessageBody::Handoff { to, task, .. } => format!("[handoff → {}] {task}", to.name),
            body => body.text().unwrap_or_default().to_string(),
        };
        eprintln!("{who:>6} {:>8}  {}", m.body.kind(), what.replace('\n', " ⏎ "));
    }
    approvals
}

#[test]
#[ignore = "needs a signed-in Claude Code and uses your plan"]
fn m1_ada_fixes_a_real_bug_and_the_history_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let repo = broken_repo(dir.path());
    let db = dir.path().join("rtveli.db");

    let (ada, channel) = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        let ada = agent(&mut core, "Ada", ADA, &repo);
        let channel = core.direct_channel(ada).unwrap();
        let text = "The test in test_calc.py fails. Find the bug and fix it, then run the tests to check.";
        core.execute(Command::send(channel, text)).unwrap();
        run(&mut core, channel);
        (ada, channel)
    };

    assert!(tests_pass(&repo), "the bug is fixed");
    assert_eq!(std::fs::read_to_string(repo.join("test_calc.py")).unwrap(), TEST, "the test is untouched");

    let core = Core::open(&db, Arc::new(|| {})).unwrap();
    let messages = core.messages(channel);
    assert!(matches!(&messages[0].body, MessageBody::User { text, .. } if text.contains("test_calc.py")));
    let edit = messages.iter().find_map(|m| match &m.body {
        MessageBody::Tool(call) => call.edits.iter().find(|e| e.path.ends_with("calc.py")),
        _ => None,
    });
    let edit = edit.unwrap_or_else(|| panic!("no stored edit of calc.py among {} messages", messages.len()));
    assert!(edit.new_text.contains("len(numbers)") && !edit.new_text.contains("- 1"), "{edit:?}");
    assert!(messages.iter().any(|m| m.author.agent() == Some(ada) && matches!(m.body, MessageBody::Agent { .. })));
}

#[test]
#[ignore = "needs a signed-in Claude Code and uses your plan"]
fn m2_ada_hands_the_review_to_linus_who_finishes_it_alone() {
    let dir = tempfile::tempdir().unwrap();
    let repo = broken_repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let ada = agent(&mut core, "Ada", ADA, &repo);
    let linus = agent(&mut core, "Linus", LINUS, &repo);
    let spec = ChannelSpec {
        name: "launch".into(),
        topic: "Fix the calc tests".into(),
        members: vec![ada, linus],
        lead: None,
    };
    let Ok(Outcome::ChannelCreated(launch)) = core.execute(Command::CreateChannel { spec }) else { panic!("channel") };

    let text = "@Ada the test in test_calc.py fails. Fix it. Once the tests pass, hand the review to Linus.";
    core.execute(Command::send(launch, text)).unwrap();
    let approvals = run(&mut core, launch);
    eprintln!("approvals the user would have given: {approvals}");

    assert!(tests_pass(&repo), "the bug is fixed");
    let messages = core.messages(launch);
    let handoff = messages
        .iter()
        .position(|m| {
            matches!(&m.body, MessageBody::Handoff { to, .. } if to.id == linus) && m.author.agent() == Some(ada)
        })
        .unwrap_or_else(|| panic!("Ada never handed off to Linus"));
    let review = messages[handoff..]
        .iter()
        .find(|m| m.author.agent() == Some(linus) && matches!(m.body, MessageBody::Agent { .. }))
        .unwrap_or_else(|| panic!("Linus never replied after the handoff"));
    eprintln!("Linus: {}", review.body.text().unwrap_or_default());
    assert!(
        messages.iter().filter(|m| m.author.agent().is_none()).all(|m| matches!(m.body, MessageBody::User { .. })),
        "the user wrote only the first message"
    );
}

const STATS: &str = "def total(numbers):\n    return sum(numbers) + 1\n";
const STATS_TEST: &str = "import unittest\nfrom stats import total\n\n\nclass TotalTest(unittest.TestCase):\n    def test_total(self):\n        self.assertEqual(total([1, 2, 3]), 6)\n\n\nif __name__ == \"__main__\":\n    unittest.main()\n";

#[test]
#[ignore = "needs signed-in Claude Code and Codex, and uses your plans"]
fn m3_ada_moves_from_claude_code_to_codex_mid_task_and_carries_on() {
    let dir = tempfile::tempdir().unwrap();
    let repo = broken_repo(dir.path());
    std::fs::write(repo.join("stats.py"), STATS).unwrap();
    std::fs::write(repo.join("test_stats.py"), STATS_TEST).unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", ADA, &repo);
    let channel = core.direct_channel(ada).unwrap();
    let text = "Two tests fail here: test_calc.py and test_stats.py. Fix calc.py first and run its test, then \
                fix stats.py and run all the tests.";
    core.execute(Command::send(channel, text)).unwrap();

    // Wait for Claude Code to be under way, then move Ada to Codex.
    let start = Instant::now();
    while !core.messages(channel).iter().any(|m| matches!(m.body, MessageBody::Tool(_))) {
        assert!(start.elapsed() < Duration::from_secs(300), "Claude Code never started on the task");
        core.poll();
        std::thread::sleep(Duration::from_millis(50));
    }
    let codex = Provider::Codex { model: std::env::var("RTVELI_E2E_CODEX_MODEL").ok() };
    eprintln!("moving Ada to {} after {:?}", codex.describe(), start.elapsed());
    core.execute(Command::SwitchProvider { agent: ada, provider: codex.clone() }).unwrap();
    run(&mut core, channel);

    assert_eq!(core.active_provider(ada), Some(&codex));
    assert!(tests_pass(&repo), "both bugs are fixed");
    let messages = core.messages(channel);
    let moved = messages
        .iter()
        .position(|m| m.body.text().is_some_and(|t| t.starts_with("Ada moved from Claude Code to Codex")))
        .unwrap_or_else(|| panic!("no move notice"));
    let after = &messages[moved..];
    // Codex itself fixed code after the move: a stopped Claude Code must not have finished the job.
    let codex_edited = after.iter().any(|m| {
        m.author.agent() == Some(ada) && matches!(&m.body, MessageBody::Tool(call) if call.title.starts_with("Edit"))
    });
    assert!(codex_edited, "Codex made no edit after the move");
    assert!(
        after.iter().any(|m| m.author.agent() == Some(ada) && matches!(m.body, MessageBody::Agent { .. })),
        "Codex replied"
    );
}

fn git(repo: &Path, args: &[&str]) -> String {
    let output = Process::new("git")
        .args(["-c", "user.name=Rtveli Test", "-c", "user.email=test@rtveli.invalid"])
        .args(args)
        .current_dir(repo)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
#[ignore = "needs a signed-in Claude Code and uses your plan"]
fn m4_the_weekly_report_runs_on_schedule_and_waits_for_approval() {
    use rtveli_core::model::{RunStatus, Schedule, Step, Weekday, WorkflowSpec};

    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("shop");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q"]);
    for (file, message) in
        [("cart.py", "Add the cart"), ("checkout.py", "Add checkout"), ("cart.py", "Fix the cart total")]
    {
        let mut text = std::fs::read_to_string(repo.join(file)).unwrap_or_default();
        text.push_str(&format!("# {message}\n"));
        std::fs::write(repo.join(file), text).unwrap();
        git(&repo, &["add", "."]);
        git(&repo, &["commit", "-q", "-m", message]);
    }
    let db = dir.path().join("rtveli.db");

    let (report, waiting_run) = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        core.set_time_zone(rtveli_core::TimeZone::UTC);
        let ada = agent(&mut core, "Ada", "You keep the team informed. Be brief.", &repo);
        let spec = ChannelSpec { name: "team".into(), topic: "The shop".into(), members: vec![ada], lead: None };
        let Ok(Outcome::ChannelCreated(team)) = core.execute(Command::CreateChannel { spec }) else {
            panic!("channel")
        };
        let spec = WorkflowSpec {
            name: "Weekly report".into(),
            channel: team,
            trigger: Some(rtveli_core::model::Trigger::Schedule(Schedule {
                days: vec![Weekday::Monday],
                hour: 9,
                minute: 0,
            })),
            steps: vec![
                Step::ask(
                    ada,
                    "Write this week's report in report.md: one line per commit in the git log, then one \
                           sentence of summary. Don't commit it.",
                ),
                Step::approve("Read report.md. Commit it?"),
                Step::ask(ada, "Commit report.md with the message \"Weekly report\"."),
            ],
            enabled: true,
            start_at: None,
        };
        let Ok(Outcome::WorkflowCreated(report)) = core.execute(Command::CreateWorkflow { spec }) else {
            panic!("workflow")
        };

        // Monday 09:00 comes: the scheduler starts it, not the user.
        let monday = core.next_run_at(report).unwrap();
        eprintln!("next run: {}", core.local_time(monday));
        assert!(core.run_due_workflows(monday));
        run(&mut core, team);
        let waiting = core.active_run(report).cloned().unwrap_or_else(|| panic!("the run isn't waiting"));
        assert_eq!((waiting.status, waiting.step), (RunStatus::AwaitingApproval, 1));
        let written = std::fs::read_to_string(repo.join("report.md")).unwrap_or_default();
        eprintln!("report.md:\n{written}");
        assert!(written.contains("checkout"), "the report covers the week's commits");
        assert!(!git(&repo, &["log", "--oneline"]).contains("Weekly report"), "nothing committed before approval");
        (report, waiting.id)
    };

    // Rtveli restarts; the approval still waits. Approve it.
    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    assert_eq!(core.active_run(report).map(|r| r.status), Some(RunStatus::AwaitingApproval));
    core.execute(Command::AnswerApproval { run: waiting_run, step: None, approve: true, note: None }).unwrap();
    let team = core.workflow(report).map(|w| w.spec.channel).unwrap();
    run(&mut core, team);
    assert_eq!(core.last_run(report).map(|r| r.status), Some(RunStatus::Done));
    assert!(git(&repo, &["log", "--oneline", "-1"]).contains("Weekly report"), "committed after approval");
}

/// Hermes Agent over ACP, with Rtveli's team tools: it fixes the bug, saves a memory for the team,
/// and its turn's tokens are counted.
#[test]
#[ignore = "needs Hermes Agent with its ACP support and a provider chosen with `hermes model`"]
fn hermes_fixes_a_real_bug_with_the_team_tools() {
    let dir = tempfile::tempdir().unwrap();
    let repo = broken_repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let spec = AgentSpec {
        name: "Hermes".into(),
        instructions: ADA.into(),
        provider: Provider::Hermes { model: None },
        folder: repo.clone(),
        ..AgentSpec::default()
    };
    let Ok(Outcome::AgentCreated(hermes)) = core.execute(Command::CreateAgent { spec }) else { panic!("create") };
    let channel = core.direct_channel(hermes).unwrap();
    let text = "The test in test_calc.py fails. Find the bug and fix it, then run the tests to check. Then save \
                a one-line team memory about what the bug was with Rtveli's remember tool, so the other agents \
                see it.";
    core.execute(Command::send(channel, text)).unwrap();
    run(&mut core, channel);

    assert!(tests_pass(&repo), "the bug is fixed");
    assert_eq!(std::fs::read_to_string(repo.join("test_calc.py")).unwrap(), TEST, "the test is untouched");
    let messages = core.messages(channel);
    assert!(messages.iter().any(|m| m.author.agent() == Some(hermes) && matches!(m.body, MessageBody::Agent { .. })));
    let spent = messages.iter().filter_map(|m| m.spent).map(|s| s.tokens.total()).sum::<u64>();
    eprintln!("tokens: {spent}, memories: {:?}", core.memories().iter().map(|m| &m.text).collect::<Vec<_>>());
    assert!(spent > 0, "its tokens are counted");
    assert!(!core.memories().is_empty(), "it used a team tool");
}
