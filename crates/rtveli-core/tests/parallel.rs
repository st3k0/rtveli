//! Workflows that run steps at once, end to end against the scripted fake agent: a Split starts a
//! thread per line, a Join waits for them all, and a line that fails, is rejected or loops too
//! often ends the whole run.

// Test helpers may panic: a failed setup is a failed test.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rtveli_agents::test_support::fake_agent;
use rtveli_core::model::{
    AgentId, AgentSpec, ChannelId, ChannelSpec, MessageBody, Next, Provider, Run, RunStatus, RunStep, RunTrigger, Step,
    StepId, StepKind, StepOutcome, Thread, ThreadStatus, Timestamp, WaitFor, WorkflowError, WorkflowId, WorkflowSpec,
};
use rtveli_core::{Command, Core, CoreError, Need, Outcome};

fn spec(name: &str, folder: &Path) -> AgentSpec {
    let provider = Provider::Custom { command: format!("\"{}\"", fake_agent().display()) };
    AgentSpec { name: name.into(), provider, folder: folder.join(name), fallback: None, ..AgentSpec::default() }
}

fn create(core: &mut Core, name: &str, folder: &Path) -> AgentId {
    match core.execute(Command::CreateAgent { spec: spec(name, folder) }) {
        Ok(Outcome::AgentCreated(id)) => id,
        other => panic!("create: {other:?}"),
    }
}

fn group(core: &mut Core, members: &[AgentId]) -> ChannelId {
    let spec = ChannelSpec { name: "harvest".into(), topic: "".into(), members: members.to_vec(), lead: None };
    match core.execute(Command::CreateChannel { spec }) {
        Ok(Outcome::ChannelCreated(id)) => id,
        other => panic!("channel: {other:?}"),
    }
}

/// Ada and Beka in #harvest.
fn team(core: &mut Core, dir: &Path) -> (AgentId, AgentId, ChannelId) {
    let ada = create(core, "Ada", dir);
    let beka = create(core, "Beka", dir);
    let harvest = group(core, &[ada, beka]);
    (ada, beka, harvest)
}

/// Steps with ids 1, 2, 3… in this order, each going on to the following one unless `next` says
/// otherwise.
fn flow(channel: ChannelId, steps: Vec<(StepKind, Next)>) -> WorkflowSpec {
    let steps = steps
        .into_iter()
        .enumerate()
        .map(|(i, (kind, next))| Step { id: StepId(i as u32 + 1), at: None, kind, next })
        .collect();
    WorkflowSpec { name: "Harvest".into(), channel, trigger: None, steps, enabled: true, start_at: None }
}

/// Step 1 splits into lines at steps 2 and 3, which meet at step 4; step 5 posts "In."
fn two_lines(channel: ChannelId, a: StepKind, b: StepKind) -> WorkflowSpec {
    flow(
        channel,
        vec![
            (split(&[3]), Next::Following),
            (a, Next::Step(StepId(4))),
            (b, Next::Following),
            (StepKind::Join {}, Next::Following),
            (post("In."), Next::Following),
        ],
    )
}

fn split(also: &[u32]) -> StepKind {
    StepKind::Split { also: also.iter().map(|&id| StepId(id)).collect() }
}

fn ask(agent: AgentId, text: &str) -> StepKind {
    StepKind::Ask { agent, text: text.into(), on_fail: None }
}

fn approve(text: &str) -> StepKind {
    StepKind::Approve { text: text.into(), on_reject: None }
}

fn post(text: &str) -> StepKind {
    StepKind::Post { text: text.into() }
}

fn wait(minutes: u32) -> StepKind {
    StepKind::Wait { wait: WaitFor::Minutes { minutes } }
}

fn create_workflow(core: &mut Core, spec: WorkflowSpec) -> WorkflowId {
    match core.execute(Command::CreateWorkflow { spec }) {
        Ok(Outcome::WorkflowCreated(id)) => id,
        other => panic!("workflow: {other:?}"),
    }
}

fn start(core: &mut Core, workflow: WorkflowId) -> rtveli_core::model::RunId {
    match core.execute(Command::RunWorkflow { workflow, from_step: None }) {
        Ok(Outcome::RunStarted(run)) => run,
        other => panic!("run: {other:?}"),
    }
}

fn answer(core: &mut Core, run: rtveli_core::model::RunId, step: Option<u32>, approve: bool) -> Result<(), CoreError> {
    core.execute(Command::AnswerApproval { run, step: step.map(StepId), approve, note: None }).map(|_| ())
}

fn settle(core: &mut Core) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        core.poll();
        if !core.any_busy() {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("timed out");
}

fn run_of(core: &Core, workflow: WorkflowId) -> Run {
    core.last_run(workflow).cloned().unwrap_or_else(|| panic!("no run"))
}

/// Each thread: its id, the step it is on, and how.
fn threads(run: &Run) -> Vec<(u32, u32, ThreadStatus)> {
    run.threads.iter().map(|t| (t.id, t.step_id.0, t.status)).collect()
}

/// The path: each step, the thread that went through it, and how it went. Each thread has at
/// most one step still going, and entries are in the order they started.
fn path(run: &Run) -> Vec<(u32, u32, StepOutcome)> {
    for (i, step) in run.path.iter().enumerate() {
        assert_eq!(step.finished_at.is_none(), step.outcome.is_open(), "{step:?}");
        let open_after = run.path[i + 1..].iter().any(|s| s.thread == step.thread);
        assert!(!step.outcome.is_open() || !open_after, "a thread has one step going: {:?}", run.path);
        if let Some(next) = run.path.get(i + 1) {
            assert!(next.started_at >= step.started_at, "{:?}", run.path);
        }
    }
    run.path.iter().map(|s| (s.step.0, s.thread, s.outcome.clone())).collect()
}

fn notices(core: &Core, channel: ChannelId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter_map(|m| if let MessageBody::Notice { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
}

fn replies(core: &Core, channel: ChannelId, agent: AgentId) -> Vec<String> {
    core.messages(channel)
        .iter()
        .filter(|m| m.author.agent() == Some(agent))
        .filter_map(|m| if let MessageBody::Agent { text } = &m.body { Some(text.clone()) } else { None })
        .collect()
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

fn waiting_approvals(core: &Core) -> Vec<(String, Option<u32>)> {
    core.needs()
        .into_iter()
        .filter_map(|n| match n {
            Need::Approval { text, step, .. } => Some((text, step.map(|s| s.0))),
            _ => None,
        })
        .collect()
}

use StepOutcome::{Done, Running, Stopped, Waiting};

// Runs

#[test]
fn two_lines_run_at_once_then_meet_and_go_on() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    let flow =
        create_workflow(&mut core, two_lines(harvest, ask(ada, "Pick the grapes."), ask(beka, "Wash the crates.")));

    start(&mut core, flow);
    let run = run_of(&core, flow);
    assert_eq!(threads(&run), [(1, 2, ThreadStatus::Running), (2, 3, ThreadStatus::Running)], "both at once");
    assert_eq!((run.status, run.step_id), (RunStatus::Running, StepId(2)), "summed up for older clients");
    assert_eq!(path(&run), [(1, 0, Done), (2, 1, Running), (3, 2, Running)]);

    settle(&mut core);
    let run = run_of(&core, flow);
    assert_eq!(run.status, RunStatus::Done);
    assert!(run.threads.is_empty(), "a finished run is on no thread");
    assert_eq!(path(&run), [(1, 0, Done), (2, 1, Done), (3, 2, Done), (4, 0, Done), (5, 0, Done)]);
    assert!(replies(&core, harvest, ada).concat().contains("Pick the grapes."));
    assert!(replies(&core, harvest, beka).concat().contains("Wash the crates."));
    let said = notices(&core, harvest);
    assert_eq!(said[said.len() - 2..], ["In.", "Workflow “Harvest” finished."]);
}

#[test]
fn three_lines_wait_for_the_one_with_an_approval() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, _, harvest) = team(&mut core, dir.path());
    let flow = create_workflow(
        &mut core,
        flow(
            harvest,
            vec![
                (split(&[3, 4]), Next::Following),
                (ask(ada, "Pick the grapes."), Next::Step(StepId(5))),
                (approve("Order the crates?"), Next::Step(StepId(5))),
                (post("Pickers, to the field."), Next::Following),
                (StepKind::Join {}, Next::Following),
                (ask(ada, "Press them."), Next::Following),
            ],
        ),
    );
    let run = start(&mut core, flow);
    settle(&mut core);

    let live = run_of(&core, flow);
    assert_eq!(
        threads(&live),
        [(1, 5, ThreadStatus::Arrived), (2, 3, ThreadStatus::AwaitingApproval), (3, 5, ThreadStatus::Arrived)]
    );
    assert_eq!((live.status, live.step_id), (RunStatus::AwaitingApproval, StepId(3)), "the only line still out waits");
    assert_eq!(waiting_approvals(&core), [("Order the crates?".to_string(), Some(3))]);
    assert_eq!(replies(&core, harvest, ada).len(), 1, "nothing after the join has run");

    answer(&mut core, run, None, true).unwrap();
    settle(&mut core);
    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Done);
    assert_eq!(
        path(&over),
        [(1, 0, Done), (2, 1, Done), (3, 2, StepOutcome::Approved), (4, 3, Done), (5, 0, Done), (6, 0, Done)]
    );
    assert!(replies(&core, harvest, ada).concat().contains("Press them."));
}

#[test]
fn a_wait_in_one_line_holds_the_join_while_another_works() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, _, harvest) = team(&mut core, dir.path());
    let flow = create_workflow(&mut core, two_lines(harvest, wait(10), ask(ada, "Pick the grapes.")));
    start(&mut core, flow);
    settle(&mut core);

    let live = run_of(&core, flow);
    assert_eq!(threads(&live), [(1, 2, ThreadStatus::Running), (2, 4, ThreadStatus::Arrived)]);
    let resume_at = live.threads[0].resume_at.unwrap_or_else(|| panic!("the wait has no time"));
    assert_eq!((live.status, live.resume_at), (RunStatus::Running, Some(resume_at)));
    assert_eq!(path(&live), [(1, 0, Done), (2, 1, Waiting), (3, 2, Done)]);
    assert!(replies(&core, harvest, ada).concat().contains("Pick the grapes."), "it worked while the other waited");

    assert!(!core.resume_waiting_runs(Timestamp(resume_at.0 - 1)));
    assert!(core.resume_waiting_runs(resume_at));
    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Done);
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, Done), (3, 2, Done), (4, 0, Done), (5, 0, Done)]);
}

#[test]
fn one_line_awaiting_approval_while_another_works_asks_in_the_channel() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let flow = create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), wait(30)));
    start(&mut core, flow);
    settle(&mut core);

    let live = run_of(&core, flow);
    assert_eq!(threads(&live), [(1, 2, ThreadStatus::AwaitingApproval), (2, 3, ThreadStatus::Running)]);
    assert_eq!(live.status, RunStatus::Running, "the summary waits only when every line does");
    assert!(live.awaits_approval());
    let asking = |core: &Core| core.snapshot().channels.iter().any(|c| c.channel.id == harvest && c.asking);
    assert!(asking(&core), "the approval shows as waiting for you");

    answer(&mut core, live.id, Some(2), true).unwrap();
    assert!(!asking(&core), "nothing waits once it's answered");
}

// Failure

#[test]
fn a_line_that_fails_stops_the_others_and_their_waiting_work() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, _, harvest) = team(&mut core, dir.path());
    let decide = StepKind::Decide { agent: ada, question: "answer Maybe.".into(), on_no: None };
    // Ada does line A first; line B's step waits in her queue.
    let flow = create_workflow(&mut core, two_lines(harvest, decide, ask(ada, "Wash the crates.")));
    start(&mut core, flow);
    settle(&mut core);

    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Failed);
    let why = "step 2's answer wasn't yes or no".to_string();
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, StepOutcome::Failed { why }), (3, 2, Stopped)]);
    assert_eq!((over.step_id, over.threads.len()), (StepId(2), 0), "it ended where the line failed");
    assert_eq!(replies(&core, harvest, ada), ["Maybe."], "line B's step never ran");
    assert!(core.waiting(ada, harvest).is_empty());
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some(
            "Workflow “Harvest” stopped: step 2's answer wasn't yes or no. The steps running at once with it stopped \
             too."
        )
    );
}

#[test]
fn a_line_that_fails_stops_another_lines_turn_mid_way() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    // Both agents stop on a permission question, so both turns are mid-way at once.
    let flow = create_workflow(
        &mut core,
        two_lines(
            harvest,
            ask(ada, "Pick the grapes, permission please."),
            ask(beka, "Wash the crates, permission please."),
        ),
    );
    start(&mut core, flow);
    let asked = Instant::now();
    while core.permissions(harvest).len() < 2 {
        assert!(asked.elapsed() < Duration::from_secs(20), "both agents should ask");
        core.poll();
        std::thread::sleep(Duration::from_millis(10));
    }
    let said = replies(&core, harvest, beka);

    // Dismissing Ada's question cancels her turn, which fails line A and so the run.
    core.execute(Command::AnswerPermission { channel: harvest, agent: ada, option_id: None, thread: None }).unwrap();
    settle(&mut core);

    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Failed);
    let why = "it was stopped".to_string();
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, StepOutcome::Failed { why }), (3, 2, Stopped)]);
    assert!(core.permissions(harvest).is_empty(), "Beka's question went with her turn");
    assert_eq!(replies(&core, harvest, beka), said, "Beka posted nothing more");
    assert!(!core.any_busy());
}

#[test]
fn a_rejection_without_a_branch_in_one_line_ends_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let flow = create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), wait(30)));
    let run = start(&mut core, flow);
    settle(&mut core);
    assert_eq!(run_of(&core, flow).status, RunStatus::Running, "one line waits for you, the other for time");

    answer(&mut core, run, Some(2), false).unwrap();
    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Rejected);
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, StepOutcome::Rejected { note: None }), (3, 2, Stopped)]);
    assert_eq!(over.resume_at, None);
    assert!(!core.resume_waiting_runs(Timestamp(i64::MAX)), "the wait went with the run");
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some("Workflow “Harvest” stopped: you rejected step 2. The steps running at once with it stopped too.")
    );
}

// Answers

#[test]
fn an_answer_names_its_approval_when_two_wait() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let flow =
        create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), approve("Call the pickers?")));
    let run = start(&mut core, flow);
    assert_eq!(run_of(&core, flow).status, RunStatus::AwaitingApproval);
    assert_eq!(
        waiting_approvals(&core),
        [("Order the crates?".to_string(), Some(2)), ("Call the pickers?".to_string(), Some(3))]
    );

    let unsure = answer(&mut core, run, None, true);
    assert!(matches!(unsure, Err(CoreError::ApprovalAmbiguous)), "{unsure:?}");
    assert_eq!(CoreError::ApprovalAmbiguous.to_string(), "Say which approval: this run waits at more than one.");
    assert_eq!(approvals(&core, harvest), [(Some(2), None), (Some(3), None)], "nothing was answered");

    answer(&mut core, run, Some(3), true).unwrap();
    assert_eq!(threads(&run_of(&core, flow)), [(1, 2, ThreadStatus::AwaitingApproval), (2, 4, ThreadStatus::Arrived)]);
    assert_eq!(approvals(&core, harvest), [(Some(2), None), (Some(3), Some(true))], "the card answered is its own");
    assert!(matches!(answer(&mut core, run, Some(3), true), Err(CoreError::ApprovalAnswered)));

    answer(&mut core, run, None, true).unwrap();
    assert_eq!(run_of(&core, flow).status, RunStatus::Done, "one left waiting: an answer without a step is for it");
    assert_eq!(approvals(&core, harvest), [(Some(2), Some(true)), (Some(3), Some(true))]);
}

// Agents

#[test]
fn the_same_agent_in_two_lines_works_them_in_turn() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, _, harvest) = team(&mut core, dir.path());
    let flow =
        create_workflow(&mut core, two_lines(harvest, ask(ada, "Pick the grapes."), ask(ada, "Wash the crates.")));
    start(&mut core, flow);
    let queued: Vec<String> = core.waiting(ada, harvest).into_iter().map(|w| w.preview).collect();
    assert!(queued.iter().any(|p| p.contains("Wash the crates.")), "line B waits its turn: {queued:?}");

    settle(&mut core);
    assert_eq!(run_of(&core, flow).status, RunStatus::Done);
    let said = replies(&core, harvest, ada);
    assert_eq!(said.len(), 2, "{said:?}");
    assert!(said[0].contains("Pick the grapes.") && said[1].contains("Wash the crates."), "{said:?}");
}

// Mid-run

#[test]
fn an_edit_that_removes_one_lines_step_cancels_the_run() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let flow =
        create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), approve("Call the pickers?")));
    start(&mut core, flow);

    // Line B now goes straight to Wait for all.
    let mut edited = core.workflow(flow).unwrap().spec.clone();
    edited.steps.retain(|s| s.id != StepId(3));
    edited.steps[0].kind = split(&[4]);
    core.execute(Command::UpdateWorkflow { workflow: flow, spec: edited }).unwrap();

    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Cancelled);
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, Stopped), (3, 2, Stopped)]);
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some(
            "Workflow “Harvest” stopped: the step it was on was removed. The steps running at once with it stopped too."
        )
    );
}

#[test]
fn removing_the_split_and_join_mid_run_cancels_it() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let flow =
        create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), approve("Call the pickers?")));
    start(&mut core, flow);

    // Both approvals stay, now one after the other.
    let mut edited = core.workflow(flow).unwrap().spec.clone();
    edited.steps.retain(|s| !matches!(s.kind, StepKind::Split { .. } | StepKind::Join {}));
    for step in &mut edited.steps {
        step.next = Next::Following;
    }
    core.execute(Command::UpdateWorkflow { workflow: flow, spec: edited }).unwrap();

    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Cancelled);
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, Stopped), (3, 2, Stopped)]);
    assert!(waiting_approvals(&core).is_empty());
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some("Workflow “Harvest” stopped: the steps it was running at once were changed.")
    );
}

#[test]
fn adding_a_line_mid_run_cancels_it_but_rewording_a_step_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (_, _, harvest) = team(&mut core, dir.path());
    let flow =
        create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), approve("Call the pickers?")));
    start(&mut core, flow);

    let mut edited = core.workflow(flow).unwrap().spec.clone();
    edited.steps[1].kind = approve("Order the big crates?");
    core.execute(Command::UpdateWorkflow { workflow: flow, spec: edited.clone() }).unwrap();
    assert_eq!(core.active_run(flow).map(|r| r.status), Some(RunStatus::AwaitingApproval), "same lines, new words");

    let truck = Step { id: StepId(6), at: None, kind: approve("Hire a truck?"), next: Next::Step(StepId(4)) };
    edited.steps[2].next = Next::Step(StepId(4));
    edited.steps.insert(3, truck);
    edited.steps[0].kind = split(&[3, 6]);
    core.execute(Command::UpdateWorkflow { workflow: flow, spec: edited }).unwrap();

    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Cancelled);
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, Stopped), (3, 2, Stopped)]);
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some("Workflow “Harvest” stopped: the steps it was running at once were changed.")
    );
}

#[test]
fn a_restart_keeps_waiting_lines_and_fails_a_run_with_one_cut_short() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let (waiting, cut_short) = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        let (ada, _, harvest) = team(&mut core, dir.path());
        let waiting = create_workflow(&mut core, two_lines(harvest, approve("Order the crates?"), wait(10)));
        start(&mut core, waiting);
        settle(&mut core);
        // Started as Rtveli closes: line B's step is under way.
        let spec = two_lines(harvest, approve("Ready to press?"), ask(ada, "[slow] Press the grapes."));
        let cut_short = create_workflow(&mut core, WorkflowSpec { name: "Pressing".into(), ..spec });
        start(&mut core, cut_short);
        (waiting, cut_short)
    };

    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    let live = core.active_run(waiting).cloned().unwrap_or_else(|| panic!("the waiting run was lost"));
    assert_eq!(threads(&live), [(1, 2, ThreadStatus::AwaitingApproval), (2, 3, ThreadStatus::Running)]);
    let resume_at = live.threads[1].resume_at.unwrap_or_else(|| panic!("the wait lost its time"));
    assert_eq!(path(&live), [(1, 0, Done), (2, 1, Waiting), (3, 2, Waiting)]);

    let why = "Rtveli closed in the middle of a step".to_string();
    let over = run_of(&core, cut_short);
    assert_eq!(over.status, RunStatus::Failed);
    assert_eq!(path(&over), [(1, 0, Done), (2, 1, Stopped), (3, 2, StepOutcome::Failed { why })]);

    answer(&mut core, live.id, None, true).unwrap();
    assert!(core.resume_waiting_runs(resume_at));
    assert_eq!(run_of(&core, waiting).status, RunStatus::Done);
}

// Loops and order

#[test]
fn a_loop_inside_a_line_stops_the_run_at_its_limit() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, _, harvest) = team(&mut core, dir.path());
    // Asked again each time Ada says no.
    let again = StepKind::Decide { agent: ada, question: "answer No.".into(), on_no: Some(StepId(2)) };
    let flow = create_workflow(&mut core, two_lines(harvest, again, approve("Order the crates?")));
    start(&mut core, flow);
    settle(&mut core);

    let over = run_of(&core, flow);
    assert_eq!(over.status, RunStatus::Failed);
    let decided = path(&over).into_iter().filter(|(step, ..)| *step == 2).count();
    assert_eq!(decided, 5, "the most a step runs in one run");
    assert_eq!(path(&over).iter().find(|e| e.0 == 3), Some(&(3, 2, Stopped)));
    assert_eq!(
        notices(&core, harvest).last().map(String::as_str),
        Some(
            "Workflow “Harvest” stopped: step 2 ran 5 times in this run. The steps running at once with it stopped too."
        )
    );
}

#[test]
fn a_workflow_with_lines_is_saved_with_each_line_in_order() {
    let dir = tempfile::tempdir().unwrap();
    let mut core = Core::in_memory(Arc::new(|| {})).unwrap();
    let (ada, beka, harvest) = team(&mut core, dir.path());
    // As a canvas might list them: the join, then line B, then line A.
    let listed = flow(
        harvest,
        vec![
            (ask(ada, "Plan the day."), Next::Step(StepId(5))),
            (StepKind::Join {}, Next::End),
            (ask(beka, "Wash the crates."), Next::Step(StepId(2))),
            (ask(ada, "Pick the grapes."), Next::Step(StepId(2))),
            (StepKind::Split { also: vec![StepId(3)] }, Next::Step(StepId(4))),
        ],
    );
    let flow = create_workflow(&mut core, listed);
    let saved: Vec<(u32, Next)> = core.workflow(flow).unwrap().spec.steps.iter().map(|s| (s.id.0, s.next)).collect();
    assert_eq!(
        saved,
        [
            (1, Next::Following),
            (5, Next::Following),
            (4, Next::Step(StepId(2))),
            (3, Next::Following),
            (2, Next::Following)
        ]
    );

    let nested = two_lines(harvest, split(&[]), ask(ada, "Pick."));
    let refused = core.execute(Command::CreateWorkflow { spec: nested });
    assert!(matches!(refused, Err(CoreError::Workflow(WorkflowError::SplitInSplit))), "{refused:?}");
}

// Old data

#[test]
fn a_run_saved_before_lines_ran_at_once_goes_on_as_one_thread() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("rtveli.db");
    let flow_id = {
        let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
        let (_, _, harvest) = team(&mut core, dir.path());
        create_workflow(
            &mut core,
            flow(harvest, vec![(approve("Ship?"), Next::Following), (post("Shipped."), Next::Following)]),
        )
    };
    // As an older build stored a run waiting for approval: no threads.
    {
        let mut store = rtveli_store::Store::open(&db).unwrap();
        let mut run = store.create_run(flow_id, RunTrigger::Manual, None, None).unwrap();
        run.status = RunStatus::AwaitingApproval;
        run.step_id = StepId(1);
        let started_at = run.started_at;
        run.path.push(RunStep {
            step: StepId(1),
            number: 1,
            started_at,
            finished_at: None,
            outcome: Waiting,
            thread: 0,
        });
        store.update_run(&run).unwrap();
    }

    let mut core = Core::open(&db, Arc::new(|| {})).unwrap();
    let run = core.active_run(flow_id).cloned().unwrap_or_else(|| panic!("the run was lost"));
    let one = Thread { id: 0, step_id: StepId(1), step: 0, status: ThreadStatus::AwaitingApproval, resume_at: None };
    assert_eq!(run.threads, [one]);
    assert_eq!(waiting_approvals(&core), [("Ship?".to_string(), Some(1))]);
    answer(&mut core, run.id, None, true).unwrap();
    assert_eq!(path(&run_of(&core, flow_id)), [(1, 0, StepOutcome::Approved), (2, 0, Done)]);
}
