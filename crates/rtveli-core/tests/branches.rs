//! Isolated agents in a real git repository, with the scripted agent writing real files.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::process::Command as Process;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::{fake_agent, rtveli_mcp};
use rtveli_core::model::{AgentId, AgentSpec, ChannelSpec, MessageBody, Provider};
use rtveli_core::{Command, Core, Outcome};

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Process::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).trim().to_string()
}

/// A repository with one commit: `app.txt`.
fn repo(dir: &Path) -> std::path::PathBuf {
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

fn agent(core: &mut Core, name: &str, folder: &Path, isolated: bool) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        provider: Provider::Custom { command: format!("\"{}\"", fake_agent().display()) },
        folder: folder.to_path_buf(),
        isolated,
        ..AgentSpec::default()
    };
    match core.execute(Command::CreateAgent { spec }).unwrap() {
        Outcome::AgentCreated(id) => id,
        other => panic!("{other:?}"),
    }
}

fn say(core: &mut Core, agent: AgentId, text: &str) {
    let channel = core.direct_channel(agent).unwrap();
    core.execute(Command::send(channel, text)).unwrap();
}

fn settle(core: &mut Core) {
    let start = Instant::now();
    loop {
        core.poll();
        if !core.any_busy() {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn two_isolated_agents_change_one_repo_without_touching_each_other() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    let linus = agent(&mut core, "Linus", &root, true);

    say(&mut core, ada, "write app.txt from Ada");
    say(&mut core, linus, "write app.txt from Linus");
    settle(&mut core);

    // Each wrote the same file, in a worktree of its own; your checkout is untouched.
    assert_eq!(std::fs::read_to_string(root.join("app.txt")).unwrap(), "one\n");
    let (ada_branch, linus_branch) = (core.branch(ada).unwrap().clone(), core.branch(linus).unwrap().clone());
    assert_eq!((ada_branch.name.as_str(), linus_branch.name.as_str()), ("rtveli/ada", "rtveli/linus"));
    assert_eq!(ada_branch.base_branch, "main");
    assert_eq!(std::fs::read_to_string(ada_branch.worktree.join("app.txt")).unwrap(), "from Ada\n");
    assert_eq!(std::fs::read_to_string(linus_branch.worktree.join("app.txt")).unwrap(), "from Linus\n");
    assert!(!ada_branch.worktree.starts_with(&root), "worktrees live outside the repository");

    let changes = core.branch_changes(ada).unwrap();
    assert_eq!((changes.files, changes.insertions, changes.deletions), (1, 1, 1));
    let snapshot = core.snapshot();
    let state = snapshot.agents.iter().find(|a| a.agent.id == ada).unwrap();
    assert_eq!(state.branch.as_ref().map(|b| (b.name.as_str(), b.changes.files)), Some(("rtveli/ada", 1)));
}

#[test]
fn an_agent_that_isnt_isolated_works_in_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, false);
    say(&mut core, ada, "write app.txt changed");
    settle(&mut core);
    assert_eq!(std::fs::read_to_string(root.join("app.txt")).unwrap(), "changed\n");
    assert!(core.branch(ada).is_none());
}

#[test]
fn a_branch_outlives_a_restart_and_its_worktree_goes_with_the_agent() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let db = dir.path().join("data").join("rtveli.db");
    let tree = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        let ada = agent(&mut core, "Ada", &root, true);
        say(&mut core, ada, "write notes.txt hello");
        settle(&mut core);
        let tree = core.branch(ada).unwrap().worktree.clone();
        assert!(tree.starts_with(dir.path().join("data").join("worktrees")), "worktrees go in the data folder");
        tree
    };
    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    let ada = core.agents()[0].id;
    assert_eq!(core.branch_changes(ada).map(|c| c.files), Some(1), "read back from the last run");

    core.execute(Command::DeleteAgent { agent: ada }).unwrap();
    assert!(!tree.exists(), "the worktree goes");
    assert_eq!(
        git(&root, &["branch", "--list", "rtveli/ada"]).trim_start_matches("* ").trim(),
        "rtveli/ada",
        "the branch stays"
    );
}

#[test]
fn a_repository_without_commits_lets_the_agent_work_in_its_folder() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("empty");
    std::fs::create_dir_all(&root).unwrap();
    git(&root, &["init", "-q"]);
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    say(&mut core, ada, "write notes.txt hello");
    settle(&mut core);
    assert_eq!(std::fs::read_to_string(root.join("notes.txt")).unwrap(), "hello\n");
    let channel = core.direct_channel(ada).unwrap();
    let said = core.messages(channel).iter().any(|m| {
        matches!(&m.body, MessageBody::Notice { text } if text.contains("not on a branch of its own") && text.contains("no commits"))
    });
    assert!(said, "the channel says why");
}

#[test]
fn a_branch_is_reviewed_merged_or_discarded_and_a_conflict_is_explained() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    let linus = agent(&mut core, "Linus", &root, true);
    say(&mut core, ada, "write app.txt from Ada\nwrite ada.txt new");
    say(&mut core, linus, "write app.txt from Linus");
    settle(&mut core);

    let files: Vec<String> = core.changes(ada).unwrap().into_iter().map(|e| e.path).collect();
    assert_eq!(files, ["ada.txt", "app.txt"]);

    // Ada's work goes into main; her branch starts again from there.
    core.execute(Command::MergeBranch { agent: ada }).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("app.txt")).unwrap(), "from Ada\n");
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Merge Ada's work (rtveli/ada)");
    assert_eq!(core.branch_changes(ada).unwrap().files, 0);
    assert!(core.changes(ada).unwrap().is_empty());

    // Linus changed the same line: the merge is undone and the error says where.
    let error = core.execute(Command::MergeBranch { agent: linus }).unwrap_err().to_string();
    assert_eq!(error, "These files changed on both sides: app.txt.");
    assert_eq!(git(&root, &["status", "--porcelain", "--untracked-files=no"]), "", "your checkout is left clean");

    // Discarding takes Linus back to where he forked.
    core.execute(Command::DiscardBranch { agent: linus }).unwrap();
    assert_eq!(core.branch_changes(linus).unwrap().files, 0);
    let linus_tree = core.branch(linus).unwrap().worktree.clone();
    assert_eq!(std::fs::read_to_string(linus_tree.join("app.txt")).unwrap(), "one\n");

    // The log has the merge and the discard, not the merge that failed.
    let logged: Vec<String> =
        core.activity().unwrap().into_iter().rev().map(|a| format!("{}: {}", a.who, a.text)).collect();
    assert_eq!(
        logged,
        ["You: Merged Ada's branch rtveli/ada into main", "You: Discarded Linus's changes on rtveli/linus"]
    );

    // No remote, no pull request; and an agent without a branch has nothing to merge.
    let error = core.execute(Command::OpenPullRequest { agent: ada }).unwrap_err().to_string();
    assert_eq!(error, "The repository has no remote to push to.");
    let plain = agent(&mut core, "Plain", &root, false);
    let error = core.execute(Command::MergeBranch { agent: plain }).unwrap_err().to_string();
    assert_eq!(error, "Plain doesn't work on a branch of its own.");
}

#[test]
fn merging_waits_for_a_clean_checkout_on_the_base_branch() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    say(&mut core, ada, "write notes.txt hello");
    settle(&mut core);

    std::fs::write(root.join("app.txt"), "your own edit\n").unwrap();
    let error = core.execute(Command::MergeBranch { agent: ada }).unwrap_err().to_string();
    assert!(error.starts_with("Your checkout has changes that aren't committed"), "{error}");
    git(&root, &["checkout", "-q", "--", "app.txt"]);

    git(&root, &["checkout", "-q", "-b", "other"]);
    let error = core.execute(Command::MergeBranch { agent: ada }).unwrap_err().to_string();
    assert_eq!(error, "Your checkout is on other, not main. Switch it to main, then merge.");
    git(&root, &["checkout", "-q", "main"]);
    core.execute(Command::MergeBranch { agent: ada }).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("notes.txt")).unwrap(), "hello\n");
}

fn checkpoints(core: &Core, agent: AgentId) -> Vec<(String, u32)> {
    let channel = core.direct_channel(agent).unwrap();
    core.messages(channel)
        .iter()
        .filter_map(|m| match &m.body {
            MessageBody::Checkpoint { commit, files, .. } => Some((commit.clone(), *files)),
            _ => None,
        })
        .collect()
}

#[test]
fn each_turn_leaves_a_checkpoint_that_the_branch_can_go_back_to() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    say(&mut core, ada, "write a.txt one");
    settle(&mut core);
    say(&mut core, ada, "write b.txt two\nwrite app.txt changed");
    settle(&mut core);
    say(&mut core, ada, "just talking");
    settle(&mut core);

    let points = checkpoints(&core, ada);
    assert_eq!(points.iter().map(|p| p.1).collect::<Vec<_>>(), [1, 2], "a turn that changed nothing leaves none");
    let tree = core.branch(ada).unwrap().worktree.clone();
    assert_eq!(git(&tree, &["log", "-1", "--format=%s"]), "checkpoint: write b.txt two");

    core.execute(Command::RestoreCheckpoint { agent: ada, commit: points[0].0.clone() }).unwrap();
    assert!(tree.join("a.txt").exists() && !tree.join("b.txt").exists());
    assert_eq!(std::fs::read_to_string(tree.join("app.txt")).unwrap(), "one\n");
    assert_eq!(core.branch_changes(ada).unwrap().files, 1);
    let channel = core.direct_channel(ada).unwrap();
    let short: String = points[0].0.chars().take(7).collect();
    let said = core.messages(channel).last().map(|m| m.body.clone());
    assert_eq!(said, Some(MessageBody::Notice { text: format!("Took Ada's branch back to checkpoint {short}.") }));

    // What came after is gone from the branch, so it can't be restored.
    let error = core.execute(Command::RestoreCheckpoint { agent: ada, commit: points[1].0.clone() }).unwrap_err();
    assert!(error.to_string().contains("isn't on rtveli/ada any more"), "{error}");
    assert_eq!(std::fs::read_to_string(root.join("app.txt")).unwrap(), "one\n", "your checkout is untouched");
}

#[test]
fn a_review_handoff_names_the_branch_to_review() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    let linus = agent(&mut core, "Linus", &root, false);
    say(&mut core, ada, "write fix.txt done");
    settle(&mut core);
    let spec = ChannelSpec { name: "launch".into(), members: vec![ada, linus], ..ChannelSpec::default() };
    let launch = match core.execute(Command::CreateChannel { spec }).unwrap() {
        Outcome::ChannelCreated(id) => id,
        other => panic!("{other:?}"),
    };
    let call = serde_json::json!({ "to": "Linus", "task": "Review my fix", "review": true });
    core.execute(Command::send(launch, format!("@Ada hand it over\nmcp handoff {call}"))).unwrap();
    settle(&mut core);

    let handoff = core.messages(launch).iter().find_map(|m| match &m.body {
        MessageBody::Handoff { task, branch, .. } => Some((task.clone(), branch.clone())),
        _ => None,
    });
    let (task, branch) = handoff.expect("a handoff");
    assert_eq!(branch.as_deref(), Some("rtveli/ada"));
    assert!(task.starts_with("Review my fix") && task.contains("git diff main...rtveli/ada"), "{task}");
    let linus_heard = core
        .messages(launch)
        .iter()
        .filter(|m| m.author.agent() == Some(linus))
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect::<String>();
    assert!(linus_heard.contains("git diff main...rtveli/ada"), "{linus_heard}");
}

/// Agents read a branch's changes through their team tools: another agent's, to review it, or
/// their own; an agent without a branch is told why there's nothing to read.
#[test]
fn agents_read_branches_through_their_tools() {
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    let plain = tempfile::tempdir().unwrap();
    let linus = agent(&mut core, "Linus", plain.path(), false);
    say(&mut core, ada, "write app.txt changed by Ada");
    settle(&mut core);

    say(&mut core, linus, "mcp read_branch {\"agent\": \"Ada\"}\nmcp read_branch {}");
    settle(&mut core);
    let channel = core.direct_channel(linus).unwrap();
    // Tool calls split the reply into pieces: all of them, together.
    let reply: String = core
        .messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.as_str()) } else { None })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(reply.contains("Ada's branch rtveli/ada (forked from main): 1 files changed."), "{reply}");
    assert!(reply.contains("--- app.txt") && reply.contains("+changed by Ada"), "{reply}");
    assert!(reply.contains("Linus doesn't work on a branch of its own"), "{reply}");
}

/// A branch that needs a review merges only once one approves it as it is: an agent asks for
/// changes (its tasks go back, the agent hears what to change), a person approves (tasks done,
/// the merge goes through), and new work needs a new review.
#[test]
fn a_branch_that_needs_review_merges_only_once_approved() {
    use rtveli_core::model::{TaskSpec, TaskStatus};
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    core.enable_team_tools(rtveli_mcp(), vec![]).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    let spec = AgentSpec { needs_review: true, ..core.agent(ada).unwrap().spec.clone() };
    core.execute(Command::UpdateAgent { agent: ada, spec }).unwrap();
    let plain = tempfile::tempdir().unwrap();
    let linus = agent(&mut core, "Linus", plain.path(), false);
    say(&mut core, ada, "write app.txt changed by Ada");
    settle(&mut core);
    let task = TaskSpec { title: "Fix app.txt".into(), assignee: Some(ada), ..TaskSpec::default() };
    let Outcome::TaskCreated(task) = core.execute(Command::CreateTask { spec: task }).unwrap() else { panic!() };
    let status = |core: &Core| core.tasks().iter().find(|t| t.id == task).unwrap().status;
    core.execute(Command::MoveTask { task, status: TaskStatus::Review }).unwrap();

    let refused = core.execute(Command::MergeBranch { agent: ada }).unwrap_err();
    assert!(refused.to_string().contains("merges only once a review approves it"), "{refused}");
    assert!(
        core.execute(Command::ReviewBranch { agent: ada, approve: false, note: " ".into() }).is_err(),
        "changes need a note"
    );

    // Another agent asks for changes; Ada hears them, and her task goes back.
    say(
        &mut core,
        linus,
        r#"mcp review_branch {"agent": "Ada", "approve": false, "note": "Keep the trailing newline."}"#,
    );
    settle(&mut core);
    assert_eq!(status(&core), TaskStatus::Doing);
    let review = core.review_of(ada).cloned().unwrap();
    assert_eq!((review.approved, review.by.as_str()), (false, "Linus"));
    let ada_dm = core.direct_channel(ada).unwrap();
    let heard: Vec<String> = core
        .messages(ada_dm)
        .iter()
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect();
    assert!(heard.iter().any(|t| t.contains("Linus reviewed your branch and asked for changes")), "{heard:?}");

    // A person approves: the task is done and the merge goes through.
    core.execute(Command::MoveTask { task, status: TaskStatus::Review }).unwrap();
    core.execute(Command::ReviewBranch { agent: ada, approve: true, note: String::new() }).unwrap();
    assert_eq!(status(&core), TaskStatus::Done);
    assert!(core.review_of(ada).is_some_and(|r| r.approved));
    core.execute(Command::MergeBranch { agent: ada }).unwrap();
    assert_eq!(std::fs::read_to_string(root.join("app.txt")).unwrap(), "changed by Ada\n");

    // New work: the approval no longer holds.
    say(&mut core, ada, "write app.txt changed again");
    settle(&mut core);
    assert!(core.review_of(ada).is_none());
    assert!(core.execute(Command::MergeBranch { agent: ada }).is_err());
}

/// A pull request is followed: failing checks send the task back and ask the agent to fix them,
/// once per commit; passing again and a merge are said; the merge finishes the task.
#[cfg(unix)]
#[test]
fn a_pull_requests_failing_checks_send_the_task_back() {
    use rtveli_core::model::{Checks, PullState, TaskSpec, TaskStatus};
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    // A stand-in for `gh`: it answers with whatever the test last wrote.
    let answer = dir.path().join("pr.json");
    let gh = dir.path().join("gh");
    std::fs::write(&gh, format!("#!/bin/sh\ncat '{}'\n", answer.display())).unwrap();
    std::fs::set_permissions(&gh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    core.set_gh(gh);

    let spec = TaskSpec { title: "Fix the sign-in test".into(), assignee: Some(ada), ..TaskSpec::default() };
    let Outcome::TaskCreated(task) = core.execute(Command::CreateTask { spec }).unwrap() else { panic!("task") };
    core.execute(Command::StartTask { task }).unwrap();
    settle(&mut core);
    let status = |core: &Core| core.tasks().iter().find(|t| t.id == task).unwrap().status;
    assert_eq!(status(&core), TaskStatus::Review);
    core.follow_pull_request(ada, "https://github.com/acme/app/pull/12").unwrap();

    let gh_says = |state: &str, head: &str, checks: serde_json::Value| {
        let json = serde_json::json!({ "state": state, "headRefOid": head, "statusCheckRollup": checks });
        std::fs::write(&answer, json.to_string()).unwrap();
    };
    let run = |name: &str, conclusion: &str| serde_json::json!({ "__typename": "CheckRun", "name": name, "status": "COMPLETED", "conclusion": conclusion });
    let hear = |core: &mut Core, done: &dyn Fn(&Core) -> bool| {
        core.check_pull_requests();
        let start = Instant::now();
        while !done(core) {
            core.poll();
            assert!(start.elapsed() < Duration::from_secs(10), "gh wasn't heard");
            std::thread::sleep(Duration::from_millis(10));
        }
        settle(core);
    };
    let notes = |core: &Core| -> Vec<String> {
        let channel = core.direct_channel(ada).unwrap();
        core.messages(channel).iter().filter_map(|m| m.body.text().map(String::from)).collect()
    };

    gh_says("OPEN", "abc1", serde_json::json!([run("test", "FAILURE"), run("lint", "SUCCESS")]));
    hear(&mut core, &|c| c.pull_request(ada).is_some_and(|p| p.checks == Checks::Failing));
    let asked = notes(&core).into_iter().filter(|t| t.starts_with("Checks failed on your pull request #12")).count();
    assert_eq!(asked, 1);
    assert!(
        notes(&core)
            .iter()
            .any(|t| t.contains("Checks failed on your pull request #12 (https://github.com/acme/app/pull/12): test."))
    );
    assert_eq!(status(&core), TaskStatus::Review, "back to Doing for the fix, and to Review when the turn ended");

    // The same commit failing again isn't news.
    hear(&mut core, &|c| c.pull_request(ada).is_some_and(|p| p.head == "abc1"));
    assert_eq!(notes(&core).iter().filter(|t| t.starts_with("Checks failed")).count(), 1, "told once per commit");

    gh_says("OPEN", "abc2", serde_json::json!([run("test", "SUCCESS")]));
    hear(&mut core, &|c| c.pull_request(ada).is_some_and(|p| p.checks == Checks::Passing));
    assert!(notes(&core).contains(&"Checks pass again on pull request #12.".to_string()));

    gh_says("MERGED", "abc2", serde_json::json!([run("test", "SUCCESS")]));
    hear(&mut core, &|c| c.pull_request(ada).is_some_and(|p| p.state == PullState::Merged));
    assert!(notes(&core).contains(&"Pull request #12 was merged.".to_string()));
    assert_eq!(status(&core), TaskStatus::Done);
}

/// Asking two agents at once: each tries on its own branch, the card says how each went, and
/// keeping one takes the other's branch back to where it started (and merges the one kept).
#[test]
fn ask_several_compares_attempts_and_keeps_one() {
    use rtveli_core::CoreError;
    use rtveli_core::model::{AttemptStatus, ChannelId};
    let dir = tempfile::tempdir().unwrap();
    let root = repo(dir.path());
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let ada = agent(&mut core, "Ada", &root, true);
    let linus = agent(&mut core, "Linus", &root, true);
    let spec = ChannelSpec { name: "launch".into(), topic: String::new(), members: vec![ada, linus], lead: None };
    let Ok(Outcome::ChannelCreated(launch)) = core.execute(Command::CreateChannel { spec }) else {
        panic!("no channel")
    };
    let ask = |agents: Vec<AgentId>| Command::SendAttempts {
        channel: launch,
        text: "write app.txt tried".into(),
        attachments: Vec::new(),
        agents,
    };
    assert!(matches!(core.execute(ask(vec![ada])), Err(CoreError::AttemptsNeedTwo)));
    core.execute(ask(vec![ada, linus])).unwrap();
    // While they work, neither can be asked again.
    assert!(matches!(core.execute(ask(vec![ada, linus])), Err(CoreError::AttemptBusy { .. })));
    settle(&mut core);

    let card = |core: &Core, channel: ChannelId| {
        core.messages(channel).iter().find_map(|m| match &m.body {
            MessageBody::Attempts { attempts, kept, .. } => Some((m.id, attempts.clone(), *kept)),
            _ => None,
        })
    };
    let (id, attempts, kept) = card(&core, launch).unwrap_or_else(|| panic!("no card"));
    assert_eq!(kept, None);
    for attempt in &attempts {
        assert_eq!(attempt.status, AttemptStatus::Done, "{attempt:?}");
        assert!(attempt.answer.as_deref().is_some_and(|a| a.contains("You said:")), "{attempt:?}");
        assert_eq!(attempt.changes.map(|c| c.files), Some(1), "{attempt:?}");
        assert!(attempt.start.is_some() && attempt.spent.is_some());
    }

    core.execute(Command::KeepAttempt { channel: launch, message: id, agent: ada, merge: true }).unwrap();
    let (_, _, kept) = card(&core, launch).unwrap_or_else(|| panic!("no card"));
    assert_eq!(kept, Some(ada));
    let linus_tree = core.branch(linus).unwrap().worktree.clone();
    assert_eq!(std::fs::read_to_string(linus_tree.join("app.txt")).unwrap(), "one\n", "Linus's attempt was taken back");
    assert_eq!(std::fs::read_to_string(root.join("app.txt")).unwrap(), "tried\n", "Ada's was merged");
    let again = core.execute(Command::KeepAttempt { channel: launch, message: id, agent: linus, merge: false });
    assert!(matches!(again, Err(CoreError::NoSuchAttempts)), "{again:?}");
}

#[test]
fn agents_sharing_a_folder_cant_try_at_once() {
    use rtveli_core::CoreError;
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let shared = dir.path().join("shared");
    let ada = agent(&mut core, "Ada", &shared, false);
    let linus = agent(&mut core, "Linus", &shared, false);
    let spec = ChannelSpec { name: "launch".into(), topic: String::new(), members: vec![ada, linus], lead: None };
    let Ok(Outcome::ChannelCreated(launch)) = core.execute(Command::CreateChannel { spec }) else {
        panic!("no channel")
    };
    let both = Command::SendAttempts {
        channel: launch,
        text: "fix it".into(),
        attachments: Vec::new(),
        agents: vec![ada, linus],
    };
    let refused = core.execute(both);
    assert!(matches!(&refused, Err(CoreError::SharedFolder { .. })), "{refused:?}");
    assert!(core.messages(launch).is_empty(), "nothing was posted");
}
