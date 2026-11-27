//! What waits for a person, as one list ([`Core::needs`]): each kind shows while it waits and
//! goes once it's answered, what holds work up comes first, and a server's snapshot carries it.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{
    AgentId, AgentSpec, Budget, ChannelId, ChannelSpec, Limit, MessageBody, Provider, Step, TaskSpec, TaskStatus,
    WorkflowSpec,
};
use rtveli_core::{Command, Core, Need, Outcome, Snapshot};

fn core() -> Core {
    Core::in_memory(Arc::new(|| {})).unwrap()
}

fn agent(core: &mut Core, name: &str, folder: &Path) -> AgentId {
    let spec = AgentSpec {
        name: name.into(),
        provider: Provider::Custom { command: format!("\"{}\"", fake_agent().display()) },
        folder: folder.join(name),
        fallback: None,
        ..AgentSpec::default()
    };
    match core.execute(Command::CreateAgent { spec }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn group(core: &mut Core, name: &str, members: &[AgentId]) -> ChannelId {
    let spec = ChannelSpec { name: name.into(), topic: String::new(), members: members.to_vec(), lead: None };
    match core.execute(Command::CreateChannel { spec }) {
        Ok(Outcome::ChannelCreated(id)) => id,
        other => panic!("channel: {other:?}"),
    }
}

fn dm(core: &Core, agent: AgentId) -> ChannelId {
    core.direct_channel(agent).unwrap()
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

#[test]
fn a_permission_question_waits_until_it_is_answered() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    assert_eq!(core.needs(), [], "a quiet workspace needs nobody");

    core.execute(Command::send(channel, "permission please")).unwrap();
    wait_until(&mut core, |c| !c.permissions(channel).is_empty());
    let needs = core.needs();
    let [Need::Permission { channel: where_, agent: who, request, thread: None }] = needs.as_slice() else {
        panic!("one permission question: {needs:?}")
    };
    assert_eq!((*where_, *who, request.title.as_str()), (channel, ada, "Run `ls`"));
    assert!(needs[0].blocks(), "its turn stands still");

    let allow = request.options.iter().find(|o| o.kind.allows()).map(|o| o.id.clone());
    core.execute(Command::AnswerPermission { channel, agent: ada, option_id: allow, thread: None }).unwrap();
    settle(&mut core);
    assert_eq!(core.needs(), []);
}

#[test]
fn an_agents_question_waits_in_any_channel_until_someone_answers() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    let linus = agent(&mut core, "Linus", dir.path());
    let launch = group(&mut core, "launch", &[ada, linus]);
    let ask = |text: &str, options: &[&str]| MessageBody::Question {
        text: text.into(),
        options: options.iter().map(|o| o.to_string()).collect(),
        answer: None,
    };
    core.post_as(launch, linus, ask("Squash the commits?", &["Squash", "Keep them"])).unwrap();
    core.post_as(dm(&core, ada), ada, ask("Which branch?", &[])).unwrap();

    let needs = core.needs();
    let questions: Vec<(ChannelId, Option<AgentId>, &str, usize)> = needs
        .iter()
        .map(|need| match need {
            Need::Question { channel, agent, text, options, .. } => (*channel, *agent, text.as_str(), options.len()),
            other => panic!("only questions: {other:?}"),
        })
        .collect();
    assert_eq!(
        questions,
        [(launch, Some(linus), "Squash the commits?", 2), (dm(&core, ada), Some(ada), "Which branch?", 0)],
        "in channel order, wherever they were asked"
    );

    let Need::Question { channel, message, .. } = needs[0].clone() else { panic!("a question") };
    core.execute(Command::AnswerQuestion { channel, message, answer: "Squash".into() }).unwrap();
    settle(&mut core);
    assert_eq!(core.needs().len(), 1, "the answered one is gone");
    assert_eq!(core.needs()[0].channel(), Some(dm(&core, ada)));
}

#[test]
fn a_workflow_waits_at_its_approval_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    let launch = group(&mut core, "launch", &[ada]);
    let spec = WorkflowSpec {
        name: "Weekly report".into(),
        channel: launch,
        trigger: None,
        steps: vec![
            Step::ask(ada, "Write this week's report."),
            Step::approve("Publish the report?"),
            Step::ask(ada, "Publish it."),
        ],
        enabled: true,
        start_at: None,
    };
    let Outcome::WorkflowCreated(workflow) = core.execute(Command::CreateWorkflow { spec }).unwrap() else {
        panic!("workflow")
    };
    let Outcome::RunStarted(run) = core.execute(Command::RunWorkflow { workflow, from_step: None }).unwrap() else {
        panic!("run")
    };
    assert_eq!(core.needs(), [], "the first step is the agent's");
    settle(&mut core);
    assert_eq!(
        core.needs(),
        [Need::Approval {
            channel: launch,
            workflow,
            run,
            name: "Weekly report".into(),
            text: "Publish the report?".into(),
            step: Some(rtveli_core::model::StepId(2)),
        }]
    );

    core.execute(Command::AnswerApproval { run, step: None, approve: true, note: None }).unwrap();
    assert_eq!(core.needs(), [], "approved: the run goes on");
    settle(&mut core);
    assert_eq!(core.needs(), []);
}

#[test]
fn an_agent_held_by_a_budget_waits_to_be_let_through() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    let channel = dm(&core, ada);
    // Each turn of the fake agent spends 1,500 tokens.
    core.execute(Command::SetBudget { budget: Budget { agent: Some(ada), limit: Limit::Tokens(1_500) } }).unwrap();
    core.execute(Command::send(channel, "one")).unwrap();
    settle(&mut core);
    assert_eq!(core.needs(), [], "under the cap");
    core.execute(Command::send(channel, "two")).unwrap();
    settle(&mut core);
    assert_eq!(
        core.needs(),
        [Need::Held { agent: ada, reason: "Ada reached its daily budget: 1.5k tokens of 1.5k tokens.".into() }]
    );

    core.execute(Command::SetBudget { budget: Budget { agent: Some(ada), limit: Limit::Tokens(10_000) } }).unwrap();
    settle(&mut core);
    assert_eq!(core.needs(), [], "raised: the work goes");
}

#[test]
fn work_to_look_at_comes_after_what_holds_work_up() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    let spec = TaskSpec { title: "Fix sign-in".into(), assignee: Some(ada), ..TaskSpec::default() };
    let Outcome::TaskCreated(task) = core.execute(Command::CreateTask { spec }).unwrap() else { panic!("task") };
    assert_eq!(core.needs(), [], "a task to do waits for nobody");
    core.execute(Command::StartTask { task }).unwrap();
    assert_eq!(core.needs(), [], "nor one being done");
    settle(&mut core);
    let review = Need::Review { task, title: "Fix sign-in".into(), agent: Some(ada) };
    assert_eq!(core.needs(), std::slice::from_ref(&review), "its turn ended: someone checks it");
    assert!(!review.blocks());

    // A question asked later still comes first: an agent waits on it.
    let question = MessageBody::Question { text: "Which branch?".into(), options: Vec::new(), answer: None };
    core.post_as(dm(&core, ada), ada, question).unwrap();
    let needs = core.needs();
    assert!(matches!(needs.as_slice(), [Need::Question { .. }, Need::Review { .. }]), "{needs:?}");
    assert_eq!(needs.iter().map(Need::blocks).collect::<Vec<_>>(), [true, false]);

    core.execute(Command::MoveTask { task, status: TaskStatus::Done }).unwrap();
    assert!(matches!(core.needs().as_slice(), [Need::Question { .. }]), "checked: only the question is left");
}

#[cfg(unix)]
#[test]
fn failing_checks_wait_once_the_agent_is_done_with_them() {
    use rtveli_core::model::Checks;
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    // A stand-in for `gh`: it answers with whatever the test last wrote.
    let answer = dir.path().join("pr.json");
    let gh = dir.path().join("gh");
    std::fs::write(&gh, format!("#!/bin/sh\ncat '{}'\n", answer.display())).unwrap();
    std::fs::set_permissions(&gh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    core.set_gh(gh);
    core.follow_pull_request(ada, "https://github.com/acme/app/pull/12").unwrap();

    let gh_says = |conclusion: &str| {
        let run = serde_json::json!({ "__typename": "CheckRun", "name": "test", "status": "COMPLETED", "conclusion": conclusion });
        let json = serde_json::json!({ "state": "OPEN", "headRefOid": "abc1", "statusCheckRollup": [run] });
        std::fs::write(&answer, json.to_string()).unwrap();
    };
    let hear = |core: &mut Core, checks: Checks| {
        core.check_pull_requests();
        wait_until(core, |c| c.pull_request(ada).is_some_and(|p| p.checks == checks));
    };

    gh_says("FAILURE");
    hear(&mut core, Checks::Failing);
    // The agent is asked to fix them, and while it works on that nobody else needs to.
    if core.agent_status(ada).is_busy() {
        assert_eq!(core.needs(), []);
    }
    settle(&mut core);
    assert_eq!(
        core.needs(),
        [Need::Checks {
            agent: ada,
            number: 12,
            url: "https://github.com/acme/app/pull/12".into(),
            failing: vec!["test".into()]
        }],
        "its turn ended and they still fail"
    );

    gh_says("SUCCESS");
    hear(&mut core, Checks::Passing);
    assert_eq!(core.needs(), []);
}

#[test]
fn a_snapshot_carries_what_waits() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = core();
    let ada = agent(&mut core, "Ada", dir.path());
    let question = MessageBody::Question { text: "Which branch?".into(), options: vec!["main".into()], answer: None };
    core.post_as(dm(&core, ada), ada, question).unwrap();

    let snapshot = core.snapshot();
    assert_eq!(snapshot.needs, core.needs());
    assert_eq!(snapshot.needs.len(), 1);
    let json = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(json["needs"][0]["kind"], "question", "thin clients read the kind");
    let wire: Snapshot = serde_json::from_value(json).unwrap();
    assert_eq!(wire.needs, snapshot.needs);
    // A snapshot from before there was a list still reads.
    let mut old = serde_json::to_value(&snapshot).unwrap();
    old.as_object_mut().unwrap().remove("needs");
    assert_eq!(serde_json::from_value::<Snapshot>(old).unwrap().needs, []);
}
